// SPDX-License-Identifier: GPL-3.0-or-later
//! Expose the selected immutable /usr through one transient, read-only mount.
use crate::{
    backend::{repo, Result},
    db::inventory,
    deployment::read_status,
    transaction::lock,
};
use std::{fs, process::Command};

const SOURCE: &str = "apk-ostree-live";

// The mount table can contain several entries for /usr. The mount ID on
// an open directory identifies the visible one even on older guest kernels.
fn usr_mount() -> Result<(String, String)> {
    use std::os::fd::AsRawFd;
    let dir = fs::File::open("/usr")?;
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", dir.as_raw_fd()))?;
    let id = info
        .lines()
        .find_map(|line| line.strip_prefix("mnt_id:"))
        .map(str::trim)
        .ok_or("missing /usr mount ID")?;
    let table = fs::read_to_string("/proc/self/mountinfo")?;
    for line in table.lines() {
        let (mount, fs) = line.split_once(" - ").ok_or("invalid mount record")?;
        let fields: Vec<_> = mount.split_ascii_whitespace().collect();
        if fields.first() == Some(&id) {
            if fields.get(4) != Some(&"/usr") {
                return Err("expected a separate /usr mount".into());
            }
            let source = fs
                .split_ascii_whitespace()
                .nth(1)
                .ok_or("missing mount source")?;
            return Ok((
                source.to_owned(),
                fields.get(5).ok_or("missing mount flags")?.to_string(),
            ));
        }
    }
    Err("missing visible /usr mount".into())
}

fn only_usr(diff: &str) -> bool {
    diff.lines().all(|line| {
        line.get(1..).map(str::trim_start).is_some_and(|path| {
            (path.starts_with("/usr/")
                && !["/usr/etc", "/usr/lib/modules", "/usr/lib/ostree"]
                    .iter()
                    .any(|dir| {
                        path == *dir
                            || path
                                .strip_prefix(*dir)
                                .is_some_and(|tail| tail.starts_with('/'))
                    }))
                || path == "/var/log/apk.log"
                || path == "/usr/etc/apk/world"
        })
    })
}

fn check_mount(flags: &str) -> Result<()> {
    if !flags.split(',').any(|f| f == "ro") {
        return Err("live changes require a read-only /usr".into());
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo")?;
    if mounts.lines().any(|s| {
        s.split_whitespace()
            .nth(4)
            .is_some_and(|m| m.starts_with("/usr/"))
    }) {
        return Err("cannot cover mounted filesystems under /usr".into());
    }
    Ok(())
}

fn append_flags(options: &mut String, flags: &str) {
    for f in flags
        .split(',')
        .filter(|s| matches!(*s, "nosuid" | "nodev" | "noexec"))
    {
        options.push(',');
        options.push_str(f);
    }
}

pub fn unlock(args: &[String]) -> Result<()> {
    let hotfix = args.iter().any(|s| s == "--hotfix");
    let transient = args.iter().any(|s| s == "--transient");
    if (hotfix && transient)
        || args
            .iter()
            .any(|s| !matches!(s.as_str(), "--hotfix" | "--transient" | "--verbose" | "-v"))
    {
        return Err("expected usroverlay [--hotfix|--transient]".into());
    }
    let _guard = lock()?;
    let (source, flags) = usr_mount()?;
    if source == SOURCE {
        return Err("reset live changes before unlocking /usr".into());
    }
    if source == "apk-ostree-unlocked" && !hotfix {
        return Ok(());
    }
    check_mount(&flags)?;
    if hotfix {
        let booted = read_status()?
            .deployments
            .into_iter()
            .find(|d| d.booted)
            .ok_or("missing booted deployment")?;
        crate::backend::ostree(&["admin", "unlock", "--hotfix"])?;
        if usr_mount()?.1.split(',').any(|s| s == "rw") {
            return Ok(());
        }
        // libostree created its recovery deployment and persistent backing
        // directories in a private mount namespace. Open a detached writable
        // bind of the physical ext4 root for the overlay in our namespace.
        use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
        let raw = unsafe {
            libc::syscall(
                libc::SYS_open_tree,
                libc::AT_FDCWD,
                c"/sysroot".as_ptr(),
                1u32 | libc::O_CLOEXEC as u32,
            )
        };
        if raw < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw as i32) };
        let mut attrs: libc::mount_attr = unsafe { std::mem::zeroed() };
        attrs.attr_clr = libc::MOUNT_ATTR_RDONLY;
        if unsafe {
            libc::syscall(
                libc::SYS_mount_setattr,
                fd.as_raw_fd(),
                c"".as_ptr(),
                libc::AT_EMPTY_PATH,
                &attrs,
                std::mem::size_of_val(&attrs),
            )
        } < 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let checkout = format!(
            "/proc/{}/fd/{}/ostree/deploy/{}/deploy/{}.{}",
            std::process::id(),
            fd.as_raw_fd(),
            booted.stateroot,
            booted.checksum,
            booted.serial
        );
        let mut options=format!("rw,lowerdir=/usr,upperdir={checkout}/.usr-ovl-upper,workdir={checkout}/.usr-ovl-work,index=off");
        append_flags(&mut options, &flags);
        if !Command::new("/bin/mount")
            .args(["-t", "overlay", "-o", &options, "apk-ostree-hotfix", "/usr"])
            .status()?
            .success()
        {
            return Err("mounting persistent hotfix failed".into());
        }
        return Ok(());
    }
    let dir = tempfile::Builder::new()
        .prefix("apk-ostree-unlock-")
        .tempdir_in("/run")?;
    let upper = dir.path().join("upper");
    let work = dir.path().join("work");
    fs::create_dir(&upper)?;
    fs::create_dir(&work)?;
    let mut options = format!(
        "{},lowerdir=/usr,upperdir={},workdir={},index=off",
        if transient { "ro" } else { "rw" },
        upper.display(),
        work.display()
    );
    append_flags(&mut options, &flags);
    if !Command::new("/bin/mount")
        .args([
            "-t",
            "overlay",
            "-o",
            &options,
            "apk-ostree-unlocked",
            "/usr",
        ])
        .status()?
        .success()
    {
        return Err("cannot create temporary writable /usr".into());
    }
    // The upper and work directories are on the boot's tmpfs.
    let _upper_storage = dir.keep();
    Ok(())
}

