// SPDX-License-Identifier: GPL-3.0-or-later
use super::{store, Requests};
use crate::{
    backend::{repo, Result},
    db,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    process::Command,
};

impl Requests {
    /// Resolve against the target vendor database, even when another profile is booted.
    /// Only APK metadata is writable. No package scripts or deployment checkout are needed.
    pub fn plan(
        &self,
        base: &str,
        deployed: &str,
        cached: bool,
        download: bool,
    ) -> Result<db::Diff> {
        self.validate()?;
        if self.empty() {
            return db::diff(deployed, base);
        }
        crate::events::phase("Preparing package metadata");
        let work = tempfile::Builder::new()
            .prefix("plan-")
            .tempdir_in(store()?)?;
        let root = work.path();
        fs::create_dir(root.join("etc"))?;
        repo(&[
            "checkout",
            "--force-copy",
            "--subpath=/usr/etc/apk",
            base,
            root.join("etc/apk")
                .to_str()
                .ok_or("invalid planning root")?,
        ])?;
        let database = root.join("lib/apk/db");
        fs::create_dir_all(&database)?;
        let raw = repo(&["cat", base, "/usr/lib/apk/db/installed"])?;
        fs::write(database.join("installed"), format!("{raw}\n\n"))?;
        let mut expected = db::parse_inventory(&raw)?;
        // Never enumerate the host's shared APKINDEX files for a fresh
        // simulation. Downloaded OCI transactions already own a private cache.
        let private = root.join("indexes");
        let shared = db::package_cache()?;
        let cache = if !cached && db::transaction_cache().is_none() {
            fs::create_dir(&private)?;
            private.to_str().ok_or("invalid APK cache")?
        } else {
            shared
        };
        let repos = crate::repositories::for_release(&crate::transaction::version(base)?, root)?;
        let apk = || {
            let mut c = Command::new("/sbin/apk");
            c.env("LC_ALL", "C")
                .arg("--root")
                .arg(root)
                .args(["--cache-dir", cache, "--repositories-file"])
                .arg(&repos)
                .args(["--no-progress", "--no-logfile", "--timeout", "20"]);
            if cached {
                c.arg("--no-network");
            }
            c
        };
        if !cached {
            crate::events::phase("Refreshing APK indexes");
            let update = apk().args(["--cache-max-age", "0", "update"]).output()?;
            if !update.status.success() {
                return Err(format!(
                    "APK index refresh failed: {}",
                    String::from_utf8_lossy(&update.stderr).trim()
                )
                .into());
            }
        }
        crate::events::phase("Resolving APK packages");
        let cmd = self.add_command(root, cached, &repos, cache)?;
        let mut simulate = Command::new(cmd.get_program());
        simulate
            .env("LC_ALL", "C")
            .args(["--simulate", "--no-progress", "--no-pretty-print"])
            .args(cmd.get_args());
        crate::weak::constrain(&mut simulate, root, crate::automation::config()?.recommends)?;
        let out = simulate.output()?;
        if !out.status.success() {
            return Err(format!(
                "APK plan failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )
            .into());
        }
        let selections = apply_plan(&mut expected, std::str::from_utf8(&out.stdout)?)?;
        let mut wanted = BTreeMap::new();
        for (tagged, version) in &selections {
            let name = tagged.split('@').next().unwrap();
            let local = self
                .packages
                .get(name)
                .or_else(|| self.replacements.get(name))
                .and_then(|s| s.strip_prefix("file:"));
            if let Some(hash) = local {
                let file = store()?.join(format!("{hash}.apk"));
                if let Some(identity) = adb_identity(&file, name, version)? {
                    expected.insert(name.into(), identity);
                    continue;
                }
                let index = root.join("local.tar.gz");
                if !Command::new("/sbin/apk")
                    .args(["index", "-q", "--no-warnings", "-o"])
                    .arg(&index)
                    .arg(&file)
                    .status()?
                    .success()
                {
                    return Err("invalid local APK identity".into());
                }
                let mut single = BTreeMap::from([(name, (version.as_str(), BTreeSet::new()))]);
                index_identities(&index, &mut single)?;
                expected.insert(
                    name.into(),
                    single
                        .remove(name)
                        .unwrap()
                        .1
                        .pop_first()
                        .ok_or("missing local APK identity")?,
                );
            } else {
                wanted.insert(name, (version.as_str(), BTreeSet::new()));
            }
        }
        if !wanted.is_empty() {
            for file in fs::read_dir(cache)? {
                let file = file?;
                if file.file_name().to_string_lossy().starts_with("APKINDEX.") {
                    index_identities(&file.path(), &mut wanted)?;
                }
            }
            let arch = fs::read_to_string(root.join("etc/apk/arch"))?;
            if !crate::transaction::component(arch.trim()) {
                return Err("invalid APK architecture".into());
            }
            for index in
                crate::repositories::local_indexes(&fs::read_to_string(&repos)?, arch.trim())
            {
                if index.is_file() {
                    index_identities(&index, &mut wanted)?;
                }
            }
            for (name, (version, mut ids)) in wanted {
                if ids.len() != 1 {
                    return Err(
                        format!("ambiguous or missing APK identity for {name}={version}").into(),
                    );
                }
                expected.insert(name.into(), ids.pop_first().unwrap());
            }
        }
        if download {
            let local: BTreeSet<_> = self
                .packages
                .iter()
                .chain(&self.replacements)
                .filter(|(_, v)| v.starts_with("file:"))
                .map(|(k, _)| k.as_str())
                .collect();
            let wanted: Vec<_> = selections
                .iter()
                .filter(|(name, _)| !local.contains(name.split('@').next().unwrap()))
                .map(|(name, ver)| format!("{name}={ver}"))
                .collect();
            if !wanted.is_empty() {
                // Let APK verify the signed index and populate its own content cache.
                crate::events::phase("Downloading APK packages");
                if !apk()
                    .args(["cache", "download", "--"])
                    .args(wanted)
                    .status()?
                    .success()
                {
                    return Err("failed to cache the resolved APKs".into());
                }
            }
        }
        if cache != shared && download {
            for e in fs::read_dir(cache)? {
                let e = e?;
                if e.file_type()?.is_file() {
                    let mut tmp = tempfile::NamedTempFile::new_in(shared)?;
                    std::io::copy(&mut fs::File::open(e.path())?, &mut tmp)?;
                    tmp.as_file().sync_all()?;
                    tmp.persist(std::path::Path::new(shared).join(e.file_name()))?;
                }
            }
        }
        Ok(db::inventory_diff(&db::inventory(deployed)?, &expected))
    }
}

// apk-tools 3 prints one numbered line per simulated change in the C locale.
fn apply_plan(
    installed: &mut BTreeMap<String, String>,
    output: &str,
) -> Result<BTreeMap<String, String>> {
    let mut fetch = BTreeMap::new();
    for line in output.lines().filter(|l| l.starts_with('(')) {
        let (_, change) = line.split_once(") ").ok_or("invalid APK plan row")?;
        let (action, versions) = change
            .rsplit_once(" (")
            .ok_or("invalid APK plan versions")?;
        let versions = versions
            .strip_suffix(')')
            .ok_or("invalid APK plan version")?;
        let (op, tagged) = action.rsplit_once(' ').ok_or("invalid APK plan action")?;
        let name = tagged.split('@').next().unwrap();
        match op {
            "Installing" | "Upgrading" | "Downgrading" | "Replacing" | "Reinstalling" => {
                let version = versions.rsplit(" -> ").next().unwrap();
                installed.insert(name.into(), version.into());
                fetch.insert(tagged.into(), version.into());
            }
            "Purging" => {
                installed.remove(name);
            }
            "Updating pinning" => {}
            _ => return Err(format!("unsupported APK solver operation: {op}").into()),
        }
    }
    Ok(fetch)
}

// Stream signed APK indexes already selected by apk-tools. Never unpack
// repository files into a writable checkout for a metadata-only check.
fn index_identities(
    path: &std::path::Path,
    wanted: &mut BTreeMap<&str, (&str, BTreeSet<String>)>,
) -> Result<()> {
    use std::io::{BufRead, BufReader};
    let mut child = Command::new("tar")
        .arg("-Oxzf")
        .arg(path)
        .arg("APKINDEX")
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    let mut record = String::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line?;
        if line.is_empty() {
            if let Some(name) = record.lines().find_map(|l| l.strip_prefix("P:")) {
                if let Some((version, ids)) = wanted.get_mut(name) {
                    if record
                        .lines()
                        .any(|l| l.strip_prefix("V:") == Some(*version))
                    {
                        ids.insert(
                            db::parse_inventory(&record)?
                                .remove(name)
                                .ok_or("invalid APK index record")?,
                        );
                    }
                }
            }
            record.clear();
        } else if matches!(line.get(..2), Some("C:" | "P:" | "V:" | "A:")) {
            record.push_str(&line);
            record.push('\n');
        }
    }
    if !child.wait()?.success() {
        return Err("cannot inspect APK index".into());
    }
    Ok(())
}

