// SPDX-License-Identifier: GPL-3.0-or-later
//! Cancel a running local CLI or bus worker, including its solver subprocess.
use crate::backend::Result;
use std::{
    fs,
    io::{self, IsTerminal},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::MetadataExt,
    },
};

pub const LOCK: &str = "/run/apk-ostree.lock";

pub fn isolate_group() -> Result<()> {
    // Interactive shells already put foreground jobs in a process group. Keep
    // the terminal foreground group intact for kargs --editor.
    if !io::stdin().is_terminal()
        && unsafe { libc::getpgrp() } != std::process::id() as i32
        && unsafe { libc::setpgid(0, 0) } != 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

fn owner(meta: &fs::Metadata) -> Result<Option<i32>> {
    let key = format!(
        "{:02x}:{:02x}:{}",
        libc::major(meta.dev()),
        libc::minor(meta.dev()),
        meta.ino()
    );
    for line in fs::read_to_string("/proc/locks")?.lines() {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        if fields.get(1..4) == Some(&["FLOCK", "ADVISORY", "WRITE"])
            && fields.get(5) == Some(&key.as_str())
        {
            return Ok(Some(fields[4].parse()?));
        }
    }
    Ok(None)
}

pub fn running() -> Result<bool> {
    match fs::symlink_metadata(LOCK) {
        Ok(meta) if meta.is_file() && meta.uid() == 0 => Ok(owner(&meta)?.is_some()),
        Ok(_) => Err("unexpected transaction lock".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub fn publication_guard() -> Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let gate = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open("/run/apk-ostree-publication.lock")?;
    gate.try_lock()
        .map_err(|_| "critical publication or cancellation in progress")?;
    Ok(gate)
}

pub fn cancel() -> Result<bool> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("administrator privileges required".into());
    }
    let _gate = publication_guard()?;
    let meta = match fs::symlink_metadata(LOCK) {
        Ok(m) if m.is_file() && m.uid() == 0 => m,
        Ok(_) => return Err("unexpected transaction lock".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let Some(pid) = owner(&meta)? else {
        return Ok(false);
    };
    if pid <= 1 || pid == std::process::id() as i32 {
        return Err("invalid transaction process".into());
    }
    // The descriptor pins the process identity across the second lock check.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    if owner(&meta)? != Some(pid) {
        return Ok(false);
    }
    if unsafe { libc::getpgid(pid) } != pid {
        return Err("cancel this transaction in its foreground terminal".into());
    }
    let executable = fs::metadata(format!("/proc/{pid}/exe"))?;
    let client = fs::metadata("/proc/self/exe")?;
    if (executable.dev(), executable.ino()) != (client.dev(), client.ino()) {
        return Err("lock held by a different executable".into());
    }
    // Linux 6.9+ PIDFD_SIGNAL_PROCESS_GROUP targets only the pinned leader's group.
    if unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            1u32 << 2,
        )
    } < 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(true)
}
