// SPDX-License-Identifier: GPL-3.0-or-later
use super::{check, output, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const SOURCES: [&str; 4] = [
    "usr/share/u-boot/rpi_arm64/u-boot.bin",
    "usr/share/alcard/boot/boot.scr",
    "usr/share/alcard/boot/menu.img",
    "usr/share/alcard/bootctl/dispatch.scr",
];
pub const NAMES: [&str; 3] = ["uboot.bin", "boot.scr", "menu.img"];

pub struct Bundle {
    pub version: String,
    pub id: String,
    hashes: Vec<String>,
    pub tree: Option<crate::tree::Tree>,
    root: PathBuf,
}

pub fn digest(path: &Path) -> Result<String> {
    let text = output("sha256sum", &[path.to_str().ok_or("Invalid path")?])?;
    let hash = text.split_whitespace().next().ok_or("Missing digest")?;
    check(is_digest(hash), "Invalid SHA256 output")?;
    Ok(hash.into())
}

pub fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|v| v.is_ascii_hexdigit() && !v.is_ascii_uppercase())
}

impl Bundle {
    pub fn installed() -> Result<Self> {
        Self::parse(
            Path::new("/"),
            option_env!("ALCARD_BOOTCTL_MANIFEST")
                .ok_or("No signed-package build manifest in this binary")?,
        )
    }
    pub fn parse(root: &Path, manifest: &str) -> Result<Self> {
        let mut lines = manifest.lines();
        let version = lines.next().ok_or("Missing package versions")?.to_owned();
        let protocols: Vec<_> = version
            .split_whitespace()
            .filter_map(|s| s.strip_prefix("protocol="))
            .collect();
        check(
            matches!(protocols.as_slice(), [] | ["1"] | ["2"]),
            "Unsupported boot bundle protocol",
        )?;
        let id = lines.next().ok_or("Missing bundle identity")?.to_owned();
        let hashes: Vec<_> = lines.map(str::to_owned).collect();
        check(
            is_digest(&id) && hashes.len() == SOURCES.len() && hashes.iter().all(|h| is_digest(h)),
            "Invalid package build manifest",
        )?;
        let tree = Self::tree_digest(&version)
            .map(|hash| crate::tree::Tree::load(root, hash))
            .transpose()?;
        Ok(Self {
            tree,
            root: root.into(),
            id,
            version,
            hashes,
        })
    }
    pub fn tree_digest(version: &str) -> Option<&str> {
        version
            .split_whitespace()
            .find_map(|v| v.strip_prefix("tree-sha256="))
    }
    pub fn firmware_version(&self) -> Result<&str> {
        self.version
            .split_whitespace()
            .next()
            .and_then(|s| s.strip_prefix("u-boot-raspberrypi="))
            .and_then(|s| s.rsplit_once("-r"))
            .map(|(version, _)| version)
            .ok_or_else(|| "Invalid U-Boot package version".into())
    }
    pub fn permits_update_from(&self, running: &str) -> Result<bool> {
        match output("apk", &["version", "-t", running, self.firmware_version()?])?.as_str() {
            "<" | "=" => Ok(true),
            ">" => Ok(false),
            _ => Err("Cannot compare U-Boot versions".into()),
        }
    }
    pub fn source(&self, index: usize) -> PathBuf {
        self.root.join(SOURCES[index])
    }
    pub fn matches(&self, path: &Path, index: usize) -> Result<bool> {
        Ok(digest(path)? == self.hashes[index])
    }
    pub fn verify(&self, path: &Path, index: usize) -> Result<()> {
        check(
            fs::metadata(path)?.len() > 0 && digest(path)? == self.hashes[index],
            &format!("Signed package checksum mismatch: {}", path.display()),
        )
    }
}
