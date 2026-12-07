// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{ostree, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Component, Path},
};

#[derive(Serialize)]
pub struct Status {
    schema_version: u32,
    state: &'static str,
    boot_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepared: Option<crate::prepared::Prepared>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<crate::automation::Update>,
    pub reboot_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transaction: Option<serde_json::Value>,
    pub deployments: Vec<Deployment>,
}

#[derive(Deserialize)]
struct Inventory {
    pub deployments: Vec<Deployment>,
}

#[derive(Deserialize, Serialize)]
pub struct Deployment {
    #[serde(skip_serializing)]
    pub index: usize,
    pub stateroot: String,
    pub checksum: String,
    pub serial: u32,
    pub version: Option<String>,
    pub booted: bool,
    pub pending: bool,
    pub rollback: bool,
    #[serde(default)]
    pub pinned: bool,
    staged: bool,
    #[serde(skip_deserializing)]
    pub menu_entry: Option<u8>,
    #[serde(skip_deserializing)]
    pub default: bool,
    #[serde(skip_deserializing)]
    factory_recovery: bool,
    #[serde(flatten, skip_deserializing)]
    package_status: crate::layer::PackageStatus,
    #[serde(skip_deserializing)]
    pub origin: Option<String>,
    #[serde(skip_deserializing)]
    digest: String,
    #[serde(skip_deserializing)]
    pub(crate) base_digest: String,
    #[serde(skip_deserializing)]
    pub base_signature_verified: bool,
}

impl Deployment {
    fn verify_base(&self, base: &str) -> bool {
        let Some(source) = self
            .origin
            .as_deref()
            .and_then(|s| crate::transaction::Source::parse(s).ok())
        else {
            return false;
        };
        if !crate::cli::offline() {
            return source.verify(base).is_ok();
        }
        let root = crate::cli::sysroot();
        let checkout = root
            .join("ostree/deploy")
            .join(&self.stateroot)
            .join("deploy")
            .join(format!("{}.{}", self.checksum, self.serial));
        let mut key = checkout
            .join("etc/apk-ostree/keys")
            .join(format!("{}.pub", source.remote));
        // A factory checkout uses this absolute, target-relative public key.
        if fs::read_link(&key)
            .is_ok_and(|target| target == Path::new("/sysroot/ostree/alcard-factory.pub"))
        {
            key = root.join("ostree/alcard-factory.pub");
        }
        key.canonicalize().is_ok_and(|path| {
            path.starts_with(root)
                && source
                    .verify_at(crate::backend::SYSTEM_REPO, &path, base)
                    .is_ok()
        })
    }
}

impl Status {
    pub fn json(&self) -> Result<serde_json::Value> {
        let mut value = serde_json::to_value(self)?;
        let target = if crate::cli::offline() {
            let Some(default) = self.deployments.iter().find(|d| d.default) else {
                return Ok(value);
            };
            let file = crate::cli::sysroot()
                .join("ostree/deploy")
                .join(&default.stateroot)
                .join("deploy")
                .join(format!("{}.{}", default.checksum, default.serial))
                .join("usr/lib/apk-ostree/target.json");
            crate::target::Target::at(&file)?
        } else {
            crate::target::Target::installed()?
        };
        if let Some(target) = target {
            let origin = self
                .deployments
                .iter()
                .find(|d| d.default)
                .and_then(|d| d.origin.as_deref())
                .and_then(|s| crate::transaction::Source::parse(s).ok());
            value["channel"] = serde_json::to_value(origin.and_then(|s| target.channel(&s)))?;
            value["target"] = serde_json::to_value(target)?;
        }
        Ok(value)
    }
    pub fn busy(&self) -> bool {
        self.state == "busy"
    }
    pub fn load_details(&mut self) -> Result<()> {
        self.state = match self.boot_mode {
            "ostree" => match crate::active::running() {
                Ok(true) => "busy",
                Ok(false) => "idle",
                Err(_) => "unknown",
            },
            other => other,
        };
        for deployment in &mut self.deployments {
            let requests = crate::layer::Requests::load(deployment)?;
            deployment.package_status = requests.package_status(&deployment.checksum)?;
            deployment.origin = crate::transaction::origin(deployment).ok();
            deployment.digest = format!("sha256:{}", deployment.checksum);
            deployment.base_digest = format!("sha256:{}", requests.base());
            deployment.base_signature_verified = deployment.verify_base(requests.base());
        }
        Ok(())
    }

