// SPDX-License-Identifier: GPL-3.0-or-later
//! Private event stream for a daemon-owned worker. Ordinary CLI output and
//! package script stdout/stderr are independent of the structured events.
use crate::backend::Result;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    path::Path,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
};
static SINK: OnceLock<Mutex<UnixStream>> = OnceLock::new();

pub fn child_channel(cmd: &mut Command, stream: &UnixStream) {
    let fd = stream.as_raw_fd();
    cmd.env("ALCARD_APK_OSTREE_EVENT_FD", "3");
    // SAFETY: the parent keeps stream open until spawn finishes. Only
    // async-signal-safe descriptor operations run between fork and exec.
    unsafe {
        cmd.pre_exec(move || {
            if libc::dup2(fd, 3) < 0 || libc::fcntl(3, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}
pub fn init() {
    if std::env::var("ALCARD_APK_OSTREE_EVENT_FD").as_deref() != Ok("3") {
        return;
    }
    // SAFETY: Startup is single threaded. Descendants must never inherit this
    // descriptor, or be able to submit events as their parent transaction.
    unsafe {
        std::env::remove_var("ALCARD_APK_OSTREE_EVENT_FD");
    }
    // Duplicate and own only a valid connected UNIX socket.
    let fd = unsafe { libc::fcntl(3, libc::F_DUPFD_CLOEXEC, 4) };
    if fd < 0 {
        return;
    }
    let socket = unsafe { UnixStream::from_raw_fd(fd) };
    if socket.peer_addr().is_ok() && unsafe { libc::fcntl(3, libc::F_SETFD, libc::FD_CLOEXEC) } == 0
    {
        let _ = SINK.set(Mutex::new(socket));
    }
}
pub fn enabled() -> bool {
    SINK.get().is_some()
}

pub fn emit(kind: &str, data: Value) {
    if let Some(stream) = SINK.get() {
        if let Ok(mut stream) = stream.lock() {
            let _ = writeln!(stream, "{}", json!({"kind":kind,"data":data}));
        }
    }
}

pub fn phase(name: &str) {
    use std::io::IsTerminal;
    emit("phase", json!(name));
    if std::io::stderr().is_terminal() && !crate::cli::quiet() {
        eprintln!("{name}");
    }
}

pub fn pull(remote: &str, revision: &str, mode: &str) -> Result<()> {
    phase(match mode {
        "all" => "Downloading system content",
        _ => "Checking release metadata",
    });
    emit(
        "task",
        json!({"operation":"pull","source":remote,"revision":revision,"mode":mode,"running":true}),
    );
    let helper = Path::new("/usr/libexec/apk-ostree/container");
    static CAPABILITIES: OnceLock<Vec<u8>> = OnceLock::new();
    let capability = if mode == "commit" {
        b"commit-pull-progress".as_slice()
    } else {
        b"bounded-pull-progress".as_slice()
    };
    let use_progress = if enabled() {
        let capabilities = CAPABILITIES.get_or_init(|| {
            Command::new(helper)
                .arg("alcard-capabilities")
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| out.stdout)
                .unwrap_or_default()
        });
        let supports = |name: &[u8]| {
            capabilities
                .split(|b| b.is_ascii_whitespace())
                .any(|v| v == name)
        };
        // Older helpers rely on libostree's automatic HTTP verification.
        // Local imports must verify object digests even without progress.
        supports(capability)
            && (supports(b"verified-pull-progress") || {
                let url = crate::backend::repo(&["remote", "show-url", remote])?;
                url.starts_with("https://") || url.starts_with("http://")
            })
    } else {
        false
    };
    if use_progress {
        let mut child = Command::new(helper)
            .args([
                "pull-progress",
                "/sysroot/ostree/repo",
                remote,
                revision,
                mode,
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut last = std::time::Instant::now();
        for row in BufReader::new(child.stdout.take().unwrap()).lines() {
            use std::io::IsTerminal;
            let transfer: Value = serde_json::from_str(&row?)?;
            if last.elapsed().as_secs() >= 1
                && std::io::stderr().is_terminal()
                && !crate::cli::quiet()
            {
                if let Some(bytes) = transfer["bytes"].as_u64() {
                    eprintln!("Downloaded {bytes} bytes");
                }
                last = std::time::Instant::now();
            }
            emit("transfer", transfer);
        }
        if !child.wait()?.success() {
            return Err("OSTree download failed".into());
        }
    } else {
        let mut args = vec![
            "pull",
            "--untrusted",
            "--network-retries=0",
            "--low-speed-limit-bytes=1",
            "--low-speed-time-seconds=20",
        ];
        match mode {
            "commit" => args.push("--commit-metadata-only"),
            "metadata" => args.extend(["--commit-metadata-only", "--depth=-1"]),
            "database" => args.extend([
                "--disable-static-deltas",
                "--subpath=/usr/lib/apk/db/installed",
            ]),
            "solver-config" => args.extend(["--disable-static-deltas", "--subpath=/usr/etc/apk"]),
            "all" => (),
            _ => return Err("invalid pull mode".into()),
        }
        args.extend([remote, revision]);
        crate::backend::repo(&args)?;
    }
    emit(
        "task",
        json!({"operation":"pull","source":remote,"revision":revision,"mode":mode,"running":false}),
    );
    Ok(())
}
