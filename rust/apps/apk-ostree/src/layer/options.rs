// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::Result;

#[derive(Default)]
pub(super) struct Options {
    pub operands: Vec<String>,
    pub install: Vec<String>,
    pub uninstall: Vec<String>,
    pub remove: Vec<String>,
    pub replace: Vec<String>,
    pub freeze: bool,
    pub source: Option<String>,
    pub cached: bool,
    pub download: bool,
    pub dry: bool,
    pub live: bool,
    pub reboot: bool,
    pub locked: bool,
    pub inactive: bool,
    pub idempotent: bool,
    pub exit77: bool,
    pub overwrite: bool,
    pub overlays: bool,
    pub overrides: bool,
    pub initramfs: bool,
}

impl Options {
    pub fn parse(action: &str, args: &[String]) -> Result<Self> {
        let mut o = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (op, value) = arg
                .split_once('=')
                .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
            match (op, value) {
                ("--", None) => {
                    o.operands.extend(args.cloned());
                    break;
                }
                ("-C" | "--cache-only", None) => o.cached = true,
                ("--experimental", None) if action == "replace" => (),
                ("--freeze", None) if action == "replace" => o.freeze = true,
                ("--from", _) if action == "replace" => {
                    let tag = value
                        .or_else(|| args.next().map(String::as_str))
                        .and_then(|s| s.strip_prefix("repo="))
                        .filter(|s| crate::transaction::component(s))
                        .ok_or("expected --from repo=TAG")?;
                    o.source = Some(tag.into());
                }
                ("--download-only", None) => o.download = true,
                ("-n" | "--dry-run", None) => o.dry = true,
                ("-A" | "--apply-live", None) => o.live = true,
                ("-r" | "--reboot", None) => o.reboot = true,
                ("--lock-finalization", None) => o.locked = true,
                ("--allow-inactive", None) => o.inactive = true,
                ("--idempotent", None) => o.idempotent = true,
                ("--unchanged-exit-77", None) => o.exit77 = true,
                ("--force-replacefiles", None) => o.overwrite = true,
                ("--assumeyes" | "-y", None) => (),
                ("--overlays" | "-l", None) if action == "reset" => o.overlays = true,
                ("--overrides" | "-o", None) if action == "reset" => o.overrides = true,
                ("--initramfs" | "-i", None) if action == "reset" => o.initramfs = true,
                ("--remove" | "--replace", _) if matches!(action, "remove" | "replace") => {
                    let v = value
                        .or_else(|| args.next().map(String::as_str))
                        .ok_or("missing override package")?;
                    if op == "--remove" {
                        o.remove.push(v.into());
                    } else {
                        o.replace.push(v.into());
                    }
                }
                ("--install" | "--uninstall", _) => {
                    let name = value
                        .or_else(|| args.next().map(String::as_str))
                        .ok_or("missing package")?;
                    if op == "--install" {
                        o.install.push(name.into());
                    } else {
                        o.uninstall.push(name.into());
                    }
                }
                ("--stateroot", _) => {
                    if value.or_else(|| args.next().map(String::as_str))
                        != Some(crate::cli::stateroot())
                    {
                        return Err("expected the alcard stateroot".into());
                    }
                }
                _ => o.operands.push(arg.clone()),
            }
        }
        if [o.download, o.dry, o.live, o.reboot, o.locked]
            .into_iter()
            .filter(|b| *b)
            .count()
            > 1
        {
            return Err("incompatible package transaction options".into());
        }
        Ok(o)
    }
}
