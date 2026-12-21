// SPDX-License-Identifier: GPL-3.0-or-later
use crate::backend::{repo, Result};
use crate::deployment::{read_status, Deployment};
use crate::transaction::{checksum, lock, origin, publish, version};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::ErrorKind,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

mod options;
mod plan;

pub const MANIFEST: &str = "usr/lib/apk-ostree/requests.json";
const STORE: &str = "/var/lib/apk-ostree";
pub const USAGE: &str = "apk-ostree install PACKAGE|FILE.apk ...\napk-ostree uninstall PACKAGE ...\napk-ostree override remove|replace|reset PACKAGE ...\napk-ostree reset\napk-ostree initramfs [--enable|--disable]\napk-ostree initramfs-etc [--track FILE|--untrack FILE|--untrack-all|--force-sync]";

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Requests {
    base: String,
    #[serde(default)]
    no_recommends: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cliwrap: Option<bool>,
    #[serde(
        default,
        skip_serializing,
        deserialize_with = "ignore_legacy_overwrite"
    )]
    force_replacefiles: bool,
    packages: BTreeMap<String, String>,
    replacements: BTreeMap<String, String>,
    removals: BTreeSet<String>,
    #[serde(default)]
    initramfs: crate::initramfs::Settings,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct PackageStatus {
    pub requested_packages: Vec<String>,
    pub packages: Vec<String>,
    pub inactive_requests: Vec<String>,
    pub local_packages: Vec<String>,
    pub base_removals: Vec<String>,
    pub base_replacements: Vec<String>,
}

fn providers<'a>(
    database: &'a str,
    requests: &BTreeMap<String, String>,
) -> Result<BTreeMap<&'a str, BTreeSet<(&'a str, &'a str)>>> {
    let mut result = BTreeMap::new();
    for record in database.split("\n\n").filter(|r| !r.trim().is_empty()) {
        let field = |prefix| record.lines().find_map(|s| s.strip_prefix(prefix));
        let package = field("P:").ok_or("missing APK package name")?;
        // The APK checksum also distinguishes local rebuilds of the same version.
        let identity = field("C:")
            .or_else(|| field("V:"))
            .ok_or("missing APK package identity")?;
        let aliases = field("p:")
            .unwrap_or("")
            .split_whitespace()
            .map(dependency_name);
        for name in std::iter::once(package).chain(aliases) {
            if requests.contains_key(name) {
                result
                    .entry(name)
                    .or_insert_with(BTreeSet::new)
                    .insert((package, identity));
            }
        }
    }
    Ok(result)
}

fn ignore_legacy_overwrite<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<bool, D::Error> {
    bool::deserialize(d).map(|_| false)
}

impl Requests {
    fn validate(&self) -> Result<()> {
        for name in self.packages.keys().chain(self.replacements.keys()) {
            if self.removals.contains(name)
                || (self.packages.contains_key(name) && self.replacements.contains_key(name))
            {
                return Err(format!("conflicting requests for {name}: reset the override or uninstall the layer first").into());
            }
        }
        Ok(())
    }
    pub fn load(deployment: &Deployment) -> Result<Self> {
        let path = PathBuf::from(format!(
            "{}/ostree/deploy/{}/deploy/{}.{}/{}",
            crate::cli::sysroot().display(),
            deployment.stateroot,
            deployment.checksum,
            deployment.serial,
            MANIFEST
        ));
        match fs::read(path) {
            Ok(bytes) => {
                let state: Self = serde_json::from_slice(&bytes)?;
                if !checksum(&state.base) {
                    return Err("invalid base commit in package requests".into());
                }
                Ok(state)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self {
                base: deployment.checksum.clone(),
                ..Default::default()
            }),
            Err(e) => Err(e.into()),
        }
    }

    pub fn package_status(&self, deployed: &str) -> Result<PackageStatus> {
        let mut status = if self.packages.is_empty() {
            PackageStatus::default()
        } else {
            let installed = "/usr/lib/apk/db/installed";
            self.classify_packages(
                &repo(&["cat", &self.base, installed])?,
                &repo(&["cat", deployed, installed])?,
            )?
        };
        status.base_removals.extend(self.removals.iter().cloned());
        status
            .base_replacements
            .extend(self.replacements.iter().map(|(name, spec)| {
                if spec.starts_with("file:") {
                    format!("{name} (local APK)")
                } else {
                    spec.clone()
                }
            }));
        Ok(status)
    }

