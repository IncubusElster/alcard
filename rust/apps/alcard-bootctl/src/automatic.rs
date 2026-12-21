// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    bundle::{is_digest, Bundle, SOURCES},
    card::Card,
    check, command, output, system, Result,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const MARKER: &str = "/var/lib/alcard-bootctl/system-trial";
pub const MANIFEST: &str = "usr/share/alcard/bootctl/bundle";

/// Read the vendor files from the verified base, including when the default is layered.
pub fn export(base: &str, path: &Path) -> Result<Bundle> {
    check(is_digest(base), "Invalid signed base checksum")?;
    let extract = |file: &str| -> Result<()> {
        let dest = path.join(file);
        fs::create_dir_all(dest.parent().unwrap())?;
        let out = fs::File::create(dest)?;
        let ok = command("ostree")
            .args(["--repo=/sysroot/ostree/repo", "cat", base, file])
            .stdout(out)
            .status()?;
        check(ok.success(), "Cannot extract signed boot bundle")
    };
    for file in SOURCES.iter().copied().chain([MANIFEST]) {
        extract(file)?;
    }
    let manifest = fs::read_to_string(path.join(MANIFEST))?;
    if Bundle::tree_digest(manifest.lines().next().unwrap_or_default()).is_some() {
        extract(crate::tree::INDEX)?;
    }
    let bundle = Bundle::parse(path, &manifest)?;
    if let Some(tree) = &bundle.tree {
        for name in tree.names() {
            extract(&format!("{}/{name}", crate::tree::DIR))?;
        }
    }
    Ok(bundle)
}

pub fn prepare(card: &Card<'_>, deployment: &str) -> Result<()> {
    check(is_digest(deployment), "Invalid target deployment")?;
    let marker = Path::new(MARKER);
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let receipt = format!(
        "{deployment} {} {} {}\n",
        card.bundle.id,
        card.target()?,
        boot.trim()
    );
    if marker.try_exists()? {
        check(
            fs::read_to_string(marker)? == receipt,
            "Finish or cancel the previous system trial",
        )?;
    } else {
        check(
            card.trial_slot()?.is_none(),
            "Finish or cancel the manual U-Boot trial",
        )?;
        if card.current()? {
            return Ok(());
        }
        card.stage(system::free_space(card.fat)?)?;
        let parent = marker.parent().unwrap();
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(receipt.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(marker)?;
        fs::File::open(parent)?.sync_all()?;
    }
    card.trial()
}

pub fn marker() -> PathBuf {
    PathBuf::from(MARKER)
}

pub fn bound(binding: &serde_json::Value, booted: &serde_json::Value, receipt: &str) -> bool {
    binding["deployment"] == *booted
        && binding["platform"]["system_trial"] == receipt
        && binding["platform"]["tryboot_armed"] == true
}

pub fn finish(card: &Card<'_>) -> Result<()> {
    let receipt = fs::read_to_string(MARKER)?;
    let mut fields = receipt.split_whitespace();
    let (Some(deployment), Some(bundle), Some(slot), Some(issuing_boot), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return Err("Invalid system trial receipt".into());
    };
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    if boot.trim() == issuing_boot {
        return Ok(());
    }
    if !card.trial_boot {
        if let Some(pending) = card.trial_slot()? {
            check(pending == slot, "Another firmware trial is pending")?;
            system::set_trial(false)?;
            card.restore_direct()?;
        }
        fs::remove_file(MARKER)?;
        eprintln!("Firmware trial did not boot. Previous bootloader retained.");
        return Ok(());
    }
    let status: serde_json::Value =
        serde_json::from_str(&output("/usr/bin/apk-ostree", &["status", "--json"])?)?;
    let binding: serde_json::Value =
        serde_json::from_slice(&fs::read("/var/lib/apk-ostree/platform-trial.json")?)?;
    check(
        bound(&binding, &status["boot_default"], &receipt),
        "Missing or mismatched platform trial binding",
    )?;
    let booted = status["deployments"]
        .as_array()
        .and_then(|d| {
            d.iter()
                .find(|d| d["booted"] == true && d["default"] == true)
        })
        .and_then(|d| d["checksum"].as_str())
        .ok_or("Expected the selected default deployment")?;
    check(
        deployment == booted
            && bundle == card.bundle.id
            && super::card::token(card.cmdline, "alcard.slot") == Some(slot),
        "Booted deployment or bundle differs from the requested system update",
    )?;
    card.confirm()?;
    fs::remove_file(MARKER)?;
    Ok(())
}

pub fn validate_trial(s: &serde_json::Value, commit: &str, bundle: &str) -> Result<()> {
    if let Some(receipt) = s["system_trial"].as_str() {
        let fields = receipt.split_whitespace().collect::<Vec<_>>();
        if fields.len() != 4
            || fields[0] != commit
            || fields[1] != bundle
            || s["fat"]["trial"] != fields[2]
            || s["tryboot_armed"] != true
        {
            return Err("platform trial does not match signed boot bundle or firmware flag".into());
        }
    } else if s["tryboot_armed"] != false || !s["fat"]["trial"].is_null() {
        return Err("unverified platform trial state".into());
    }
    Ok(())
}
