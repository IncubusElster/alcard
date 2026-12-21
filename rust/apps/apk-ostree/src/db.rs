// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{at, Result, SYSTEM_REPO};
use crate::deployment::read_status;
use crate::transaction::checksum;
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
};

pub const USAGE: &str = "apk-ostree db list|version|advisories [REV] [--json]\napk-ostree db diff [OLD NEW] [--json]\napk-ostree search|whatprovides PATTERN [--json]\napk-ostree refresh-md [--advisories]";

const CACHE: &str = "/var/cache/apk-ostree/apk";

static TRANSACTION_CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn transaction_cache() -> Option<&'static str> {
    TRANSACTION_CACHE.get().map(String::as_str)
}

pub fn select_cache(path: &std::path::Path) -> Result<()> {
    if path.canonicalize()? != path || !path.is_dir() {
        return Err("missing or redirected transaction cache".into());
    }
    TRANSACTION_CACHE
        .set(path.to_str().ok_or("invalid cache path")?.to_owned())
        .map_err(|_| "package cache already selected".into())
}

pub fn package_cache() -> Result<&'static str> {
    let cache = transaction_cache().unwrap_or(CACHE);
    std::fs::create_dir_all(cache)?;
    Ok(cache)
}

pub fn inventory(commit: &str) -> Result<BTreeMap<String, String>> {
    inventory_at(SYSTEM_REPO, commit)
}

fn inventory_at(repository: &str, commit: &str) -> Result<BTreeMap<String, String>> {
    parse_inventory(&at(
        repository,
        &["cat", commit, "/usr/lib/apk/db/installed"],
    )?)
}

pub fn parse_inventory(raw: &str) -> Result<BTreeMap<String, String>> {
    let mut packages = BTreeMap::new();
    for record in raw.split("\n\n").filter(|r| !r.trim().is_empty()) {
        let field = |prefix| record.lines().find_map(|s| s.strip_prefix(prefix));
        let name = field("P:").ok_or("missing APK package name")?;
        let version = field("V:").ok_or("missing APK package version")?;
        let arch = field("A:").ok_or("missing APK architecture")?;
        let hash = field("C:").ok_or("missing APK identity")?;
        if [version, arch, hash]
            .iter()
            .any(|v| v.is_empty() || v.contains(char::is_whitespace))
        {
            return Err("invalid APK identity".into());
        }
        if packages
            .insert(name.to_owned(), format!("{version} {arch} {hash}"))
            .is_some()
        {
            return Err("duplicate installed APK".into());
        }
    }
    Ok(packages)
}

pub fn artifact_digest(path: &std::path::Path) -> Result<String> {
    let result = Command::new("/usr/bin/sha256sum").arg(path).output()?;
    let hash = std::str::from_utf8(&result.stdout)?
        .split_whitespace()
        .next()
        .unwrap_or("");
    if !result.status.success() || !checksum(hash) {
        return Err("cannot hash APK artifact".into());
    }
    Ok(hash.into())
}
pub fn version_of(identity: &str) -> &str {
    identity.split_whitespace().next().unwrap_or_default()
}

pub type Diff = BTreeMap<String, (Option<String>, Option<String>)>;

pub fn diff(old: &str, new: &str) -> Result<Diff> {
    changes(SYSTEM_REPO, old, new)
}
fn changes(repository: &str, old: &str, new: &str) -> Result<Diff> {
    let old = inventory_at(repository, old)?;
    let new = inventory_at(repository, new)?;
    Ok(inventory_diff(&old, &new))
}

pub fn inventory_diff(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> Diff {
    let mut diff = BTreeMap::new();
    for name in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
        if old.get(name) != new.get(name) {
            diff.insert(
                name.clone(),
                (old.get(name).cloned(), new.get(name).cloned()),
            );
        }
    }
    diff
}

pub fn package_fields(identity: &str) -> serde_json::Value {
    let mut fields = identity.split_whitespace();
    // Installed APK records do not reliably retain a repository URL.
    serde_json::json!({"version":fields.next(),"architecture":fields.next(),"checksum":fields.next(),"repository":null})
}

pub fn structured_diff(diff: &Diff) -> serde_json::Value {
    let result: serde_json::Map<_, _> = diff
        .iter()
        .map(|(name, (old, new))| {
            (
                name.clone(),
                serde_json::json!([
                    old.as_deref().map(package_fields),
                    new.as_deref().map(package_fields)
                ]),
            )
        })
        .collect();
    result.into()
}