    pub fn print_details(&self, out: &mut impl std::io::Write) -> std::io::Result<()> {
        for (name, spec) in self.packages.iter().chain(&self.replacements) {
            if let Some(hash) = spec.strip_prefix("file:") {
                writeln!(out, "  Local APK: {name} sha256:{hash}")?;
            }
        }
        if self.initramfs.active() {
            writeln!(
                out,
                "  Initramfs: {}",
                serde_json::to_string(&self.initramfs)?
            )?;
        }
        if self.force_replacefiles {
            writeln!(out, "  Replace conflicting files: yes")?;
        }
        Ok(())
    }

    fn classify_packages(&self, base: &str, installed: &str) -> Result<PackageStatus> {
        let base = providers(base, &self.packages)?;
        let installed = providers(installed, &self.packages)?;
        let mut status = PackageStatus::default();
        for (name, spec) in &self.packages {
            let request = if spec.starts_with("file:") {
                name
            } else {
                spec
            };
            if spec.starts_with("file:") {
                status.local_packages.push(name.clone());
            }
            status.requested_packages.push(request.clone());
            if base.contains_key(name.as_str())
                && base.get(name.as_str()) == installed.get(name.as_str())
            {
                status.inactive_requests.push(request.clone());
            } else {
                status.packages.push(name.clone());
            }
        }
        Ok(status)
    }

    fn change_packages(
        &mut self,
        base: &str,
        action: &str,
        options: &options::Options,
        boot_config: bool,
    ) -> Result<()> {
        let operands = &options.operands;
        let inventory = crate::db::inventory(base)?;
        for (operation, arg) in operands
            .iter()
            .filter(|_| !boot_config)
            .map(|a| (action, a))
            .chain(options.remove.iter().map(|a| ("remove", a)))
            .chain(options.replace.iter().map(|a| ("replace", a)))
            .chain(options.uninstall.iter().map(|a| ("uninstall", a)))
            .chain(options.install.iter().map(|a| ("install", a)))
        {
            match operation {
                "install" | "replace" => {
                    let (name, value) = if operation == "replace" && !arg.ends_with(".apk") {
                        let (name, spec) = constraint(arg)?;
                        if options.freeze {
                            let (_dir, files) = crate::download::packages(
                                std::slice::from_ref(arg),
                                options.source.as_deref(),
                                options.cached,
                            )?;
                            package(files[&name].to_str().ok_or("invalid package path")?)?
                        } else if let Some(tag) = &options.source {
                            if spec.contains('@') {
                                return Err("duplicate repository tag".into());
                            }
                            let tail = &spec[name.len()..];
                            (name.clone(), format!("{name}@{tag}{tail}"))
                        } else {
                            (name, spec)
                        }
                    } else {
                        package(arg)?
                    };
                    if operation == "replace" {
                        if !inventory.contains_key(&name) {
                            return Err(format!("no base package named {name}").into());
                        }
                        self.replacements.insert(name, value);
                    } else {
                        if self.packages.get(&name) == Some(&value)
                            && !(options.idempotent || options.exit77)
                        {
                            return Err(format!("package already requested: {name}").into());
                        }
                        if inventory.contains_key(&name)
                            && !options.inactive
                            && !self.packages.contains_key(&name)
                        {
                            return Err(format!("package already in the base: {name} (use --allow-inactive to retain the request)").into());
                        }
                        self.packages.insert(name, value);
                    }
                }
                "uninstall" if arg == "--all" => self.packages.clear(),
                "uninstall" => {
                    if self.packages.remove(arg).is_none()
                        && !(options.idempotent || options.exit77)
                    {
                        return Err(format!("package not requested: {arg}").into());
                    }
                }
                "remove" if package_name(arg) && inventory.contains_key(arg) => {
                    self.removals.insert(arg.into());
                }
                "override-reset" if arg == "--all" => {
                    self.replacements.clear();
                    self.removals.clear();
                }
                "override-reset" if package_name(arg) => {
                    let removed =
                        self.replacements.remove(arg).is_some() | self.removals.remove(arg);
                    if !removed && !options.idempotent {
                        return Err(format!("no override for {arg}").into());
                    }
                }
                _ => return Err(USAGE.into()),
            }
        }
        self.force_replacefiles = options.overwrite && !self.empty();
        self.validate()
    }

