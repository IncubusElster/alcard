// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, deployment, events, target::Target};
use std::{path::Path, process::Command};

const ADAPTER: &str = "/usr/libexec/apk-ostree/platform-boot";
const READY: &str = "/run/apk-ostree-reboot-ready";

use crate::deployment::Identity;
use serde::{Deserialize, Serialize};
use std::fs;
const JOURNAL: &str = "/var/lib/apk-ostree/system-update.json";

#[derive(Serialize, Deserialize, PartialEq, Debug, Clone)]
struct Ready {
    deployment: Identity,
    platform: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct Intent {
    previous: Identity,
    commit: String,
    platform: bool,
    // None until the adapter has successfully prepared the candidate.
    prepared: Option<Ready>,
}

pub fn write_state(path: &Path, state: &impl Serialize) -> Result<()> {
    let dir = path.parent().ok_or("missing state directory")?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(tmp.as_file(), state)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
pub fn remove_state(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => fs::File::open(path.parent().unwrap())?.sync_all()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
fn state(helper: Option<&Path>) -> Result<Option<serde_json::Value>> {
    let Some(h) = helper else { return Ok(None) };
    let output = Command::new(h).arg("transaction-status").output()?;
    if !output.status.success() {
        return Err("platform adapter lacks transactional status".into());
    }
    Ok(Some(serde_json::from_slice(&output.stdout)?))
}

const BINDING: &str = "/var/lib/apk-ostree/platform-trial.json";

fn publish_ready(ready: &Ready) -> Result<()> {
    if ready.platform.is_some() {
        write_state(Path::new(BINDING), ready)?;
    }
    write_state(Path::new(READY), ready)
}

fn current() -> Result<Identity> {
    let d = deployment::read_status()?
        .deployments
        .into_iter()
        .find(|d| !d.staged)
        .ok_or("no boot default")?;
    if d.stateroot != crate::cli::stateroot() {
        return Err("global boot default belongs to another stateroot".into());
    }
    Ok(d.identity())
}

fn pending() -> Result<Option<Intent>> {
    match fs::read(crate::cli::shared_var().join("lib/apk-ostree/system-update.json")) {
        Ok(bytes) => {
            let i: Intent = serde_json::from_slice(&bytes)?;
            if !crate::transaction::checksum(&i.commit)
                || !crate::transaction::checksum(&i.previous.checksum)
                || i.previous.stateroot != crate::cli::stateroot()
                || i.prepared.as_ref().is_some_and(|p| {
                    p.platform.is_some() != i.platform
                        || (p.deployment != i.previous
                            && (p.deployment.stateroot != i.previous.stateroot
                                || p.deployment.checksum != i.commit))
                })
            {
                return Err("invalid system-update.json identity".into());
            }
            Ok(Some(i))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn diagnostic() -> Option<String> {
    match pending() {
        Ok(None) => None,
        Ok(Some(i)) => Some(format!("system-update.json pending for {}", i.commit)),
        Err(e) => Some(format!("system-update.json: {e}")),
    }
}

pub fn emergency() -> Result<()> {
    if let Err(e) = invalidate() {
        eprintln!("Platform trial needs manual cancellation from Recovery: {e}");
        remove_state(Path::new(READY))?;
    }
    Ok(())
}

fn abort(intent: &Intent) -> Result<()> {
    if intent.platform
        && !Command::new(ADAPTER)
            .args(["abort", &intent.commit])
            .status()?
            .success()
    {
        return Err("cannot disarm platform trial, retaining recovery journal".into());
    }
    remove_state(Path::new(JOURNAL))
}

// The libostree BLS swap is the commit point. A killed process may leave
// either inventory on disk, including after a helper reports an I/O error.
pub fn recover() -> Result<()> {
    let _gate = crate::active::publication_guard()?;
    let Some(intent) = pending()? else {
        return Ok(());
    };
    let now = current()?;
    if now == intent.previous && (intent.prepared.is_none() || now.checksum != intent.commit) {
        return abort(&intent);
    }
    if now.stateroot != intent.previous.stateroot
        || now.checksum != intent.commit
        || intent.prepared.is_none()
    {
        return Err("unexpected boot order during update recovery".into());
    }
    let mut ready = intent.prepared.as_ref().unwrap().clone();
    if ready.deployment != now {
        if ready.deployment != intent.previous {
            return Err("deployment serial changed during recovery".into());
        }
        ready.deployment = now;
    }
    // /run is cleared on reboot. Never recreate readiness for an already booted OS.
    let status = deployment::read_status()?;
    if !status
        .deployments
        .iter()
        .any(|d| d.booted && d.identity() == ready.deployment)
    {
        if ready.platform != state(adapter()?)? {
            if ready.deployment != intent.previous {
                let previous = status
                    .deployments
                    .iter()
                    .find(|d| d.identity() == intent.previous)
                    .ok_or("cannot recover previous deployment")?;
                crate::boot::rollback(previous)?;
            }
            return abort(&intent);
        }
        publish_ready(&ready)?;
    }
    remove_state(Path::new(JOURNAL))
}

pub fn invalidate() -> Result<()> {
    if !crate::cli::offline() || crate::offline::worker() {
        if let Ok(bytes) = fs::read(READY) {
            if let Ok(ready) = serde_json::from_slice::<Ready>(&bytes) {
                if ready.platform.is_some()
                    && !Command::new(ADAPTER)
                        .args(["abort", &ready.deployment.checksum])
                        .status()?
                        .success()
                {
                    return Err("cannot disarm pending system trial".into());
                }
            }
        }
        remove_state(Path::new(READY))?;
    }
    Ok(())
}

pub fn apply(
    previous: &deployment::Deployment,
    commit: &str,
    base: &str,
    source: &str,
    publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let _gate = crate::active::publication_guard()?;
    invalidate()?;
    let helper = adapter()?;
    if current()? != previous.identity() {
        return Err("boot default changed".into());
    }
    if Target::installed()?.is_some() {
        let target = Target::parse(
            crate::backend::repo(&["cat", base, "/usr/lib/apk-ostree/target.json"])?.as_bytes(),
        )?;
        if let Some(required) = target.platform_boot_abi {
            let h = helper.ok_or("signed target requires platform adapter")?;
            let abi = Command::new(h).arg("abi-version").output()?;
            if !abi.status.success()
                || !matches!(abi.stdout.as_slice(), b"2\n" | b"3\n")
                || (required == 3 && abi.stdout != b"3\n")
            {
                return Err(
                    format!("signed target requires platform adapter ABI {required}").into(),
                );
            }
        }
    }
    if helper.is_some() {
        crate::transaction::Source::parse(source)?.verify(base)?;
        state(helper)?;
    }
    crate::layer::store()?;
    let mut intent = Intent {
        previous: previous.identity(),
        commit: commit.into(),
        platform: helper.is_some(),
        prepared: None,
    };
    let journal = Path::new(JOURNAL);
    write_state(journal, &intent)?;
    let result = (|| -> Result<()> {
        if let Some(h) = helper {
            events::phase("Preparing bootloader update");
            if !Command::new(h)
                .args(["prepare", base, commit])
                .status()?
                .success()
            {
                return Err("platform boot preparation failed".into());
            }
        }
        let platform = state(helper)?;
        if let Some(h) = helper {
            if Command::new(h).arg("abi-version").output()?.stdout == b"3\n" {
                let check = Command::new(h).args(["verify", base, commit]).output()?;
                if !check.status.success()
                    || Some(serde_json::from_slice(&check.stdout)?) != platform
                {
                    return Err("platform trial readback failed or changed".into());
                }
            }
        }
        intent.prepared = Some(Ready {
            deployment: previous.identity(),
            platform,
        });
        write_state(journal, &intent)?;
        publish()?;
        let now = current()?;
        if now.checksum != commit {
            return Err("unexpected boot target".into());
        }
        let ready = intent.prepared.as_mut().unwrap();
        ready.deployment = now;
        if ready.platform != state(helper)? {
            return Err("platform changed during publication".into());
        }
        write_state(journal, &intent)?;
        publish_ready(intent.prepared.as_ref().unwrap())?;
        remove_state(journal)
    })();
    if result.is_err() {
        let now = current()?;
        if now == intent.previous {
            abort(&intent)?;
        } else if now.checksum == intent.commit && now.stateroot == intent.previous.stateroot {
            let previous = deployment::read_status()?
                .deployments
                .into_iter()
                .find(|d| d.identity() == intent.previous)
                .ok_or("cannot recover previous deployment")?;
            crate::boot::rollback(&previous)?;
            abort(&intent)?;
        }
    }
    result
}

pub fn reboot_ready() -> Result<()> {
    let _lock = crate::transaction::lock()?;
    if crate::cli::offline() {
        return Err("cannot reboot an offline sysroot".into());
    }
    let ready: Ready = serde_json::from_slice(&fs::read(READY)?)?;
    if ready
        != (Ready {
            deployment: current()?,
            platform: state(adapter()?)?,
        })
    {
        remove_state(Path::new(READY))?;
        return Err("deployment or platform changed since the system update".into());
    }
    crate::transaction::reboot()
}

fn select(helper: &Path, required: Option<bool>) -> Result<Option<&Path>> {
    if required == Some(false) {
        return Ok(None);
    }
    if !helper.try_exists()? {
        return if required == Some(true) {
            Err("required platform boot adapter is missing".into())
        } else {
            Ok(None)
        };
    }
    match Command::new(helper).arg("applicable").status()?.code() {
        Some(0) => {
            if required == Some(true) {
                let abi = Command::new(helper).arg("abi-version").output()?;
                if !abi.status.success() || !matches!(abi.stdout.as_slice(), b"2\n" | b"3\n") {
                    return Err("required platform boot adapter must implement ABI 2 or 3".into());
                }
            }
            Ok(Some(helper))
        }
        // The adapter can explicitly exclude emulated or unsupported hardware.
        Some(77) => Ok(None),
        _ => Err("cannot determine boot platform".into()),
    }
}

pub fn adapter() -> Result<Option<&'static Path>> {
    let required = Target::installed()?.and_then(|target| target.platform_boot_required);
    select(Path::new(ADAPTER), required)
}

pub fn finish() -> Result<()> {
    let _guard = crate::transaction::lock()?;
    crate::live::reconcile()?;
    if let Some(helper) = adapter()? {
        if !Command::new(helper).arg("finish").status()?.success() {
            return Err("platform boot finalization failed".into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "system_update_tests.rs"]
mod tests;
