// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, deployment, events};
use std::{fs, path::Path, process::Command};

/// Hold the deployment lock while selecting the signed base and arming its FAT trial.
pub fn prepare() -> Result<()> {
    let compatible = fs::read("/proc/device-tree/compatible").unwrap_or_default();
    if compatible
        .split(|b| *b == 0)
        .any(|v| v == b"raspberrypi,0-compute-module")
        && Command::new("/sbin/apk")
            .args(["info", "--exists", "alcard-board-zero-v5"])
            .status()?
            .success()
    {
        let mut status = deployment::read_status()?;
        status.load_details()?;
        let target = status
            .deployments
            .iter()
            .find(|d| d.default)
            .ok_or("Missing default deployment")?;
        if !target.base_signature_verified {
            return Err("OS prepared. U-Boot requires a verified deployment signature".into());
        }
        let base = target
            .base_digest
            .strip_prefix("sha256:")
            .ok_or("Missing signed base")?;
        events::phase("Preparing bootloader update");
        let helper = Path::new("/usr/bin/alcard-bootctl");
        if !Command::new(helper)
            .args(["prepare-system", base, &target.checksum])
            .status()?
            .success()
        {
            return Err(
                "OS prepared. Bootloader preparation failed; retry the system update".into(),
            );
        }
    }
    Ok(())
}
