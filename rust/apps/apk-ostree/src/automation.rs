// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    backend::Result,
    deployment::read_status,
    layer::store,
    transaction::{self, origin},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub recommends: bool,
    pub policy: Policy,
    pub lock_layering: bool,
    pub countme_url: Option<String>,
    pub idle_exit_seconds: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            recommends: true,
            policy: Default::default(),
            lock_layering: false,
            countme_url: None,
            idle_exit_seconds: 0,
        }
    }
}

#[derive(Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    #[default]
    None,
    Check,
    Stage,
    Apply,
}

pub fn config() -> Result<Config> {
    match fs::read("/etc/apk-ostree/automatic.json") {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e.into()),
    }
}

#[derive(Deserialize, Serialize)]
struct Boot {
    boot_id: String,
    timestamp: u64,
    checksum: String,
    serial: u32,
    source: String,
    version: Option<String>,
}

pub fn record_boot() -> Result<()> {
    if !Path::new("/run/ostree-booted").try_exists()? {
        return Ok(());
    }
    let directory = store()?.join("history");
    fs::create_dir_all(&directory)?;
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id")?
        .trim()
        .to_owned();
    let path = directory.join(&boot_id);
    if path.try_exists()? {
        return Ok(());
    }
    let d = read_status()?
        .deployments
        .into_iter()
        .find(|d| d.booted)
        .ok_or("missing booted deployment")?;
    let record = Boot {
        boot_id,
        timestamp: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        source: origin(&d)?,
        checksum: d.checksum,
        serial: d.serial,
        version: d.version,
    };
    let mut temp = tempfile::NamedTempFile::new_in(&directory)?;
    serde_json::to_writer(&mut temp, &record)?;
    temp.flush()?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    temp.as_file().sync_all()?;
    match temp.persist_noclobber(path) {
        Ok(_) => fs::File::open(directory)?.sync_all()?,
        Err(e) if e.error.kind() == ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

pub fn history(args: &[String]) -> Result<()> {
    let mut json = false;
    let mut limit = 3usize;
    let mut verbose = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--all" => limit = usize::MAX,
            "--verbose" | "-v" => verbose = true,
            "-n" | "--limit" => limit = it.next().ok_or("missing limit")?.parse()?,
            x if x.starts_with("--limit=") => limit = x[8..].parse()?,
            _ => return Err("expected history [--json] [--all|--limit NUMBER]".into()),
        }
    }
    if limit == 0 {
        return Err("history limit must be positive".into());
    }
    let mut boots: Vec<Boot> = Vec::new();
    match fs::read_dir(crate::cli::shared_var().join("lib/apk-ostree/history")) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                if entry.file_name().as_encoded_bytes().first() == Some(&b'.') {
                    continue;
                }
                boots.push(serde_json::from_reader(fs::File::open(entry.path())?)?);
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    boots.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| a.boot_id.cmp(&b.boot_id))
    });
    boots.truncate(limit);
    if json {
        println!("{}", serde_json::to_string(&boots)?);
    } else {
        for b in boots {
            if verbose {
                println!("Boot {}", b.boot_id);
            }
            println!(
                "{} {} {}.{} {}",
                b.timestamp,
                b.version.as_deref().unwrap_or("-"),
                b.checksum,
                b.serial,
                b.source
            );
        }
    }
    Ok(())
}

pub fn automatic() -> Result<()> {
    let policy = config()?.policy;
    if matches!(policy, Policy::None) {
        return Ok(());
    }
    let st = read_status()?;
    if st.deployments.is_empty() {
        return Ok(());
    }
    if st.prepared.is_some() || !st.deployments.iter().any(|d| d.default && d.booted) {
        return Ok(());
    }
    let mode = if matches!(policy, Policy::Check) {
        "--check"
    } else {
        "--stage"
    };
    if let Err(e) = transaction::run("system-update", &[mode.into()]) {
        if e.is::<transaction::Unchanged>() {
            return Ok(());
        }
        return Err(e);
    }
    if matches!(policy, Policy::Apply)
        && crate::prepared::load()?.is_some_and(|p| !p.locked)
        && !Command::new("/sbin/reboot").status()?.success()
    {
        return Err("OpenRC reboot request failed".into());
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub struct Update {
    #[serde(default)]
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer_error: Option<String>,
    pub previous: String,
    pub source: String,
    pub checksum: String,
    pub version: String,
    #[serde(default)]
    pub packages: crate::db::Diff,
}

const AVAILABLE: &str = "/var/lib/apk-ostree/available.json";

pub fn record_update(update: &Update) -> Result<()> {
    let dir = store()?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, update)?;
    temp.flush()?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    temp.as_file().sync_all()?;
    temp.persist(AVAILABLE)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn available(default: &crate::deployment::Deployment) -> Result<Option<Update>> {
    let update: Update =
        match fs::read(crate::cli::shared_var().join("lib/apk-ostree/available.json")) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
    if !transaction::checksum(&update.checksum) || !transaction::component(&update.version) {
        return Err("invalid cached update identity".into());
    }
    Ok((update.previous == default.checksum
        && update.source == origin(default)?
        && (update.layer_error.is_some()
            || !update.packages.is_empty()
            || update.checksum != crate::layer::Requests::load(default)?.base()))
    .then_some(update))
}

pub fn reload() -> Result<()> {
    println!("{}", serde_json::to_string(&config()?)?);
    Ok(())
}

/// Opt-in weekly repository counting, using the four public DNF age buckets.
/// The operator supplies a counting endpoint. No identifier leaves the machine.
pub fn countme() -> Result<()> {
    let Some(url) = config()?.countme_url else {
        return Ok(());
    };
    let host = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next())
        .filter(|host| {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".:-[]".contains(&b))
        });
    if host.is_none()
        || url.contains(['?', '#'])
        || url.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return Err("expected an HTTPS counting endpoint without credentials or query".into());
    }
    let _guard = transaction::lock()?;
    let dir = store()?;
    let file = dir.join("countme.json");
    let week = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .saturating_sub(345600)
        / 604800;
    let (epoch, previous) = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice::<(u64, Option<u64>)>(&bytes)?,
        Err(e) if e.kind() == ErrorKind::NotFound => (week, None),
        Err(e) => return Err(e.into()),
    };
    if previous.is_some_and(|p| p >= week) {
        return Ok(());
    }
    let bucket = match week.saturating_sub(epoch) {
        0 => 1,
        1..=3 => 2,
        4..=23 => 3,
        _ => 4,
    };
    if !Command::new("/usr/bin/curl")
        .args([
            "--proto",
            "=https",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "30",
            "--output",
            "/dev/null",
            &format!("{url}?countme={bucket}"),
        ])
        .status()?
        .success()
    {
        return Err("repository counting request failed".into());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &(epoch, Some(week)))?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
