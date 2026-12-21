// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

pub(super) fn build(
    file: &Path,
    repo: &Path,
    name: &str,
    dest: &Path,
    opts: &Options,
) -> Result<()> {
    let t = manifest(file)?;
    let ext = t.extensions.get(name).ok_or("unknown extension")?;
    let (packages, details) = match ext {
        Extension::Packages(p) => (p, None),
        Extension::Description(d) => (&d.packages, Some(d)),
    };
    if packages.is_empty() {
        return Err("empty extension".into());
    }
    if details
        .and_then(|d| d.architectures.as_ref())
        .is_some_and(|a| !a.contains(&t.arch))
    {
        return Err(format!("extension {name} excludes {}", t.arch).into());
    }
    let development = match details.and_then(|d| d.kind.as_deref()) {
        Some("development") => true,
        None | Some("os-extension") => false,
        _ => return Err("invalid extension kind".into()),
    };
    if dest.exists() && !dest.join("extension.lock.json").is_file() {
        return Err("destination is not an extension directory".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let work = tempfile::tempdir_in(parent)?;
    let repo = repository(repo)?;
    let rev = opts.base.as_deref().unwrap_or(&t.base);
    if !rev.split('/').all(component) {
        return Err("invalid extension base ref".into());
    }
    for p in &opts.layers {
        ostree(&[
            &repo,
            "pull-local",
            "--untrusted",
            p.to_str().ok_or("invalid layer repository")?,
            rev,
        ])?;
    }
    let base = ostree(&[&repo, "rev-parse", rev])?;
    let solve = tempfile::tempdir_in(parent)?;
    let tree = solve.path().join("root");
    if let Some(root) = &opts.source {
        if !Command::new("/bin/cp")
            .args(["-a", "--reflink=auto"])
            .arg(root)
            .arg(&tree)
            .status()?
            .success()
        {
            return Err("cannot stage extension base".into());
        }
    } else {
        ostree(&[
            &repo,
            "checkout",
            "--force-copy",
            &base,
            tree.to_str().ok_or("invalid solver path")?,
        ])?;
    }
    let before = inventory(&tree)?;
    fs::rename(tree.join("usr/etc"), tree.join("etc"))?;
    if fs::read_to_string(tree.join("etc/apk/arch"))?.trim() != t.arch {
        return Err("extension architecture differs from base".into());
    }
    let mut packages = packages.clone();
    if let Some(name) = details.and_then(|d| d.match_base_evr.as_ref()) {
        let version = before.get(name).ok_or("extension base package not found")?;
        for spec in &mut packages {
            if !crate::layer::package_name(spec) {
                return Err("match-base-evr requires plain package names".into());
            }
            spec.push('=');
            spec.push_str(crate::db::version_of(version));
        }
    }
    let repositories = solve.path().join("repositories");
    let mut sources = fs::read_to_string(&t.repositories)?;
    if let Some(d) = details {
        for src in &d.repos {
            if src.chars().any(char::is_control) {
                return Err("invalid extension repository".into());
            }
            let line = if src.starts_with('/') || src.starts_with("https://") {
                src.as_str()
            } else {
                sources
                    .lines()
                    .filter_map(|s| s.split_once(char::is_whitespace))
                    .find(|(tag, _)| tag.strip_prefix('@') == Some(src.as_str()))
                    .map(|(_, url)| url.trim())
                    .ok_or("missing extension repository tag")?
            }
            .to_owned();
            sources.push('\n');
            sources.push_str(&line);
            sources.push('\n');
        }
    }
    fs::write(&repositories, sources)?;
    let extra = if development {
        packages
    } else {
        let mut add = Command::new("/sbin/apk");
        opts.apk(&mut add)?;
        if !add
            .arg("--root")
            .arg(&tree)
            .args(["--arch", &t.arch, "--repositories-file"])
            .arg(&repositories)
            .args(["add", "--no-scripts", "--"])
            .args(&packages)
            .status()?
            .success()
        {
            return Err("extension dependencies conflict with the base".into());
        }
        let after = inventory(&tree)?;
        if before.iter().any(|(name, v)| after.get(name) != Some(v)) {
            return Err("extension would replace or remove base packages".into());
        }
        after
            .iter()
            .filter(|(p, _)| !before.contains_key(*p))
            .map(|(p, v)| format!("{p}={}", crate::db::version_of(v)))
            .collect()
    };
    // apk fetch without --recursive selects package names. Fetch all indexed
    // versions for an exact pin and retain only the requested signed archive.
    // A development extension may have dependencies unsatisfiable on this base.
    for request in extra {
        let downloads = tempfile::tempdir_in(solve.path())?;
        let mut fetch = Command::new("/sbin/apk");
        opts.apk(&mut fetch)?;
        fetch
            .args(["--arch", &t.arch, "--keys-dir"])
            .arg(tree.join("etc/apk/keys"))
            .arg("--repositories-file")
            .arg(&repositories)
            .arg("fetch");
        let (name, pin) = if let Some((name, version)) = request.split_once('=') {
            if !component(version) {
                return Err("invalid extension package version".into());
            }
            fetch.arg("--all-matches");
            (name, Some(format!("{name}-{version}.apk")))
        } else {
            (request.as_str(), None)
        };
        if !crate::layer::package_name(name) {
            return Err("extensions require a package name or exact version pin".into());
        }
        if !fetch
            .arg("--output")
            .arg(downloads.path())
            .args(["--", name])
            .status()?
            .success()
        {
            return Err("cannot fetch extension APK".into());
        }
        let file = if let Some(pin) = pin {
            downloads.path().join(pin)
        } else {
            let files = fs::read_dir(downloads.path())?.collect::<std::io::Result<Vec<_>>>()?;
            let [file] = files.as_slice() else {
                return Err("expected one selected extension APK".into());
            };
            file.path()
        };
        if !file.is_file() {
            return Err(format!("missing resolved extension {request}").into());
        }
        fs::rename(
            &file,
            work.path()
                .join(file.file_name().ok_or("missing APK name")?),
        )?;
    }
    let mut lock = BTreeMap::new();
    for entry in fs::read_dir(work.path())? {
        let entry = entry?;
        if !Command::new("/sbin/apk")
            .arg("--keys-dir")
            .arg(tree.join("etc/apk/keys"))
            .arg("verify")
            .arg(entry.path())
            .status()?
            .success()
        {
            return Err("extension APK signature failed".into());
        }
        let out = Command::new("/usr/bin/sha256sum")
            .arg(entry.path())
            .output()?;
        let hex = std::str::from_utf8(&out.stdout)?
            .split_whitespace()
            .next()
            .filter(|v| checksum(v))
            .ok_or("missing APK checksum")?;
        if !out.status.success() {
            return Err("cannot hash extension".into());
        }
        lock.insert(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "invalid APK filename")?,
            hex.to_owned(),
        );
    }
    let mut manifest = fs::File::create(work.path().join("extension.lock.json"))?;
    serde_json::to_writer_pretty(&mut manifest, &lock)?;
    manifest.flush()?;
    if dest.exists() {
        let previous: BTreeMap<String, String> =
            serde_json::from_reader(fs::File::open(dest.join("extension.lock.json"))?)?;
        if previous == lock
            && lock.iter().all(|(name, digest)| {
                Command::new("/usr/bin/sha256sum")
                    .arg(dest.join(name))
                    .output()
                    .is_ok_and(|out| {
                        out.status.success()
                            && String::from_utf8_lossy(&out.stdout)
                                .split_whitespace()
                                .next()
                                == Some(digest)
                    })
            })
        {
            return Ok(());
        }
        exchange(work.path(), dest)?;
    } else {
        fs::rename(work.path(), dest)?;
    }
    touch(opts)
}