pub fn print_diff(diff: &Diff) {
    for (name, (a, b)) in diff {
        println!(
            "{name} {} -> {}",
            a.as_deref().unwrap_or("-"),
            b.as_deref().unwrap_or("-")
        );
    }
}

pub fn revision(s: &str) -> Result<String> {
    if checksum(s) {
        return Ok(s.into());
    }
    let st = read_status()?;
    if s == "available" || s == "prepared" {
        return if s == "available" {
            return Err(
                "available is an update plan, use upgrade --preview or db diff available".into(),
            );
        } else {
            st.prepared.map(|p| p.commit)
        }
        .ok_or_else(|| format!("no {s} deployment").into());
    }
    let d = st
        .deployments
        .iter()
        .find(|d| match s {
            "booted" => d.booted,
            "default" | "0" => d.default,
            "reserve" | "1" => d.rollback,
            _ => false,
        })
        .ok_or("expected a commit, booted, default (0) or reserve (1)")?;
    Ok(d.checksum.clone())
}

pub fn run(cmd: &str, args: &[String]) -> Result<()> {
    let v2 = cmd == "db" && args.iter().any(|s| s == "--json-v2");
    let json = v2 || args.iter().any(|s| s == "--json");
    let positional: Vec<_> = args
        .iter()
        .filter(|s| *s != "--json" && (!v2 || *s != "--json-v2"))
        .cloned()
        .collect();
    let args = positional.as_slice();
    if cmd == "search" || cmd == "whatprovides" {
        let mut terms = Vec::new();
        let mut iter = args.iter();
        while let Some(term) = iter.next() {
            let (name, _inline) = term
                .split_once('=')
                .map_or((term.as_str(), None), |(k, v)| (k, Some(v)));
            match name {
                "--cache-only" | "-C" | "--all" => (),
                "--" => {
                    terms.extend(iter);
                    break;
                }
                _ if name.starts_with('-') => {
                    return Err(format!("unsupported {cmd} option: {term}").into())
                }
                _ => terms.push(term),
            }
        }
        if terms.is_empty() || terms.iter().any(|s| s.starts_with('-')) {
            return Err(USAGE.into());
        }
        let mut apk = Command::new("/sbin/apk");
        if std::path::Path::new(CACHE).is_dir() {
            apk.args(["--cache-dir", CACHE]);
        }
        if args
            .iter()
            .any(|s| matches!(s.as_str(), "--cache-only" | "-C"))
        {
            apk.arg("--no-network");
        }
        {
            apk.args([
                "query",
                "--all-matches",
                "--match",
                if cmd == "search" {
                    "name,description"
                } else {
                    "provides"
                },
            ]);
            if json {
                apk.args(["--format", "json"]);
            }
            apk.arg("--");
        }
        if !apk.args(terms).status()?.success() {
            return Err("APK query failed".into());
        }
        return Ok(());
    }
    if cmd == "refresh-md" && !json {
        let _lock = crate::transaction::lock()?;
        if args == ["--advisories"] {
            return crate::advisories::refresh(&revision(if crate::cli::offline() {
                "default"
            } else {
                "booted"
            })?);
        }
        if !args.is_empty() && args != ["--force"] {
            return Err(USAGE.into());
        }
        let mut apk = Command::new("/sbin/apk");
        if args == ["--force"] {
            apk.arg("--force-refresh");
        }
        if !apk
            .args(["--cache-dir", package_cache()?, "update"])
            .status()?
            .success()
        {
            return Err("APK metadata refresh failed".into());
        }
        return Ok(());
    }
    let (action, rest) = args.split_first().ok_or(USAGE)?;
    let mut repository = SYSTEM_REPO.into();
    let mut revs = Vec::new();
    let mut form = if json { "json" } else { "diff" };
    let mut base = false;
    let mut advisories = false;
    let mut changelogs = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let (op, v) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
        match op {
            "--repo" | "-r" => {
                let p = v
                    .or_else(|| it.next().map(String::as_str))
                    .ok_or("missing repository")?;
                repository = format!(
                    "--repo={}",
                    std::path::Path::new(p).canonicalize()?.display()
                );
            }
            "--format" | "-F" => {
                form = v
                    .or_else(|| it.next().map(String::as_str))
                    .ok_or("missing format")?
            }
            "--base" => base = true,
            "--changelogs" | "-c" => changelogs = true,
            "--advisories" | "-a" => advisories = true,
            "--json" => form = "json",
            s if s.starts_with('-') => return Err(USAGE.into()),
            _ => revs.push(arg.as_str()),
        }
    }
    if v2
        && (form != "json"
            || !matches!(action.as_str(), "list" | "diff")
            || advisories
            || changelogs)
    {
        return Err("--json-v2 requires db list or diff without extra reports".into());
    }
    if !matches!(form, "json" | "diff" | "block") {
        return Err("unknown output format".into());
    }
    let resolve = |s: &str| -> Result<String> {
        let rev = if repository == SYSTEM_REPO
            && matches!(
                s,
                "0" | "1" | "booted" | "default" | "reserve" | "prepared" | "available"
            ) {
            revision(s)?
        } else {
            if !s.split('/').all(crate::transaction::component) {
                return Err("invalid ref".into());
            }
            at(&repository, &["rev-parse", s])?
        };
        if !checksum(&rev) {
            return Err("invalid commit".into());
        }
        if base {
            // The manifest exists only on a locally derived deployment.
            let file = format!("/{}", crate::layer::MANIFEST);
            if let Ok(raw) = at(&repository, &["cat", &rev, &file]) {
                let state: crate::layer::Requests = serde_json::from_str(&raw)?;
                if !checksum(state.base()) {
                    return Err("invalid base checksum".into());
                }
                return Ok(state.base().into());
            }
        }
        Ok(rev)
    };
    if action == "diff"
        && repository == SYSTEM_REPO
        && matches!(revs.as_slice(), ["available"] | ["default", "available"])
    {
        let update = read_status()?.available.ok_or("no available update")?;
        if !matches!(update.state.as_str(), "planned" | "downloaded")
            || base
            || advisories
            || changelogs
        {
            return Err("exact diff requires upgrade --preview or a composed deployment".into());
        }
        if v2 {
            println!(
                "{}",
                serde_json::json!({"schema_version":2,"packages":structured_diff(&update.packages)})
            );
        } else if form == "json" {
            println!("{}", serde_json::to_string(&update.packages)?)
        } else {
            print_diff(&update.packages)
        }
        return Ok(());
    }
    if action == "diff" {
        let (a, b) = match revs.as_slice() {
            [] if crate::cli::offline() => ("reserve", "default"),
            [] => ("booted", "default"),
            [a] => (*a, "default"),
            [a, b] => (*a, *b),
            _ => return Err(USAGE.into()),
        };
        let (a, b) = (resolve(a)?, resolve(b)?);
        let result = changes(&repository, &a, &b)?;
        let mut extra = serde_json::Map::new();
        if advisories {
            extra.insert(
                "advisories".into(),
                crate::advisories::report(&repository, &b)?,
            );
        }
        if changelogs {
            extra.insert(
                "sources".into(),
                source_changes(&repository, &a, &b, &result)?,
            );
        }
        if v2 {
            println!(
                "{}",
                serde_json::json!({"schema_version":2,"packages":structured_diff(&result)})
            );
        } else if form == "json" {
            if extra.is_empty() {
                println!("{}", serde_json::to_string(&result)?);
            } else {
                extra.insert("packages".into(), serde_json::to_value(result)?);
                println!("{}", serde_json::Value::Object(extra));
            }
        } else {
            if form == "block" {
                for (group, added, removed) in [
                    ("Added", true, false),
                    ("Removed", false, true),
                    ("Changed", false, false),
                ] {
                    let rows: Diff = result
                        .iter()
                        .filter(|(_, (a, b))| a.is_none() == added && b.is_none() == removed)
                        .map(|(n, p)| (n.clone(), p.clone()))
                        .collect();
                    if !rows.is_empty() {
                        println!("{group}");
                        print_diff(&rows);
                    }
                }
            } else {
                print_diff(&result);
            }
            for (k, v) in extra {
                println!("{k} {v}");
            }
        }
        return Ok(());
    }
    if !matches!(action.as_str(), "list" | "version" | "advisories") {
        return Err(USAGE.into());
    }
    let mut filters = Vec::new();
    let mut commits = Vec::new();
    if revs.is_empty() {
        revs.push(if crate::cli::offline() {
            "default"
        } else {
            "booted"
        });
    }
    for r in revs {
        match resolve(r) {
            Ok(commit) if filters.is_empty() => commits.push(commit),
            Err(_) if action == "list" && !commits.is_empty() => filters.push(r),
            Ok(_) => return Err("place package filters after all revisions".into()),
            Err(e) => return Err(e),
        }
    }
    let mut records = Vec::new();
    for commit in &commits {
        let mut packages = inventory_at(&repository, commit)?;
        let data = if action == "version" {
            let listing = at(
                &repository,
                &["ls", "-C", commit, "/usr/lib/apk/db/installed"],
            )?;
            let hash = listing
                .split_whitespace()
                .find(|s| checksum(s))
                .ok_or("missing database checksum")?;
            if form != "json" {
                println!("{}:{hash}", packages.len());
            }
            serde_json::json!({"packages":packages.len(),"checksum":hash})
        } else if action == "advisories" {
            let data = crate::advisories::report(&repository, commit)?;
            if form != "json" {
                crate::advisories::print(&data);
            }
            data
        } else {
            let patterns = filters
                .iter()
                .map(|s| std::ffi::CString::new(s.as_bytes()))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            packages.retain(|p, _| {
                filters.is_empty()
                    || filters.iter().any(|f| p.starts_with(f))
                    || std::ffi::CString::new(p.as_bytes()).is_ok_and(|name| {
                        patterns.iter().any(
                            |pat| unsafe { libc::fnmatch(pat.as_ptr(), name.as_ptr(), 0) } == 0,
                        )
                    })
            });
            if form != "json" {
                if commits.len() > 1 {
                    println!("{commit}");
                }
                for (p, v) in &packages {
                    println!("{p} {v}");
                }
            }
            let mut data = if v2 {
                let entries: serde_json::Map<_, _> = packages
                    .iter()
                    .map(|(name, id)| (name.clone(), package_fields(id)))
                    .collect();
                serde_json::json!({"schema_version":2,"packages":entries})
            } else {
                serde_json::to_value(packages)?
            };
            if advisories {
                let issues = crate::advisories::report(&repository, commit)?;
                if form != "json" {
                    crate::advisories::print(&issues);
                }
                data = serde_json::json!({"packages":data,"advisories":issues});
            }
            data
        };
        records.push(data);
    }
    if form == "json" {
        if records.len() == 1 {
            println!("{}", records[0]);
        } else {
            println!("{}", serde_json::to_string(&records)?);
        }
    }
    Ok(())
}

