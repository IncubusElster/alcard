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

/// Each channel has its own linear history, including stable across Alpine series.
fn publish_channels(branch: &str, alpine: &str, release: &str) -> Result<Vec<String>> {
    let Some(rest) = branch.strip_prefix("releases/v5/alpine-") else {
        return Ok(vec![]);
    };
    let (series, profile) = rest.split_once('/').ok_or("missing release profile")?;
    if Some(series) != alpine.rsplit_once('.').map(|(s, _)| s)
        || !matches!(profile, "alcard-base" | "alcard-console" | "alcard-shell")
    {
        return Err("release branch differs from Alpine series or profile".into());
    }
    let channels = if crate::transaction::channel_accepts("dev", release) {
        vec!["dev"]
    } else if crate::transaction::channel_accepts(series, release) {
        vec!["stable", series]
    } else {
        return Err("invalid Alcard channel version".into());
    };
    Ok(channels
        .iter()
        .map(|c| format!("releases/v5/channels/{c}/{profile}"))
        .collect())
}

pub(crate) fn release_order(version: &str) -> Result<([u64; 3], bool, u64)> {
    let (base, revision) = version.split_once('-').ok_or("invalid release version")?;
    let rc = revision.starts_with("rc");
    let serial = revision
        .strip_prefix(if rc { "rc" } else { "r" })
        .ok_or("invalid release revision")?;
    Ok((
        base.split('.')
            .map(str::parse)
            .collect::<std::result::Result<Vec<_>, _>>()?
            .try_into()
            .map_err(|_| "expected a three-part Alpine version")?,
        !rc,
        serial.parse()?,
    ))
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
    let descriptor = crate::target::from_commit(&repo, &checksum)?;
    let channels = if let Some(target) = &descriptor {
        let (prefix, profile) = target
            .factory_ref
            .rsplit_once('/')
            .ok_or("invalid target factory ref")?;
        let (series, _) = alpine.rsplit_once('.').ok_or("invalid Alpine series")?;
        let canonical = format!("{prefix}/alpine-{series}/{profile}");
        if branch != &canonical && branch != &target.factory_ref {
            return Err("publisher ref does not belong to the committed target".into());
        }
        target
            .channels
            .iter()
            .filter(|(name, _)| crate::transaction::channel_accepts(name, release))
            .map(|(_, channel)| channel.branch.clone())
            .collect()
    } else {
        publish_channels(branch, &alpine, release)?
    };
    // Serialize the canonical ref and its channel tips in this staging repository.
    let guard = std::fs::File::open(repository)?;
    guard.try_lock()?;
    let refs = ostree(&[&repo, "refs"])?;
    let mut destinations = vec![branch.as_str()];
    destinations.extend(channels.iter().map(String::as_str));
    let mut publish = Vec::new();
    for dest in destinations {
        if let Some((channel, _)) = dest
            .strip_prefix("releases/v5/channels/")
            .and_then(|s| s.split_once('/'))
        {
            if !crate::transaction::channel_accepts(channel, release) {
                return Err(format!("version {release} is invalid for {channel}").into());
            }
        }
        if (!channels.is_empty() || dest.starts_with("releases/v5/channels/"))
            && refs.lines().any(|r| r == dest)
        {
            let previous = crate::transaction::version_at(&repo, dest)?;
            let next = release_order(release)?;
            let last = release_order(&previous)?;
            match next.cmp(&last) {
                // A new RC cycle may start on the same Alpine patch after an rN.
                std::cmp::Ordering::Less
                    if dest == branch
                        && !channels.is_empty()
                        && next.0 == last.0
                        && next.1 != last.1 => {}
                // A backport advances only the destinations that still track it.
                std::cmp::Ordering::Less
                    if dest == branch && !channels.is_empty() && next.0 < last.0 =>
                {
                    continue
                }
                std::cmp::Ordering::Less if dest != branch && next.0[..2] < last.0[..2] => continue,
                std::cmp::Ordering::Less => return Err(format!("refusing to rewind {dest}").into()),
                std::cmp::Ordering::Equal => {
                    // Replaying an interrupted promotion is safe. A published version is immutable.
                    let tree = |rev: &str| -> Result<String> {
                        ostree(&[&repo, "show", rev])?
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("ContentChecksum:")
                                    .map(|s| s.trim().to_owned())
                            })
                            .ok_or_else(|| "missing content checksum".into())
                    };
                    if tree(dest)? != tree(&checksum)? {
                        return Err(format!(
                            "version {release} already exists with different content on {dest}"
                        )
                        .into());
                    }
                    continue;
                }
                _ => (),
            }
        }
        publish.push(dest);
    }
    let mut commit_args = vec![
        repo.clone(),
        "commit".into(),
        format!("--tree=ref={checksum}"),
        format!("--subject=Alcard {release}"),
        "--sign-type=ed25519".into(),
        key,
    ];
    if let Some(target) = &descriptor {
        let release = ostree(&[&repo, "cat", &checksum, "/usr/lib/os-release"])?;
        if !crate::target::os_matches(&release, &target.os_id) {
            return Err("target and os-release disagree".into());
        }
        commit_args.push(format!(
            "--add-metadata-string=org.alcairn.target={}",
            target.name
        ));
    }
    for name in ostree(&[&repo, "show", "--list-metadata-keys", &checksum])?.lines() {
        if name.starts_with("ostree.") || (descriptor.is_some() && name == "org.alcairn.target") {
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
    for dest in publish {
        commit_args.push(format!("--branch={dest}"));
        let commit = ostree(&commit_args.iter().map(String::as_str).collect::<Vec<_>>())?;
        commit_args.pop();
        println!("{dest} {release} {commit}");
    }
    ostree(&[&repo, "summary", "--update"])?;
    Ok(())
}
