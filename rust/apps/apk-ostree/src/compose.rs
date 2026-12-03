// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{ostree, Result};
use crate::transaction::component;
use std::path::Path;

pub const USAGE: &str = "apk-ostree compose publish REPOSITORY CHANNEL INPUT-REF ED25519-KEY-FILE\napk-ostree compose tree|install TREEFILE REPOSITORY WORK\napk-ostree compose postprocess|commit WORK\napk-ostree compose rootfs TREEFILE REPO WORK\napk-ostree compose image TREEFILE REPO WORK DESTINATION\napk-ostree compose extensions TREEFILE REPO NAME DIRECTORY\napk-ostree compose container-encapsulate|build-chunked-oci REPO REF OCI-DESTINATION";

/// Encode typed treefile metadata in GLib's textual GVariant format. OSTree
/// consumes each result as a single argv element, independent of shell syntax.
pub fn variant(value: &serde_json::Value) -> Result<String> {
    fn quoted(s: &str) -> Result<String> {
        if s.contains('\0') {
            return Err("metadata strings cannot contain NUL".into());
        }
        Ok(format!(
            "'{}'",
            s.replace('\\', "\\\\").replace('\'', "\\'")
        ))
    }
    Ok(match value {
        serde_json::Value::Null => "@mv nothing".into(),
        serde_json::Value::Bool(v) => v.to_string(),
        serde_json::Value::Number(v) => {
            let ty = if v.is_i64() {
                "int64"
            } else if v.is_u64() {
                "uint64"
            } else {
                "double"
            };
            format!("{ty} {v}")
        }
        serde_json::Value::String(s) => quoted(s)?,
        serde_json::Value::Array(a) => {
            let vals = a
                .iter()
                .map(|v| Ok(format!("<{}>", variant(v)?)))
                .collect::<Result<Vec<_>>>()?;
            format!("@av [{}]", vals.join(", "))
        }
        serde_json::Value::Object(o) => {
            let vals = o
                .iter()
                .map(|(k, v)| Ok(format!("{}: <{}>", quoted(k)?, variant(v)?)))
                .collect::<Result<Vec<_>>>()?;
            format!("@a{{sv}} {{{}}}", vals.join(", "))
        }
    })
}

pub fn run(args: &[String]) -> Result<()> {
    if let Some((op, rest)) = args.split_first() {
        if matches!(op.as_str(), "container-encapsulate" | "build-chunked-oci") {
            return crate::oci::compose(rest, op == "build-chunked-oci");
        }
    }
    if args.first().is_some_and(|s| s != "publish") {
        return crate::treefile::run(args);
    }
    let [action, repository, branch, input, key] = args else {
        return Err(USAGE.into());
    };
    if action != "publish"
        || !branch.split('/').all(component)
        || !input.split('/').all(component)
        || branch == input
    {
        return Err(USAGE.into());
    }
    let repo = format!("--repo={}", Path::new(repository).canonicalize()?.display());
    let key = format!(
        "--sign-from-file={}",
        Path::new(key).canonicalize()?.display()
    );
    // Publish the tree under its distribution channel and sign the new ref
    // binding together with the version. The private key stays in the file.
    let checksum = ostree(&[&repo, "rev-parse", input])?;
    let release = ostree(&[&repo, "show", "--print-metadata-key=version", &checksum])?;
    let release = release
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .filter(|s| component(s))
        .ok_or("invalid release metadata")?;
    let alpine = ostree(&[&repo, "cat", &checksum, "/usr/etc/alpine-release"])?;
    let rev = release
        .strip_prefix(&alpine)
        .and_then(|v| v.strip_prefix('-'))
        .and_then(|v| v.strip_prefix("rc").or_else(|| v.strip_prefix('r')));
    if alpine.split('.').count() != 3
        || !alpine
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        || !rev.is_some_and(|v| {
            !v.is_empty() && !v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit())
        })
    {
        return Err("published Alcard releases require ALPINE-rcN or ALPINE-rN".into());
    }
    if !ostree(&[&repo, "cat", &checksum, "/usr/lib/os-release"])?
        .lines()
        .any(|line| {
            line.strip_prefix("VERSION_ID=")
                .is_some_and(|s| s.trim_matches('"') == release)
        })
    {
        return Err("commit version differs from the deployed os-release".into());
    }
    let mut commit_args = vec![
        repo.clone(),
        "commit".into(),
        format!("--branch={branch}"),
        format!("--tree=ref={checksum}"),
        format!("--subject=Alcard {release}"),
        "--sign-type=ed25519".into(),
        key,
    ];
    for name in ostree(&[&repo, "show", "--list-metadata-keys", &checksum])?.lines() {
        if name.starts_with("ostree.") {
            continue;
        }
        let value = ostree(&[
            &repo,
            "show",
            &format!("--print-metadata-key={name}"),
            &checksum,
        ])?;
        commit_args.push(format!("--add-metadata={name}={value}"));
    }
    // Transfer only our JSON-string detached records. Signatures belong to
    // the new commit and must be generated anew.
    let detached = match ostree(&[&repo, "show", "--list-detached-metadata-keys", &checksum]) {
        Ok(keys) => keys,
        Err(e) if e.to_string().contains("No detached metadata for commit") => String::new(),
        Err(e) => return Err(e),
    };
    for name in detached
        .lines()
        .filter(|k| matches!(*k, "alcard.apk-repos" | "alcard.advisories"))
    {
        let encoded = ostree(&[
            &repo,
            "show",
            &format!("--print-detached-metadata-key={name}"),
            &checksum,
        ])?;
        let quote = encoded
            .chars()
            .next()
            .filter(|c| matches!(c, '\'' | '"'))
            .ok_or("invalid detached string")?;
        let mut chars = encoded
            .strip_prefix(quote)
            .and_then(|s| s.strip_suffix(quote))
            .ok_or("invalid detached string")?
            .chars();
        let mut value = String::new();
        while let Some(c) = chars.next() {
            if c == '\\' {
                value.push(chars.next().ok_or("unterminated metadata escape")?);
            } else {
                value.push(c);
            }
        }
        let json: serde_json::Value = serde_json::from_str(&value)?;
        commit_args.push(format!("--add-detached-metadata-string={name}={json}"));
    }
    let commit = ostree(&commit_args.iter().map(String::as_str).collect::<Vec<_>>())?;
    ostree(&[&repo, "summary", "--update"])?;
    println!("{branch} {release} {commit}");
    Ok(())
}
