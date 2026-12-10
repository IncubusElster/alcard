// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    bundle::{digest, is_digest},
    check, Result,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub const DIR: &str = "usr/share/alcard/bootctl/tree";
pub const INDEX: &str = "usr/share/alcard/bootctl/tree.sha256";
pub const DTB: &str = "bcm2710-rpi-cm0.dtb";

pub struct Tree {
    files: BTreeMap<String, String>,
    root: PathBuf,
}

impl Tree {
    pub fn load(root: &Path, expected: &str) -> Result<Self> {
        let index = root.join(INDEX);
        check(
            is_digest(expected) && digest(&index)? == expected,
            "Invalid signed DT index",
        )?;
        let mut files = BTreeMap::new();
        for line in fs::read_to_string(index)?.lines() {
            let (hash, name) = line.split_once("  ").ok_or("Invalid DT index entry")?;
            let allowed = name == DTB
                || name == "alcard.cfg"
                || name == "overlays/overlay_map.dtb"
                || name
                    .strip_prefix("overlays/")
                    .and_then(|n| n.strip_suffix(".dtbo"))
                    .is_some_and(|stem| {
                        !stem.is_empty()
                            && stem.bytes().all(|c| {
                                c.is_ascii_lowercase()
                                    || c.is_ascii_digit()
                                    || c == b'-'
                                    || c == b'_'
                            })
                    });
            check(
                allowed
                    && is_digest(hash)
                    && files.insert(name.to_owned(), hash.to_owned()).is_none(),
                "Invalid or duplicate DT payload path",
            )?;
        }
        for name in [
            DTB,
            "alcard.cfg",
            "overlays/overlay_map.dtb",
            "overlays/alcard-zero-v5.dtbo",
        ] {
            check(files.contains_key(name), "Incomplete DT payload")?;
        }
        Ok(Self {
            files,
            root: root.join(DIR),
        })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    pub fn verify(&self, dir: &Path) -> Result<()> {
        for (name, hash) in &self.files {
            let path = dir.join(name);
            check(
                fs::metadata(&path)?.len() > 0 && digest(&path)? == *hash,
                &format!("DT payload checksum mismatch: {name}"),
            )?;
        }
        Ok(())
    }

    pub fn space(&self) -> Result<u64> {
        self.verify(&self.root)?;
        let mut bytes = 0;
        for name in self.files.keys() {
            bytes += fs::metadata(self.root.join(name))?.len();
        }
        Ok(bytes)
    }

    pub fn stage(&self, dest: &Path) -> Result<()> {
        let overlays = dest.join("overlays");
        // Only the inactive, unarmed slot reaches stage. Drop overlays that
        // disappeared from the new signed inventory before reusing the slot.
        if overlays.try_exists()? {
            fs::remove_dir_all(&overlays)?;
        }
        fs::create_dir(&overlays)?;
        for name in self.files.keys() {
            super::card::write_file(&dest.join(name), &fs::read(self.root.join(name))?)?;
        }
        self.verify(dest)
    }
}
