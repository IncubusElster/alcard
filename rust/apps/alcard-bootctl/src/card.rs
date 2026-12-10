// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    bundle::{Bundle, NAMES, SOURCES},
    check, Result,
};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};

pub const FACTORY: &str =
    "[all]\narm_64bit=1\nkernel=alcard-uboot.bin\nauto_initramfs=0\ninclude alcard.cfg\n";
fn slot_config(slot: &str, tree: bool) -> String {
    let profile = if tree {
        format!("device_tree=alcard-{slot}/{}\noverlay_prefix=alcard-{slot}/overlays/\ninclude alcard-{slot}/alcard.cfg", crate::tree::DTB)
    } else {
        "include alcard.cfg".to_owned()
    };
    format!("[all]\narm_64bit=1\nkernel=alcard-{slot}/uboot.bin\nauto_initramfs=0\ncmdline=alcard-{slot}/cmdline.txt\n{profile}\n")
}
fn active(config: &str) -> Result<&'static str> {
    if config == FACTORY {
        return Ok("factory");
    }
    for slot in ["a", "b"] {
        if config == slot_config(slot, false) || config == slot_config(slot, true) {
            return Ok(slot);
        }
    }
    Err("Unrecognized config.txt, preserving existing boot configuration".into())
}
pub(crate) fn write_file(path: &Path, data: &[u8]) -> Result<()> {
    // All writes are serialized by the runtime lock. The reserved temporary
    // name can be reused after a crash without truncating an active file.
    let parent = path.parent().ok_or("Missing parent")?;
    let temp = parent.join("alcard-update.tmp");
    let mut f = File::create(&temp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(temp, path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
pub fn token<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let mut values = line
        .split_ascii_whitespace()
        .filter_map(|s| s.split_once('='))
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| v);
    let first = values.next()?;
    values.next().is_none().then_some(first)
}
pub struct Card<'a> {
    pub fat: &'a Path,
    pub bundle: &'a Bundle,
    pub cmdline: &'a str,
    pub trial_boot: bool,
}
impl Card<'_> {
    fn text(&self, name: &str) -> Result<String> {
        Ok(fs::read_to_string(self.fat.join(name))?)
    }
    pub fn active(&self) -> Result<&'static str> {
        active(&self.text("config.txt")?)
    }
    pub(crate) fn target(&self) -> Result<&'static str> {
        Ok(if self.active()? == "a" { "b" } else { "a" })
    }
    fn direct(&self) -> Result<String> {
        let text = self.text("config-direct.txt")?;
        let classic = "[all]\narm_64bit=1\nkernel=vmlinuz-rpi\ninitramfs initramfs-rpi followkernel\ninclude alcard.cfg\n";
        let atomic = classic.replace("include", "cmdline=cmdline-recovery.txt\ninclude");
        check(
            text == classic || text == atomic,
            "Unrecognized direct recovery configuration",
        )?;
        for name in [
            "boot.scr",
            "alcard-uboot.bin",
            "alcard-menu.img",
            "vmlinuz-rpi",
            "initramfs-rpi",
            "alcard.cfg",
        ] {
            check(
                fs::metadata(self.fat.join(name))?.len() > 0,
                "Incomplete factory boot files",
            )?;
        }
        let board = self.text("alcard.cfg")?;
        for line in board
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            check(
                line == "[all]"
                    || [
                        "dtoverlay=",
                        "dtparam=",
                        "enable_uart=",
                        "camera_auto_detect=",
                    ]
                    .iter()
                    .any(|k| line.starts_with(k)),
                "Unrecognized board configuration on FAT",
            )?;
        }
        for name in [
            "autoboot.txt",
            "extlinux/extlinux.conf",
            "boot/extlinux/extlinux.conf",
            "boot/boot.scr",
            "boot/boot.scr.uimg",
        ] {
            check(
                !self.fat.join(name).try_exists()?,
                "Conflicting boot selector on FAT",
            )?;
        }
        if text == atomic {
            check(
                token(&self.text("cmdline-recovery.txt")?, "ostree")
                    == Some("/ostree/alcard-factory"),
                "Missing factory deployment",
            )?;
        }
        Ok(text)
    }
    pub fn trial_slot(&self) -> Result<Option<&'static str>> {
        let text = self.text("tryboot.txt")?;
        if text == self.direct()? {
            return Ok(None);
        }
        for slot in ["a", "b"] {
            if text == slot_config(slot, false) || text == slot_config(slot, true) {
                return Ok(Some(slot));
            }
        }
        Err("Existing tryboot.txt belongs to another update".into())
    }
    fn args(&self, slot: &str, dt: bool) -> Result<String> {
        let line = self.text("cmdline.txt")?;
        let line = line.trim_end();
        check(
            !line.contains(['\n', '\r'])
                && token(line, "root").is_some()
                && token(line, "root") == token(self.cmdline, "root")
                && !line.split_whitespace().any(|s| {
                    [
                        "alcard.slot=",
                        "alcard.bundle=",
                        "alcard.menu=",
                        "alcard.dt=",
                    ]
                    .iter()
                    .any(|k| s.starts_with(k))
                }),
            "Invalid factory cmdline.txt",
        )?;
        let tree = if dt { " alcard.dt=slot" } else { "" };
        Ok(format!(
            "{line} alcard.slot={slot} alcard.bundle={}{tree}\n",
            self.bundle.id
        ))
    }
    fn verify_loader(&self, slot: &str, dt: bool) -> Result<()> {
        self.bundle.verify(&self.fat.join("boot.scr.uimg"), 3)?;
        for (i, name) in NAMES.iter().enumerate() {
            self.bundle
                .verify(&self.fat.join(format!("alcard-{slot}/{name}")), i)?;
        }
        check(
            self.text(&format!("alcard-{slot}/cmdline.txt"))? == self.args(slot, dt)?,
            "Staged kernel arguments changed",
        )
    }
    fn verified_slot(&self, slot: &str) -> Result<()> {
        self.verify_loader(slot, self.bundle.tree.is_some())?;
        if let Some(tree) = &self.bundle.tree {
            tree.verify(&self.fat.join(format!("alcard-{slot}")))?;
        }
        Ok(())
    }
    pub fn stage(&self, available: u64) -> Result<()> {
        let slot = self.target()?;
        if self.active()? != "factory" && self.current()? {
            return Err("This bundle is already active".into());
        }
        check(
            self.trial_slot()?.is_none(),
            "Finish or cancel the outstanding trial first",
        )?;
        check(
            token(self.cmdline, "alcard.slot") != Some(slot),
            "Reboot into the current default before replacing this slot",
        )?;
        let args = self.args(slot, self.bundle.tree.is_some())?;
        let mut needed = 128 * 1024;
        for i in 0..SOURCES.len() {
            let path = self.bundle.source(i);
            self.bundle.verify(&path, i)?;
            needed += fs::metadata(path)?.len();
        }
        if let Some(tree) = &self.bundle.tree {
            needed += tree.space()?;
        }
        check(available >= needed, "Insufficient free space on BOOT")?;
        let dispatcher = self.fat.join("boot.scr.uimg");
        if dispatcher.try_exists()? {
            self.bundle.verify(&dispatcher, 3)?;
        }
        let dest = self.fat.join(format!("alcard-{slot}"));
        fs::create_dir_all(&dest)?;
        for (i, name) in NAMES.iter().enumerate() {
            write_file(&dest.join(name), &fs::read(self.bundle.source(i))?)?;
            self.bundle.verify(&dest.join(name), i)?;
        }
        if let Some(tree) = &self.bundle.tree {
            tree.stage(&dest)?;
        }
        write_file(&dest.join("cmdline.txt"), args.as_bytes())?;
        if !dispatcher.try_exists()? {
            write_file(&dispatcher, &fs::read(self.bundle.source(3))?)?;
        }
        self.verified_slot(slot)
    }
    pub fn trial(&self) -> Result<()> {
        let slot = self.target()?;
        check(
            token(self.cmdline, "alcard.slot") != Some(slot),
            "Already running the trial slot",
        )?;
        let pending = self.trial_slot()?;
        check(
            pending.is_none() || pending == Some(slot),
            "A different trial is pending",
        )?;
        self.verified_slot(slot)?;
        write_file(
            &self.fat.join("tryboot.txt"),
            slot_config(slot, self.bundle.tree.is_some()).as_bytes(),
        )
    }
    pub fn confirm(&self) -> Result<()> {
        let slot = token(self.cmdline, "alcard.slot")
            .filter(|s| matches!(*s, "a" | "b"))
            .ok_or("Not running a managed boot")?;
        check(
            self.trial_boot
                && token(self.cmdline, "alcard.bundle") == Some(self.bundle.id.as_str())
                && token(self.cmdline, "alcard.menu") == Some(slot)
                && matches!(token(self.cmdline, "alcard.boot"), Some("ext4" | "ostree")),
            "Missing successful candidate, menu or normal Linux boot receipt",
        )?;
        // A trial armed by the rc7 loader still uses the factory DT files.
        // Confirm exactly the selector that actually booted. A later update
        // can stage a separate trial with the signed DT payload.
        let pending_config = self.text("tryboot.txt")?;
        let config = if self.trial_slot()?.is_some() {
            pending_config
        } else {
            self.text("config.txt")?
        };
        if config == slot_config(slot, false) {
            check(
                token(self.cmdline, "alcard.dt").is_none(),
                "Trial used a different DT selector",
            )?;
            self.verify_loader(slot, false)?;
        } else {
            check(
                token(self.cmdline, "alcard.dt") == Some("slot")
                    && self.bundle.tree.is_some()
                    && config == slot_config(slot, true),
                "Unexpected DT trial selector",
            )?;
            self.verified_slot(slot)?;
        }
        let pending = self.trial_slot()?;
        let current = self.active()?;
        if pending.is_none() && current == slot {
            return Ok(());
        }
        check(
            pending == Some(slot),
            "Trial configuration no longer matches this boot",
        )?;
        write_file(&self.fat.join("config.txt"), config.as_bytes())?;
        self.restore_direct()
    }
    pub fn restore_direct(&self) -> Result<()> {
        self.trial_slot()?;
        write_file(&self.fat.join("tryboot.txt"), self.direct()?.as_bytes())
    }
    pub fn current(&self) -> Result<bool> {
        let slot = self.active()?;
        if slot != "factory" {
            return Ok(
                self.text("config.txt")? == slot_config(slot, self.bundle.tree.is_some())
                    && self.verified_slot(slot).is_ok(),
            );
        }
        for (index, name) in ["alcard-uboot.bin", "boot.scr", "alcard-menu.img"]
            .iter()
            .enumerate()
        {
            if !self.bundle.matches(&self.fat.join(name), index)? {
                return Ok(false);
            }
        }
        if let Some(tree) = &self.bundle.tree {
            return Ok(tree.verify(self.fat).is_ok());
        }
        Ok(true)
    }
    pub fn inventory(&self) -> Result<serde_json::Value> {
        let slot = self.active()?;
        let names = if slot == "factory" {
            vec![
                "alcard-uboot.bin".into(),
                "boot.scr".into(),
                "alcard-menu.img".into(),
            ]
        } else {
            NAMES.iter().map(|n| format!("alcard-{slot}/{n}")).collect()
        };
        let mut files = serde_json::Map::new();
        for name in names {
            let hash = super::bundle::digest(&self.fat.join(&name))?;
            files.insert(name, hash.into());
        }
        Ok(
            serde_json::json!({"active":slot,"current":self.current()?,"files":files,"trial":self.trial_slot()?,
            "staged":self.verified_slot(self.target()?).is_ok()}),
        )
    }
}
