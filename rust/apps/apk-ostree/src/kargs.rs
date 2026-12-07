// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    backend::Result,
    deployment::read_status,
    transaction::{lock, origin, publish_with_args, version},
};
use std::fs;

pub const USAGE: &str = "apk-ostree kargs [--deploy-index=0|1] [--append=ARG|--replace=KEY=VALUE|--delete=ARG|--append-if-missing=ARG|--delete-if-present=ARG ...]\napk-ostree usroverlay";

fn key(arg: &str) -> &str {
    arg.split_once('=').map_or(arg, |(name, _)| name)
}

/// The Linux boot command line uses double quotes to keep whitespace in a
/// value. Preserve the quotes when serializing it back into U-Boot's uEnv.
pub fn tokens(line: &str) -> Result<Vec<&str>> {
    let mut result = Vec::new();
    let mut start = None;
    let mut quoted = false;
    for (i, b) in line.bytes().enumerate() {
        if !quoted && b.is_ascii_whitespace() {
            if let Some(begin) = start.take() {
                result.push(&line[begin..i]);
            }
        } else {
            if b == b'"' {
                quoted = !quoted;
            } else if !b.is_ascii_graphic() && b != b' ' {
                return Err("invalid kernel argument byte".into());
            }
            start.get_or_insert(i);
        }
    }
    if quoted {
        return Err("unterminated quoted kernel argument".into());
    }
    if let Some(begin) = start {
        result.push(&line[begin..]);
    }
    Ok(result)
}
fn editable(arg: &str) -> bool {
    let name = key(arg);
    !name.is_empty()
        && !matches!(name, "ostree" | "alcard.version")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        && tokens(arg).is_ok_and(|parts| parts == [arg])
        && !arg
            .split_ascii_whitespace()
            .skip(1)
            .any(|s| matches!(key(s), "ostree" | "alcard.version"))
}

pub fn entry(index: u8) -> Result<Vec<String>> {
    let variable = match index {
        0 => "bootargs=",
        1 => "bootargs2=",
        _ => return Err("expected menu entry 0 or 1".into()),
    };
    let menu = fs::read_to_string(crate::cli::sysroot().join("boot/loader/uEnv.txt"))?;
    let value = menu
        .lines()
        .find_map(|s| s.strip_prefix(variable))
        .ok_or("missing boot arguments")?;
    Ok(tokens(value)?
        .into_iter()
        .filter(|s| !matches!(key(s), "ostree" | "alcard.version"))
        .map(str::to_owned)
        .collect())
}

