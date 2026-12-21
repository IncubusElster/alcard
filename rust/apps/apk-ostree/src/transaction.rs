// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{repo, Result};
use crate::deployment::{read_status, Deployment};
use std::process::Command;
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub const USAGE: &str = "apk-ostree upgrade|update [--preview|--download-only|--cache-only]
apk-ostree deploy VERSION|CHECKSUM [--preview|--download-only|--cache-only]
apk-ostree rebase REMOTE:BRANCH|alcard-base|alcard-console|alcard-shell [--preview|--download-only|--cache-only]
apk-ostree system-update [--check|--stage|--lock-finalization|--releases|--reboot|--reboot-ready|--channel=dev|--channel=stable|--channel=MAJOR.MINOR]
apk-ostree rollback
apk-ostree cleanup
apk-ostree upgrade|deploy VERSION|rebase REMOTE:BRANCH --stage|--lock-finalization
apk-ostree finalize-deployment
apk-ostree cancel";

pub fn lock() -> Result<File> {
    let guard = acquire()?;
    recover()?;
    Ok(guard)
}

fn recover() -> Result<()> {
    crate::system_update::recover()?;
    crate::prepared::reconcile()
}

fn acquire() -> Result<File> {
    // SAFETY: geteuid has no arguments or memory preconditions.
    if unsafe { libc::geteuid() } != 0 {
        return Err("administrator privileges required (use doas)".into());
    }
    if !crate::offline::worker() && !Path::new("/run/ostree-booted").try_exists()? {
        return Err("this operation requires a booted OSTree deployment".into());
    }
    crate::active::isolate_group()?;
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(crate::active::LOCK)?;
    guard
        .try_lock()
        .map_err(|e| format!("cannot acquire transaction lock: {e}"))?;
    if !crate::cli::offline() {
        let status = read_status()?;
        if !status
            .deployments
            .iter()
            .any(|d| d.booted && d.stateroot == crate::cli::stateroot())
        {
            return Err("refusing mutation outside the running stateroot".into());
        }
    }
    Ok(guard)
}

#[derive(Default)]
struct Mode {
    preview: bool,
    download: bool,
    check: bool,
    cached: bool,
    stage: bool,
    locked: bool,
    unchanged_exit: bool,
    reboot: bool,
    allow_downgrade: bool,
    forbid_older: bool,
    detached: bool,
    cliwrap: Option<bool>,
    keep_origin: bool,
    bypass_driver: bool,
    driver: Option<String>,
    remote: Option<String>,
    branch: Option<String>,
    description: Option<String>,
    url: Option<String>,
    install: Vec<String>,
    uninstall: Vec<String>,
}

#[derive(Debug)]
pub struct Unchanged;
impl std::fmt::Display for Unchanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unchanged")
    }
}
impl std::error::Error for Unchanged {}

impl Mode {
    fn parse(args: &[String]) -> Result<(Vec<&str>, Self)> {
        let mut operands = Vec::new();
        let mut m = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                name if matches!(
                    name.split('=').next().unwrap_or(""),
                    "--install"
                        | "--uninstall"
                        | "--register-driver"
                        | "--remote"
                        | "-m"
                        | "--branch"
                        | "-b"
                        | "--custom-origin-url"
                        | "--custom-origin-description"
                ) =>
                {
                    let (op, value) = match name.split_once('=') {
                        Some(pair) => pair,
                        None => (
                            name,
                            args.next()
                                .map(String::as_str)
                                .ok_or("missing option value")?,
                        ),
                    };
                    if value.is_empty() || value.chars().any(char::is_control) {
                        return Err("invalid option value".into());
                    }
                    match op {
                        "--install" => m.install.push(value.into()),
                        "--uninstall" => m.uninstall.push(value.into()),
                        "--register-driver" if component(value) => m.driver = Some(value.into()),
                        "--remote" | "-m" => m.remote = Some(value.into()),
                        "--branch" | "-b" => m.branch = Some(value.into()),
                        "--custom-origin-url" => m.url = Some(value.into()),
                        "--custom-origin-description" => m.description = Some(value.into()),
                        _ => return Err("invalid transaction option".into()),
                    }
                }
                "--disallow-downgrade" => m.forbid_older = true,
                "--skip-branch-check" => m.detached = true,
                "--bypass-driver" => m.bypass_driver = true,
                "--experimental" => (),
                "--skip-purge" => m.keep_origin = true,
                v if v.starts_with("--ex-cliwrap=") => m.cliwrap = Some(v[13..].parse()?),
                "--preview" => m.preview = true,
                "--check" => {
                    m.preview = true;
                    m.check = true;
                }
                "--download-only" => m.download = true,
                "--cache-only" | "-C" => m.cached = true,
                "--stage" => m.stage = true,
                "--lock-finalization" => {
                    m.stage = true;
                    m.locked = true;
                }
                "--unchanged-exit-77" => m.unchanged_exit = true,
                "--allow-downgrade" => m.allow_downgrade = true,
                "--reboot" | "-r" => m.reboot = true,
                other if other.starts_with('-') => return Err(USAGE.into()),
                operand => operands.push(operand),
            }
        }
        if [m.preview, m.download, m.stage]
            .into_iter()
            .filter(|v| *v)
            .count()
            > 1
            || (m.reboot && (m.preview || m.download || m.locked))
        {
            return Err("incompatible transaction options".into());
        }
        Ok((operands, m))
    }
}