    pub fn print(&self, out: &mut impl Write) -> std::io::Result<()> {
        writeln!(out, "State: {}", self.state)?;
        if self.reboot_required {
            writeln!(out, "Reboot required: yes")?;
        }
        if let Some(t) = &self.transaction {
            writeln!(
                out,
                "Transaction: {} ({})",
                t["command"].as_str().unwrap_or("unknown"),
                t["phase"].as_str().unwrap_or("running")
            )?;
            if let Some(bytes) = t["bytes"].as_u64() {
                writeln!(out, "Downloaded: {bytes} bytes")?;
            }
        }
        if self.deployments.is_empty() {
            writeln!(out, "Deployments:")?;
            return writeln!(
                out,
                "{}",
                if self.boot_mode == "conventional" {
                    "Conventional boot"
                } else {
                    "No matching deployments"
                }
            );
        }
        if let Some(u) = &self.available {
            writeln!(out, "Available {} {}", u.version, u.checksum)?;
            if !u.packages.is_empty() {
                writeln!(out, "Package changes: {}", u.packages.len())?;
            }
        }
        if let Some(p) = &self.prepared {
            writeln!(
                out,
                "Prepared {} {}{}",
                p.version,
                p.commit,
                if p.locked { " [locked]" } else { "" }
            )?;
        }
        writeln!(out, "Deployments:")?;
        for (index, d) in self.deployments.iter().enumerate() {
            if index > 0 {
                writeln!(out)?;
            }
            let role = d
                .menu_entry
                .map(|n| n.to_string())
                .unwrap_or_else(|| "-".into());
            let marker = if d.booted { "●" } else { " " };
            let transport = if d.base_signature_verified {
                "ostree-image-signed"
            } else {
                "ostree"
            };
            writeln!(
                out,
                "{marker} {transport}: {}",
                d.origin.as_deref().unwrap_or(&d.stateroot)
            )?;
            write!(out, "    {:>15}: {role}", "Deployment")?;
            for (present, label) in [
                (d.booted, "booted"),
                (d.default, "default"),
                (d.pending, "pending"),
                (d.rollback, "rollback"),
                (d.staged, "staged"),
                (d.pinned, "pinned"),
                (d.factory_recovery, "FAT recovery"),
            ] {
                if present {
                    write!(out, " [{label}]")?;
                }
            }
            writeln!(out)?;
            writeln!(out, "    {:>15}: {} (OSTree commit)", "Digest", d.digest)?;
            if d.digest != d.base_digest {
                writeln!(
                    out,
                    "    {:>15}: {}",
                    "BaseCommit",
                    d.base_digest.trim_start_matches("sha256:")
                )?;
            }
            writeln!(
                out,
                "    {:>15}: {}",
                "Version",
                d.version.as_deref().unwrap_or("(unknown)")
            )?;
            if d.serial != 0 {
                writeln!(out, "    {:>15}: {}", "Serial", d.serial)?;
            }
            let packages = &d.package_status;
            if packages.packages.is_empty() {
                writeln!(out, "    {:>15}: (none)", "LayeredPackages")?;
            } else {
                writeln!(
                    out,
                    "    {:>15}: {}",
                    "LayeredPackages",
                    packages.packages.join(" ")
                )?;
            }
            for (label, items) in [
                ("LocalPackages", &packages.local_packages),
                ("BaseRemovals", &packages.base_removals),
                ("BaseReplacements", &packages.base_replacements),
            ] {
                if !items.is_empty() {
                    writeln!(out, "    {label:>15}: {}", items.join(" "))?;
                }
            }
            if !packages.inactive_requests.is_empty() {
                writeln!(
                    out,
                    "    {:>15}: {}",
                    "InactiveRequests",
                    packages.inactive_requests.join(" ")
                )?;
            }
        }
        Ok(())
    }
}

