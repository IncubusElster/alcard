// SPDX-License-Identifier: GPL-3.0-or-later
//! Execute an offline transaction in the target deployment's own userspace.
//! Its /var and merged /etc belong to the target. No booted deployment is invented.
use crate::{backend::Result, cli, deployment};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
    process::Command,
};

pub fn worker() -> bool {
    Path::new("/run/apk-ostree-offline").is_dir()
}

pub fn enter(cmd: &str, args: &[String]) -> Result<()> {
    if !matches!(
        cmd,
        "deploy"
            | "rebase"
            | "upgrade"
            | "update"
            | "cleanup"
            | "cancel"
            | "finalize-deployment"
            | "install"
            | "uninstall"
            | "override"
            | "reset"
            | "rebuild"
            | "kargs"
            | "initramfs"
            | "initramfs-etc"
            | "refresh-md"
            | "search"
            | "whatprovides"
            | "repos"
            | "reload"
    ) {
        return Err("operation requires a running deployment".into());
    }
    if args.iter().any(|s| {
        matches!(
            s.as_str(),
            "--reboot"
                | "--reboot-ready"
                | "--apply-live"
                | "--shutdown"
                | "--import-proc-cmdline"
                | "--editor"
        )
    }) || (!matches!(cmd, "cleanup") && args.iter().any(|s| matches!(s.as_str(), "-r" | "-A")))
    {
        return Err("offline transactions cannot change a running kernel or reboot it".into());
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err("offline transaction namespaces require administrator privileges".into());
    }
    let root = cli::sysroot();
    // Keep competing namespaces from mounting the same persistent overlay upper
    // concurrently, including while the default checkout is being selected.
    let _guard = crate::container::offline_lock(root)?;
    let status = deployment::read_status()?;
    let default = status
        .deployments
        .iter()
        .find(|d| d.default && d.stateroot == crate::cli::stateroot())
        .ok_or("missing default Alcard deployment")?;
    let state = root.join("ostree/deploy").join(cli::stateroot());
    let checkout = state
        .join(format!("deploy/{}.{}", default.checksum, default.serial))
        .canonicalize()?;
    let var = state.join("var").canonicalize()?;
    if !checkout.starts_with(root) || !var.starts_with(root) {
        return Err("target checkout escapes its sysroot".into());
    }
    let vendor = checkout.join("etc").canonicalize()?;
    if !vendor.starts_with(&checkout) {
        return Err("invalid target vendor configuration".into());
    }
    let configuration = var.join("lib/alcard-etc");
    let mut bubble = Command::new("/usr/bin/bwrap");
    bubble
        .args([
            "--die-with-parent",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-uts",
            "--cap-add",
            "ALL",
            "--ro-bind",
        ])
        .arg(&checkout)
        .args(["/", "--bind"])
        .arg(root)
        .args(["/sysroot", "--bind"])
        .arg(&var)
        .args([
            "/var", "--tmpfs", "/run", "--tmpfs", "/tmp", "--dev", "/dev", "--proc", "/proc",
        ]);
    let legacy = !checkout
        .join("usr/lib/apk-ostree/initramfs-init.patch")
        .try_exists()?
        || ((configuration.try_exists()? || configuration.is_symlink())
            && !vendor.join(".alcairn-deployment-etc").try_exists()?);
    if legacy {
        for dir in [
            &configuration,
            &configuration.join("upper"),
            &configuration.join("work"),
        ] {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
            if dir.canonicalize()? != *dir || dir.metadata()?.uid() != 0 {
                return Err("invalid offline configuration store".into());
            }
        }
        bubble
            .arg("--overlay-src")
            .arg(&vendor)
            .arg("--overlay")
            .arg(configuration.join("upper"))
            .arg(configuration.join("work"))
            .arg("/etc");
    } else {
        bubble.arg("--bind").arg(&vendor).arg("/etc");
    }
    bubble
        .args(["--dir", "/run/apk-ostree-offline", "--ro-bind"])
        .arg(std::env::current_exe()?)
        .args([
            "/usr/bin/apk-ostree",
            "--ro-bind",
            crate::boot::HELPER,
            crate::boot::OFFLINE_HELPER,
            "--dir",
            "/run/apk-inputs",
            "--chdir",
            "/",
        ]);
    let mut operands = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        let (prefix, input) = arg
            .split_once('=')
            .filter(|(op, _)| matches!(*op, "--install" | "--replace"))
            .map_or(("", arg.as_str()), |(op, s)| (op, s));
        if input.ends_with(".apk") {
            let path = Path::new(input).canonicalize()?;
            let dest = format!("/run/apk-inputs/{i}.apk");
            bubble.arg("--ro-bind").arg(path).arg(&dest);
            operands.push(if prefix.is_empty() {
                dest
            } else {
                format!("{prefix}={dest}")
            });
        } else {
            operands.push(arg.clone());
        }
    }
    let result = bubble
        .args([
            "--",
            "/usr/bin/apk-ostree",
            "--stateroot",
            cli::stateroot(),
            cmd,
        ])
        .args(operands)
        .status()?;
    match result.code() {
        Some(0) => Ok(()),
        Some(77) => Err(crate::transaction::Unchanged.into()),
        _ => Err(format!("offline transaction failed ({result})").into()),
    }
}
