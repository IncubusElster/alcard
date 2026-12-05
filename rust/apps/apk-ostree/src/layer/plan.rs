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
        let cache = db::package_cache()?;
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
        let cmd = self.add_command(root, cached, &repos)?;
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
