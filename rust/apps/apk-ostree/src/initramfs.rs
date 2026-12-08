// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, transaction::component};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    path::{Component, Path},
    process::{Command, Stdio},
};

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    regenerate: bool,
    args: Vec<String>,
    #[serde(alias = "etc")]
    files: BTreeSet<String>,
}

impl Settings {
    pub fn compose(&mut self, args: &[String], disabled: bool) -> Result<()> {
        let mut opts = vec![if self.regenerate || !args.is_empty() {
            "--enable"
        } else {
            "--disable"
        }
        .into()];
        opts.extend(self.args.iter().chain(args).map(|s| format!("--arg={s}")));
        self.change("initramfs", &opts)?;
        if disabled && self.regenerate {
            return Err("no-initramfs conflicts with regeneration".into());
        }
        Ok(())
    }

    pub fn active(&self) -> bool {
        self.regenerate || !self.files.is_empty()
    }

    pub fn change(&mut self, cmd: &str, args: &[String]) -> Result<bool> {
        if args.is_empty() {
            println!("{}", serde_json::to_string(self)?);
            return Ok(false);
        }
        if cmd == "initramfs" {
            let mut state = None;
            let mut values = Vec::new();
            let mut opts = args.iter();
            while let Some(arg) = opts.next() {
                match arg.as_str() {
                    "--enable" if state.is_none() => state = Some(true),
                    "--disable" if state.is_none() => state = Some(false),
                    "--arg" => values.push(opts.next().ok_or("missing mkinitfs argument")?.clone()),
                    x if x.starts_with("--arg=") => values.push(x[6..].into()),
                    _ => return Err("expected initramfs --enable [--arg ARG] or --disable".into()),
                }
            }
            self.regenerate = state.ok_or("choose --enable or --disable")?;
            let mut it = values.iter();
            while let Some(arg) = it.next() {
                match arg.as_str() {
                    "-q" | "-s" | "-K" => (),
                    "-C" if it.next().is_some_and(|v| {
                        matches!(v.as_str(), "gzip" | "none" | "xz" | "lz4" | "zstd")
                    }) => {}
                    "-F" if it
                        .next()
                        .is_some_and(|v| !v.is_empty() && v.split_whitespace().all(component)) => {}
                    _ => {
                        return Err(
                            "unsupported mkinitfs argument (expected -C, -F, -q, -s or -K)".into(),
                        )
                    }
                }
            }
            if !self.regenerate && !values.is_empty() {
                return Err("--arg requires --enable".into());
            }
            self.args = values;
            return Ok(false);
        }
        let mut resync = false;
        let mut args = args.iter();
        while let Some(option) = args.next() {
            let (op, v) = option
                .split_once('=')
                .map_or((option.as_str(), None), |(k, v)| (k, Some(v)));
            match op {
                "--force-sync" if v.is_none() => resync = true,
                "--untrack-all" if v.is_none() => self.files.clear(),
                "--track"|"--untrack" => {
                    let path = v.or_else(|| args.next().map(String::as_str)).ok_or("expected /etc file")?;
                    if !safe_path(path) {return Err("expected a regular file beneath /etc".into());}
                    if op == "--track" {self.files.insert(path.into());} else {self.files.remove(path);}
                }
                _ => return Err("expected initramfs-etc [--track FILE|--untrack FILE|--untrack-all|--force-sync]".into()),
            }
        }
        Ok(resync)
    }

    pub fn build(&self, work: &Path, tree: &Path) -> Result<()> {
        self.build_from(work, tree, Path::new("/"))
    }

