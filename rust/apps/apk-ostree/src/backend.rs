// SPDX-License-Identifier: GPL-3.0-or-later
use std::{error::Error, process::Command};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn ostree(args: &[&str]) -> Result<String> {
    let mut command = Command::new("/usr/bin/ostree");
    if crate::offline::worker()
        && args.first() == Some(&"admin")
        && !args.iter().any(|s| s.starts_with("--sysroot="))
    {
        command.args(["admin", "--sysroot=/sysroot"]);
    }
    let args = if command.get_args().next().is_some() {
        &args[1..]
    } else {
        args
    };
    let output = command
        .current_dir("/")
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .env_remove("OSTREE_REPO")
        .env_remove("OSTREE_SYSROOT")
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "ostree {} ({}): {}",
            args.first().unwrap_or(&""),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}

pub const SYSTEM_REPO: &str = "--repo=/sysroot/ostree/repo";
pub fn repo(args: &[&str]) -> Result<String> {
    at(SYSTEM_REPO, args)
}
pub fn at(repository: &str, args: &[&str]) -> Result<String> {
    let physical;
    let repository = if repository == SYSTEM_REPO && crate::cli::offline() {
        physical = format!("--repo={}/ostree/repo", crate::cli::sysroot().display());
        &physical
    } else {
        repository
    };
    let mut argv = vec![repository];
    argv.extend_from_slice(args);
    ostree(&argv)
}
