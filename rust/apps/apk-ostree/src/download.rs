// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::Result;
use std::{collections::BTreeMap, fs, io::Write, path::PathBuf, process::Command};

/// Fetch into a private directory. An optional source names an enabled @tag in
/// the administrator's repositories file. Callers never provide a URL or a key.
pub fn packages(
    queries: &[String],
    source: Option<&str>,
    offline: bool,
) -> Result<(tempfile::TempDir, BTreeMap<String, PathBuf>)> {
    if queries.is_empty() || queries.len() > 64 {
        return Err("expected 1 to 64 package constraints".into());
    }
    let mut wanted = BTreeMap::new();
    for query in queries {
        let (name, _) = crate::layer::constraint(query)?;
        if query.contains('@') || wanted.insert(name, query).is_some() {
            return Err("expected distinct package names and a separate repository tag".into());
        }
    }
    let dir = tempfile::tempdir()?;
    let mut fetch = Command::new("/sbin/apk");
    let mut repos = tempfile::NamedTempFile::new()?;
    if let Some(tag) = source {
        if !crate::transaction::component(tag) {
            return Err("invalid repository tag".into());
        }
        let tag = format!("@{tag}");
        let mut found = false;
        for line in fs::read_to_string("/etc/apk/repositories")?.lines() {
            if let Some((name, url)) = line.trim().split_once(char::is_whitespace) {
                if name == tag {
                    writeln!(repos, "{}", url.trim())?;
                    found = true;
                }
            }
        }
        if !found {
            return Err("no enabled APK repository with this tag".into());
        }
        fetch.arg("--repositories-file").arg(repos.path());
    }
    if offline {
        fetch.arg("--no-network");
    }
    fetch.args([
        "--cache-dir",
        crate::db::package_cache()?,
        "fetch",
        "--recursive",
        "--output",
    ]);
    if !fetch
        .arg(dir.path())
        .arg("--")
        .args(queries)
        .status()?
        .success()
    {
        return Err("package download failed".into());
    }
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(dir.path())? {
        let path = entry?.path();
        let Some(name) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once('-'))
            .and_then(|(s, _)| s.rsplit_once('-'))
            .map(|(s, _)| s)
        else {
            return Err("unexpected APK filename".into());
        };
        if !wanted.contains_key(name) {
            continue;
        }
        if !Command::new("/sbin/apk")
            .arg("verify")
            .arg(&path)
            .status()?
            .success()
        {
            return Err("downloaded APK signature failed".into());
        }
        if files.insert(name.to_owned(), path).is_some() {
            return Err("ambiguous package result".into());
        }
    }
    if files.len() != wanted.len() {
        return Err("APK did not return every requested package".into());
    }
    Ok((dir, files))
}