    pub fn with_packages(
        &self,
        base: &str,
        install: &[String],
        uninstall: &[String],
    ) -> Result<Self> {
        if install.is_empty() && uninstall.is_empty() {
            return Ok(self.clone());
        }
        if crate::automation::config()?.lock_layering {
            return Err("local package changes are disabled".into());
        }
        let mut next = self.clone();
        let opt = options::Options {
            install: install.to_vec(),
            uninstall: uninstall.to_vec(),
            inactive: true,
            idempotent: true,
            ..Default::default()
        };
        next.change_packages(base, "", &opt, false)?;
        Ok(next)
    }

    pub fn resolve_packages(&self, base: &str, release: &str, cached: bool) -> Result<String> {
        self.validate()?;
        let mut configured = self.clone();
        configured.no_recommends = !crate::automation::config()?.recommends;
        if !configured.empty() || configured.initramfs.active() || configured.cliwrap.is_some() {
            crate::events::phase("Composing local deployment");
        }
        configured.materialize(base, release, cached)
    }

    pub fn local_files(&self) -> impl Iterator<Item = &str> {
        self.packages
            .values()
            .chain(self.replacements.values())
            .filter_map(|v| v.strip_prefix("file:"))
    }

    pub fn empty(&self) -> bool {
        self.packages.is_empty() && self.replacements.is_empty() && self.removals.is_empty()
    }