pub fn reboot() -> Result<()> {
    if crate::cli::offline() {
        return Err("cannot reboot an offline sysroot".into());
    }
    crate::events::phase("Rebooting");
    if !Command::new("/sbin/reboot").status()?.success() {
        return Err("OpenRC reboot failed".into());
    }
    Ok(())
}

#[derive(Debug)]
pub struct Source<'a> {
    pub remote: &'a str,
    pub branch: &'a str,
    pub image: Option<&'a str>,
}

pub fn component(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

pub(crate) fn valid_series(s: &str) -> bool {
    s.split_once('.')
        .is_some_and(|(a, b)| number(a) && number(b))
}

pub(crate) fn valid_channel(s: &str) -> bool {
    matches!(s, "dev" | "stable") || valid_series(s)
}

fn channel_ref(origin: &str, channel: &str) -> Result<String> {
    let source = Source::parse(origin)?;
    if let Some(target) = crate::target::Target::installed()? {
        return target.switch(&source, channel);
    }
    let (prefix, profile) = source
        .branch
        .rsplit_once('/')
        .ok_or("missing Alcard profile")?;
    if source.image.is_some()
        || !matches!(profile, "alcard-shell" | "alcard-console" | "alcard-base")
        || !(prefix == "releases/v5"
            || prefix
                .strip_prefix("releases/v5/alpine-")
                .is_some_and(valid_series)
            || prefix
                .strip_prefix("releases/v5/channels/")
                .is_some_and(valid_channel))
        || !valid_channel(channel)
    {
        return Err("expected an Alcard v5 release profile and channel".into());
    }
    let remote = if source.remote == "factory" {
        "alcard-rc"
    } else {
        source.remote
    };
    Ok(format!("{remote}:releases/v5/channels/{channel}/{profile}"))
}

pub(crate) fn channel_accepts(channel: &str, release: &str) -> bool {
    let Some((base, revision)) = release.split_once('-') else {
        return false;
    };
    let Some((series, patch)) = base.rsplit_once('.') else {
        return false;
    };
    let suffix = if channel == "dev" { "rc" } else { "r" };
    valid_series(series)
        && number(patch)
        && (matches!(channel, "stable" | "dev") || channel == series)
        && revision
            .strip_prefix(suffix)
            .is_some_and(|s| number(s) && s != "0")
}

impl<'a> Source<'a> {
    pub fn parse(value: &'a str) -> Result<Self> {
        let (value, image) = value
            .split_once('@')
            .map_or((value, None), |(s, i)| (s, Some(i)));
        if image.is_some_and(|s| !crate::oci::valid_image(s)) {
            return Err("invalid OCI image transport".into());
        }
        let (remote, branch) = value
            .split_once(':')
            .ok_or("expected a signed update source REMOTE:BRANCH (use rebase to select one)")?;
        if !component(remote) || !branch.split('/').all(component) {
            return Err("invalid OSTree remote or branch".into());
        }
        Ok(Self {
            remote,
            branch,
            image,
        })
    }

    fn verify_signature(&self, commit: &str) -> Result<()> {
        let key = format!("--keys-file=/etc/apk-ostree/keys/{}.pub", self.remote);
        repo(&["sign", "--verify", "--sign-type=ed25519", &key, commit])?;
        Ok(())
    }

    pub fn verify(&self, commit: &str) -> Result<()> {
        self.verify_at(
            crate::backend::SYSTEM_REPO,
            &Path::new("/etc/apk-ostree/keys").join(format!("{}.pub", self.remote)),
            commit,
        )
    }

    pub fn verify_at(&self, repository: &str, key: &Path, commit: &str) -> Result<()> {
        crate::backend::at(
            repository,
            &[
                "sign",
                "--verify",
                "--sign-type=ed25519",
                &format!("--keys-file={}", key.display()),
                commit,
            ],
        )?;
        crate::events::emit(
            "signature",
            serde_json::json!({"algorithm":"ed25519","commit":commit,"remote":self.remote,"verified":true}),
        );
        // Channel membership itself is signed commit metadata.
        let binding = crate::backend::at(
            repository,
            &["show", "--print-metadata-key=ostree.ref-binding", commit],
        )?;
        let branches = binding
            .strip_prefix('[')
            .and_then(|v| v.strip_suffix(']'))
            .unwrap_or("");
        if !branches
            .split(',')
            .any(|v| v.trim() == format!("'{}'", self.branch))
        {
            return Err(format!("signed commit is not bound to {}", self.branch).into());
        }
        if let Some(channel) = self
            .branch
            .strip_prefix("releases/")
            .and_then(|v| v.split_once('/'))
            .and_then(|(_, v)| v.strip_prefix("channels/"))
            .and_then(|v| v.split_once('/'))
            .map(|(channel, _)| channel)
        {
            let release = version_at(repository, commit)?;
            if !channel_accepts(channel, &release) {
                return Err(
                    format!("release {release} does not belong to channel {channel}").into(),
                );
            }
        }
        Ok(())
    }
}

pub fn origin(d: &Deployment) -> Result<String> {
    let path = format!(
        "{}/ostree/deploy/{}/deploy/{}.{}.origin",
        crate::cli::sysroot().display(),
        d.stateroot,
        d.checksum,
        d.serial
    );
    let file = fs::read_to_string(path)?;
    let mut section = "";
    let mut refspec = None;
    let mut image = None;
    for line in file.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
        }
        if section == "[origin]" {
            if let Some(source) = line.strip_prefix("refspec=") {
                refspec = Some(source);
            }
        } else if section == "[apk-ostree]" {
            if let Some(value) = line.strip_prefix("image=") {
                image = Some(value);
            }
        }
    }
    let source = refspec.ok_or("deployment has no update source")?;
    Ok(image.map_or_else(|| source.to_owned(), |image| format!("{source}@{image}")))
}

