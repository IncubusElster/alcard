// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{ostree, Result};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};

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
    pub recovery_required: bool,
    pub recovery_diagnostics: Vec<String>,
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
    pub staged: bool,
    #[serde(skip_deserializing)]
    pub menu_entry: Option<usize>,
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

#[derive(Clone, Deserialize, Serialize, Debug, PartialEq, Eq)]
pub struct Identity {
    pub stateroot: String,
    pub checksum: String,
    pub serial: u32,
}
impl Deployment {
    pub fn identity(&self) -> Identity {
        Identity {
            stateroot: self.stateroot.clone(),
            checksum: self.checksum.clone(),
            serial: self.serial,
        }
    }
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
        let key = checkout
            .join("etc/apk-ostree/keys")
            .join(format!("{}.pub", source.remote));
        let key = crate::boot::cardputer::offline_key(root, key);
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
        value["package_schema_version"] = 2.into();
        if let Some(update) = &self.available {
            value["available"]["package_details"] = crate::db::structured_diff(&update.packages);
        }
        if let Some(origin) = self
            .deployments
            .iter()
            .find(|d| d.default)
            .and_then(|d| d.origin.as_ref())
        {
            if let Ok(bytes) =
                std::fs::read(crate::cli::shared_var().join("lib/apk-ostree/releases.json"))
            {
                if let Ok((saved, releases)) =
                    serde_json::from_slice::<(String, Vec<crate::oci::registry::Release>)>(&bytes)
                {
                    if &saved == origin {
                        value["releases"] = serde_json::to_value(releases)?;
                    }
                }
            }
        }
        if self.boot_mode == "ostree" {
            value["live"] = crate::live::status();
        }
        if let Some(global) = self.deployments.iter().find(|d| !d.staged) {
            value["boot_default"] = serde_json::to_value(global.identity())?;
        }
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
                Ok(false) if self.recovery_required => "recovery-required",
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
        for message in &self.recovery_diagnostics {
            writeln!(out, "Recovery required: {message}")?;
        }
        if self.boot_mode == "ostree" {
            let live = crate::live::status();
            if live["reset_required"] == true {
                writeln!(out, "Live: {live}")?;
            }
        }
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
            if let Some(reason) = &u.layer_error {
                writeln!(out, "Layer check failed: {reason}")?;
            }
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
            recovery_required: false,
            recovery_diagnostics: Vec::new(),
            available: None,
            reboot_required: false,
            transaction: None,
            deployments: vec![],
        });
    }
    let root = crate::cli::sysroot();
    let inventory = inventory_at(crate::boot::sysroot())?;
    let mut status = from_inventory(root, inventory)?;
    if let Some(d) = status.deployments.iter().find(|d| d.default) {
        status.available = crate::automation::available(d).unwrap_or_else(|e| {
            eprintln!("Ignoring invalid available.json: {e}");
            None
        });
    }
    if let Err(e) = crate::prepared::check_intent() {
        status
            .recovery_diagnostics
            .push(format!("stage-intent.json: {e}"));
    }
    match crate::prepared::load() {
        Ok(p) => {
            if let Some(item) = &p {
                if let Err(e) = crate::prepared::check_pin(item) {
                    status
                        .recovery_diagnostics
                        .push(format!("prepared ref: {e}"));
                }
            }
            status.prepared = p;
        }
        Err(e) => status
            .recovery_diagnostics
            .push(format!("prepared.json: {e}")),
    }
    if let Some(message) = crate::system_update::diagnostic() {
        status.recovery_diagnostics.push(message);
    }
    status.recovery_required = !status.recovery_diagnostics.is_empty();
    status.reboot_required |=
        !crate::cli::offline() && status.prepared.as_ref().is_some_and(|p| !p.locked);
    Ok(status)
}

fn inventory_at(root: &Path) -> Result<Inventory> {
    let output = ostree(&[
        "admin",
        "status",
        "--json",
        "--skip-signatures",
        &format!("--sysroot={}", root.display()),
    ])?;
    let mut inventory: Inventory = serde_json::from_str(&output)?;
    inventory.deployments.sort_by_key(|d| d.index);
    if inventory
        .deployments
        .iter()
        .enumerate()
        .any(|(i, d)| i != d.index)
    {
        return Err("inconsistent libostree inventory".into());
    }
    Ok(inventory)
}

pub fn default_at(root: &Path) -> Result<Deployment> {
    inventory_at(root)?
        .deployments
        .into_iter()
        .find(|d| !d.staged && d.stateroot == crate::cli::stateroot())
        .ok_or_else(|| "missing default deployment".into())
}

fn from_inventory(root: &Path, mut inventory: Inventory) -> Result<Status> {
    if inventory.deployments.iter().filter(|d| d.booted).count()
        != usize::from(!crate::cli::offline())
    {
        return Err("OSTree did not identify exactly one running deployment".into());
    }
    // libostree orders deployments by BLS version. Staged trees have no
    // published BLS entry. Keep the old JSON field only as a display hint.
    let mut published = inventory
        .deployments
        .iter_mut()
        .filter(|d| !d.staged && d.stateroot == crate::cli::stateroot());
    let default = published.next().ok_or("missing default deployment")?;
    default.default = true;
    let os = default.stateroot.clone();
    let reserve = published.find(|d| d.stateroot == os).map(|d| d.index);
    let factory = crate::boot::Platform::at(root, &os)?.factory(root)?;
    for d in &mut inventory.deployments {
        let path = root
            .join("ostree/deploy")
            .join(&d.stateroot)
            .join("deploy")
            .join(format!("{}.{}", d.checksum, d.serial));
        d.factory_recovery = factory.as_ref() == Some(&path);
        d.rollback = Some(d.index) == reserve;
        if !d.staged {
            d.menu_entry = Some(d.index);
        }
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
        recovery_required: false,
        recovery_diagnostics: Vec::new(),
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
        .find(|d| d.rollback)
        .ok_or("missing reserve deployment")?;
    crate::boot::rollback(reserve)?;
    drop(guard);
    Ok(())
}

#[cfg(test)]
mod tests;