    fn add_command(&self, tree: &Path, cached: bool, repos: &Path, cache: &str) -> Result<Command> {
        let root = tree.to_str().ok_or("invalid checkout path")?;
        let world = tree.join("etc/apk/world");
        let original = fs::read_to_string(&world)?;
        let mut retained = String::new();
        for line in original.lines() {
            let name = dependency_name(line.trim_start_matches('!'));
            if !self.removals.contains(name) && !self.replacements.contains_key(name) {
                retained.push_str(line);
                retained.push('\n');
            }
        }
        fs::write(&world, retained)?;
        let mut cmd = Command::new("/sbin/apk");
        cmd.args(["--root", root, "--repositories-file"]).arg(repos);
        cmd.args([
            "--cache-dir",
            cache,
            "--cache-packages",
            "--no-logfile",
            "--timeout",
            "20",
        ]);
        if self.force_replacefiles {
            cmd.arg("--force-overwrite");
        }
        if cached {
            cmd.arg("--no-network");
        }
        cmd.args(["add", "--"]);
        for value in self.packages.values().chain(self.replacements.values()) {
            if let Some(hash) = value.strip_prefix("file:") {
                if !checksum(hash) {
                    return Err("invalid local APK checksum".into());
                }
                let file = Path::new(STORE).join(format!("{hash}.apk"));
                if crate::db::artifact_digest(&file)? != hash {
                    return Err("cached APK digest mismatch".into());
                }
                cmd.arg(file);
            } else {
                cmd.arg(value);
            }
        }
        for name in &self.removals {
            cmd.arg(format!("!{name}"));
        }
        Ok(cmd)
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn materialize(&self, base: &str, release: &str, cached: bool) -> Result<String> {
        if self.empty() && !self.initramfs.active() && self.cliwrap.is_none() {
            return Ok(base.into());
        }
        let work = tempfile::Builder::new()
            .prefix("compose-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(store()?)?;
        let mut manifest = self.clone();
        manifest.base = base.to_owned();
        fs::write(
            work.path().join("request"),
            serde_json::to_vec(&(
                manifest,
                release,
                cached,
                self.force_replacefiles,
                crate::db::transaction_cache(),
            ))?,
        )?;
        let status = Command::new("/usr/bin/bwrap")
            .args([
                "--die-with-parent",
                "--unshare-pid",
                "--dev-bind",
                "/",
                "/",
                "--proc",
                "/proc",
                "--cap-add",
                "ALL",
            ])
            .args([
                "--",
                "/usr/bin/apk-ostree",
                "--stateroot",
                crate::cli::stateroot(),
                "compose-checkout",
            ])
            .arg(work.path())
            .status()?;
        if !status.success() {
            return Err("package checkout transaction failed".into());
        }
        let commit = fs::read_to_string(work.path().join("result"))?;
        if !checksum(&commit) {
            return Err("invalid package composition result".into());
        }
        Ok(commit)
    }

    fn compose_checkout(&self, work: &Path, release: &str, cached: bool) -> Result<String> {
        let base = &self.base;
        let tree = work.join("tree");
        let root = tree.to_str().ok_or("invalid checkout path")?;
        let physical = work.join("physical");
        let upper = work.join("upper");
        let overlay_work = work.join("overlay-work");
        for dir in [&tree, &physical, &upper, &overlay_work] {
            fs::create_dir(dir)?;
        }
        // A non-recursive bind in this worker's private namespace gives checkout
        // a single mount for both the repository objects and the stateroot /var.
        // Hard links across the public /sysroot and /var binds fail with EXDEV.
        for flags in [vec!["--bind", "/sysroot"], vec!["-o", "remount,bind,rw"]] {
            if !Command::new("/bin/mount")
                .args(flags)
                .arg(&physical)
                .status()?
                .success()
            {
                return Err("cannot open writable private sysroot view".into());
            }
        }
        let lower = work.join("lower");
        let alias = physical
            .join("ostree/deploy")
            .join(crate::cli::stateroot())
            .join("var")
            .join(lower.strip_prefix("/var")?);
        let src_meta = work.metadata()?;
        let alias_meta = alias.parent().unwrap().metadata()?;
        if (src_meta.dev(), src_meta.ino()) != (alias_meta.dev(), alias_meta.ino()) {
            return Err("expected shared stateroot /var".into());
        }
        eprintln!("Preparing package checkout for {base}");
        crate::backend::ostree(&[
            &format!("--repo={}/ostree/repo", physical.display()),
            "checkout",
            "--require-hardlinks",
            "--fsync=false",
            base,
            alias.to_str().ok_or("invalid checkout path")?,
        ])?;
        let options = format!(
            "lowerdir={},upperdir={},workdir={},index=off,redirect_dir=off",
            lower.display(),
            upper.display(),
            overlay_work.display()
        );
        if !Command::new("/bin/mount")
            .args(["-t", "overlay", "-o", &options, "overlay"])
            .arg(&tree)
            .status()?
            .success()
        {
            return Err("cannot mount package checkout overlay".into());
        }
        // APK needs /etc. Its writes enter the overlay over the vendor defaults.
        // Keep all repository hardlinks below the overlay read-only to package scripts.
        let etc = tree.join("etc");
        fs::create_dir(&etc)?;
        if !Command::new("/bin/mount")
            .arg("--bind")
            .arg(tree.join("usr/etc"))
            .arg(&etc)
            .status()?
            .success()
        {
            return Err("cannot mount vendor configuration in package checkout".into());
        }
        if !self.empty() {
            let repos = crate::repositories::for_release(release, work)?;
            let mut add = self.add_command(&tree, cached, &repos, crate::db::package_cache()?)?;
            crate::weak::run(&mut add, &tree, !self.no_recommends, false)?;
            crate::var_seed::capture(&upper, &tree)?;
        }
        if let Some(enabled) = self.cliwrap {
            crate::cli::wrapper_profile(&tree.join("etc"), enabled)?;
        }
        self.initramfs.build(work, &tree)?;
        if !Command::new("/bin/umount").arg(&etc).status()?.success() {
            return Err("cannot unmount checkout configuration".into());
        }
        fs::remove_dir(etc)?;
        let path = tree.join(MANIFEST);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, serde_json::to_vec(self)?)?;
        // Keep the pristine base reachable even after booting multiple local
        // compositions. Future uninstalls always start from this commit.
        repo(&[
            "refs",
            &format!("--create=apk-ostree/bases/{base}"),
            "--force",
            base,
        ])?;
        eprintln!("Committing the resolved package set");
        let commit = repo(&[
            "commit",
            "--link-checkout-speedup",
            "--orphan",
            &format!("--parent={base}"),
            &format!("--tree=dir={root}"),
            &format!("--add-metadata-string=version={release}"),
            "--subject=Alcard local package deployment",
        ])?;
        Ok(commit)
    }
}

pub fn checkout_worker(path: &Path) -> Result<()> {
    // This entry point is invoked by the root transaction in its private mount namespace.
    if unsafe { libc::geteuid() } != 0
        || path.parent() != Some(Path::new(STORE))
        || !path
            .file_name()
            .is_some_and(|s| s.as_encoded_bytes().starts_with(b"compose-"))
        || path.canonicalize()? != path
    {
        return Err("invalid package composition workspace".into());
    }
    let meta = path.metadata()?;
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o077 != 0 {
        return Err("unsafe composition workspace".into());
    }
    let (mut requests, release, cached, overwrite, cache): (
        Requests,
        String,
        bool,
        bool,
        Option<String>,
    ) = serde_json::from_slice(&fs::read(path.join("request"))?)?;
    if !checksum(&requests.base) || !crate::transaction::component(&release) {
        return Err("invalid package composition request".into());
    }
    if let Some(ref path) = cache {
        crate::db::select_cache(Path::new(path))?;
    }
    requests.force_replacefiles = overwrite;
    requests.validate()?;
    let result = requests.compose_checkout(path, &release, cached)?;
    fs::write(path.join("result"), result)?;
    Ok(())
}

pub fn store() -> Result<&'static Path> {
    let path = Path::new(STORE);
    if let Err(e) = fs::DirBuilder::new().mode(0o755).create(path) {
        if e.kind() != ErrorKind::AlreadyExists {
            return Err(e.into());
        }
    }
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err("unsafe apk-ostree state directory".into());
    }
    Ok(path)
}

