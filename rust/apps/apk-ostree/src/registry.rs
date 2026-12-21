// SPDX-License-Identifier: GPL-3.0-or-later
//! Cosign-authenticated manifests carry paged channel history. Resolve the
//! mutable tag once, then use only digests, including for historical releases.
use super::{advertised_commit, cache_ref, pinned_registry, registry_metadata, sha256};
use crate::{
    backend::{repo, Result, SYSTEM_REPO},
    compose::release_order,
    target::Target,
    transaction::{channel_accepts, checksum, version, Source},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::Path,
    process::{Command, Stdio},
};

const KEY: &str = "/usr/lib/apk-ostree/cosign.pub";
const CACHE: &str = "/var/cache/apk-ostree/oci";

#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct Release {
    pub version: String,
    pub commit: String,
    // Pre-Cosign ancestors can establish continuity but cannot be installed.
    pub digest: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    fingerprint: String,
    digest: String,
    manifest: String,
    binding: String,
    pages: Vec<String>,
    packages: Option<String>,
    local: Vec<String>,
}

impl Receipt {
    fn package_dir(&self, cache: &Path) -> Result<Option<std::path::PathBuf>> {
        self.packages
            .as_deref()
            .map(|id| {
                if !checksum(id) {
                    return Err("invalid package cache identifier".into());
                }
                Ok(cache.join(format!("packages-{id}")))
            })
            .transpose()
    }
}

pub struct Manifest {
    pub release: Release,
    history: Vec<Release>,
    raw: Vec<u8>,
    binding: Option<String>,
    pages: Vec<String>,
}

impl Manifest {
    fn parse(raw: Vec<u8>, digest: String, target: &Target, source: &Source<'_>) -> Result<Self> {
        let channel = target
            .channel(source)
            .ok_or("unrecognized target channel")?;
        let image: serde_json::Value = serde_json::from_slice(&raw)?;
        let labels = &image["annotations"];
        if image["schemaVersion"] != 2
            || !image["layers"].is_array()
            || labels["org.alcairn.target"] != target.name
            || labels["org.alcairn.architecture"] != target.architecture
            || labels["org.alcairn.branch"] != source.branch
        {
            return Err("OCI manifest does not match this target, architecture and channel".into());
        }
        let release = Release {
            version: labels["org.opencontainers.image.version"]
                .as_str()
                .ok_or("missing OCI version")?
                .into(),
            commit: advertised_commit(&raw)?.ok_or("missing ostree.commit")?,
            digest: Some(digest),
        };
        let history: Vec<Release> = serde_json::from_str(
            labels["org.alcairn.history"]
                .as_str()
                .ok_or("missing signed channel history")?,
        )?;
        let mut seen = HashSet::new();
        let mut previous = None;
        for item in std::iter::once(&release).chain(&history) {
            let order = release_order(&item.version)?;
            if !checksum(&item.commit)
                || !seen.insert(&item.commit)
                || item.digest.as_deref().is_some_and(|v| !checksum(v))
                || !channel_accepts(channel, &item.version)
                || previous.is_some_and(|newer| newer <= order)
            {
                return Err("invalid OCI channel history".into());
            }
            previous = Some(order);
        }
        Ok(Self {
            release,
            history,
            raw,
            binding: None,
            pages: Vec::new(),
        })
    }

    fn fetch(target: &Target, source: &Source<'_>, expected: Option<&Release>) -> Result<Self> {
        let registry = source
            .image
            .and_then(|s| s.strip_prefix("registry:"))
            .ok_or("expected registry image")?;
        let image = match expected {
            None => format!("registry:{registry}"),
            Some(old) => {
                let digest = old
                    .digest
                    .as_deref()
                    .ok_or("release predates signed registry history")?;
                format!(
                    "registry:{}",
                    &pinned_registry(registry, digest)?["docker://".len()..]
                )
            }
        };
        let raw = registry_metadata(&image)?;
        let digest = sha256(&raw)?;
        let pinned = pinned_registry(registry, &digest)?;
        let reference = &pinned["docker://".len()..];
        // A pinned distribution key is our trust root. No Fulcio, Rekor or
        // online key discovery is required on the device.
        let verification = Command::new("/usr/bin/cosign")
            .env("GOMAXPROCS", "1")
            .env("GOMEMLIMIT", "48MiB")
            .args(["verify", "--key", KEY, "--insecure-ignore-tlog", reference])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()?;
        if !verification.status.success() {
            let error = String::from_utf8_lossy(&verification.stderr);
            return Err(format!(
                "Cosign verification failed: {}",
                error.lines().last().unwrap_or("unknown error")
            )
            .into());
        }
        let manifest = Self::parse(raw, digest, target, source)?;
        if expected.is_some_and(|r| r != &manifest.release) {
            return Err("registry revision differs from signed channel history".into());
        }
        crate::events::emit(
            "signature",
            serde_json::json!({"algorithm":"cosign","image":reference,"verified":true}),
        );
        Ok(manifest)
    }

