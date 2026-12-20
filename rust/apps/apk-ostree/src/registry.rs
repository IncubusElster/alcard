// SPDX-License-Identifier: GPL-3.0-or-later
//! One Cosign-authenticated manifest carries the channel history. Resolve the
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

pub struct Manifest {
    pub release: Release,
    history: Vec<Release>,
    raw: Vec<u8>,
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

    pub fn resolve(
        target: &Target,
        source: &Source<'_>,
        revision: Option<&str>,
        cached: bool,
    ) -> Result<Self> {
        target
            .channel(source)
            .ok_or("OCI source does not match installed target")?;
        let head = if cached {
            let (fingerprint, digest, manifest): (String, String, String) =
                serde_json::from_slice(&fs::read(Self::receipt(source)?)?)?;
            let raw = manifest.into_bytes();
            if sha256(&fs::read(KEY)?)? != fingerprint || sha256(&raw)? != digest {
                return Err("cached OCI metadata or trust key changed".into());
            }
            Self::parse(raw, digest, target, source)?
        } else {
            Self::fetch(target, source, None)?
        };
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

    fn receipt(source: &Source<'_>) -> Result<std::path::PathBuf> {
        Ok(Path::new(CACHE).join(format!(
            "{}.cosign",
            cache_ref(source)?.rsplit('/').next().unwrap()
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
        if !cached {
            let file = tempfile::NamedTempFile::new_in(cache)?;
            serde_json::to_writer(
                &file,
                &(
                    sha256(&fs::read(KEY)?)?,
                    digest,
                    std::str::from_utf8(&self.raw)?,
                ),
            )?;
            file.as_file().sync_all()?;
            file.persist(Self::receipt(source)?)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