pub fn package_name(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+._-".contains(&b))
}

pub fn dependency_name(s: &str) -> &str {
    s.split(['=', '<', '>', '~', '@']).next().unwrap_or("")
}

pub fn constraint(arg: &str) -> Result<(String, String)> {
    if !arg.ends_with(".apk") {
        let name = dependency_name(arg);
        if !package_name(name)
            || !arg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+._-<>=~@".contains(&b))
        {
            return Err(format!("invalid APK package constraint: {arg}").into());
        }
        return Ok((name.into(), arg.into()));
    }
    Err("expected an APK constraint".into())
}

fn package(arg: &str) -> Result<(String, String)> {
    if !arg.ends_with(".apk") {
        return constraint(arg);
    }
    // Copy once before verification and hashing so concurrent edits to the
    // supplied path cannot change the bytes recorded in the deployment.
    let state = store()?;
    let temp = tempfile::Builder::new().suffix(".apk").tempfile_in(state)?;
    std::io::copy(&mut fs::File::open(arg)?, &mut temp.as_file())?;
    let checked = Command::new("/sbin/apk")
        .arg("verify")
        .arg(temp.path())
        .status()?;
    if !checked.success() {
        return Err("local APK signature verification failed".into());
    }
    let name = local_name(temp.path())?;
    let hash = Command::new("/usr/bin/sha256sum")
        .arg(temp.path())
        .output()?;
    let digest = std::str::from_utf8(&hash.stdout)?
        .split_whitespace()
        .next()
        .filter(|s| checksum(s))
        .ok_or("missing APK digest")?;
    if !hash.status.success() {
        return Err("cannot hash local APK".into());
    }
    temp.as_file().sync_all()?;
    temp.persist(state.join(format!("{digest}.apk")))?;
    Ok((name, format!("file:{digest}")))
}

pub fn local_name(path: &Path) -> Result<String> {
    let work = tempfile::tempdir()?;
    let index = work.path().join("packages.adb");
    if !Command::new("/sbin/apk")
        .args(["mkndx", "-o"])
        .arg(&index)
        .arg(path)
        .status()?
        .success()
    {
        return Err("cannot read local APK metadata".into());
    }
    let meta = Command::new("/sbin/apk")
        .args(["adbdump", "--format", "json"])
        .arg(index)
        .output()?;
    if !meta.status.success() {
        return Err("cannot decode local APK index".into());
    }
    let data: serde_json::Value = serde_json::from_slice(&meta.stdout)?;
    let name = data["packages"][0]["name"]
        .as_str()
        .filter(|s| package_name(s))
        .ok_or("missing APK name")?;
    Ok(name.into())
}