pub fn origin_label(source: &str) -> Result<Option<(String, String)>> {
    let path = crate::cli::shared_var().join("lib/apk-ostree/origins.json");
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice::<
            std::collections::BTreeMap<String, (String, String)>,
        >(&bytes)?
        .remove(source)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn record_label(source: &str, mode: &Mode) -> Result<()> {
    if mode.url.is_none() && mode.description.is_none() {
        return Ok(());
    }
    let dir = crate::layer::store()?;
    let file = dir.join("origins.json");
    let mut origins: std::collections::BTreeMap<String, (String, String)> = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(e.into()),
    };
    let label = origins.entry(source.into()).or_default();
    if let Some(url) = &mode.url {
        label.0 = url.clone();
    }
    if let Some(text) = &mode.description {
        label.1 = text.clone();
    }
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, &origins)?;
    use std::os::unix::fs::PermissionsExt;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn checksum(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn version(commit: &str) -> Result<String> {
    version_at(crate::backend::SYSTEM_REPO, commit)
}
pub fn version_at(repository: &str, commit: &str) -> Result<String> {
    let value = crate::backend::at(
        repository,
        &["show", "--print-metadata-key=version", commit],
    )?;
    let value = value
        .strip_prefix('\'')
        .and_then(|v| v.strip_suffix('\''))
        .filter(|v| component(v))
        .ok_or("commit has invalid release version metadata")?;
    Ok(value.to_owned())
}

fn resolve(
    source: &Source<'_>,
    refspec: &str,
    revision: Option<&str>,
    mode: &Mode,
) -> Result<String> {
    if let Some(r) = revision {
        if !component(r) {
            return Err("invalid release version or checksum".into());
        }
    }
    if mode.detached {
        let sha = revision
            .filter(|s| checksum(s))
            .ok_or("--skip-branch-check requires an exact commit checksum")?;
        if source.image.is_some() {
            return Err("detached deployment requires a native signed remote".into());
        }
        if !mode.cached {
            crate::events::pull(source.remote, sha, "all")?;
        }
        source.verify_signature(sha)?;
        return Ok(sha.into());
    }
    if !mode.cached && source.image.is_none() {
        crate::events::pull(source.remote, source.branch, "metadata")?;
    }
    let mut current = if source.image.is_some() {
        crate::oci::head(source, mode.cached)?
    } else {
        repo(&["rev-parse", refspec])?
    };
    while checksum(&current) {
        source.verify(&current)?;
        if revision.is_none()
            || revision == Some(&current)
            || revision == Some(version(&current)?.as_str())
        {
            let needs_database = !mode.install.is_empty() || !mode.uninstall.is_empty();
            if !mode.cached && source.image.is_none() && (!mode.check || needs_database) {
                crate::events::pull(
                    source.remote,
                    &current,
                    if mode.preview { "database" } else { "all" },
                )?;
                source.verify(&current)?;
            }
            return Ok(current);
        }
        if source.image.is_some() {
            return Err("unmanaged image has no signed registry history".into());
        }
        current = repo(&["rev-parse", &format!("{current}^")])
            .map_err(|_| "revision not found in available channel history")?;
    }
    Err("invalid checksum returned by OSTree".into())
}

pub fn publish(commit: &str, version: &str, refspec: &str) -> Result<()> {
    publish_with_args(commit, version, refspec, &crate::kargs::default_args()?)
}

pub fn publish_with_args(
    commit: &str,
    version: &str,
    refspec: &str,
    kargs: &[String],
) -> Result<()> {
    crate::events::phase("Publishing boot entry");
    let mut origin_file = tempfile::NamedTempFile::new_in("/run")?;
    let (source, image) = refspec
        .split_once('@')
        .map_or((refspec, None), |(s, i)| (s, Some(i)));
    writeln!(origin_file, "[origin]\nrefspec={source}")?;
    if let Some(image) = image {
        writeln!(origin_file, "[apk-ostree]\nimage={image}")?;
    }
    crate::boot::deploy(
        crate::boot::sysroot(),
        crate::cli::stateroot(),
        commit,
        version,
        origin_file.path(),
        kargs,
    )
}

pub fn run(command: &str, args: &[String]) -> Result<()> {
    let system = command == "system-update";
    if system && args == ["--reboot-ready"] {
        return crate::system_update::reboot_ready();
    }
    let releases = system && args == ["--releases"];
    let channel = if system && args.len() == 1 {
        args[0].strip_prefix("--channel=")
    } else {
        None
    };
    if channel.is_some_and(|s| !valid_channel(s)) {
        return Err("expected dev, stable or an Alpine MAJOR.MINOR".into());
    }
    if system
        && channel.is_none()
        && !args.is_empty()
        && !releases
        && args != ["--stage"]
        && args != ["--lock-finalization"]
        && args != ["--check"]
        && args != ["--reboot"]
    {
        return Err(
            "expected system-update [--check|--stage|--lock-finalization|--releases|--reboot|--reboot-ready|--channel=CHANNEL]"
                .into(),
        );
    }
    let args = if channel.is_some() || releases {
        &[]
    } else {
        args
    };
    let command = if system { "upgrade" } else { command };
    let shutdown = command == "finalize-deployment" && args == ["--shutdown"];
    let (args, mode) = if matches!(
        command,
        "cleanup" | "cancel" | "finalize-deployment" | "rollback"
    ) {
        (args.iter().map(String::as_str).collect(), Mode::default())
    } else {
        Mode::parse(args)?
    };
    match (command, args.len()) {
        ("upgrade" | "update", 0) | ("rebase", 1 | 2) | ("deploy", 1) => (),
        ("deploy", 0) if mode.driver.is_some() || mode.cliwrap.is_some() => (),
        ("rebase", 0) if mode.remote.is_some() || mode.branch.is_some() => (),
        ("finalize-deployment", _)
            if args.iter().all(|s| {
                checksum(s)
                    || matches!(
                        *s,
                        "--allow-missing-checksum" | "--allow-unlocked" | "--reboot" | "--shutdown"
                    )
            }) => {}
        ("cancel", 1) if checksum(args[0]) => (),
        ("cancel" | "finalize-deployment", 0) | ("cleanup", _) => (),
        ("rollback", 0) => (),
        ("rollback", 1) if matches!(args[0], "--reboot" | "-r") => (),
        _ => return Err(USAGE.into()),
    }
    if command == "cancel" && args.is_empty() && crate::active::cancel()? {
        println!("Requested transaction cancellation");
        return Ok(());
    }
    let _lock = acquire()?;
    let emergency = match recover() {
        Ok(()) => false,
        Err(e) if command == "rollback" && args.is_empty() => {
            eprintln!("Emergency rollback, recovery required: {e}. Keeping journals and all deployments. Check platform trial before reboot.");
            true
        }
        Err(e) => return Err(format!("recovery required: {e}").into()),
    };
    let status = read_status()?;
    let default = status
        .deployments
        .iter()
        .find(|d| d.default)
        .ok_or("missing default")?;
    let booted = status
        .deployments
        .iter()
        .find(|d| {
            if crate::cli::offline() {
                d.default
            } else {
                d.booted
            }
        })
        .ok_or("missing deployment")?;
    if default.stateroot != crate::cli::stateroot() || booted.stateroot != crate::cli::stateroot() {
        return Err("expected the Alcard stateroot".into());
    }
    if command == "cancel" {
        if let Some(expected) = args.first() {
            if status
                .prepared
                .as_ref()
                .is_none_or(|p| p.commit != *expected)
            {
                return Err("prepared deployment checksum mismatch".into());
            }
        }
        crate::system_update::invalidate()?;
    }
    if command == "cancel" || command == "finalize-deployment" {
        let expected: Vec<_> = args.iter().copied().filter(|a| checksum(a)).collect();
        if expected.len() > 1 || (args.contains(&"--shutdown") && !shutdown) {
            return Err(USAGE.into());
        }
        if !shutdown && command == "finalize-deployment" {
            if !expected.is_empty() && args.contains(&"--allow-missing-checksum") {
                return Err("choose an expected checksum or --allow-missing-checksum".into());
            }
            let pending = crate::prepared::load()?.ok_or("no prepared deployment")?;
            if expected.first().is_some_and(|sha| pending.commit != **sha) {
                return Err("prepared deployment checksum mismatch".into());
            }
            if !pending.locked && !args.contains(&"--allow-unlocked") {
                return Err("prepared deployment is unlocked".into());
            }
        }
        crate::prepared::finish(default, command == "cancel", shutdown)?;
        if args.contains(&"--reboot") {
            reboot()?;
        }
        return Ok(());
    }
    if !emergency
        && command != "cleanup"
        && crate::prepared::load()?.is_some()
        && !mode.preview
        && !mode.download
        && !releases
    {
        return Err("finalize or cancel the prepared deployment first".into());
    }
    if command == "cleanup" {
        return crate::cleanup::run(&args);
    }
    if command == "rollback" {
        let target = if booted.default {
            status
                .deployments
                .iter()
                .find(|d| d.rollback)
                .ok_or("no reserve deployment")?
        } else {
            booted
        };
        if emergency {
            crate::system_update::emergency()?;
            crate::boot::select_reserve(target)?;
        } else {
            crate::boot::rollback(target)?;
        }
        println!("Next boot: {}", target.checksum);
        if !args.is_empty() {
            reboot()?;
        }
        return Ok(());
    }
    let requests = crate::layer::Requests::load(default)?;
    let old_origin = origin(default)?;
    if matches!(command, "upgrade" | "update") && Source::parse(&old_origin).is_err() {
        if let Ok(raw) = repo(&[
            "cat",
            requests.base(),
            "/usr/lib/apk-ostree/unconfigured-state.json",
        ]) {
            return Err(format!(
                "{} (configure a signed source using rebase)",
                serde_json::from_str::<String>(&raw)?
            )
            .into());
        }
    }
    let driver_file = Path::new("/run/apk-ostree-update-driver");
    if let Some(driver) = &mode.driver {
        if command != "deploy" {
            return Err("--register-driver requires deploy".into());
        }
        let mut temp = tempfile::NamedTempFile::new_in("/run")?;
        writeln!(temp, "{driver}")?;
        temp.persist(driver_file)?;
        if args.is_empty() || args == [""] {
            return Ok(());
        }
    } else if driver_file.try_exists()? && !mode.bypass_driver && !mode.preview {
        return Err(format!(
            "updates are managed by {} (use --bypass-driver to override)",
            fs::read_to_string(driver_file)?.trim()
        )
        .into());
    }
    let derived;
    let command = if channel.is_some() { "rebase" } else { command };
    let refspec = if let Some(channel) = channel {
        derived = channel_ref(&old_origin, channel)?;
        derived.as_str()
    } else if command == "rebase" {
        if mode.remote.is_some() || mode.branch.is_some() {
            if !args.is_empty() {
                return Err("use a refspec or --branch/--remote".into());
            }
            let (remote, branch) = old_origin.split_once(':').unwrap_or(("", &old_origin));
            derived = format!(
                "{}:{}",
                mode.remote.as_deref().unwrap_or(remote),
                mode.branch.as_deref().unwrap_or(branch)
            );
            derived.as_str()
        } else if matches!(args[0], "alcard-base" | "alcard-console" | "alcard-shell") {
            let source = Source::parse(&old_origin)?;
            let (prefix, profile) = source
                .branch
                .rsplit_once('/')
                .ok_or("select an Alcard profile channel with an explicit REMOTE:BRANCH first")?;
            if source.image.is_some()
                || !matches!(profile, "alcard-base" | "alcard-console" | "alcard-shell")
            {
                return Err("select the target profile with an explicit REMOTE:BRANCH".into());
            }
            derived = format!("{}:{prefix}/{}", source.remote, args[0]);
            derived.as_str()
        } else {
            args[0]
        }
    } else {
        if mode.branch.is_some() || mode.remote.is_some() {
            return Err("channel options require rebase".into());
        }
        let source = Source::parse(&old_origin)?;
        let target = crate::target::Target::installed()?;
        let update_channel = Path::new("/usr/lib/apk-ostree/default-channel");
        let path = Path::new("/usr/lib/apk-ostree/upgrade-ref");
        if let Some(target) = target.filter(|_| matches!(command, "upgrade" | "update")) {
            if target.channel(&source).is_some() {
                // An explicitly selected native remote stays native on upgrade.
                old_origin.as_str()
            } else if source.image.is_none()
                && update_channel.try_exists()?
                && source.remote == "factory"
            {
                let transport = match fs::read_to_string("/usr/lib/apk-ostree/default-transport") {
                    Ok(s) => s,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => "oci".into(),
                    Err(e) => return Err(e.into()),
                };
                derived = target.factory_source(
                    &source,
                    fs::read_to_string(update_channel)?.trim(),
                    transport.trim(),
                )?;
                derived.as_str()
            } else {
                old_origin.as_str()
            }
        } else if matches!(command, "upgrade" | "update") && path.try_exists()? {
            let mapping = fs::read_to_string(path)?;
            let mut fields = mapping.split_whitespace();
            let (Some(from), Some(to), None) = (fields.next(), fields.next(), fields.next()) else {
                return Err("Invalid vendor upgrade-ref".into());
            };
            let source = Source::parse(&old_origin)?;
            if source.image.is_none() && source.branch == from {
                derived = format!("{}:{to}", source.remote);
                let next = Source::parse(&derived)?;
                if next.remote != source.remote || next.image.is_some() {
                    return Err("Invalid vendor upgrade branch".into());
                }
                derived.as_str()
            } else {
                old_origin.as_str()
            }
        } else {
            old_origin.as_str()
        }
    };
    if mode.cliwrap.is_some() && command != "deploy" {
        return Err("--ex-cliwrap requires deploy".into());
    }
    if mode.keep_origin && command != "rebase" {
        return Err("--skip-purge requires rebase".into());
    }
    let revision = match command {
        "deploy" => args.first().copied(),
        "rebase" => args.get(1).copied(),
        _ => None,
    };
    let source = Source::parse(refspec)?;
    let descriptor = crate::target::Target::installed()?;
    let registry = descriptor.as_ref().filter(|_| source.image.is_some());
    let upgrading = matches!(command, "upgrade" | "update");
    if releases && registry.is_none() {
        return Err("release listing requires a managed OCI channel".into());
    }
    let mut downloaded = None;
    let target = if command == "deploy" && mode.cliwrap.is_some() && revision.is_none() {
        requests.base().to_owned()
    } else if let Some(device) = registry {
        if mode.detached {
            return Err("cannot detach from an OCI channel".into());
        }
        let manifest = crate::oci::registry::Manifest::resolve(
            device,
            &source,
            revision,
            mode.cached,
            upgrading.then_some(requests.base()),
            releases,
        )?;
        if releases {
            return manifest.print_releases(refspec);
        }
        if (upgrading && !mode.allow_downgrade) || mode.forbid_older || channel.is_some() {
            let old = Source::parse(&old_origin)?;
            manifest.check_upgrade(
                requests.base(),
                &version(requests.base())?,
                device.channel(&old).is_some() && old.branch == source.branch,
            )?;
        }
        if mode.check {
            if !mode.install.is_empty() || !mode.uninstall.is_empty() {
                return Err("use --preview to resolve package changes against OCI".into());
            }
            let release = manifest.release;
            let same = release.commit == requests.base();
            let mut layer_error = None;
            let plan = if !requests.empty() {
                // For a new base the local plan is informative only. Exact
                // reconciliation needs the new vendor database during preview.
                requests
                    .plan(requests.base(), &default.checksum, mode.cached, false)
                    .unwrap_or_else(|err| {
                        eprintln!("Layer check failed: {err}");
                        layer_error = Some(err.to_string());
                        crate::db::Diff::new()
                    })
            } else {
                crate::db::Diff::new()
            };
            crate::events::emit(
                "check",
                serde_json::json!({"base_available":!same,"version":release.version,"layer_error":layer_error,"packages":plan}),
            );
            if upgrading && channel.is_none() {
                crate::automation::record_update(&crate::automation::Update {
                    previous: default.checksum.clone(),
                    source: old_origin.clone(),
                    checksum: release.commit.clone(),
                    version: release.version.clone(),
                    state: if same && layer_error.is_none() {
                        "planned"
                    } else {
                        "metadata-only"
                    }
                    .into(),
                    layer_error: layer_error.clone(),
                    packages: plan.clone(),
                })?;
            }
            if same && refspec == old_origin && plan.is_empty() {
                if let Some(error) = layer_error {
                    return Err(format!("Base unchanged, layer check failed: {error}").into());
                }
                println!("Already default: {} {}", release.version, release.commit);
                if mode.unchanged_exit || upgrading {
                    return Err(Unchanged.into());
                }
            } else {
                println!("{} {}", release.version, release.commit);
            }
            return Ok(());
        }
        manifest.import(&source, device, mode.cached)?;
        let commit = manifest.release.commit.clone();
        downloaded = Some(manifest);
        commit
    } else {
        resolve(&source, refspec, revision, &mode)?
    };
    if let Some(device) = descriptor.as_ref() {
        if source.image.is_none() && !mode.cached && (mode.preview || mode.check) {
            repo(&[
                "pull",
                "--untrusted",
                "--disable-static-deltas",
                "--network-retries=0",
                "--subpath=/usr/lib/apk-ostree/target.json",
                "--subpath=/usr/lib/os-release",
                "--subpath=/usr/etc/apk/arch",
                source.remote,
                &target,
            ])?;
        }
        device.validate(crate::backend::SYSTEM_REPO, &target)?;
    }
    if mode.forbid_older {
        let date = |rev: &str| -> Result<String> {
            repo(&["show", rev])?
                .lines()
                .find_map(|s| s.strip_prefix("Date:"))
                .map(|s| s.trim().to_owned())
                .ok_or_else(|| "missing UTC commit timestamp".into())
        };
        if date(&target)? < date(requests.base())? {
            return Err("target commit predates the current base".into());
        }
    }
    if registry.is_none() && upgrading && target != requests.base() && !mode.allow_downgrade {
        let mut ancestor = target.clone();
        while ancestor != requests.base() {
            if source.image.is_some() && ancestor != target {
                source.verify(&ancestor)?;
            }
            ancestor = repo(&["rev-parse", &format!("{ancestor}^")]).map_err(|_| {
                "channel change is not a fast-forward; select an explicit revision with deploy"
            })?;
            if !checksum(&ancestor) {
                return Err("invalid commit ancestry".into());
            }
        }
    }
    let release = version(&target)?;
    let mut updated = requests.with_packages(&target, &mode.install, &mode.uninstall)?;
    if let Some(enabled) = mode.cliwrap {
        if crate::automation::config()?.lock_layering {
            return Err("local changes are disabled".into());
        }
        updated.cliwrap = Some(enabled);
    }
    let changed = target != requests.base() || refspec != old_origin || updated != requests;
    let layered = !updated.empty();
    let inspect = (mode.cached && registry.is_some()) || mode.preview || mode.download || layered;
    if inspect && layered && !mode.cached && mode.preview {
        let source = Source::parse(refspec)?;
        if source.image.is_none() {
            // A metadata-only pull may have the commit but neither solver input.
            crate::events::pull(source.remote, &target, "solver-config")?;
            if mode.check {
                crate::events::pull(source.remote, &target, "database")?;
            }
        }
    }
    if mode.download && downloaded.is_some() && layered {
        crate::oci::registry::Manifest::isolate_packages()?;
    }
    let plan = if inspect && (layered || !mode.check) {
        updated.plan(&target, &default.checksum, mode.cached, mode.download)?
    } else {
        crate::db::Diff::new()
    };
    if let Some(manifest) = downloaded.as_ref().filter(|_| mode.download || mode.cached) {
        manifest.seal(
            &source,
            revision,
            &default.identity(),
            (&updated, &plan, crate::automation::config()?.recommends),
            &updated,
            mode.cached,
        )?;
    }
    if (mode.preview || mode.download)
        && upgrading
        && channel.is_none()
        && mode.install.is_empty()
        && mode.uninstall.is_empty()
    {
        crate::automation::record_update(&crate::automation::Update {
            previous: default.checksum.clone(),
            source: old_origin.clone(),
            checksum: target.clone(),
            version: release.clone(),
            layer_error: None,
            state: if mode.download {
                "downloaded"
            } else if mode.check && !layered {
                "metadata-only"
            } else {
                "planned"
            }
            .into(),
            packages: plan.clone(),
        })?;
    }
    if !changed && plan.is_empty() {
        if !mode.preview && !mode.download {
            record_label(refspec, &mode)?;
        }
        println!("Already default: {release} {target}");
        if mode.unchanged_exit || (mode.preview && matches!(command, "upgrade" | "update")) {
            return Err(Unchanged.into());
        }
        if system && !mode.preview && !mode.stage && !mode.download {
            crate::system_update::apply(
                default,
                &default.checksum,
                requests.base(),
                refspec,
                || Ok(()),
            )?;
            if mode.reboot {
                reboot()?;
            }
        }
        return Ok(());
    }
    if mode.preview {
        println!("{release} {target}");
        if !mode.check {
            crate::db::print_diff(&plan);
        }
        return Ok(());
    }
    if mode.download {
        println!("Downloaded {release} {target}");
        return Ok(());
    }
    let commit = updated.resolve_packages(&target, &release, mode.cached)?;
    if layered && crate::db::diff(&default.checksum, &commit)? != plan {
        return Err("composed APK database differs from approved package plan".into());
    }
    if mode.stage {
        crate::prepared::stage_with_args(
            &commit,
            &release,
            refspec,
            default,
            mode.locked,
            None,
            Some(target.clone()),
        )?;
        println!("Prepared {release} {commit}");
    } else {
        crate::system_update::apply(default, &commit, &target, refspec, || {
            publish(&commit, &release, refspec)
        })?;
        println!("Next boot: {release} {commit}");
    }
    if command == "rebase" && refspec != old_origin {
        crate::cleanup::retire_origin(&old_origin, mode.keep_origin)?;
    }
    record_label(refspec, &mode)?;
    if mode.reboot {
        reboot()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