// apk index only accepts v2 archives. Use the v3 package's own identity,
// not the SHA256 of the entire archive reported by mkndx.
fn adb_identity(path: &std::path::Path, name: &str, version: &str) -> Result<Option<String>> {
    use std::io::{Read, Write};
    let mut magic = [0; 3];
    fs::File::open(path)?.read_exact(&mut magic)?;
    if &magic != b"ADB" {
        return Ok(None);
    }
    let out = Command::new("/sbin/apk")
        .args(["adbdump", "--format", "json"])
        .arg(path)
        .output()?;
    if !out.status.success() {
        return Err("cannot read APK v3 metadata".into());
    }
    let data: serde_json::Value = serde_json::from_slice(&out.stdout)?;
    let info = &data["info"];
    if info["name"] != name || info["version"] != version {
        return Err("APK solver selected a different local package".into());
    }
    let arch = info["arch"].as_str().ok_or("missing local architecture")?;
    let hash = info["hashes"]
        .as_str()
        .filter(|h| h.len() == 40 && h.is_ascii())
        .ok_or("unsupported APK identity")?;
    let bytes = (0..hash.len())
        .step_by(2)
        .map(|n| u8::from_str_radix(&hash[n..n + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut child = Command::new("/bin/base64")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(&bytes)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err("cannot encode APK identity".into());
    }
    Ok(Some(format!(
        "{version} {arch} Q1{}",
        std::str::from_utf8(&out.stdout)?.trim()
    )))
}
