// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, deployment::Deployment};
use std::{path::Path, process::Command};

pub const HELPER: &str = "/usr/libexec/apk-ostree/boot";
pub const OFFLINE_HELPER: &str = "/run/apk-ostree-offline/boot";

fn helper() -> Command {
    let path = if crate::offline::worker() && Path::new(OFFLINE_HELPER).is_file() {
        OFFLINE_HELPER
    } else {
        HELPER
    };
    Command::new(path)
}

fn invoke(root: &Path, d: &Deployment, action: &str) -> Result<String> {
    let out = helper()
        .arg(action)
        .arg(root)
        .args([&d.stateroot, &d.checksum, &d.serial.to_string()])
        .output()?;
    if !out.status.success() {
        return Err(format!(
            "libostree {action}: {}",
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

pub fn sysroot() -> &'static Path {
    if crate::cli::offline() {
        crate::cli::sysroot()
    } else {
        Path::new("/")
    }
}

pub fn deploy(
    root: &Path,
    os: &str,
    commit: &str,
    version: &str,
    origin: &Path,
    args: &[String],
) -> Result<()> {
    if root == Path::new("/") {
        crate::system_update::invalidate()?;
    }
    let output = helper()
        .arg("deploy")
        .arg(root)
        .args([os, commit])
        .arg(origin)
        .args(args)
        .args(Platform::at(root, os)?.version_arg(version))
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "libostree deploy: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

pub fn rollback(d: &Deployment) -> Result<()> {
    if d.stateroot != crate::cli::stateroot() {
        return Err("rollback would switch stateroot".into());
    }
    crate::system_update::invalidate()?;
    select_reserve(d)
}

pub fn select_reserve(d: &Deployment) -> Result<()> {
    if d.stateroot != crate::cli::stateroot() || d.staged {
        return Err("invalid rollback target".into());
    }
    invoke(sysroot(), d, "rollback")?;
    Ok(())
}

#[derive(serde::Serialize)]
pub struct Config {
    kernel_image: String,
    ramdisk_image: Option<String>,
    pub bootargs: String,
}

pub fn config(root: &Path, d: &Deployment) -> Result<Config> {
    let data = invoke(root, d, "config")?;
    let mut fields = data.split('\0');
    let kernel = fields.next().ok_or("missing BLS linux")?;
    let initrd = fields.next().ok_or("missing BLS initrd field")?;
    let options = fields.next().ok_or("missing BLS options")?;
    Ok(Config {
        kernel_image: format!("/boot{kernel}"),
        ramdisk_image: (!initrd.is_empty()).then(|| format!("/boot{initrd}")),
        bootargs: options.into(),
    })
}

// Only the Cardputer firmware consumes a version argument and a separate FAT
// recovery link. Older cards predate target.json and use the alcard stateroot.
pub fn managed_argument(key: &str) -> bool {
    key == "ostree" || cardputer::managed_argument(key)
}

pub enum Platform {
    Cardputer,
    Bls,
}

impl Platform {
    pub fn at(root: &Path, os: &str) -> Result<Self> {
        let target = if root == Path::new("/")
            || (!crate::cli::offline() && root == Path::new("/sysroot"))
        {
            crate::target::Target::installed()?
        } else if root.join("ostree/repo/config").exists() {
            let default = crate::deployment::default_at(root)?;
            crate::target::Target::at(&root.join(format!(
                "ostree/deploy/{os}/deploy/{}.{}/usr/lib/apk-ostree/target.json",
                default.checksum, default.serial
            )))?
        } else {
            None
        };
        let card = if let Some(t) = target {
            t.stateroot == os
                && t.boot == "uboot"
                && t.recovery == "fat-recovery"
                && matches!(
                    t.board.as_str(),
                    "alcard-board-zero-v5" | "alcard-board-zero-v5-lite"
                )
        } else {
            os == "alcard"
                && (root.join("ostree/alcard-factory").is_symlink()
                    || Path::new("/usr/bin/alcard-bootctl").exists())
        };
        Ok(if card { Self::Cardputer } else { Self::Bls })
    }
    pub fn version_arg(&self, version: &str) -> Option<String> {
        match self {
            Self::Cardputer => Some(format!("alcard.version={version}")),
            Self::Bls => None,
        }
    }
    pub fn factory(&self, root: &Path) -> std::io::Result<Option<std::path::PathBuf>> {
        match self {
            Self::Cardputer => cardputer::factory(root),
            Self::Bls => Ok(None),
        }
    }
}

pub mod cardputer {
    use std::path::Path;
    pub fn managed_argument(key: &str) -> bool {
        matches!(key, "alcard.version" | "alcard.menu" | "alcard.boot")
    }

    pub fn offline_key(root: &Path, key: std::path::PathBuf) -> std::path::PathBuf {
        if key
            .read_link()
            .is_ok_and(|target| target == Path::new("/sysroot/ostree/alcard-factory.pub"))
        {
            root.join("ostree/alcard-factory.pub")
        } else {
            key
        }
    }

    pub fn factory(root: &Path) -> std::io::Result<Option<std::path::PathBuf>> {
        match root.join("ostree/alcard-factory").canonicalize() {
            Ok(path) => Ok(Some(path)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}
