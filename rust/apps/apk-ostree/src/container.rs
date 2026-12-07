// SPDX-License-Identifier: GPL-3.0-or-later
//! APK operations during an OCI image build. These run in a disposable build layer.
use crate::backend::Result;
use std::{fs, io::Write, path::Path, process::Command};

pub fn in_build() -> bool {
    !crate::cli::offline()
        && !Path::new("/run/ostree-booted").exists()
        && (Path::new("/run/.containerenv").exists() || Path::new("/.dockerenv").exists())
        && fs::read_to_string("/usr/lib/os-release").is_ok_and(|release| {
            crate::target::Target::installed().is_ok_and(|t| {
                crate::target::os_matches(&release, t.as_ref().map_or("alcard", |t| &t.os_id))
            })
        })
}

pub fn packages(kind: &str, args: &[String]) -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("container package changes require root".into());
    }
    let mut repos = fs::read_to_string("/etc/apk/repositories")?;
    let mut toggles = Vec::new();
    let mut values = Vec::new();
    let mut release = None;
    let mut cmd = Command::new("/sbin/apk");
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let (op, v) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(a, b)| (a, Some(b)));
        match op {
            "--enablerepo" | "--disablerepo" | "--releasever" => {
                let value = v
                    .or_else(|| iter.next().map(String::as_str))
                    .ok_or("missing repository option value")?;
                if value.chars().any(char::is_control) {
                    return Err("invalid repository option".into());
                }
                match op {
                    "--releasever" => release = Some(value.trim_start_matches('v')),
                    _ => toggles.push((op == "--enablerepo", value)),
                }
            }
            "--dry-run" | "-n" => {
                cmd.arg("--simulate");
            }
            "--cache-only" | "-C" => {
                cmd.arg("--no-network");
            }
            "--force-replacefiles" => {
                cmd.arg("--force-overwrite");
            }
            "--assumeyes" | "-y" | "--allow-inactive" | "--idempotent" => (),
            s if s.starts_with('-') => {
                return Err(format!("unsupported option in an OCI build: {s}").into())
            }
            _ => values.push(arg),
        }
    }
    if values.is_empty() {
        return Err("expected packages".into());
    }
    if !toggles.is_empty() {
        let mut entries: Vec<(String, bool)> = repos
            .lines()
            .filter_map(|s| {
                let s = s.trim();
                let entry = s.trim_start_matches('#').trim_start();
                (entry.starts_with('@') || entry.contains("://") || entry.starts_with('/'))
                    .then(|| (entry.to_owned(), !s.starts_with('#')))
            })
            .collect();
        for (enable, selector) in toggles {
            let mut matched = false;
            for (line, enabled) in &mut entries {
                let tag = line.split_whitespace().next().unwrap_or("");
                let url = line.split_whitespace().last().unwrap_or("");
                if selector == "*"
                    || selector == url
                    || Some(selector) == url.trim_end_matches('/').rsplit('/').next()
                    || tag
                        .strip_prefix('@')
                        .is_some_and(|v| v == selector.trim_start_matches('@'))
                {
                    *enabled = enable;
                    matched = true;
                }
            }
            if !matched {
                if enable
                    && (selector.starts_with("https://")
                        || selector.starts_with("http://")
                        || selector.starts_with('/'))
                {
                    entries.push((selector.into(), true));
                } else {
                    return Err(format!("unknown repository {selector}").into());
                }
            }
        }
        repos = entries
            .into_iter()
            .filter(|(_, enabled)| *enabled)
            .map(|(s, _)| format!("{s}\n"))
            .collect();
    }
    if let Some(release) = release {
        if release.split('.').count() != 2
            || !release
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err("expected Alpine major.minor".into());
        }
        let current = fs::read_to_string("/etc/alpine-release")?;
        let (current, _) = current
            .trim()
            .rsplit_once('.')
            .ok_or("invalid Alpine release")?;
        repos = repos
            .replace(&format!("/v{current}/"), &format!("/v{release}/"))
            .replace("$releasever", release);
    }
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(repos.as_bytes())?;
    if !cmd
        .arg("--repositories-file")
        .arg(file.path())
        .args([if kind == "install" { "add" } else { "del" }, "--"])
        .args(values)
        .status()?
        .success()
    {
        return Err("APK operation in container failed".into());
    }
    Ok(())
}

