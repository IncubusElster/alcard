// SPDX-License-Identifier: GPL-3.0-or-later
//! Import defaults created by local APKs only when this deployment boots.
use crate::backend::Result;
use std::{
    fs, io,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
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

fn metadata(file: &fs::File, src: &fs::Metadata, path: &Path) -> io::Result<()> {
    // SAFETY: the file descriptor remains open for both operations.
    if unsafe { libc::fchown(file.as_raw_fd(), src.uid(), src.gid()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    file.set_permissions(fs::Permissions::from_mode(src.mode() & 0o1777))?;
    let original = fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    copy_attributes(&original, file)?;
    file.sync_all()
}

// Copy data and ACLs, never overlay internals, capabilities or security labels.
fn copy_attributes(source: &fs::File, dest: &fs::File) -> io::Result<()> {
    let fd = source.as_raw_fd();
    // SAFETY: all descriptors remain live. Linux bounds xattr lists and
    // individual values at 64 KiB. Attribute names are NUL terminated.
    unsafe {
        let len = libc::flistxattr(fd, std::ptr::null_mut(), 0);
        if len < 0 {
            let err = io::Error::last_os_error();
            return if err.raw_os_error() == Some(libc::ENOTSUP) {
                Ok(())
            } else {
                Err(err)
            };
        }
        if len == 0 {
            return Ok(());
        }
        let mut names = vec![0u8; len as usize];
        if libc::flistxattr(fd, names.as_mut_ptr().cast(), names.len()) != len {
            return Err(io::Error::last_os_error());
        }
        for name in names.split(|v| *v == 0).filter(|n| {
            n.starts_with(b"user.") && !n.starts_with(b"user.overlay.")
                || matches!(*n, b"system.posix_acl_access" | b"system.posix_acl_default")
        }) {
            let name = std::ffi::CString::new(name)?;
            let mut value = vec![0u8; 65536];
            let n = libc::fgetxattr(fd, name.as_ptr(), value.as_mut_ptr().cast(), value.len());
            if n < 0
                || libc::fsetxattr(
                    dest.as_raw_fd(),
                    name.as_ptr(),
                    value.as_ptr().cast(),
                    n as usize,
                    0,
                ) < 0
            {
                return Err(io::Error::last_os_error());
            }
        }
    }
    Ok(())
}

fn publish(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let src = CString::new(from.as_os_str().as_bytes())?;
    let dst = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: the owned path arguments outlive the syscall.
    if unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            src.as_ptr(),
            libc::AT_FDCWD,
            dst.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    }
    Ok(())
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
                // Publish only complete subtrees. A crash can leave a private
                // temporary directory, never a partially initialized destination.
                let tmp = tempfile::Builder::new()
                    .prefix(".apk-seed-")
                    .tempdir_in(&base)?;
                let child = tmp.path().join("new");
                fs::create_dir(&child)?;
                merge(&entry.path(), &child, false)?;
                metadata(&fs::File::open(&child)?, &source, &entry.path())?;
                publish(&child, &target)?;
            } else {
                merge(&entry.path(), &target, false)?;
            }
        } else if existing.is_none() && source.is_symlink() {
            use std::{ffi::CString, os::unix::ffi::OsStrExt};
            let tmp = tempfile::tempdir_in(&base)?;
            let link = tmp.path().join("new");
            std::os::unix::fs::symlink(fs::read_link(entry.path())?, &link)?;
            let c = CString::new(link.as_os_str().as_bytes())?;
            // SAFETY: lchown changes the private link, never its target.
            if unsafe { libc::lchown(c.as_ptr(), source.uid(), source.gid()) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            publish(&link, &target)?;
        } else if existing.is_none() && source.is_file() {
            let mut temp = tempfile::NamedTempFile::new_in(&base)?;
            io::copy(&mut fs::File::open(entry.path())?, &mut temp)?;
            metadata(temp.as_file(), &source, &entry.path())?;
            temp.persist_noclobber(target)?;
        }
    }
    parent.sync_all()?;
    Ok(())
}
#[cfg(test)]
#[path = "var_seed_tests.rs"]
mod tests;
