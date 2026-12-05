// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{check, output, Result};
use std::{
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt},
    },
    path::{Path, PathBuf},
};

fn identity(path: &Path, tag: &str) -> Result<String> {
    output(
        "blkid",
        &[
            "-p",
            "-s",
            tag,
            "-o",
            "value",
            path.to_str().ok_or("Invalid device")?,
        ],
    )
}
pub fn partition() -> Result<PathBuf> {
    let mount = if Path::new("/run/ostree-booted").exists() {
        output("/usr/libexec/alcard/ostree-storage", &[])?;
        "/sysroot"
    } else {
        "/"
    };
    let mm = output("findmnt", &["-nro", "MAJ:MIN", "-M", mount])?;
    let part = fs::canonicalize(Path::new("/sys/dev/block").join(mm))?;
    check(
        fs::read_to_string(part.join("partition"))?.trim() == "2",
        "ROOT must be partition 2",
    )?;
    let disk = part.parent().ok_or("Missing parent disk")?;
    let dev = |p: &Path| -> Result<PathBuf> {
        let node = Path::new("/dev").join(p.file_name().ok_or("Invalid sysfs device")?);
        let meta = fs::metadata(&node)?;
        let id = meta.rdev();
        check(
            meta.file_type().is_block_device()
                && fs::read_to_string(p.join("dev"))?.trim()
                    == format!("{}:{}", libc::major(id), libc::minor(id)),
            "Block device identity mismatch",
        )?;
        Ok(node)
    };
    check(
        identity(&dev(&part)?, "TYPE")? == "ext4"
            && identity(&dev(&part)?, "LABEL")? == "ALCARDROOT"
            && identity(&dev(disk)?, "PTTYPE")? == "dos",
        "Expected an Alcard MBR/ext4 system",
    )?;
    for item in fs::read_dir(disk)? {
        let sibling = item?.path();
        if fs::read_to_string(sibling.join("partition")).is_ok_and(|s| s.trim() == "1") {
            let boot = dev(&sibling)?;
            check(
                identity(&boot, "TYPE")? == "vfat" && identity(&boot, "LABEL")? == "ALCARDBOOT",
                "Unexpected BOOT filesystem",
            )?;
            let mm = fs::read_to_string(sibling.join("dev"))?;
            check(
                !fs::read_to_string("/proc/self/mountinfo")?
                    .lines()
                    .any(|l| l.split_whitespace().nth(2) == Some(mm.trim())),
                "BOOT is already mounted",
            )?;
            return Ok(boot);
        }
    }
    Err("Missing BOOT partition".into())
}
pub fn with_fat<T>(write: bool, run: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let device = partition()?;
    // A private namespace also releases the mount if the process is killed.
    if unsafe { libc::unshare(libc::CLONE_NEWNS) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    output("mount", &["--make-rprivate", "/"])?;
    let mount = "/run/alcard-bootctl-fat";
    fs::create_dir_all(mount)?;
    let flags = if write {
        "rw,nosuid,nodev,noexec,umask=077"
    } else {
        "ro,nosuid,nodev,noexec,umask=077"
    };
    output(
        "mount",
        &[
            "-t",
            "vfat",
            "-o",
            flags,
            device.to_str().ok_or("Invalid device")?,
            mount,
        ],
    )?;
    let result = run(Path::new(mount));
    output("umount", &[mount])?;
    result
}
pub fn free_space(mount: &Path) -> Result<u64> {
    let c = std::ffi::CString::new(mount.as_os_str().as_bytes())?;
    let mut stat = std::mem::MaybeUninit::uninit();
    if unsafe { libc::statvfs(c.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stat = unsafe { stat.assume_init() };
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

pub fn flags() -> Result<u32> {
    let words = output("vcmailbox", &["0x00030064", "4", "0", "0"])?;
    parse_flags(&words)
}
pub fn parse_flags(words: &str) -> Result<u32> {
    let values = words
        .split_whitespace()
        .map(|s| u32::from_str_radix(s.strip_prefix("0x").unwrap_or(""), 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    match values.as_slice() {
        [28, 0x80000000, 0x00030064, 4, 0x80000004, value, 0] => Ok(*value),
        _ => Err("Invalid mailbox readback".into()),
    }
}
pub fn set_trial(armed: bool) -> Result<()> {
    let old = flags()?;
    let value = if armed { old | 1 } else { old & !1 };
    if old != value {
        output("vcmailbox", &["0x00038064", "4", "0", &value.to_string()])?;
    }
    check(
        flags()? == value,
        "Firmware did not acknowledge the tryboot flag",
    )
}
