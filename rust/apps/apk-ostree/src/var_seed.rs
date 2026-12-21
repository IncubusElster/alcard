// SPDX-License-Identifier: GPL-3.0-or-later
//! Import defaults created by local APKs only when this deployment boots.
use crate::backend::Result;
use std::{
    fs, io,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::Path,
};

const PATH: &str = "usr/lib/apk-ostree/var-seed";

pub fn capture(upper: &Path, tree: &Path) -> Result<()> {
    let changes = upper.join("var");
    if changes.is_dir() {
        let dest = tree.join(PATH);
        if dest.try_exists()? {
            return Err("reserved package seed path already exists".into());
        }
        fs::create_dir_all(&dest)?;
        merge(&changes, &dest, true)?;
    }
    Ok(())
}

pub fn initialize() -> Result<()> {
    let seed = Path::new("/").join(PATH);
    if seed.try_exists()? {
        merge(&seed, Path::new("/var"), true)?;
    }
    Ok(())
}

fn metadata(file: &fs::File, src: &fs::Metadata) -> io::Result<()> {
    // SAFETY: the file descriptor remains open for both operations.
    if unsafe { libc::fchown(file.as_raw_fd(), src.uid(), src.gid()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    file.set_permissions(fs::Permissions::from_mode(src.mode() & 0o1777))?;
    file.sync_all()
}

fn merge(src: &Path, dest: &Path, top: bool) -> Result<()> {
    // Pin the destination directory. Never follow a link in user state.
    let parent = fs::File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(dest)?;
    let base = std::path::PathBuf::from(format!("/proc/self/fd/{}", parent.as_raw_fd()));
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if top
            && matches!(
                name.to_str(),
                Some("cache" | "log" | "tmp" | "run" | "lock")
            )
        {
            continue;
        }
        let target = base.join(name);
        let source = entry.metadata()?;
        let existing = match target.symlink_metadata() {
            Ok(m) => Some(m),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        if source.is_dir() {
            if existing.as_ref().is_some_and(|m| !m.is_dir()) {
                continue;
            }
            if existing.is_none() {
                fs::DirBuilder::new().mode(0o700).create(&target)?;
            }
            merge(&entry.path(), &target, false)?;
            if existing.is_none() {
                let sub = fs::File::options()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(target)?;
                metadata(&sub, &source)?;
            }
        } else if existing.is_none() && source.is_file() {
            let mut temp = tempfile::NamedTempFile::new_in(&base)?;
            io::copy(&mut fs::File::open(entry.path())?, &mut temp)?;
            metadata(temp.as_file(), &source)?;
            temp.persist_noclobber(target)?;
        }
    }
    parent.sync_all()?;
    Ok(())
}
#[cfg(test)]
#[path = "var_seed_tests.rs"]
mod tests;