    pub fn build_from(&self, work: &Path, tree: &Path, source: &Path) -> Result<()> {
        if !self.active() {
            return Ok(());
        }
        let modules = tree.join("usr/lib/modules");
        let mut abis = fs::read_dir(&modules)?
            .map(|r| r.map(|r| r.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        if abis.len() != 1 {
            return Err("expected one installed kernel ABI".into());
        }
        let abi = abis
            .pop()
            .unwrap()
            .into_string()
            .map_err(|_| "invalid kernel ABI")?;
        if !component(&abi) {
            return Err("invalid kernel ABI".into());
        }
        let (_, flavor) = abi.rsplit_once('-').ok_or("missing Alpine kernel flavor")?;
        let vendor_image = format!("/boot/initramfs-{flavor}");
        let vendor_path = tree.join(vendor_image.trim_start_matches('/'));
        let output = work.join("initramfs.img");
        if self.regenerate {
            let config = work.join("mkinitfs.conf");
            fs::write(
                &config,
                format!(
                    "{}\nfeatures=\"$features ostree\"\ncpio() {{ for opt do if [ \"$opt\" = -o ]; then set -- --reproducible \"$@\"; break; fi; done; command cpio \"$@\"; }}\n",
                    fs::read_to_string(tree.join("etc/mkinitfs/mkinitfs.conf"))?
                ),
            )?;
            let init = work.join("init");
            let policy = tree.join("usr/lib/apk-ostree/initramfs-init.patch");
            // A pre-policy deployment must regenerate its original boot behavior.
            let patch_path = if policy.try_exists()? {
                policy
            } else {
                let legacy = work.join("init.patch");
                fs::write(&legacy, include_bytes!("../data/initramfs-init.patch"))?;
                legacy
            };
            let patch = Command::new("/usr/bin/patch")
                .args(["--batch", "--fuzz=0", "-o"])
                .arg(&init)
                .arg(tree.join("usr/share/mkinitfs/initramfs-init"))
                .arg(&patch_path)
                .status()?;
            if !patch.success() {
                return Err("Alpine initramfs handoff patch did not apply".into());
            }
            let mut cmd = Command::new("/usr/bin/bwrap");
            cmd.env("LC_ALL", "C").env("SOURCE_DATE_EPOCH", "0");
            cmd.args([
                "--unshare-pid",
                "--unshare-net",
                "--unshare-ipc",
                "--unshare-uts",
                "--die-with-parent",
                "--bind",
            ])
            .arg(tree)
            .args([
                "/",
                "--dev",
                "/dev",
                "--proc",
                "/proc",
                "--tmpfs",
                "/tmp",
                "--tmpfs",
                "/run",
                "--ro-bind",
            ])
            .arg(&config)
            .args(["/run/config", "--ro-bind"])
            .arg(&init)
            .args(["/run/init", "--chdir", "/", "--", "/sbin/mkinitfs"]);
            let mut args = self.args.iter();
            while let Some(arg) = args.next() {
                cmd.arg(arg);
                if arg == "-F" {
                    let features = args.next().ok_or("missing mkinitfs features")?;
                    cmd.arg(format!("{features} base ext4 ostree"));
                } else if arg == "-C" {
                    cmd.arg(args.next().ok_or("missing compression")?);
                }
            }
            let result = cmd
                .args([
                    "-c",
                    "/run/config",
                    "-i",
                    "/run/init",
                    "-o",
                    &vendor_image,
                    &abi,
                ])
                .status()?;
            if !result.success() {
                return Err("mkinitfs failed in deployment checkout".into());
            }
        }
        fs::copy(&vendor_path, &output)?;
        if !self.files.is_empty() {
            // Linux unpacks successive initramfs archives. Append a newc archive
            // after the vendor payload so its tracked files take precedence.
            let mut paths = BTreeSet::new();
            for file in &self.files {
                let path = Path::new(file);
                let staged = source.canonicalize()?.join(file.trim_start_matches('/'));
                if !safe_path(file) || staged.canonicalize()? != staged || !staged.is_file() {
                    return Err(format!("tracked path is not a regular /etc file: {file}").into());
                }
                paths.extend(
                    path.ancestors()
                        .filter_map(|p| p.strip_prefix("/").ok())
                        .filter(|p| !p.as_os_str().is_empty()),
                );
            }
            let mut out = fs::OpenOptions::new().append(true).open(&output)?;
            let padding = (4 - out.metadata()?.len() % 4) % 4;
            out.write_all(&[0; 3][..padding as usize])?;
            let mut cpio = Command::new("/usr/bin/cpio")
                .current_dir(source)
                .args(["-o", "-H", "newc"])
                .stdin(Stdio::piped())
                .stdout(out)
                .spawn()?;
            let mut input = cpio.stdin.take().unwrap();
            let written = paths
                .into_iter()
                .try_for_each(|p| writeln!(input, "{}", p.display()));
            drop(input);
            let status = cpio.wait()?;
            written?;
            if !status.success() {
                return Err("initramfs /etc archive failed".into());
            }
        }
        for dest in [vendor_path, modules.join(abi).join("initramfs.img")] {
            if dest.symlink_metadata().is_ok() {
                fs::remove_file(&dest)?;
            }
            fs::copy(&output, dest)?;
        }
        Ok(())
    }
}

fn safe_path(s: &str) -> bool {
    s.strip_prefix("/etc/").is_some_and(|rel| {
        !rel.is_empty()
            && !rel.contains("//")
            && !rel.ends_with('/')
            && !rel.bytes().any(|b| b.is_ascii_control())
            && rel.split('/').all(|p| p != "." && p != "..")
            && Path::new(rel)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
    })
}
