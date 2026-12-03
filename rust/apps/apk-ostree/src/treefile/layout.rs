// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::os::unix::fs::{symlink, FileTypeExt, MetadataExt, PermissionsExt};

/// Convert empty mount points without discarding files supplied by a package.
fn directory(path: &Path) -> Result<()> {
    if path.is_symlink() {
        fs::remove_file(path)?;
    }
    fs::create_dir_all(path)?;
    Ok(())
}

fn link_to(tree: &Path, path: &str, target: &str, relative: &str) -> Result<()> {
    let path = tree.join(path);
    let target = tree.join(target);
    directory(&target)?;
    if path.is_symlink() {
        fs::remove_file(&path)?;
    } else if path.try_exists()? {
        for row in fs::read_dir(&path)? {
            let row = row?;
            let dest = target.join(row.file_name());
            if dest.symlink_metadata().is_ok() {
                return Err(format!("layout collision at {}", dest.display()).into());
            }
            fs::rename(row.path(), dest)?;
        }
        fs::remove_dir(path.as_path())?;
    }
    symlink(relative, path)?;
    Ok(())
}

fn owned_files(tree: &Path, groups: &[Vec<String>]) -> Result<()> {
    let db = fs::read_to_string(tree.join("usr/lib/apk/db/installed"))?;
    for group in groups {
        let (name, patterns) = group
            .split_first()
            .ok_or("expected package and path expressions")?;
        if patterns.is_empty() {
            return Err("missing package path expressions".into());
        }
        let filters = regex::RegexSet::new(patterns)?;
        let prefix = format!("P:{name}");
        let row = db
            .split("\n\n")
            .find(|r| r.lines().any(|l| l == prefix))
            .ok_or_else(|| format!("missing package {name}"))?;
        let mut dir = "";
        for line in row.lines() {
            if let Some(d) = line.strip_prefix("F:") {
                dir = d;
            }
            if let Some(file) = line.strip_prefix("R:") {
                let path = Path::new("/").join(dir).join(file);
                if filters.is_match(path.to_str().ok_or("invalid APK filename")?) {
                    let dest = customize::destination(tree, &path)?;
                    if dest.is_dir() && !dest.is_symlink() {
                        return Err("APK file has become a directory".into());
                    }
                    if dest.symlink_metadata().is_ok() {
                        fs::remove_file(dest)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn special_files(tree: &Path, ignore: bool, ima: Option<bool>) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let mut pending = vec![tree.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let ty = entry.file_type()?;
            if ty.is_dir() {
                pending.push(path);
                continue;
            }
            if ty.is_char_device() || ty.is_block_device() {
                let whiteout = ty.is_char_device() && path.symlink_metadata()?.rdev() == 0;
                if !whiteout && !ignore {
                    return Err(format!("device node in checkout: {}", path.display()).into());
                }
                if whiteout {
                    let mut name = std::ffi::OsString::from(".ostree-wh.");
                    name.push(entry.file_name());
                    fs::File::create_new(path.with_file_name(name))?;
                }
                fs::remove_file(path)?;
            } else if ty.is_file() && ima == Some(false) {
                let name = CString::new(path.as_os_str().as_bytes())?;
                let attr = c"security.ima";
                if unsafe { libc::lgetxattr(name.as_ptr(), attr.as_ptr(), std::ptr::null_mut(), 0) }
                    >= 0
                {
                    if unsafe { libc::lremovexattr(name.as_ptr(), attr.as_ptr()) } != 0 {
                        return Err(std::io::Error::last_os_error().into());
                    }
                } else {
                    let err = std::io::Error::last_os_error();
                    if !matches!(err.raw_os_error(), Some(libc::ENODATA | libc::ENOTSUP)) {
                        return Err(err.into());
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn apply(t: &Treefile, tree: &Path, work: &Path) -> Result<()> {
    for (file, value) in [
        ("origin-label.json", serde_json::to_value(&t.custom)?),
        (
            "unconfigured-state.json",
            serde_json::to_value(&t.unconfigured_state)?,
        ),
    ] {
        if !value.is_null() {
            let dest = customize::destination(tree, &Path::new("usr/lib/apk-ostree").join(file))?;
            if dest.is_symlink() {
                return Err("invalid compose origin metadata path".into());
            }
            fs::write(dest, serde_json::to_vec(&value)?)?;
        }
    }
    if !t.remove_from_packages.is_empty() {
        owned_files(tree, &t.remove_from_packages)?;
    }
    let db = tree.join("usr/lib/apk/db/installed");
    if t.rpmdb_normalize {
        let data = fs::read_to_string(&db)?;
        let mut rows: Vec<_> = data.trim_end().split("\n\n").collect();
        rows.sort_by_key(|r| r.lines().find_map(|s| s.strip_prefix("P:")));
        fs::write(db, format!("{}\n\n", rows.join("\n\n")))?;
    }
    if let Some(backend) = &t.rpmdb {
        let mut cmd = match backend.as_str() {
            "host" => {
                let mut c = Command::new("/sbin/apk");
                c.arg("--root").arg(tree);
                c
            }
            "target" | "bdb" | "b-d-b" | "ndb" | "sqlite" => {
                let mut c = Command::new("/usr/sbin/chroot");
                c.arg(tree).arg("/sbin/apk");
                c
            }
            _ => return Err("invalid package database backend".into()),
        };
        let output = cmd.args(["info", "--installed", "apk-tools"]).output()?;
        if !output.status.success() {
            return Err("package database is unreadable by the selected APK tool".into());
        }
    }
    if let Some(platform) = &t.platform_module {
        let release = fs::read_to_string(tree.join("etc/alpine-release"))?;
        let (branch, _) = release
            .trim()
            .rsplit_once('.')
            .ok_or("invalid Alpine release")?;
        if platform
            .trim_start_matches("alpine:")
            .trim_start_matches('v')
            != branch
        {
            return Err("target Alpine release does not match platform-module".into());
        }
    }
    {
        let mode = t.sysusers.as_deref().unwrap_or("compose-auto");
        let binary = [
            "/usr/bin/sd-sysusers",
            "/usr/bin/systemd-sysusers",
            "/usr/bin/sysusers",
            "/sbin/sysusers",
        ]
        .into_iter()
        .find(|s| tree.join(&s[1..]).is_file());
        if !matches!(mode, "compose-auto" | "compose-forced") {
            return Err("invalid sysusers mode".into());
        }
        if let Some(binary) = binary {
            if !Command::new("/usr/sbin/chroot")
                .arg(tree)
                .arg(binary)
                .status()?
                .success()
            {
                return Err("sysusers failed".into());
            }
        } else if mode == "compose-forced" {
            return Err("install a sysusers provider in the target".into());
        }
    }
    let edition = t.edition.as_deref();
    if edition.is_some_and(|s| !matches!(s, "2014" | "2024")) {
        return Err("unknown treefile edition".into());
    }
    let tmp_dir = t.tmp_is_dir.or(if t.container {
        Some(true)
    } else {
        edition.map(|e| e == "2024")
    });
    match tmp_dir {
        Some(true) => {
            let tmp = tree.join("tmp");
            directory(&tmp)?;
            fs::set_permissions(tmp, fs::Permissions::from_mode(0o1777))?;
        }
        Some(false) => {
            let tmp = tree.join("tmp");
            if tmp.is_symlink() {
                fs::remove_file(&tmp)?;
            } else if tmp.exists() {
                fs::remove_dir(&tmp)?;
            }
            symlink("sysroot/tmp", tmp)?;
        }
        None => (),
    }
    match t.opt_usrlocal.as_deref() {
        Some("root") => {
            for path in ["opt", "usr/local"] {
                directory(&tree.join(path))?;
            }
        }
        Some("var") => {
            link_to(tree, "opt", "var/opt", "var/opt")?;
            link_to(tree, "usr/local", "var/usrlocal", "../var/usrlocal")?;
        }
        Some("state-overlay" | "stateoverlay") => {
            link_to(tree, "opt", "usr/lib/opt", "usr/lib/opt")?;
            directory(&tree.join("usr/local"))?;
            let service =
                customize::destination(tree, Path::new("etc/init.d/alcard-state-overlay"))?;
            fs::write(&service, include_bytes!("state-overlay.initd"))?;
            fs::set_permissions(&service, fs::Permissions::from_mode(0o755))?;
            let enable =
                customize::destination(tree, Path::new("etc/runlevels/boot/alcard-state-overlay"))?;
            if !enable.is_symlink() {
                symlink("../../init.d/alcard-state-overlay", enable)?;
            }
        }
        None => (),
        _ => return Err("invalid opt-usrlocal layout".into()),
    }
    special_files(tree, t.ignore_devices, t.ima)?;
    if t.container {
        return Ok(());
    }
    let mut init = t.initramfs.clone();
    init.compose(&t.initramfs_args, t.no_initramfs)?;
    init.build_from(work, tree, tree)?;
    let location =
        t.boot_location
            .as_deref()
            .or(edition.map(|e| if e == "2024" { "modules" } else { "new" }));
    if let Some(location) = location {
        if !matches!(location, "modules" | "kernel-install" | "new") {
            return Err("unknown kernel layout".into());
        }
        let modules = tree.join("usr/lib/modules");
        for abi in fs::read_dir(modules)? {
            let abi = abi?;
            let name = abi
                .file_name()
                .into_string()
                .map_err(|_| "invalid kernel ABI")?;
            let (_, flavor) = name.rsplit_once('-').ok_or("missing kernel flavor")?;
            for (file, basename, bootname) in [
                ("vmlinuz", "vmlinuz", "vmlinuz"),
                ("initramfs.img", "initramfs", "initramfs"),
            ] {
                let path = abi.path().join(file);
                if !path.is_file() || location == "kernel-install" {
                    // Alpine may hardlink these two names. Truncating the
                    // destination in place would also truncate the source.
                    let source = tree.join("boot").join(format!("{bootname}-{flavor}"));
                    let tmp = tempfile::NamedTempFile::new_in(abi.path())?;
                    fs::copy(source, tmp.path())?;
                    tmp.persist(&path)?;
                }
                if location == "new" {
                    let old = tree.join("usr/lib/ostree-boot");
                    fs::create_dir_all(&old)?;
                    fs::copy(&path, old.join(format!("{basename}-{name}")))?;
                }
            }
        }
    }
    Ok(())
}