    fn extend(&mut self, page: Self) -> Result<()> {
        if self.history.last() != Some(&page.release) || page.history.is_empty() {
            return Err("broken signed history boundary".into());
        }
        let seen: HashSet<_> = self
            .history
            .iter()
            .map(|r| &r.commit)
            .chain([&self.release.commit])
            .collect();
        if page.history.iter().any(|item| seen.contains(&item.commit)) {
            return Err("cyclic signed registry history".into());
        }
        self.pages.push(String::from_utf8(page.raw)?);
        self.history.extend(page.history);
        Ok(())
    }

    pub fn resolve(
        target: &Target,
        source: &Source<'_>,
        revision: Option<&str>,
        cached: bool,
        ancestor: Option<&str>,
        list: bool,
    ) -> Result<Self> {
        target
            .channel(source)
            .ok_or("OCI source does not match installed target")?;
        let mut head = if cached {
            let receipt: Receipt =
                serde_json::from_slice(&fs::read(Self::receipt(source, revision)?)?)?;
            if let Some(path) = receipt.package_dir(Path::new(CACHE))? {
                crate::db::select_cache(&path)?;
            }
            let Receipt {
                fingerprint,
                digest,
                manifest,
                binding,
                pages,
                ..
            } = receipt;
            let raw = manifest.into_bytes();
            if sha256(&fs::read(KEY)?)? != fingerprint || sha256(&raw)? != digest {
                return Err("cached OCI metadata or trust key changed".into());
            }
            {
                let mut head = Self::parse(raw, digest, target, source)?;
                for raw in pages {
                    let digest = sha256(raw.as_bytes())?;
                    head.extend(Self::parse(raw.into_bytes(), digest, target, source)?)?;
                }
                head.binding = Some(binding);
                head
            }
        } else {
            Self::fetch(target, source, None)?
        };
        // Each full page ends at a signed, digest-addressed ancestor.
        // A normal check stops as soon as the running base is found.
        let mut count = head.history.len();
        while !cached && count >= 64 && head.history.last().is_some_and(|r| r.digest.is_some()) {
            if !list
                && std::iter::once(&head.release)
                    .chain(&head.history)
                    .any(|r| {
                        revision.map_or(ancestor.is_none_or(|a| r.commit == a), |rev| {
                            r.commit == rev || r.version == rev
                        })
                    })
            {
                break;
            }
            let next = Self::fetch(target, source, head.history.last())?;
            count = next.history.len();
            if count == 0 {
                break;
            }
            head.extend(next)?;
        }
        let Some(rev) = revision else { return Ok(head) };
        if rev == head.release.commit || rev == head.release.version {
            return Ok(head);
        }
        if cached {
            return Err("requested version is not cached".into());
        }
        let item = head
            .history
            .iter()
            .find(|r| rev == r.commit || rev == r.version)
            .ok_or("revision not found in signed registry history")?;
        Self::fetch(target, source, Some(item))
    }

    fn receipt(source: &Source<'_>, revision: Option<&str>) -> Result<std::path::PathBuf> {
        Ok(Path::new(CACHE).join(format!(
            "{}.cosign",
            sha256(&serde_json::to_vec(&(
                crate::cli::stateroot(),
                cache_ref(source)?,
                revision
            ))?)?
        )))
    }

    pub fn print_releases(&self) -> Result<()> {
        let releases: Vec<_> = std::iter::once(&self.release)
            .chain(&self.history)
            .filter(|r| r.digest.is_some())
            .collect();
        println!("{}", serde_json::to_string(&releases)?);
        Ok(())
    }

    pub fn check_upgrade(
        &self,
        base: &str,
        current_version: &str,
        same_channel: bool,
    ) -> Result<()> {
        if self.release.commit == base {
            return Ok(());
        }
        let next = release_order(&self.release.version)?;
        let current = release_order(current_version)?;
        if next < current
            || (same_channel && (next == current || !self.history.iter().any(|r| r.commit == base)))
        {
            return Err(
                "OCI update would rewind or fork this channel; use explicit deploy or rebase"
                    .into(),
            );
        }
        Ok(())
    }