pub fn preflight() -> Result<()> {
    let (source, flags) = usr_mount()?;
    if source == SOURCE || source == "apk-ostree-unlocked" {
        return Err("reset live changes before applying another".into());
    }
    check_mount(&flags)
}
const RECORD: &str = "/run/apk-ostree-live.json";

pub fn status() -> serde_json::Value {
    let claimed = std::path::Path::new(RECORD).is_file();
    let mount = usr_mount().ok();
    let mounted = mount.as_ref().is_some_and(|(s, _)| s == SOURCE);
    let mut data = serde_json::json!({"mounted":mounted,"mount":mount,"reset_required":mounted || claimed,"reboot_required":mounted!=claimed});
    if let Ok(bytes) = fs::read(RECORD) {
        if let Ok(record) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            data["source"] = record["source"].clone();
            data["target"] = record["target"].clone();
            data["commit"] = record["commit"].clone();
        }
    }
    data
}

pub fn run(args: &[String]) -> Result<()> {
    let _lock = lock()?;
    apply_locked(args, None)
}
pub fn apply_locked(args: &[String], expected: Option<crate::deployment::Identity>) -> Result<()> {
    let (mount_source, flags) = usr_mount()?;
    let mounted = mount_source == SOURCE;
    if args == ["--reset"] {
        if mounted
            && !Command::new("/bin/umount")
                .args(["-l", "/usr"])
                .status()?
                .success()
        {
            return Err("failed to remove live deployment mount".into());
        }
        crate::system_update::remove_state(std::path::Path::new(RECORD))?;
        // A lazy detach can leave readers in a private mount namespace.
        // Keep hardlinks until the next boot, even after releasing the ref.
        clear_pin()?;
        return Ok(());
    }
    let mut replacements = false;
    let mut revision = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--allow-replacement" => replacements = true,
            "--target" => revision = Some(args.next().ok_or("missing target deployment")?.as_str()),
            x if x.starts_with("--target=") => revision = Some(&x[9..]),
            _ => {
                return Err(
                    "expected apply-live [--target COMMIT] [--allow-replacement] or --reset".into(),
                )
            }
        }
    }
    if mounted {
        return Err("reset the current live change before applying another".into());
    }
    let status = read_status()?;
    let booted = status
        .deployments
        .iter()
        .find(|d| d.booted)
        .ok_or("missing booted deployment")?;
    let installed = status.deployments.iter().find(|d| {
        d.stateroot == crate::cli::stateroot() && revision.map_or(d.default, |v| v == d.checksum)
    });
    if expected.is_some() && installed.map(|d| d.identity()) != expected {
        return Err("live deployment serial changed".into());
    }
    if booted.stateroot != crate::cli::stateroot()
        || installed.is_some_and(|d| d.stateroot != crate::cli::stateroot())
    {
        return Err("expected Alcard deployments".into());
    }
    let sha = if let Some(d) = installed {
        d.checksum.as_str()
    } else {
        let rev = revision
            .filter(|s| crate::transaction::checksum(s))
            .ok_or("expected an installed or verified cached commit")?;
        let cached = repo(&["refs", "--list", "apk-ostree/downloads"])?;
        let mut trusted = false;
        for r in cached
            .lines()
            .filter(|r| r.starts_with("apk-ostree/downloads/"))
        {
            if repo(&["rev-parse", r])? == rev {
                trusted = true;
                break;
            }
        }
        if !trusted {
            let origin = crate::transaction::origin(booted)?;
            crate::transaction::Source::parse(&origin)?.verify(rev)?;
        }
        rev
    };
    if booted.checksum == sha {
        return Ok(());
    }
    for line in repo(&["diff", &booted.checksum, sha])?.lines() {
        if only_usr(line) {
            continue;
        }
        let path = line.get(1..).unwrap_or_default().trim_start();
        // BusyBox's trigger recreates its applet symlinks. Alpine with SELinux
        // disabled can keep the booted symlink when the only change is its label.
        let applet = line.starts_with('M')
            && path.starts_with("/bin/")
            && !std::path::Path::new("/sys/fs/selinux/enforce").exists();
        if applet {
            let old = repo(&["ls", &booted.checksum, path])?;
            let new = repo(&["ls", sha, path])?;
            if old == new
                && old.starts_with('l')
                && (old.ends_with(" -> /bin/busybox") || old.ends_with(" -> /bin/bbsuid"))
            {
                let mut benign = true;
                for rev in [booted.checksum.as_str(), sha] {
                    let listing = repo(&["ls", "-X", rev, path])?;
                    let attrs = listing
                        .split_once('{')
                        .and_then(|(_, s)| s.split_once('}'))
                        .map(|(s, _)| s.trim());
                    benign &= attrs.is_some_and(|s| {
                        s == "@a(ayay) []"
                            || s == "[]"
                            || (s.starts_with("[(b'security.selinux', b'")
                                && s.ends_with("')]")
                                && s.matches("(b'").count() == 1)
                    });
                }
                if benign {
                    continue;
                }
            }
        }
        return Err(format!("live update requires a reboot for {path}").into());
    }
    if !replacements {
        let next = inventory(sha)?;
        if inventory(&booted.checksum)?
            .iter()
            .any(|(p, v)| next.get(p) != Some(v))
        {
            return Err("replacing or removing live packages requires --allow-replacement".into());
        }
    }
    check_mount(&flags)?;
    // A read-only overlay without an upper directory needs at least two lower
    // directories. The second one is private, empty and lives until unmount.
    let empty = tempfile::Builder::new()
        .prefix("apk-ostree-live-")
        .tempdir_in("/run")?;
    // Always own the lower tree. OSTree may undeploy any non-booted
    // checkout during a later BLS write, even without an explicit cleanup.
    let lower = {
        let root = live_cache()?;
        let path = root.join(sha);
        if !path.exists() {
            let work = tempfile::tempdir_in(&root)?;
            let checkout = work.path().join("usr");
            repo(&[
                "checkout",
                "--subpath=/usr",
                sha,
                checkout.to_str().ok_or("invalid live checkout")?,
            ])?;
            fs::rename(checkout, &path)?;
        }
        path
    };
    repo(&["refs", "--force", &format!("--create={}", pin()), sha])?;
    crate::system_update::write_state(
        std::path::Path::new(RECORD),
        &serde_json::json!({
            "commit":sha,"source":booted.identity(),"target":installed.map(|d|d.identity())
        }),
    )?;
    let mut options = format!("ro,lowerdir={}:{}", lower.display(), empty.path().display());
    append_flags(&mut options, &flags);
    fs::set_permissions(RECORD, std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    if !Command::new("/bin/mount")
        .args(["-t", "overlay", "-o", &options, SOURCE, "/usr"])
        .status()?
        .success()
    {
        crate::system_update::remove_state(std::path::Path::new(RECORD))?;
        return Err("cannot mount live deployment".into());
    }
    let _lower = empty.keep();
    Ok(())
}

fn pin() -> String {
    format!("apk-ostree/live/{}", crate::cli::stateroot())
}
fn clear_pin() -> Result<()> {
    let name = pin();
    if repo(&["refs", "--list", &name])?.lines().any(|s| s == name) {
        repo(&["refs", "--delete", &name])?;
    }
    Ok(())
}
pub fn reconcile() -> Result<()> {
    if !crate::cli::offline()
        && !std::path::Path::new(RECORD).exists()
        && usr_mount().is_ok_and(|(s, _)| s != SOURCE)
    {
        clear_pin()?;
        if crate::layer::store()?.join("live").exists() {
            let _ = live_cache()?;
        }
    }
    Ok(())
}

fn live_cache() -> Result<std::path::PathBuf> {
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let id = id.trim();
    if !crate::transaction::component(id) {
        return Err("invalid boot id".into());
    }
    let base = crate::layer::store()?.join("live");
    fs::create_dir_all(&base)?;
    for entry in fs::read_dir(&base)? {
        let e = entry?;
        if e.file_name() != id && e.file_type()?.is_dir() {
            fs::remove_dir_all(e.path())?;
        }
    }
    let path = base.join(id);
    fs::create_dir_all(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests;
