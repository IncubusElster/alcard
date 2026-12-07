// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, deployment, events};
use std::{path::Path, process::Command};

/// Hold the deployment lock while selecting the signed base and arming its FAT trial.
pub fn prepare() -> Result<()> {
    let helper = Path::new("/usr/libexec/apk-ostree/platform-boot");
    if !helper.try_exists()? {
        if Path::new("/usr/bin/alcard-bootctl").try_exists()? {
            return Err("install the matching boot integration before updating this system".into());
        }
        return Ok(());
    }
    match Command::new(helper).arg("applicable").status()?.code() {
        Some(77) => return Ok(()),
        Some(0) => (),
        _ => return Err("cannot determine boot platform".into()),
    }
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
