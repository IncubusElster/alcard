// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{backend::Result, transaction::Source};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

#[derive(Deserialize, Serialize)]
pub struct Channel {
    pub branch: String,
    pub image: String,
}

#[derive(Deserialize, Serialize)]
pub struct Target {
    pub name: String,
    pub os_id: String,
    pub architecture: String,
    pub board: String,
    pub desktop: String,
    pub boot: String,
    /// None discovers a legacy adapter. New targets explicitly select their policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_boot_required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_boot_abi: Option<u32>,
    pub recovery: String,
    pub key: String,
    pub history_url: String,
    pub apk_url: String,
    pub stateroot: String,
    pub remote: String,
    pub factory_ref: String,
    pub channels: BTreeMap<String, Channel>,
}

impl Target {
    pub fn installed() -> Result<Option<Self>> {
        Self::at(Path::new("/usr/lib/apk-ostree/target.json"))
    }

    pub fn at(file: &Path) -> Result<Option<Self>> {
        let data = match fs::read(file) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound && file.symlink_metadata().is_err() => {
                return Ok(None)
            }
            Err(e) => return Err(e.into()),
        };
        Ok(Some(Self::parse(&data)?))
    }
    pub fn parse(data: &[u8]) -> Result<Self> {
        let target: Self = serde_json::from_slice(data)?;
        if ![
            &target.name,
            &target.os_id,
            &target.stateroot,
            &target.remote,
            &target.architecture,
            &target.board,
            &target.boot,
            &target.recovery,
            &target.desktop,
        ]
        .into_iter()
        .all(|s| crate::transaction::component(s))
            || !target
                .factory_ref
                .split('/')
                .all(crate::transaction::component)
            || target.key != format!("/etc/apk-ostree/keys/{}.pub", target.remote)
            || [&target.history_url, &target.apk_url].iter().any(|url| {
                !url.strip_prefix("https://")
                    .is_some_and(|s| !s.is_empty() && !s.starts_with('/'))
                    || url
                        .bytes()
                        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
            })
            || target.channels.is_empty()
        {
            return Err("invalid installed update target".into());
        }
        let (prefix, profile) = target
            .factory_ref
            .rsplit_once('/')
            .ok_or("invalid factory ref")?;
        let mut images = std::collections::BTreeSet::new();
        for (name, channel) in &target.channels {
            if !crate::transaction::valid_channel(name)
                || channel.branch != format!("{prefix}/channels/{name}/{profile}")
                || !images.insert(&channel.image)
                || !crate::oci::valid_image(&channel.image)
            {
                return Err("invalid installed update channel".into());
            }
        }
        Ok(target)
    }

    // The descriptor and the APK architecture are files in the signed tree.
    // A branch binding alone cannot establish hardware compatibility.
    pub fn validate(&self, repo: &str, commit: &str) -> Result<()> {
        // Native checks pull only the signed files. Listing /usr/lib also
        // opens unrelated child dirtrees which can legitimately be absent.
        let read = |path: &str| crate::backend::at(repo, &["cat", commit, path]);
        let next = Self::parse(read("/usr/lib/apk-ostree/target.json")?.as_bytes())?;
        if self.name != next.name
            || self.os_id != next.os_id
            || self.board != next.board
            || self.stateroot != next.stateroot
            || self.architecture != next.architecture
            || self.boot != next.boot
            || self.recovery != next.recovery
            || matches!((self.platform_boot_required, next.platform_boot_required),
                (Some(a), Some(b)) if a != b)
            || (next.platform_boot_abi.is_some() && next.platform_boot_required != Some(true))
            || next
                .platform_boot_abi
                .is_some_and(|v| !(2..=3).contains(&v))
            || crate::backend::at(
                repo,
                &["show", "--print-metadata-key=org.alcairn.target", commit],
            )? != format!("'{}'", self.name)
            || read("/usr/etc/apk/arch")? != self.architecture
            || !os_matches(&read("/usr/lib/os-release")?, &self.os_id)
        {
            return Err("incompatible signed target, BSP, OS or boot policy".into());
        }
        Ok(())
    }

    pub fn channel(&self, source: &Source<'_>) -> Option<&str> {
        self.channels
            .iter()
            .find(|(_, ch)| {
                source.remote == self.remote
                    && source.branch == ch.branch
                    && source.image.is_none_or(|image| image == ch.image)
            })
            .map(|(n, _)| n.as_str())
    }

    pub fn factory_source(
        &self,
        origin: &Source<'_>,
        name: &str,
        transport: &str,
    ) -> Result<String> {
        let full = self.switch(origin, name)?;
        match transport {
            "oci" => Ok(full),
            "ostree" => Ok(full
                .split_once('@')
                .ok_or("missing channel image")?
                .0
                .into()),
            _ => Err("invalid factory transport".into()),
        }
    }

    pub fn switch(&self, origin: &Source<'_>, name: &str) -> Result<String> {
        let legacy = origin.image.is_none()
            && (origin.remote == self.remote || origin.remote == "factory")
            && (origin.branch == self.factory_ref
                || self
                    .factory_ref
                    .rsplit_once('/')
                    .is_some_and(|(prefix, profile)| {
                        origin
                            .branch
                            .strip_prefix(prefix)
                            .and_then(|s| s.strip_prefix("/alpine-"))
                            .and_then(|s| s.rsplit_once('/'))
                            .is_some_and(|(series, p)| {
                                crate::transaction::valid_series(series) && p == profile
                            })
                    }));
        if !legacy && self.channel(origin).is_none() {
            return Err("origin belongs to a different update target".into());
        }
        let ch = self
            .channels
            .get(name)
            .ok_or("channel unavailable for this target")?;
        Ok(format!("{}:{}@{}", self.remote, ch.branch, ch.image))
    }
}

pub fn validate_installed(commit: &str) -> Result<()> {
    if let Some(device) = Target::installed()? {
        device.validate(crate::backend::SYSTEM_REPO, commit)?;
    }
    Ok(())
}

pub fn query(args: &[String]) -> Result<()> {
    let target = Target::installed()?.ok_or("no installed OCI target descriptor")?;
    let [field] = args else {
        return Err("expected target --json or target FIELD".into());
    };
    let value = serde_json::to_value(&target)?;
    if field == "--json" {
        println!("{value}");
    } else {
        println!(
            "{}",
            value
                .get(field)
                .and_then(|v| v.as_str())
                .ok_or("unknown target field")?
        );
    }
    Ok(())
}

pub fn os_matches(release: &str, id: &str) -> bool {
    release
        .lines()
        .find_map(|l| l.strip_prefix("ID="))
        .is_some_and(|s| s.trim_matches('"') == id)
}

pub fn from_commit(repo: &str, revision: &str) -> Result<Option<Target>> {
    // A missing descriptor identifies images from before target metadata. Other
    // read errors must not silently downgrade an image to legacy validation.
    for (dir, name) in [
        ("/usr/lib", "apk-ostree"),
        ("/usr/lib/apk-ostree", "target.json"),
    ] {
        let files = crate::backend::ostree(&[repo, "ls", revision, dir])?;
        let path = format!("{dir}/{name}");
        if !files
            .lines()
            .any(|line| line.split_whitespace().last() == Some(path.as_str()))
        {
            return Ok(None);
        }
    }
    let path = "/usr/lib/apk-ostree/target.json";
    let data = crate::backend::ostree(&[repo, "cat", revision, path])?;
    Ok(Some(Target::parse(data.as_bytes())?))
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
