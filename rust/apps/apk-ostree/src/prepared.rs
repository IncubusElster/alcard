// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenRC hosts can prepare an update ahead of publishing its boot entry.
use crate::backend::{repo, Result};
use crate::deployment::Deployment;
use crate::transaction::publish;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
};

const FILE: &str = "/var/lib/apk-ostree/prepared.json";

#[derive(Serialize, Deserialize)]
pub struct Prepared {
    pub commit: String,
    pub version: String,
    pub source: String,
    previous: String,
    previous_serial: u32,
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kargs: Option<Vec<String>>,
}

pub fn load() -> Result<Option<Prepared>> {
    match fs::read(crate::cli::shared_var().join(FILE.trim_start_matches("/var/"))) {
        Ok(data) => Ok(Some(serde_json::from_slice(&data)?)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn stage(
    commit: &str,
    version: &str,
    source: &str,
    default: &Deployment,
    locked: bool,
) -> Result<()> {
    stage_with_args(commit, version, source, default, locked, None)
}

pub fn stage_with_args(
    commit: &str,
    version: &str,
    source: &str,
    default: &Deployment,
    locked: bool,
    kargs: Option<Vec<String>>,
) -> Result<()> {
    let dir = crate::layer::store()?;
    if load()?.is_some() {
        return Err("a prepared deployment already exists; finalize or cancel it first".into());
    }
    crate::events::phase("Preparing next deployment");
    let pending = Prepared {
        commit: commit.into(),
        version: version.into(),
        source: source.into(),
        previous: default.checksum.clone(),
        previous_serial: default.serial,
        locked,
        kargs,
    };
    crate::system_update::invalidate()?;
    let journal = dir.join("stage-intent.json");
    crate::system_update::write_state(&journal, &pending)?;
    repo(&[
        "refs",
        "--force",
        &format!("--create={}", reference()),
        commit,
    ])?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &pending)?;
    tmp.flush()?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(FILE)?;
    fs::File::open(dir)?.sync_all()?;
    crate::system_update::remove_state(&journal)?;
    Ok(())
}

pub fn finish(default: &Deployment, cancel: bool, shutdown: bool) -> Result<()> {
    let Some(pending) = load()? else {
        return Ok(());
    };
    if shutdown && pending.locked {
        return Ok(());
    }
    if !cancel
        && (default.checksum != pending.commit
            || crate::transaction::origin(default)? != pending.source
            || (pending.kargs.is_some()
                && pending.kargs.as_ref() != Some(&crate::kargs::default_args()?)))
    {
        if default.checksum != pending.previous || default.serial != pending.previous_serial {
            return Err("default deployment changed since preparation".into());
        }
        if repo(&["rev-parse", &reference()])? != pending.commit {
            return Err("prepared deployment does not match its pinned commit".into());
        }
        if let Some(kargs) = pending.kargs {
            crate::transaction::publish_with_args(
                &pending.commit,
                &pending.version,
                &pending.source,
                &kargs,
            )?;
        } else {
            publish(&pending.commit, &pending.version, &pending.source)?;
        }
    }
    crate::system_update::invalidate()?;
    fs::remove_file(FILE)?;
    fs::File::open(Path::new(FILE).parent().unwrap())?.sync_all()?;
    reconcile()?;
    Ok(())
}

fn reference() -> String {
    format!("apk-ostree/prepared-roots/{}", crate::cli::stateroot())
}

// The synced JSON is authoritative. A stage interrupted before its rename
// leaves only a private pin, never a deployment to finalize on shutdown.
pub fn reconcile() -> Result<()> {
    let name = reference();
    let current = repo(&["refs", "--list", &name])?.lines().any(|r| r == name);
    if let Some(p) = load()? {
        if !crate::transaction::checksum(&p.commit) {
            return Err("invalid prepared checksum".into());
        }
        if !current || repo(&["rev-parse", &name])? != p.commit {
            repo(&["refs", "--force", &format!("--create={name}"), &p.commit])?;
        }
    } else if current {
        repo(&["refs", "--delete", &name])?;
    }
    crate::system_update::remove_state(Path::new("/var/lib/apk-ostree/stage-intent.json"))
}