pub fn read_status() -> Result<Status> {
    if !crate::cli::offline() && !Path::new("/run/ostree-booted").try_exists()? {
        return Ok(Status {
            schema_version: 1,
            state: "unknown",
            boot_mode: "conventional",
            prepared: None,
            available: None,
            reboot_required: false,
            transaction: None,
            deployments: vec![],
        });
    }
    let root = crate::cli::sysroot();
    let mut query = vec!["admin", "status", "--json", "--skip-signatures"];
    let sysroot = format!("--sysroot={}", root.display());
    if crate::cli::offline() {
        query.push(&sysroot);
    }
    let output = ostree(&query)?;
    let inventory: Inventory = serde_json::from_str(&output)?;
    let menu = fs::read_to_string(root.join("boot/loader/uEnv.txt"))?;
    let mut status = from_inventory(root, inventory, &menu)?;
    if let Some(d) = status.deployments.iter().find(|d| d.default) {
        status.available = crate::automation::available(d)?;
    }
    status.prepared = crate::prepared::load()?;
    status.reboot_required |=
        !crate::cli::offline() && status.prepared.as_ref().is_some_and(|p| !p.locked);
    Ok(status)
}

fn from_inventory(root: &Path, mut inventory: Inventory, menu: &str) -> Result<Status> {
    if inventory.deployments.iter().filter(|d| d.booted).count()
        != usize::from(!crate::cli::offline())
    {
        return Err("OSTree did not identify exactly one running deployment".into());
    }
    // U-Boot reads the unsuffixed entry first and suffix 2 for the reserve.
    // Match the resolved checkout, including its serial, independently of the
    // booted flag or libostree's ordering (which can include a staged update).
    let vars: std::collections::HashMap<_, _> = menu
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    for (role, suffix) in [(0, ""), (1, "2")] {
        let get = |name: &str| {
            vars.get(format!("{name}{suffix}").as_str())
                .copied()
                .filter(|v| !v.is_empty())
        };
        let (Some(args), Some(_), Some(_)) =
            (get("bootargs"), get("kernel_image"), get("ramdisk_image"))
        else {
            if role == 0 {
                return Err("U-Boot default entry is incomplete".into());
            }
            continue;
        };
        let mut paths = crate::kargs::tokens(args)?
            .into_iter()
            .filter_map(|arg| arg.strip_prefix("ostree=/"));
        let link = Path::new(paths.next().ok_or("missing ostree= in U-Boot entry")?);
        if paths.next().is_some()
            || !(link.starts_with("ostree/boot.0") || link.starts_with("ostree/boot.1"))
            || !link.components().all(|c| matches!(c, Component::Normal(_)))
        {
            return Err("invalid OSTree boot link".into());
        }
        let checkout = root.join(link).canonicalize()?;
        let deployments = root.join("ostree/deploy");
        let entry = inventory
            .deployments
            .iter_mut()
            .find(|d| {
                deployments
                    .join(&d.stateroot)
                    .join("deploy")
                    .join(format!("{}.{}", d.checksum, d.serial))
                    == checkout
            })
            .ok_or("U-Boot entry does not match the OSTree deployment inventory")?;
        if entry.menu_entry.replace(role).is_some() {
            return Err("duplicate deployment in the U-Boot menu".into());
        }
        entry.default = role == 0;
    }
    let factory = match root.join("ostree/alcard-factory").canonicalize() {
        Ok(path) => Some(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    for d in &mut inventory.deployments {
        let path = root
            .join("ostree/deploy")
            .join(&d.stateroot)
            .join("deploy")
            .join(format!("{}.{}", d.checksum, d.serial));
        d.factory_recovery = factory.as_ref() == Some(&path);
        d.rollback = d.menu_entry == Some(1);
    }
    let reboot_required =
        !crate::cli::offline() && inventory.deployments.iter().any(|d| d.default && !d.booted);
    Ok(Status {
        reboot_required,
        transaction: None,
        schema_version: 1,
        state: "unknown",
        boot_mode: if crate::cli::offline() {
            "offline"
        } else {
            "ostree"
        },
        prepared: None,
        available: None,
        deployments: inventory.deployments,
    })
}

pub fn offline_rollback(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err("offline rollback takes no options".into());
    }
    let root = crate::cli::sysroot();
    let guard = crate::container::offline_lock(root)?;
    let st = read_status()?;
    if st.prepared.is_some() {
        return Err("target has a prepared deployment".into());
    }
    let reserve = st
        .deployments
        .iter()
        .find(|d| d.menu_entry == Some(1))
        .ok_or("missing reserve deployment")?;
    ostree(&[
        "admin",
        &format!("--sysroot={}", root.display()),
        "set-default",
        &reserve.index.to_string(),
    ])?;
    drop(guard);
    Ok(())
}

#[cfg(test)]
mod tests;