    pub fn import(&self, source: &Source<'_>, target: &Target, cached: bool) -> Result<()> {
        let key = Path::new(&target.key);
        let digest = self
            .release
            .digest
            .as_deref()
            .ok_or("missing release digest")?;
        let cache = Path::new(CACHE);
        let commit = super::import_at(
            source,
            cached,
            SYSTEM_REPO,
            key,
            cache,
            Some((digest, &self.raw)),
        )?;
        if commit != self.release.commit
            || version(&commit)? != self.release.version
            || repo(&["show", "--print-metadata-key=org.alcairn.target", &commit])?
                != format!("'{}'", target.name)
            || repo(&["cat", &commit, "/usr/etc/apk/arch"])? != target.architecture
        {
            return Err("embedded release differs from signed OCI metadata".into());
        }
        if let Some(parent) = self.history.first() {
            if repo(&["rev-parse", &format!("{commit}^")])? != parent.commit {
                return Err("embedded parent differs from signed OCI history".into());
            }
        }
        Ok(())
    }

    pub fn isolate_packages() -> Result<()> {
        let id = sha256(&fs::read("/proc/sys/kernel/random/uuid")?)?;
        let path = Path::new(CACHE).join(format!("packages-{id}"));
        fs::create_dir(&path)?;
        crate::db::select_cache(&path)
    }

    // The only mutable pointer is this receipt. An import by itself is
    // never a candidate for offline activation.
    pub fn seal(
        &self,
        source: &Source<'_>,
        revision: Option<&str>,
        inputs: impl Serialize,
        requests: &crate::layer::Requests,
        cached: bool,
    ) -> Result<()> {
        let binding = sha256(&serde_json::to_vec(&inputs)?)?;
        if cached {
            if self.binding.as_ref() != Some(&binding) {
                return Err("cached transaction inputs or APK plan changed".into());
            }
            return Ok(());
        }
        let digest = self.release.digest.as_deref().ok_or("missing OCI digest")?;
        let packages = if let Some(dir) = crate::db::transaction_cache() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    fs::File::open(entry.path())?.sync_all()?;
                }
            }
            fs::File::open(dir)?.sync_all()?;
            Some(
                dir.rsplit_once("packages-")
                    .ok_or("invalid package cache")?
                    .1
                    .into(),
            )
        } else {
            None
        };
        crate::system_update::write_state(
            &Self::receipt(source, revision)?,
            &Receipt {
                fingerprint: sha256(&fs::read(KEY)?)?,
                digest: digest.into(),
                manifest: std::str::from_utf8(&self.raw)?.into(),
                binding,
                pages: self.pages.clone(),
                packages,
                local: requests.local_files().map(String::from).collect(),
            },
        )
    }
}

// The compressed transfer cache is disposable. Booted, rollback, live and
// prepared trees have their own independent OSTree pins. Only an outstanding
// download also needs the digest ref. Do not prune any other stateroot's pins.
pub fn collect(cache: &Path, incoming: Option<&str>) -> Result<HashSet<String>> {
    let mut local = HashSet::new();
    if !cache.is_dir() {
        return Ok(local);
    }
    let mut retained = HashSet::new();
    let mut plans = HashSet::new();
    for e in fs::read_dir(cache)? {
        let path = e?.path();
        if path.extension().is_some_and(|s| s == "cosign") {
            let Ok(receipt) = serde_json::from_slice::<Receipt>(&fs::read(&path)?) else {
                eprintln!(
                    "Ignoring invalid or obsolete OCI receipt {}",
                    path.display()
                );
                continue;
            };
            if let Some(path) = receipt.package_dir(cache)? {
                plans.insert(path);
            }
            retained.insert(receipt.digest);
            local.extend(receipt.local);
        }
    }
    if let Some(d) = incoming {
        retained.insert(d.to_owned());
    }
    let prefix = format!("apk-ostree/oci/{}/", crate::cli::stateroot());
    for line in repo(&["refs", "--list", prefix.trim_end_matches("/")])?.lines() {
        if let Some(digest) = line.strip_prefix(&prefix) {
            if checksum(digest) && !retained.contains(digest) {
                repo(&["refs", "--delete", line])?;
            }
        }
    }
    for e in fs::read_dir(cache)? {
        let e = e?;
        let name = e.file_name();
        let Some(d) = name.to_str() else { continue };
        if d.strip_prefix("packages-").is_some_and(checksum)
            && e.file_type()?.is_dir()
            && !plans.contains(&e.path())
        {
            fs::remove_dir_all(e.path())?;
        }
        if checksum(d) && e.file_type()?.is_dir() && incoming != Some(d) {
            // The verified OSTree ref is sufficient for offline activation.
            // Release compressed copies even for completed downloads.
            fs::remove_dir_all(e.path())?;
        }
        if let Some(id) = d.strip_suffix(".verified").filter(|id| checksum(id)) {
            if !retained.contains(id) {
                crate::system_update::remove_state(&e.path())?;
            }
        }
    }
    Ok(local)
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