fn edit(values: &mut Vec<String>, operation: &str, arg: &str) -> Result<()> {
    if !editable(arg) {
        return Err(format!("invalid or deployment-managed kernel argument: {arg}").into());
    }
    let name = key(arg);
    let positions: Vec<_> = values
        .iter()
        .enumerate()
        .filter(|(_, s)| key(s) == name)
        .map(|(i, _)| i)
        .collect();
    match operation {
        "--append" => values.push(arg.into()),
        "--append-if-missing" => {
            if positions.is_empty() {
                values.push(arg.into());
            }
        }
        "--delete" | "--delete-if-present" => {
            let matched: Vec<_> = positions
                .into_iter()
                .filter(|i| !arg.contains('=') || values[*i] == arg)
                .collect();
            match matched.as_slice() {
                [i] => {
                    values.remove(*i);
                }
                [] if operation == "--delete-if-present" => (),
                _ => {
                    return Err(
                        format!("expected exactly one matching kernel argument: {arg}").into(),
                    )
                }
            }
        }
        "--replace" => {
            let (_, change) = arg
                .split_once('=')
                .ok_or("expected KEY=VALUE or KEY=OLD=NEW")?;
            let (old, new) = change
                .split_once('=')
                .map_or((None, change), |(a, b)| (Some(a), b));
            let matched: Vec<_> = positions
                .into_iter()
                .filter(|i| old.is_none_or(|v| values[*i] == format!("{name}={v}")))
                .collect();
            let [i] = matched.as_slice() else {
                return Err(
                    format!("expected exactly one kernel argument to replace: {name}").into(),
                );
            };
            values[*i] = format!("{name}={new}");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let mut index = 0;
    let mut operations = Vec::new();
    let mut import = false;
    let mut editor = false;
    let mut reboot = false;
    let mut exit77 = false;
    let mut locked = false;
    let mut args = args.iter();
    while let Some(option) = args.next() {
        match option.as_str() {
            "--import-proc-cmdline" => {
                import = true;
                continue;
            }
            "--editor" => {
                editor = true;
                continue;
            }
            "--unchanged-exit-77" => {
                exit77 = true;
                continue;
            }
            "--reboot" | "-r" => {
                reboot = true;
                continue;
            }
            "--lock-finalization" => {
                locked = true;
                continue;
            }
            _ => (),
        }
        let pair = option.split_once('=');
        let op = pair.map_or(option.as_str(), |(op, _)| op);
        let value = pair
            .map(|(_, val)| val)
            .or_else(|| args.next().map(String::as_str))
            .ok_or(USAGE)?;
        if op == "--deploy-index" {
            index = value.parse()?;
        } else {
            operations.push((op, value));
        }
    }
    if locked && reboot {
        return Err("incompatible --reboot and --lock-finalization".into());
    }
    let change = import || editor || !operations.is_empty();
    let _guard = change.then(lock).transpose()?;
    let mut values = entry(index)?;
    if !change {
        println!("{}", values.join(" "));
        return Ok(());
    }
    if crate::prepared::load()?.is_some() {
        return Err("finalize or cancel the prepared deployment first".into());
    }
    let before = values.clone();
    if import {
        values = tokens(&std::fs::read_to_string("/proc/cmdline")?)?
            .into_iter()
            .filter(|s| !matches!(key(s), "ostree" | "alcard.version" | "BOOT_IMAGE"))
            .map(str::to_owned)
            .collect();
    }
    if editor {
        use std::io::Write;
        let mut tmp = tempfile::NamedTempFile::new_in("/run")?;
        writeln!(tmp, "{}", values.join(" "))?;
        let editor = std::env::var_os("VISUAL")
            .or_else(|| std::env::var_os("EDITOR"))
            .unwrap_or_else(|| "vi".into());
        if !std::process::Command::new(editor)
            .arg(tmp.path())
            .status()?
            .success()
        {
            return Err("editor exited unsuccessfully".into());
        }
        values = tokens(&fs::read_to_string(tmp.path())?)?
            .into_iter()
            .map(str::to_owned)
            .collect();
    }
    if !values.iter().all(|s| editable(s)) {
        return Err("invalid or managed kernel arguments".into());
    }
    for (op, arg) in operations {
        edit(&mut values, op, arg)?;
    }
    if values == before {
        if exit77 {
            return Err(crate::transaction::Unchanged.into());
        }
        return Ok(());
    }
    let st = read_status()?;
    let d = st
        .deployments
        .iter()
        .find(|d| d.menu_entry == Some(index) && d.stateroot == crate::cli::stateroot())
        .ok_or("missing Alcard deployment")?;
    if locked {
        let current = st
            .deployments
            .iter()
            .find(|d| d.default)
            .ok_or("missing default")?;
        crate::prepared::stage_with_args(
            &d.checksum,
            &version(&d.checksum)?,
            &origin(d)?,
            current,
            true,
            Some(values.clone()),
        )?;
    } else {
        publish_with_args(&d.checksum, &version(&d.checksum)?, &origin(d)?, &values)?;
    }
    if reboot {
        crate::transaction::reboot()?;
    }
    println!("{}", values.join(" "));
    Ok(())
}

#[cfg(test)]
mod tests;

pub fn boot_config(args: &[String]) -> Result<()> {
    let index = match args {
        [] => 0,
        [v] => v.parse::<u8>()?,
        [v, j] if j == "--json" => v.parse()?,
        _ => return Err("expected boot-config [0|1] [--json]".into()),
    };
    if index > 1 {
        return Err("expected menu entry 0 or 1".into());
    }
    let env = fs::read_to_string(crate::cli::sysroot().join("boot/loader/uEnv.txt"))?;
    let suffix = if index == 0 { "" } else { "2" };
    let mut info = std::collections::BTreeMap::new();
    for key in ["kernel_image", "ramdisk_image", "bootargs"] {
        let prefix = format!("{key}{suffix}=");
        info.insert(
            key,
            env.lines()
                .find_map(|s| s.strip_prefix(&prefix))
                .ok_or("missing U-Boot entry")?,
        );
    }
    println!("{}", serde_json::to_string(&info)?);
    Ok(())
}
