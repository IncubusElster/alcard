// SPDX-License-Identifier: GPL-3.0-or-later
//! Toggle entries without rewriting comments, ordering, or repository tags.
use crate::{backend::Result, transaction::lock};
use serde::Serialize;
use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path};

const FILE: &str = "/etc/apk/repositories";
const OFF: &str = "# apk-ostree disabled: ";

#[derive(Serialize)]
struct Entry<'a> {
    line: usize,
    enabled: bool,
    repository: &'a str,
}

fn entry(line: &str, index: usize) -> Option<Entry<'_>> {
    let line = line.trim();
    let (enabled, repository) = line.strip_prefix(OFF).map_or((true, line), |v| (false, v));
    (!repository.is_empty() && !repository.starts_with('#')).then_some(Entry {
        line: index + 1,
        enabled,
        repository,
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let file = Path::new(FILE);
    let list = args == ["list"] || args == ["list", "--json"];
    let _lock = (!list).then(lock).transpose()?;
    let original = fs::read_to_string(file)?;
    if list {
        let entries: Vec<_> = original
            .lines()
            .enumerate()
            .filter_map(|(i, s)| entry(s, i))
            .collect();
        if args.len() == 2 {
            println!("{}", serde_json::to_string(&entries)?);
        } else {
            for e in entries {
                println!(
                    "{} {} {}",
                    e.line,
                    if e.enabled { "enabled" } else { "disabled" },
                    e.repository
                );
            }
        }
        return Ok(());
    }
    let [op, repo] = args else {
        return Err("expected repos list [--json] or repos enable|disable ENTRY".into());
    };
    let wanted = match op.as_str() {
        "enable" => true,
        "disable" => false,
        _ => return Err("expected enable or disable".into()),
    };
    if original
        .lines()
        .enumerate()
        .filter_map(|(i, s)| entry(s, i))
        .filter(|e| e.repository == repo)
        .count()
        != 1
    {
        return Err("expected one matching repository entry".into());
    }
    let mut data = String::new();
    for (i, line) in original.split_inclusive('\n').enumerate() {
        if let Some(e) = entry(line, i).filter(|e| e.repository == repo && e.enabled != wanted) {
            if !wanted {
                data.push_str(OFF);
            }
            data.push_str(e.repository);
            if line.ends_with('\n') {
                data.push('\n');
            }
        } else {
            data.push_str(line);
        }
    }
    if data != original {
        if !file.symlink_metadata()?.is_file() {
            return Err("expected a regular APK repositories file".into());
        }
        let dir = file.parent().unwrap();
        let mut out = tempfile::NamedTempFile::new_in(dir)?;
        out.write_all(data.as_bytes())?;
        out.as_file().set_permissions(fs::Permissions::from_mode(
            file.metadata()?.permissions().mode() & 0o777,
        ))?;
        out.as_file().sync_all()?;
        out.persist(file)?;
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}
