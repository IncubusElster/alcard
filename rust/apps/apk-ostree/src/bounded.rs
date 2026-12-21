// SPDX-License-Identifier: GPL-3.0-or-later
//! Registry helpers run outside the worker's process group. Forward a safe
//! cancellation to the entire helper group and reap its leader before returning.
use crate::backend::Result;
use std::{
    io::Read,
    os::unix::process::CommandExt,
    process::{Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn cancel(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}
struct Restore(libc::sighandler_t);
impl Drop for Restore {
    fn drop(&mut self) {
        unsafe {
            libc::signal(libc::SIGTERM, self.0);
        }
    }
}

pub fn run(
    cmd: &mut Command,
    limit: Duration,
    mut progress: impl FnMut(),
) -> Result<(ExitStatus, Vec<u8>)> {
    // These calls are made by a single transaction worker, never the daemon.
    STOP.store(false, Ordering::Relaxed);
    let old = unsafe { libc::signal(libc::SIGTERM, cancel as *const () as libc::sighandler_t) };
    if old == libc::SIG_ERR {
        return Err(std::io::Error::last_os_error().into());
    }
    let _restore = Restore(old);
    let owner = std::process::id() as i32;
    // SAFETY: only async-signal-safe operations between fork and exec.
    unsafe {
        cmd.process_group(0).pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 || libc::getppid() != owner {
                return Err(std::io::Error::from_raw_os_error(libc::ECHILD));
            }
            Ok(())
        });
    }
    let mut child = cmd.stdin(Stdio::null()).spawn()?;
    let started = Instant::now();
    let pipe = child.stdout.take().map(|out| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            out.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
            Ok::<_, std::io::Error>(bytes)
        })
    });
    let mut last = None;
    loop {
        let cancelled = STOP.load(Ordering::Relaxed);
        if cancelled || started.elapsed() >= limit {
            // SAFETY: the unreaped leader pins this process group ID.
            unsafe {
                libc::kill(-(child.id() as i32), libc::SIGKILL);
            }
            child.wait()?;
            let reason = if cancelled { "cancelled" } else { "timed out" };
            return Err(format!("{} {reason}", cmd.get_program().to_string_lossy()).into());
        }
        if pipe.as_ref().is_none_or(|p| p.is_finished()) {
            if let Some(status) = child.try_wait()? {
                let bytes = match pipe {
                    Some(p) => p.join().map_err(|_| "manifest reader failed")??,
                    None => Vec::new(),
                };
                if bytes.len() > 1024 * 1024 {
                    return Err("OCI manifest exceeds 1 MiB".into());
                }
                return Ok((status, bytes));
            }
        }
        if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(450)) {
            progress();
            last = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(75));
    }
}