// APK records the aports source commit rather than embedding upstream changelog text.
fn source_changes(repository: &str, a: &str, b: &str, changes: &Diff) -> Result<serde_json::Value> {
    let mut result = serde_json::Map::new();
    for (key, rev) in [("from", a), ("to", b)] {
        let raw = at(repository, &["cat", rev, "/usr/lib/apk/db/installed"])?;
        for rec in raw.split("\n\n") {
            let field = |k| rec.lines().find_map(|line| line.strip_prefix(k));
            if let Some(p) = field("P:").filter(|p| changes.contains_key(*p)) {
                result
                    .entry(p.to_owned())
                    .or_insert_with(|| serde_json::json!({}))[key] =
                    serde_json::json!({"origin":field("o:").unwrap_or(p),"commit":field("c:")});
            }
        }
    }
    let checkout = crate::cli::shared_var().join("lib/apk-ostree/aports");
    if checkout.join(".git").exists() {
        for row in result.values_mut() {
            let id = |value: &serde_json::Value| {
                value
                    .as_str()
                    .filter(|s| {
                        matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                    .map(str::to_owned)
            };
            let (Some(old), Some(new), Some(origin)) = (
                id(&row["from"]["commit"]),
                id(&row["to"]["commit"]),
                row["to"]["origin"].as_str(),
            ) else {
                continue;
            };
            if !crate::layer::package_name(origin) {
                return Err("invalid aports origin".into());
            }
            let output = Command::new("/usr/bin/git")
                .arg("-C")
                .arg(&checkout)
                .args([
                    "--no-pager",
                    "log",
                    "--no-decorate",
                    "--format=%h %s",
                    &format!("{old}..{new}"),
                    "--",
                ])
                .args(["main", "community", "testing"].map(|repo| format!("{repo}/{origin}")))
                .output()?;
            if !output.status.success() {
                return Err("configured aports checkout lacks the requested history".into());
            }
            row["changelog"] = String::from_utf8(output.stdout)?.trim_end().into();
        }
    }
    Ok(result.into())
}
