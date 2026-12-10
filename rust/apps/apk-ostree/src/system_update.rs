// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, deployment, events, target::Target};
use std::{path::Path, process::Command};

const ADAPTER: &str = "/usr/libexec/apk-ostree/platform-boot";
const READY: &str = "/run/apk-ostree-reboot-ready";

pub fn begin() -> Result<Option<&'static Path>> {
    if !crate::cli::offline() {
        match std::fs::remove_file(READY) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    adapter()
}

/// Called under the transaction lock, after the default boot entry is published.
pub fn complete(helper: Option<&Path>, commit: &str, restart: bool) -> Result<()> {
    if let Some(helper) = helper {
        prepare(helper)?;
    }
    if restart {
        return crate::transaction::reboot();
    }
    if !crate::cli::offline() {
        std::fs::write(READY, commit)?;
    }
    Ok(())
}

pub fn reboot_ready() -> Result<()> {
    let _lock = crate::transaction::lock()?;
    if crate::cli::offline() {
        return Err("cannot reboot an offline sysroot".into());
    }
    let expected = match std::fs::read_to_string(READY) {
        Ok(commit) => commit,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("no completed system update is ready to reboot".into())
        }
        Err(e) => return Err(e.into()),
    };
    let status = deployment::read_status()?;
    if !status
        .deployments
        .iter()
        .any(|d| d.default && d.stateroot == crate::cli::stateroot() && d.checksum == expected)
    {
        return Err("the default deployment has changed since the system update".into());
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
                if !abi.status.success() || abi.stdout != b"2\n" {
                    return Err("required platform boot adapter must implement ABI 2".into());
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
    if let Some(helper) = adapter()? {
        if !Command::new(helper).arg("finish").status()?.success() {
            return Err("platform boot finalization failed".into());
        }
    }
    Ok(())
}

pub fn prepare(helper: &Path) -> Result<()> {
    let mut status = deployment::read_status()?;
    status.load_details()?;
    let target = status
        .deployments
        .iter()
        .find(|d| d.default)
        .ok_or("Missing default deployment")?;
    if !target.base_signature_verified {
        return Err(
            "OS prepared. platform boot preparation requires a verified deployment signature"
                .into(),
        );
    }
    let base = target
        .base_digest
        .strip_prefix("sha256:")
        .ok_or("Missing signed base")?;
    events::phase("Preparing bootloader update");
    if !Command::new(helper)
        .args(["prepare", base, &target.checksum])
        .status()?
        .success()
    {
        return Err("OS prepared. Bootloader preparation failed; retry the system update".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "system_update_tests.rs"]
mod tests;
