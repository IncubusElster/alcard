// SPDX-License-Identifier: GPL-3.0-or-later
use crate::transaction::checksum;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Blob {
    digest: String,
    size: u64,
}
#[derive(Deserialize)]
struct Manifest {
    config: Blob,
    layers: Vec<Blob>,
}

pub(super) struct Download {
    dir: PathBuf,
    missing: BTreeMap<PathBuf, u64>,
    existing_temps: HashSet<OsString>,
    pub total: u64,
}

fn size(path: &Path) -> Option<u64> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

impl Download {
    pub fn new(dir: &Path, manifest: &[u8]) -> Option<Self> {
        // Image indexes have no byte total for the selected platform here.
        let manifest: Manifest = serde_json::from_slice(manifest).ok()?;
        let mut missing = BTreeMap::new();
        for blob in manifest.layers.into_iter().chain([manifest.config]) {
            let digest = blob
                .digest
                .strip_prefix("sha256:")
                .filter(|d| checksum(d))?;
            let file = dir.join("blobs/sha256").join(digest);
            if size(&file) != Some(blob.size) {
                missing.insert(file, blob.size);
            }
        }
        let total = missing.values().try_fold(0u64, |n, b| n.checked_add(*b))?;
        let existing_temps = fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        Some(Self {
            dir: dir.into(),
            missing,
            existing_temps,
            total,
        })
    }
    pub fn received(&self) -> u64 {
        let complete: u64 = self
            .missing
            .iter()
            .filter(|(p, n)| size(p) == Some(**n))
            .map(|(_, n)| n)
            .sum();
        // Skopeo streams each compressed blob into the OCI layout and then renames
        // it to its digest. Ignore files left by previous, interrupted downloads.
        let partial = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .as_encoded_bytes()
                    .starts_with(b"oci-put-blob")
                    && !self.existing_temps.contains(&e.file_name())
            })
            .filter_map(|e| size(&e.path()))
            .fold(0u64, u64::saturating_add);
        complete.saturating_add(partial).min(self.total)
    }
}

pub(super) fn check_capacity(dir: &Path, required: u64) -> crate::backend::Result<()> {
    use std::os::fd::AsRawFd;
    let file = fs::File::open(dir)?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the descriptor stays open and fstatvfs initializes stats on success.
    if unsafe { libc::fstatvfs(file.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stats = unsafe { stats.assume_init() };
    if stats.f_bavail.saturating_mul(stats.f_frsize) < required.saturating_add(32 * 1024 * 1024) {
        return Err("insufficient space for OCI transfer and recovery reserve".into());
    }
    Ok(())
}
