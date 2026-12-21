// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    backend::{ostree, repo, Result},
    deployment::read_status,
    layer::Requests,
    transaction::checksum,
};
use std::{collections::BTreeSet, fs, path::Path};

const RETIRED: &str = "/var/lib/apk-ostree/retired-sources.json";
fn retired() -> Result<BTreeSet<String>> {
    match fs::read(RETIRED) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.into()),
    }
}
fn save_retired(sources: &BTreeSet<String>) -> Result<()> {
    let state = crate::layer::store()?;
    let mut file = tempfile::NamedTempFile::new_in(state)?;
    serde_json::to_writer(&mut file, sources)?;
    file.as_file().sync_all()?;
    file.persist(RETIRED)?;
    fs::File::open(state)?.sync_all()?;
    Ok(())
}
pub fn retire_origin(source: &str, keep: bool) -> Result<()> {
    if crate::transaction::Source::parse(source).is_ok() {
        let mut sources = retired()?;
        if keep {
            sources.remove(source);
        } else {
            sources.insert(source.to_owned());
        }
        save_retired(&sources)?;
    }
    Ok(())
}
fn purge_origins(status: &crate::deployment::Status) -> Result<()> {
    let mut sources = retired()?;
    let mut retained = BTreeSet::new();
    for d in status.deployments.iter() {
        let Ok(origin) = crate::transaction::origin(d) else {
            return Ok(());
        };
        retained.insert(origin);
    }
    if let Some(p) = &status.prepared {
        retained.insert(p.source.clone());
    }
    let old = sources.clone();
    for retired in old.difference(&retained) {
        let src = crate::transaction::Source::parse(retired)?;
        let reference = if src.image.is_some() {
            crate::oci::cache_ref(&src)?
        } else {
            retired.clone()
        };
        if repo(&["refs", "--list", &reference])?
            .lines()
            .any(|r| r == reference)
        {
            repo(&["refs", "--delete", &reference])?;
        }
        sources.remove(retired);
    }
    if sources != old {
        save_retired(&sources)?;
    }
    Ok(())
}

pub fn run(args: &[&str]) -> Result<()> {
    if args.iter().any(|a| {
        !matches!(
            *a,
            "--base" | "-b" | "--pending" | "-p" | "--rollback" | "-r" | "--repomd" | "-m"
        )
    }) {
        return Err("expected cleanup [--base] [--pending] [--rollback] [--repomd]".into());
    }
    for a in args {
        let status = read_status()?;
        let d = match *a {
            "--pending" | "-p" => {
                if status.prepared.is_some() {
                    let default = status
                        .deployments
                        .iter()
                        .find(|d| d.default)
                        .ok_or("missing default")?;
                    crate::prepared::finish(default, true, false)?;
                }
                status
                    .deployments
                    .iter()
                    .find(|d| d.pending && !d.booted && d.stateroot == crate::cli::stateroot())
            }
            "--rollback" | "-r" => status.deployments.iter().find(|d| d.rollback && !d.booted),
            "--repomd" | "-m" => {
                let cache = Path::new("/var/cache/apk-ostree/apk");
                if cache.try_exists()? {
                    for entry in fs::read_dir(cache)? {
                        let entry = entry?;
                        if entry.file_type()?.is_file()
                            && entry
                                .file_name()
                                .as_encoded_bytes()
                                .starts_with(b"APKINDEX.")
                        {
                            fs::remove_file(entry.path())?;
                        }
                    }
                }
                None
            }
            _ => None,
        };
        if let Some(d) = d.filter(|deployment| !deployment.pinned) {
            crate::system_update::invalidate()?;
            ostree(&["admin", "undeploy", &d.index.to_string()])?;
        }
    }
    let status = read_status()?;

    let mut bases = BTreeSet::new();
    let mut files = BTreeSet::new();
    let prune = if args.iter().any(|a| matches!(*a, "--base" | "-b")) && status.prepared.is_none() {
        status
            .deployments
            .iter()
            .find(|d| d.default)
            .map(|d| d.identity())
    } else {
        None
    };
    files.extend(crate::oci::registry::collect(
        Path::new("/var/cache/apk-ostree/oci"),
        None,
        prune.as_ref(),
    )?);
    for d in status.deployments.iter() {
        let state = Requests::load(d)?;
        bases.insert(state.base().to_owned());
        files.extend(state.local_files().map(str::to_owned));
    }
    let pins = [
        "apk-ostree/downloads",
        "apk-ostree/live",
        "apk-ostree/prepared-roots",
    ];
    for prefix in pins {
        for reference in repo(&["refs", "--list", prefix])?.lines() {
            if !reference.starts_with(&format!("{prefix}/")) {
                continue;
            }
            // Legacy download refs have no stateroot field. Never guess
            // ownership. Limit enumeration to the two relevant directories.
            if repo(&["ls", reference, "/usr/lib"])?
                .lines()
                .any(|l| l.ends_with(" /usr/lib/apk-ostree"))
                && repo(&["ls", reference, "/usr/lib/apk-ostree"])?
                    .lines()
                    .any(|l| l.ends_with(" /usr/lib/apk-ostree/requests.json"))
            {
                let raw = repo(&["cat", reference, crate::layer::MANIFEST])?;
                let saved: Requests = serde_json::from_str(&raw)?;
                bases.insert(saved.base().into());
                files.extend(saved.local_files().map(str::to_owned));
            }
        }
    }
    // A prepared composition can reference a base that has not booted yet.
    let other_prepared = std::fs::read_dir(crate::cli::sysroot().join("ostree/deploy"))?
        .map(|root| {
            root?
                .path()
                .join("var/lib/apk-ostree/prepared.json")
                .try_exists()
        })
        .collect::<std::io::Result<Vec<_>>>()?
        .contains(&true);
    if !other_prepared && status.prepared.is_none() {
        purge_origins(&status)?;
        for reference in repo(&["refs", "--list", "apk-ostree/bases"])?.lines() {
            if let Some(base) = reference.strip_prefix("apk-ostree/bases/") {
                if checksum(base) && !bases.contains(base) {
                    repo(&["refs", "--delete", reference])?;
                }
            }
        }
        let state = crate::layer::store()?;
        for entry in fs::read_dir(state)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if let Some(sha) = name.strip_suffix(".apk") {
                if checksum(sha) && !files.contains(sha) {
                    fs::remove_file(entry.path())?;
                }
            } else if name.starts_with("compose-") && entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            }
        }
    }
    ostree(&["admin", "cleanup"])?;
    Ok(())
}