pub fn run(action: &str, args: &[String]) -> Result<()> {
    let (action, args) = if action == "override" {
        let (op, rest) = args.split_first().ok_or(USAGE)?;
        if !matches!(op.as_str(), "remove" | "replace" | "reset") {
            return Err(USAGE.into());
        }
        (
            if op == "reset" {
                "override-reset"
            } else {
                op.as_str()
            },
            rest,
        )
    } else {
        (action, args)
    };
    let boot_config = matches!(action, "initramfs" | "initramfs-etc");
    let options = options::Options::parse(action, args)?;
    let operands = &options.operands;
    if (matches!(action, "reset" | "rebuild") && !operands.is_empty())
        || (!boot_config
            && !matches!(action, "reset" | "rebuild")
            && operands.is_empty()
            && options.install.is_empty()
            && options.uninstall.is_empty()
            && options.remove.is_empty()
            && options.replace.is_empty())
    {
        return Err(USAGE.into());
    }
    let query = boot_config && args.is_empty();
    let _guard = (!query).then(lock).transpose()?;
    if options.live {
        crate::live::preflight()?;
    }
    if !query && crate::automation::config()?.lock_layering {
        return Err("local package changes are disabled in /etc/apk-ostree/automatic.json".into());
    }
    if !query && crate::prepared::load()?.is_some() {
        return Err("finalize or cancel the prepared deployment first".into());
    }
    let status = read_status()?;
    let default = status
        .deployments
        .iter()
        .find(|d| d.default && d.stateroot == crate::cli::stateroot())
        .ok_or("missing default Alcard deployment")?;
    let old = Requests::load(default)?;
    let mut next = old.clone();
    if action == "reset" {
        let all = !(options.overlays || options.overrides || options.initramfs);
        if all || options.overlays {
            next.cliwrap = None;
            next.packages.clear();
        }
        if all || options.overrides {
            next.removals.clear();
            next.replacements.clear();
        }
        if all || options.initramfs {
            next.initramfs = Default::default();
        }
    }
    let rebuild = action == "rebuild";
    if rebuild {
        #[derive(Deserialize, Default)]
        #[serde(deny_unknown_fields, default)]
        struct Config {
            packages: Vec<String>,
            remove: Vec<String>,
            replace: Vec<String>,
        }
        let cfg: Config = serde_json::from_slice(&fs::read("/etc/apk-ostree/packages.json")?)?;
        next.packages.clear();
        next.removals.clear();
        next.replacements.clear();
        for (kind, operands) in [
            ("install", cfg.packages),
            ("remove", cfg.remove),
            ("replace", cfg.replace),
        ] {
            let opts = options::Options {
                operands,
                inactive: true,
                ..Default::default()
            };
            next.change_packages(&old.base, kind, &opts, false)?;
        }
    }
    let force = rebuild || (boot_config && next.initramfs.change(action, operands)?);
    if query {
        return Ok(());
    }
    next.change_packages(&old.base, action, &options, boot_config)?;
    if next == old && !force {
        println!("Package requests already match");
        if options.exit77 {
            return Err(crate::transaction::Unchanged.into());
        }
        return Ok(());
    }
    let release = version(&next.base)?;
    if options.dry || options.download {
        let diff = next.plan(
            &next.base,
            &default.checksum,
            options.cached,
            options.download,
        )?;
        crate::db::print_diff(&diff);
        return Ok(());
    }
    let commit = next.resolve_packages(&next.base, &release, options.cached)?;
    let source = origin(default)?;
    if options.locked {
        crate::prepared::stage(&commit, &release, &source, default, true)?;
        println!("Prepared {release} {commit}");
        return Ok(());
    }
    publish(&commit, &release, &source)?;
    println!("Next boot: {release} {commit}");
    if options.live {
        let selected = crate::deployment::default_at(crate::boot::sysroot())?;
        if selected.checksum != commit {
            return Err("deployment saved, live target changed".into());
        }
        crate::live::apply_locked(&[], Some(selected.identity()))
            .map_err(|e| format!("deployment saved, live apply failed: {e}"))?;
    }
    if options.reboot {
        crate::transaction::reboot()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
