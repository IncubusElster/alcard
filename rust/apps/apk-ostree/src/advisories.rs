// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare installed APK source-package versions with Alpine's branch-specific secfixes.
use crate::backend::{at, Result, SYSTEM_REPO};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap, fs, io::Write, os::unix::fs::PermissionsExt, path::PathBuf,
    process::Command,
};

#[derive(Deserialize, Serialize)]
struct Feed {
    distroversion: String,
    reponame: String,
    archs: Vec<String>,
    packages: Vec<Row>,
}
#[derive(Deserialize, Serialize)]
struct Row {
    pkg: Package,
}
#[derive(Deserialize, Serialize)]
struct Package {
    name: String,
    secfixes: BTreeMap<String, Vec<String>>,
}

fn branch(repository: &str, commit: &str) -> Result<String> {
    let s = at(repository, &["cat", commit, "/usr/etc/alpine-release"])?;
    let parts: Vec<_> = s.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("expected a stable Alpine major.minor.patch base".into());
    }
    Ok(format!("v{}.{}", parts[0], parts[1]))
}

fn path(branch: &str) -> PathBuf {
    crate::cli::shared_var()
        .join("cache/apk-ostree")
        .join(format!("{branch}-secdb.json"))
}

fn validate(feed: &Feed, branch: &str, repository: &str, arch: &str) -> Result<()> {
    if feed.distroversion != branch
        || feed.reponame != repository
        || !feed.archs.iter().any(|a| a == arch)
    {
        return Err("Alpine security feed does not match the deployment".into());
    }
    Ok(())
}

pub fn refresh(commit: &str) -> Result<()> {
    let branch = branch(SYSTEM_REPO, commit)?;
    let arch = at(SYSTEM_REPO, &["cat", commit, "/usr/etc/apk/arch"])?;
    let path = path(&branch);
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut feeds = Vec::new();
    for repository in ["main", "community"] {
        let url = format!("https://secdb.alpinelinux.org/{branch}/{repository}.json");
        let result = Command::new("/usr/bin/curl")
            .args([
                "--proto",
                "=https",
                "--fail",
                "--silent",
                "--show-error",
                "--max-time",
                "30",
                &url,
            ])
            .output()?;
        if !result.status.success() {
            return Err(format!("could not download {url}").into());
        }
        let feed: Feed = serde_json::from_slice(&result.stdout)?;
        validate(&feed, &branch, repository, &arch)?;
        feeds.push(feed);
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &feeds)?;
    tmp.flush()?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(&path)?;
    fs::File::open(dir)?.sync_all()?;
    println!("Refreshed Alpine security data for {branch}");
    Ok(())
}

pub fn report(repository: &str, commit: &str) -> Result<serde_json::Value> {
    let branch = branch(repository, commit)?;
    let arch = at(repository, &["cat", commit, "/usr/etc/apk/arch"])?;
    let raw = at(repository, &["cat", commit, "/usr/lib/apk/db/installed"])?;
    let fixes = fixes(&path(&branch), &branch, &arch, &raw)?;
    Ok(serde_json::json!({"commit":commit,"branch":branch,"fixes":fixes}))
}

pub fn fixes(
    file: &std::path::Path,
    branch: &str,
    arch: &str,
    raw: &str,
) -> Result<serde_json::Value> {
    let feeds: Vec<Feed> = serde_json::from_reader(fs::File::open(file).map_err(|e| {
        format!("no readable {branch} security data; run refresh-md --advisories: {e}")
    })?)?;
    if feeds.len() != 2 {
        return Err("incomplete Alpine security feed cache".into());
    }
    for (feed, name) in feeds.iter().zip(["main", "community"]) {
        validate(feed, branch, name, arch)?;
    }
    let mut sources: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for row in raw.split("\n\n").filter(|r| !r.is_empty()) {
        let field = |p| row.lines().find_map(|s| s.strip_prefix(p));
        let name = field("P:").ok_or("missing package name")?;
        sources
            .entry((
                field("o:").unwrap_or(name).into(),
                field("V:").ok_or("missing package version")?.into(),
            ))
            .or_default()
            .push(name.into());
    }
    let mut advisories = Vec::new();
    for feed in feeds {
        for Row { pkg } in feed.packages {
            for ((_, installed), names) in sources
                .range((pkg.name.clone(), String::new())..)
                .take_while(|((name, _), _)| name == &pkg.name)
            {
                for (fixed, ids) in &pkg.secfixes {
                    if fixed == "0" {
                        continue;
                    }
                    let cmp = Command::new("/sbin/apk")
                        .args(["version", "--test", "--", installed, fixed])
                        .output()?;
                    if !cmp.status.success() {
                        return Err("invalid secfix version".into());
                    }
                    if cmp.stdout == b"<\n" {
                        advisories.push(serde_json::json!({"origin":pkg.name,"packages":names,"installed":installed,"fixed":fixed,"advisories":ids}));
                    }
                }
            }
        }
    }
    Ok(serde_json::to_value(advisories)?)
}

pub fn print(report: &serde_json::Value) {
    for row in report["fixes"].as_array().into_iter().flatten() {
        println!(
            "{} {} -> {} {}",
            row["origin"], row["installed"], row["fixed"], row["advisories"]
        );
    }
}
