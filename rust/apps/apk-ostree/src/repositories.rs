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

/// apk-tools reads file repositories directly, without a cached APKINDEX.
pub fn local_indexes(config: &str, arch: &str) -> impl Iterator<Item = std::path::PathBuf> {
    config
        .lines()
        .filter_map(|line| {
            let e = entry(line, 0)?;
            if !e.enabled {
                return None;
            }
            let mut fields = e.repository.split_whitespace();
            let url = fields.find(|s| !s.starts_with('@'))?;
            let path = Path::new(url.strip_prefix("file://").unwrap_or(url));
            path.is_absolute()
                .then(|| path.join(arch).join("APKINDEX.tar.gz"))
        })
        .collect::<Vec<_>>()
        .into_iter()
}

/// Release-layer solvers run on the old host before the target deployment boots.
pub fn for_release(release: &str, work: &Path) -> Result<std::path::PathBuf> {
    let original = fs::read_to_string(FILE)?;
    let file = work.join("solver-repositories");
    fs::write(&file, managed_for_release(&original, release))?;
    Ok(file)
}

fn managed_for_release(config: &str, release: &str) -> String {
    let mut version = release.split('-').next().unwrap_or("").split('.');
    let (Some(major), Some(minor), Some(patch), None) = (
        version.next(),
        version.next(),
        version.next(),
        version.next(),
    ) else {
        return config.to_owned();
    };
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if ![major, minor, patch].into_iter().all(numeric) {
        return config.to_owned();
    }
    let mut result = String::with_capacity(config.len());
    for line in config.split_inclusive('\n') {
        let Some(parsed) = entry(line, 0) else {
            result.push_str(line);
            continue;
        };
        let content = parsed.repository.split('#').next().unwrap_or("").trim();
        let url = content.split_whitespace().last().unwrap_or("");
        let replacement = [
            (
                "https://dl-cdn.alpinelinux.org/alpine/v",
                &["main", "community"][..],
            ),
            ("https://cdn.alpinelinux.org/v", &["main", "community"][..]),
            (
                "https://alcard.166-1-227-122.sslip.io/apk/v",
                &["alcard"][..],
            ),
        ]
        .iter()
        .find_map(|(prefix, components)| {
            let (branch, name) = url.strip_prefix(prefix)?.split_once('/')?;
            let (a, b) = branch.split_once('.')?;
            (numeric(a) && numeric(b) && components.contains(&name.trim_end_matches('/')))
                .then(|| format!("{prefix}{major}.{minor}/{name}"))
        });
        match replacement {
            Some(target) => result.push_str(&line.replacen(url, &target, 1)),
            None => result.push_str(line),
        }
    }
    result
}

pub fn sync_booted() -> Result<()> {
    let release = fs::read_to_string("/usr/etc/alpine-release")?;
    let file = Path::new(FILE);
    let original = fs::read_to_string(file)?;
    let updated = managed_for_release(&original, release.trim());
    if updated == original {
        return Ok(());
    }
    if !fs::symlink_metadata(file)?.is_file() {
        return Err("Expected regular APK repositories file".into());
    }
    let mut temp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    temp.as_file()
        .set_permissions(file.metadata()?.permissions())?;
    temp.write_all(updated.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(file)?;
    Ok(())
}

#[cfg(test)]
mod tests;