/// Import a signed embedded commit into an explicitly named, initialized target.
pub fn deploy_from_self(args: &[String]) -> Result<()> {
    use crate::backend::ostree;
    use crate::transaction::{checksum, Source};
    let mut values = Vec::new();
    let mut repository = Path::new("/ostree/repo");
    let mut reboot = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--repo" => repository = Path::new(iter.next().ok_or("missing embedded repository")?),
            "--reboot" => reboot = true,
            _ => values.push(arg),
        }
    }
    let [target, channel] = values.as_slice() else {
        return Err(
            "expected ex deploy-from-self TARGET REMOTE:BRANCH [--repo EMBEDDED_REPO] [--reboot]"
                .into(),
        );
    };
    let source = Source::parse(channel)?;
    if source.image.is_some() {
        return Err("expected an embedded OSTree release branch".into());
    }
    let target = Path::new(target).canonicalize()?;
    let physical = if target.join("sysroot/ostree/repo/config").is_file() {
        target.join("sysroot")
    } else {
        target.clone()
    };
    let sysroot = format!("--sysroot={}", physical.display());
    if reboot && target != Path::new("/") {
        return Err("reboot is available only when operating on the running target".into());
    }
    let _guard = if target == Path::new("/") {
        crate::transaction::lock()?
    } else {
        offline_lock(&physical)?
    };
    let embedded = repository.canonicalize()?;
    let repo = format!("--repo={}", embedded.display());
    let rev = ostree(&[&repo, "rev-parse", source.branch])?;
    if !checksum(&rev) {
        return Err("invalid embedded commit".into());
    }
    let key = target
        .join("etc/apk-ostree/keys")
        .join(format!("{}.pub", source.remote));
    let dst = format!("--repo={}/ostree/repo", physical.display());
    ostree(&[
        &dst,
        "pull-local",
        "--untrusted",
        embedded.to_str().ok_or("invalid repository")?,
        &rev,
    ])?;
    source.verify_at(&dst, &key, &rev)?;
    let version = crate::transaction::version_at(&dst, &rev)?;
    let menu = fs::read_to_string(physical.join("boot/loader/uEnv.txt"))?;
    let original = menu
        .lines()
        .find_map(|l| l.strip_prefix("bootargs="))
        .ok_or("missing target default")?;
    let mut origin = tempfile::NamedTempFile::new()?;
    writeln!(origin, "[origin]\nrefspec={channel}")?;
    let mut cmd = Command::new("/usr/bin/ostree");
    let entry = crate::kargs::tokens(original)?;
    let os = entry
        .iter()
        .find_map(|arg| arg.strip_prefix("ostree=/ostree/"))
        .and_then(|path| {
            let (slot, rest) = path.split_once('/')?;
            matches!(slot, "boot.0" | "boot.1")
                .then(|| rest.split('/').next())
                .flatten()
        })
        .filter(|n| crate::transaction::component(n))
        .ok_or("invalid target boot entry")?;
    cmd.args([
        "admin",
        &sysroot,
        "deploy",
        &format!("--os={os}"),
        "--karg-none",
    ])
    .arg(format!("--origin-file={}", origin.path().display()));
    for arg in crate::kargs::tokens(original)?
        .into_iter()
        .filter(|s| !s.starts_with("ostree=") && !s.starts_with("alcard.version="))
    {
        cmd.arg(format!("--karg-append={arg}"));
    }
    if !cmd
        .arg(format!("--karg=alcard.version={version}"))
        .arg(&rev)
        .status()?
        .success()
    {
        return Err("embedded deployment failed".into());
    }
    println!("Next boot: {version} {rev}");
    if reboot {
        crate::transaction::reboot()?;
    }
    Ok(())
}

pub fn offline_lock(physical: &Path) -> Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(physical.join("ostree/apk-ostree.lock"))?;
    lock.try_lock()?;
    Ok(lock)
}
