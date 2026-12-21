// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::Result;
use std::{
    fs,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    sync::OnceLock,
};

static STATEROOT: OnceLock<String> = OnceLock::new();
pub fn stateroot() -> &'static str {
    STATEROOT.get().map(String::as_str).unwrap_or("alcard")
}

static OFFLINE: OnceLock<PathBuf> = OnceLock::new();

pub fn sysroot() -> &'static Path {
    OFFLINE
        .get()
        .map(PathBuf::as_path)
        .unwrap_or(Path::new("/sysroot"))
}

pub fn offline() -> bool {
    OFFLINE.get().is_some() || crate::offline::worker()
}

pub fn shared_var() -> PathBuf {
    if offline() {
        sysroot()
            .join("ostree/deploy")
            .join(crate::cli::stateroot())
            .join("var")
    } else {
        PathBuf::from("/var")
    }
}

pub struct Global {
    pub args: Vec<String>,
    pub help: bool,
    pub version: bool,
    quiet: bool,
    root: Option<PathBuf>,
    stateroot: Option<String>,
}

impl Global {
    pub fn selection(&self) -> Option<&str> {
        self.stateroot.as_deref()
    }
    pub fn parse(args: Vec<String>) -> Result<Self> {
        let mut g = Self {
            args: Vec::new(),
            quiet: false,
            help: false,
            version: false,
            root: None,
            stateroot: None,
        };
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            if a == "--" {
                g.args.push(a);
                g.args.extend(it);
                break;
            }
            // Pass option values through literally, including values such as
            // "initramfs --arg -q" or a search pattern named "--help".
            if matches!(
                a.as_str(),
                "--arg"
                    | "--label"
                    | "--cmd"
                    | "--append"
                    | "--replace"
                    | "--delete"
                    | "--append-if-missing"
                    | "--delete-if-present"
                    | "--track"
                    | "--untrack"
                    | "--install"
                    | "--uninstall"
                    | "--remove"
                    | "--jsonpath"
                    | "-J"
            ) {
                g.args.push(a);
                g.args.push(it.next().ok_or("missing option value")?);
                continue;
            }
            match a.split('=').next().unwrap() {
                "--sysroot" | "--stateroot" => {
                    let (key, value) = if let Some((k, v)) = a.split_once('=') {
                        (k, v.to_owned())
                    } else {
                        (a.as_str(), it.next().ok_or("missing root option value")?)
                    };
                    if key == "--sysroot" {
                        g.root = Some(value.into());
                    } else if !crate::transaction::component(&value)
                        || g.stateroot.replace(value).is_some()
                    {
                        return Err("invalid or repeated stateroot".into());
                    }
                }
                _ => match a.as_str() {
                    "--peer" => return Err("--peer is unsupported".into()),
                    "--quiet" | "-q" => g.quiet = true,
                    "--version" => g.version = true,
                    "--help" | "-h" => g.help = true,
                    _ => g.args.push(a),
                },
            }
        }
        Ok(g)
    }

    pub fn configure(&self, cmd: &str, args: &[String]) -> Result<()> {
        if let Some(path) = &self.root {
            let root = path.canonicalize()?;
            if root != Path::new("/")
                && !(Path::new("/run/ostree-booted").exists() && root == Path::new("/sysroot"))
            {
                if !root.join("ostree/repo/config").is_file() {
                    return Err("expected a physical OSTree sysroot".into());
                }
                OFFLINE.set(root).map_err(|_| "sysroot already selected")?;
            }
        }
        let selected = if let Some(name) = &self.stateroot {
            Some(name.clone())
        } else if OFFLINE.get().is_some() {
            let mut roots = fs::read_dir(sysroot().join("ostree/deploy"))?
                .map(|e| e.map(|v| v.file_name()))
                .collect::<std::io::Result<Vec<_>>>()?;
            if roots.len() != 1 {
                return Err("select an offline deployment with --stateroot".into());
            }
            let name = roots
                .pop()
                .unwrap()
                .into_string()
                .map_err(|_| "invalid stateroot")?;
            if !crate::transaction::component(&name) {
                return Err("invalid target stateroot".into());
            }
            Some(name)
        } else {
            crate::target::Target::installed()?.map(|t| t.stateroot)
        };
        if let Some(name) = selected {
            STATEROOT
                .set(name)
                .map_err(|_| "stateroot already selected")?;
        }
        QUIET_PROGRESS.store(self.quiet, std::sync::atomic::Ordering::Relaxed);
        if self.quiet
            && !matches!(
                cmd,
                "status" | "history" | "db" | "boot-config" | "search" | "whatprovides" | "repos"
            )
            && !(matches!(cmd, "kargs" | "initramfs" | "initramfs-etc") && args.is_empty())
        {
            let dev = fs::File::options().write(true).open("/dev/null")?;
            // SAFETY: Both descriptors are valid for the duration of dup2.
            if unsafe { libc::dup2(dev.as_raw_fd(), libc::STDOUT_FILENO) } < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(())
    }
}

static QUIET_PROGRESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn quiet() -> bool {
    QUIET_PROGRESS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn help(args: &[String]) -> String {
    let cmd = args.first().map(String::as_str);
    match cmd {
        Some("status") => "apk-ostree status [--booted] [--verbose] [--json | --jsonpath EXPRESSION] [--advisories] [--pending-exit-77]",
        Some("history") => "apk-ostree history [--json] [--limit N | --all]",
        Some("boot-config") => "apk-ostree boot-config [INDEX] [--json]",
        Some("install" | "uninstall" | "override" | "reset" | "initramfs" | "initramfs-etc") => crate::layer::USAGE,
        Some("kargs" | "usroverlay") => crate::kargs::USAGE,
        Some("compose") => crate::compose::USAGE,
        Some("db" | "search" | "whatprovides" | "refresh-md") => crate::db::USAGE,
        Some("system-update" | "upgrade" | "update" | "deploy" | "rebase" | "rollback" | "cleanup" | "cancel" | "finalize-deployment") => crate::transaction::USAGE,
        _ => return crate::usage(),
    }.to_owned()
}

pub fn wrapper_profile(etc: &Path, enabled: bool) -> Result<()> {
    let root = etc.canonicalize()?;
    let dir = root.join("profile.d");
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    if !dir.canonicalize()?.starts_with(&root) {
        return Err("invalid profile.d path in checkout".into());
    }
    let tree = etc
        .parent()
        .ok_or("missing checkout root")?
        .canonicalize()?;
    let bin = tree.join("usr/bin").canonicalize()?;
    if !bin.starts_with(&tree) {
        return Err("invalid usr/bin path in checkout".into());
    }
    let link = bin.join("apk");
    let target = Path::new("../libexec/apk-ostree/wrappers/apk");
    if enabled {
        match link.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::os::unix::fs::symlink(target, &link)?;
            }
            Err(e) => return Err(e.into()),
            Ok(_) if link.read_link().ok().as_deref() == Some(target) => (),
            Ok(_) => return Err(format!("unmanaged {}", link.display()).into()),
        }
    } else if link.read_link().ok().as_deref() == Some(target) {
        fs::remove_file(link)?;
    }
    let path = dir.join("apk-ostree.sh");
    if path.symlink_metadata().is_ok() {
        fs::remove_file(&path)?;
    }
    if enabled {
        fs::write(path, "export PATH=/usr/libexec/apk-ostree/wrappers:$PATH\n")?;
    }
    Ok(())
}
