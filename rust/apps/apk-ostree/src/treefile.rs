// SPDX-License-Identifier: GPL-3.0-or-later
//! Declarative customization of an already bootable Alcard base.
use crate::{
    backend::{ostree, Result},
    transaction::{checksum, component},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

mod accounts;
mod customize;
mod extensions;
mod image;
mod layout;
mod options;
use options::Options;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Treefile {
    #[serde(default, alias = "base-refspec")]
    base: String,
    #[serde(alias = "ref")]
    branch: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    automatic_version_prefix: Option<String>,
    #[serde(default)]
    automatic_version_suffix: Option<String>,
    #[serde(default)]
    container_image_reference: Option<String>,
    #[serde(default)]
    image_key: Option<PathBuf>,
    #[serde(default, alias = "gpg-key")]
    sign_key: Option<PathBuf>,
    #[serde(default)]
    override_commit: Option<String>,
    #[serde(default)]
    ostree_layers: Vec<String>,
    #[serde(default)]
    ostree_override_layers: Vec<String>,
    #[serde(default)]
    exclude_packages: Vec<String>,
    #[serde(default)]
    repo_packages: Vec<RepoPackages>,
    #[serde(default)]
    override_remove: Vec<String>,
    #[serde(default)]
    packages_local: Vec<PathBuf>,
    #[serde(default)]
    packages_local_fileoverride: Vec<PathBuf>,
    #[serde(default)]
    override_replace_local: Vec<PathBuf>,
    #[serde(default)]
    override_replace: Vec<String>,
    #[serde(default)]
    repovars: BTreeMap<String, String>,
    #[serde(default)]
    container_cmd: Vec<String>,
    #[serde(default)]
    metadata: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    readonly_executables: bool,
    #[serde(default)]
    selinux: bool,
    #[serde(default)]
    selinux_label_version: u8,
    #[serde(default)]
    check_passwd: accounts::Check,
    #[serde(default)]
    check_groups: accounts::Check,
    #[serde(default)]
    ignore_removed_users: Vec<String>,
    #[serde(default)]
    ignore_removed_groups: Vec<String>,
    #[serde(default = "default_recommends")]
    preserve_passwd: bool,
    #[serde(default)]
    etc_group_members: Vec<String>,
    #[serde(default)]
    units: Vec<String>,
    #[serde(default)]
    default_target: Option<String>,
    #[serde(default)]
    cliwrap_binaries: Option<Vec<String>>,
    #[serde(default = "default_recommends")]
    documentation: bool,
    #[serde(default)]
    install_langs: Option<Vec<String>>,
    #[serde(default)]
    machineid_compat: Option<bool>,
    #[serde(default)]
    mutate_os_release: Option<String>,
    #[serde(default)]
    edition: Option<String>,
    #[serde(default)]
    remove_from_packages: Vec<Vec<String>>,
    #[serde(default)]
    container: bool,
    #[serde(default)]
    initramfs: crate::initramfs::Settings,
    #[serde(default)]
    initramfs_args: Vec<String>,
    #[serde(default)]
    no_initramfs: bool,
    #[serde(default)]
    rpmdb: Option<String>,
    #[serde(default)]
    rpmdb_normalize: bool,
    #[serde(default)]
    platform_module: Option<String>,
    #[serde(default)]
    sysusers: Option<String>,
    #[serde(default)]
    tmp_is_dir: Option<bool>,
    #[serde(default)]
    opt_usrlocal: Option<String>,
    #[serde(default)]
    ima: Option<bool>,
    #[serde(default)]
    boot_location: Option<String>,
    #[serde(default)]
    lockfile_repos: Vec<String>,
    #[serde(default = "default_recommends")]
    ignore_devices: bool,
    #[serde(default)]
    repo_metadata: Option<MetadataStorage>,
    #[serde(default)]
    advisories_metadata: Option<MetadataStorage>,
    #[serde(default)]
    advisories_file: Option<PathBuf>,
    #[serde(default)]
    custom: Option<OriginLabel>,
    #[serde(default)]
    unconfigured_state: Option<String>,
    #[serde(default)]
    rojig: Option<ImageDescription>,
    #[serde(default)]
    finalizers: Vec<PathBuf>,
    repositories: PathBuf,
    #[serde(default = "device_arch")]
    #[serde(alias = "basearch")]
    arch: String,
    #[serde(default)]
    packages: Vec<String>,
    #[serde(default = "default_recommends")]
    recommends: bool,
    #[serde(default)]
    lock: Option<PathBuf>,
    #[serde(default)]
    extensions: BTreeMap<String, Extension>,
    #[serde(default)]
    add_files: Vec<(PathBuf, PathBuf)>,
    #[serde(default)]
    remove_files: Vec<PathBuf>,
    #[serde(default)]
    postprocess: Vec<String>,
    #[serde(default)]
    postprocess_script: Option<PathBuf>,
    #[serde(default)]
    runlevels: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    cliwrap: bool,
    #[serde(default)]
    add_commit_metadata: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum MetadataStorage {
    Inline,
    Detached,
    Disabled,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OriginLabel {
    url: String,
    description: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ImageDescription {
    name: String,
    summary: String,
    license: String,
    description: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Extension {
    Packages(Vec<String>),
    Description(ExtensionDetails),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct ExtensionDetails {
    packages: Vec<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    architectures: Option<Vec<String>>,
    #[serde(default)]
    repos: Vec<String>,
    #[serde(default)]
    match_base_evr: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RepoPackages {
    repo: String,
    packages: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Build {
    #[serde(default)]
    previous: Option<String>,
    #[serde(default)]
    install_inputs: Option<String>,
    treefile: Treefile,
    base: String,
    repository: PathBuf,
}

fn default_recommends() -> bool {
    true
}

fn device_arch() -> String {
    "aarch64".into()
}

fn repository(path: &Path) -> Result<String> {
    Ok(format!("--repo={}", path.canonicalize()?.display()))
}

fn manifest(file: &Path) -> Result<Treefile> {
    let file = file.canonicalize()?;
    let mut t: Treefile =
        serde_json::from_value(customize::load(&file, &mut Default::default())?.into())?;
    if let Some(image) = &t.container_image_reference {
        let src = crate::transaction::Source::parse(image)?;
        if src.image.is_none() || !t.base.is_empty() {
            return Err("choose either a native base or a signed image source".into());
        }
        t.base = crate::oci::cache_ref(&src)?;
    }
    if !matches!(t.arch.as_str(), "aarch64" | "x86_64")
        || !(component(&t.version)
            || (t.version.is_empty() && t.automatic_version_prefix.is_some()))
        || !t.branch.split('/').all(component)
        || !t.base.split('/').all(component)
        || t.base == t.branch
        || !t.extensions.keys().all(|k| component(k))
    {
        return Err("invalid base, branch, version or extension name".into());
    }
    Ok(t)
}

fn install(
    manifest_file: &Path,
    repository_path: &Path,
    dest: &Path,
    opts: &Options,
) -> Result<()> {
    if dest.exists() {
        return Err("compose workspace already exists".into());
    }
    let mut t = manifest(manifest_file)?;
    if opts.disable_selinux {
        t.selinux = false;
    }
    if let Some(lock) = &opts.lock {
        t.lock = Some(lock.clone());
    }
    t.add_commit_metadata.extend(opts.metadata.clone());
    let repository_path = repository_path.canonicalize()?;
    let repo = repository(&repository_path)?;
    if let Some(image) = &t.container_image_reference {
        let src = crate::transaction::Source::parse(image)?;
        let key = t.image_key.clone().unwrap_or_else(|| {
            Path::new("/etc/apk-ostree/keys").join(format!("{}.pub", src.remote))
        });
        let cache = opts
            .cache
            .clone()
            .unwrap_or_else(|| repository_path.join("tmp/alcard-image-cache"));
        crate::oci::head_at(&src, opts.offline, &repo, &key, &cache)?;
    }
    for layer in &opts.layers {
        ostree(&[
            &repo,
            "pull-local",
            "--untrusted",
            layer.to_str().ok_or("invalid layer repo")?,
            &t.base,
        ])?;
    }
    let source = t.override_commit.as_deref().unwrap_or(&t.base);
    if t.override_commit.is_some() && !checksum(source) {
        return Err("override-commit must be a checksum".into());
    }
    let base = ostree(&[&repo, "rev-parse", source])?;
    if !checksum(&base) {
        return Err("invalid base commit".into());
    }
    if let Some(prefix) = &t.automatic_version_prefix {
        if !t.version.is_empty() {
            return Err("choose explicit or automatic release numbering".into());
        }
        let suffix = t.automatic_version_suffix.as_deref().unwrap_or("");
        if suffix.len() > 1
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
        {
            return Err("invalid release separator".into());
        }
        let mut prefix = prefix.clone();
        while let Some(pos) = prefix.find("<date:") {
            let end = pos + prefix[pos..].find('>').ok_or("unterminated release date")?;
            let format = &prefix[pos + 6..end];
            if format.is_empty()
                || !format
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"%_-. ".contains(&b))
            {
                return Err("invalid release date format".into());
            }
            let mut date = Command::new("/bin/date");
            date.arg("-u").env("LC_ALL", "C");
            if let Ok(epoch) = std::env::var("SOURCE_DATE_EPOCH") {
                date.args(["-d", &format!("@{}", epoch.parse::<u64>()?)]);
            }
            let output = date.arg(format!("+{format}")).output()?;
            if !output.status.success() {
                return Err("release date conversion failed".into());
            }
            prefix.replace_range(pos..=end, String::from_utf8(output.stdout)?.trim_end());
        }
        let stem = format!("{prefix}{suffix}");
        if !component(&stem) {
            return Err("invalid automatic release prefix".into());
        }
        let prior = if let Some(v) = &opts.previous_version {
            Some(v.clone())
        } else if ostree(&[&repo, "refs", "--list", &t.branch])? == t.branch {
            Some(crate::transaction::version_at(&repo, &t.branch)?)
        } else {
            None
        };
        let seq = prior
            .as_deref()
            .and_then(|s| s.strip_prefix(&stem))
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("release sequence overflow")?;
        t.version = format!("{stem}{seq}");
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let work = tempfile::tempdir_in(parent)?;
    let tree = work.path().join("root");
    if let Some(source) = &opts.source {
        if !Command::new("/bin/cp")
            .args(["-a", "--reflink=auto"])
            .arg(source)
            .arg(&tree)
            .status()?
            .success()
        {
            return Err("copying compose source root failed".into());
        }
    } else {
        ostree(&[
            &repo,
            "checkout",
            "--force-copy",
            "--fsync=false",
            &base,
            tree.to_str().ok_or("expected UTF-8 workspace")?,
        ])?;
    }
    if fs::read_to_string(tree.join("usr/etc/apk/arch"))?.trim() != t.arch {
        return Err("treefile architecture differs from base".into());
    }
    fs::rename(tree.join("usr/etc"), tree.join("etc"))?;
    let previous = if let Some(previous) = &opts.base {
        if !previous.split('/').all(component) {
            return Err("invalid previous commit".into());
        }
        ostree(&[&repo, "rev-parse", previous])?
    } else if ostree(&[&repo, "refs", "--list", &t.branch])? == t.branch {
        ostree(&[&repo, "rev-parse", &t.branch])?
    } else {
        base.clone()
    };
    accounts::check(&t, &tree, &repo, &previous, true)?;
    let repos = work.path().join("repositories");
    let mut repo_text = fs::read_to_string(&t.repositories)?;
    for (key, value) in &t.repovars {
        if !component(key) || value.chars().any(char::is_control) {
            return Err("invalid repository variable".into());
        }
        repo_text = repo_text.replace(&["$", "{", key, "}"].concat(), value);
    }
    if !t.lockfile_repos.is_empty() {
        // A strict lock pins the entire inventory. Tagged lock repositories are
        // visible to the solver only for this complete, checked resolution.
        let mut found = std::collections::BTreeSet::new();
        let mut entries = String::new();
        for line in repo_text.lines() {
            if let Some((tag, url)) = line.trim().split_once(char::is_whitespace) {
                if t.lockfile_repos
                    .iter()
                    .any(|name| Some(name.as_str()) == tag.strip_prefix('@'))
                {
                    found.insert(tag.trim_start_matches('@'));
                    if t.lock.is_some() {
                        entries.push_str(url.trim());
                        entries.push('\n');
                    }
                    continue;
                }
            }
            entries.push_str(line);
            entries.push('\n');
        }
        if !t
            .lockfile_repos
            .iter()
            .all(|tag| found.contains(tag.as_str()))
        {
            return Err("missing lockfile repository tag".into());
        }
        repo_text = entries;
    }
    fs::write(&repos, repo_text)?;
    let mut requests = t.packages.clone();
    for group in &t.repo_packages {
        if !component(&group.repo) {
            return Err("invalid repository tag".into());
        }
        for spec in &group.packages {
            let (name, value) = crate::layer::constraint(spec)?;
            if value.contains('@') {
                return Err("duplicate package repository tag".into());
            }
            requests.push(format!("{name}@{}{}", group.repo, &value[name.len()..]));
        }
    }
    let before = inventory(&tree)?;
    let mut remove = std::collections::BTreeSet::new();
    for spec in &t.override_remove {
        if !before.contains_key(spec) {
            return Err(format!("cannot override missing base package {spec}").into());
        }
        remove.insert(spec.clone());
        requests.push(format!("!{spec}"));
    }
    for spec in &t.override_replace {
        let (name, _) = crate::layer::constraint(spec)?;
        if !before.contains_key(&name) {
            return Err(format!("cannot replace missing base package {name}").into());
        }
        remove.insert(name);
        requests.push(spec.clone());
    }
    for path in t
        .packages_local
        .iter()
        .chain(&t.packages_local_fileoverride)
        .chain(&t.override_replace_local)
    {
        if path.extension().is_none_or(|v| v != "apk") {
            return Err("expected a local signed APK".into());
        }
        if t.override_replace_local.contains(path) {
            let name = crate::layer::local_name(path)?;
            if !before.contains_key(&name) {
                return Err(format!("cannot replace missing base package {name}").into());
            }
            remove.insert(name);
        }
        requests.push(path.to_str().ok_or("invalid local APK path")?.to_owned());
    }
    if !remove.is_empty() {
        let world = tree.join("etc/apk/world");
        let keep: String = fs::read_to_string(&world)?
            .lines()
            .filter(|s| !remove.contains(crate::layer::dependency_name(s)))
            .map(|s| format!("{s}\n"))
            .collect();
        fs::write(world, keep)?;
    }
    for name in &t.exclude_packages {
        if !crate::layer::package_name(name)
            || before.contains_key(name)
            || requests
                .iter()
                .any(|r| crate::layer::dependency_name(r) == name)
        {
            return Err(format!("excluded package is explicitly requested, installed in the base, or invalid: {name}").into());
        }
        requests.push(format!("!{name}"));
    }
    let private_cache = tempfile::tempdir_in(work.path())?;
    let apk_cache = opts
        .cache
        .as_deref()
        .unwrap_or_else(|| private_cache.path());
    let mut add = Command::new("/sbin/apk");
    opts.apk(&mut add)?;
    if opts.cache.is_none() {
        add.arg("--cache-dir")
            .arg(apk_cache.canonicalize()?)
            .arg("--cache-packages");
    }
    // APK simulation reads only cached indexes. A new isolated compose
    // cache is empty even when the host has already run apk update.
    if !opts.offline && (!t.recommends || opts.preview) && !requests.is_empty() {
        let mut update = Command::new("/sbin/apk");
        opts.apk(&mut update)?;
        if !update
            .arg("--root")
            .arg(&tree)
            .args(["--arch", &t.arch, "--repositories-file"])
            .arg(&repos)
            .arg("--cache-dir")
            .arg(apk_cache.canonicalize()?)
            .arg("update")
            .status()?
            .success()
        {
            return Err("failed to refresh compose APK indexes".into());
        }
    }
    if !t.packages_local_fileoverride.is_empty() {
        add.arg("--force-overwrite");
    }
    if opts.preview {
        add.arg("--simulate");
    }
    add.arg("--root")
        .arg(&tree)
        .args(["--arch", &t.arch, "--repositories-file"])
        .arg(&repos)
        .arg("add");
    if opts.download {
        add.arg("--no-scripts");
    }
    add.arg("--");
    add.args(&requests);
    let locked = t
        .lock
        .as_ref()
        .map(|file| -> Result<PackageLock> { Ok(serde_json::from_reader(fs::File::open(file)?)?) })
        .transpose()?;
    if let Some(lock) = &locked {
        if lock.base != base {
            return Err("lockfile base changed".into());
        }
        let pins = &lock.packages;
        // Use a temporary world to constrain dependencies without marking every
        // locked dependency explicitly requested in the resulting system.
        let world = tree.join("etc/apk/world");
        let mut requested = fs::read_to_string(&world)?;
        for package in &requests {
            requested.push('\n');
            if package.ends_with(".apk") {
                requested.push_str(&crate::layer::local_name(Path::new(package))?);
            } else {
                requested.push_str(package);
            }
        }
        requested.push('\n');
        add.args(
            pins.iter()
                .map(|(name, v)| format!("{name}={}", crate::db::version_of(v))),
        );
        crate::weak::run(&mut add, &tree, t.recommends, opts.preview)?;
        if opts.preview {
            return Ok(());
        }
        if &inventory(&tree)? != pins {
            return Err("installed package set differs from lockfile".into());
        }
        let world: std::collections::BTreeSet<_> =
            requested.lines().filter(|s| !s.is_empty()).collect();
        fs::write(
            tree.join("etc/apk/world"),
            world
                .into_iter()
                .map(|s| format!("{s}\n"))
                .collect::<String>(),
        )?;
    } else if !requests.is_empty() {
        crate::weak::run(&mut add, &tree, t.recommends, opts.preview)?;
    }
    if opts.preview {
        return Ok(());
    }
    let packages = inventory(&tree)?;
    let mut archives = BTreeMap::new();
    for (name, id) in &packages {
        if before.get(name) == Some(id) {
            continue;
        }
        let prefix = format!("{name}-{}.", crate::db::version_of(id));
        let mut candidates = Vec::new();
        for entry in fs::read_dir(apk_cache)? {
            let entry = entry?;
            let filename = entry.file_name();
            let filename = filename.to_string_lossy();
            if filename.starts_with(&prefix) && filename.ends_with(".apk") {
                candidates.push(entry.path());
            }
        }
        for spec in requests.iter().filter(|v| v.ends_with(".apk")) {
            if crate::layer::local_name(Path::new(spec))? == *name {
                candidates = vec![spec.into()];
                break;
            }
        }
        let [file] = candidates.as_slice() else {
            return Err(format!("expected one cached artifact for {name}").into());
        };
        archives.insert(name.clone(), crate::db::artifact_digest(file)?);
    }
    let result = PackageLock {
        base: base.clone(),
        packages,
        archives,
    };
    if locked.is_some_and(|lock| lock != result) {
        return Err("APK artifact digest differs from lockfile".into());
    }
    fs::write(
        work.path().join("packages.lock.json"),
        serde_json::to_vec_pretty(&result)?,
    )?;
    drop(private_cache);
    if let Some(dest) = &opts.write_lock {
        fs::copy(work.path().join("packages.lock.json"), dest)?;
    }
    if opts.download {
        return Ok(());
    }
    if opts.previous_version.is_some()
        && t.automatic_version_prefix.is_none()
        && crate::transaction::version_at(&repo, &previous)?
            != *opts.previous_version.as_ref().unwrap()
    {
        return Err("previous release version differs".into());
    }
    let mut manifest_inputs = serde_json::to_value(&t)?;
    if t.automatic_version_prefix.is_some() {
        manifest_inputs["version"] = serde_json::Value::Null;
    }
    let inputs = ostree(&[
        &repo,
        "commit",
        "--orphan",
        "--parent=none",
        "--timestamp=1970-01-01T00:00:00Z",
        &format!("--tree=dir={}", tree.display()),
        &format!("--add-metadata-string=alcard.manifest={manifest_inputs}"),
        &format!("--add-metadata-string=alcard.base={base}"),
    ])?;
    let changed = if let Some(hash) = &opts.input_hash {
        hash != &inputs
    } else {
        !ostree(&[
            &repo,
            "show",
            "--print-metadata-key=alcard.install-inputs",
            &previous,
        ])
        .is_ok_and(|v| v == format!("'{inputs}'"))
    };
    fs::write(
        work.path().join("compose.json"),
        serde_json::to_vec(&Build {
            previous: Some(previous),
            install_inputs: Some(inputs),
            treefile: t,
            base,
            repository: repository_path,
        })?,
    )?;
    fs::write(
        work.path().join("install-changed"),
        if changed { "1" } else { "0" },
    )?;
    fs::rename(work.path(), dest)?;
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PackageLock {
    base: String,
    packages: BTreeMap<String, String>,
    archives: BTreeMap<String, String>,
}

fn inventory(tree: &Path) -> Result<BTreeMap<String, String>> {
    crate::db::parse_inventory(&fs::read_to_string(tree.join("usr/lib/apk/db/installed"))?)
}

fn load(work: &Path) -> Result<Build> {
    Ok(serde_json::from_reader(fs::File::open(
        work.join("compose.json"),
    )?)?)
}

fn postprocess(work: &Path) -> Result<()> {
    let mut build = load(work)?;
    let root = work.join("root");
    if work.join("postprocessed").try_exists()? {
        return Ok(());
    }
    if root.join("usr/etc/apk/world").is_file() && !root.join("etc").exists() {
        // The atomic exchange completed before the completion marker was persisted.
        fs::write(work.join("postprocessed"), b"1\n")?;
        return Ok(());
    }
    let staging = tempfile::tempdir_in(work)?;
    let tree = staging.path().join("root");
    if !Command::new("/bin/cp")
        .args(["-a", "--reflink=auto"])
        .arg(&root)
        .arg(&tree)
        .status()?
        .success()
    {
        return Err("cannot stage postprocessing checkout".into());
    }
    if !tree.join("etc").is_dir() {
        return Err("compose install must complete before postprocessing".into());
    }
    if !build.treefile.ostree_layers.is_empty() || !build.treefile.ostree_override_layers.is_empty()
    {
        let repo = repository(&build.repository)?;
        fs::rename(tree.join("etc"), tree.join("usr/etc"))?;
        for (layers, mode) in [
            (&build.treefile.ostree_layers, "--union-identical"),
            (&build.treefile.ostree_override_layers, "--union"),
        ] {
            for layer in layers {
                if !layer.split('/').all(component) {
                    return Err("invalid OSTree layer ref".into());
                }
                ostree(&[
                    &repo,
                    "checkout",
                    "--force-copy",
                    mode,
                    layer,
                    tree.to_str().ok_or("invalid checkout path")?,
                ])?;
            }
        }
        fs::rename(tree.join("usr/etc"), tree.join("etc"))?;
    }
    customize::apply(&build.treefile, &tree)?;
    layout::apply(&build.treefile, &tree, staging.path())?;
    accounts::check(
        &build.treefile,
        &tree,
        &repository(&build.repository)?,
        build.previous.as_deref().unwrap_or(&build.base),
        false,
    )?;
    if tree.join("etc").is_dir() && !tree.join("usr/etc").exists() {
        fs::rename(tree.join("etc"), tree.join("usr/etc"))?;
    }
    if !tree.join("usr/etc/apk/world").is_file() {
        return Err("missing vendor APK world".into());
    }
    for hook in &build.treefile.finalizers {
        let dir = hook
            .parent()
            .and_then(Path::parent)
            .ok_or("missing finalize.d directory")?;
        if !Command::new(hook)
            .current_dir(&tree)
            .env("RPMOSTREE_WORKDIR", dir)
            .env("ALCARD_WORKDIR", dir)
            .status()?
            .success()
        {
            return Err(format!("compose finalizer failed: {}", hook.display()).into());
        }
    }
    if build.treefile.automatic_version_prefix.is_some() {
        // Fingerprint the effective checkout before writing its generated version.
        // Replaying the same inputs must keep the already published release ID.
        let repo = repository(&build.repository)?;
        let mut config = serde_json::to_value(&build.treefile)?;
        config["version"] = serde_json::Value::Null;
        let inputs = ostree(&[
            &repo,
            "commit",
            "--orphan",
            "--parent=none",
            "--timestamp=1970-01-01T00:00:00Z",
            &format!("--tree=dir={}", tree.display()),
            &format!("--add-metadata-string=alcard.config={config}"),
            &format!("--add-metadata-string=alcard.base={}", build.base),
        ])?;
        if let Some(prev) = &build.previous {
            let prior = crate::transaction::version_at(&repo, prev)?;
            let stem = build
                .treefile
                .version
                .trim_end_matches(|c: char| c.is_ascii_digit());
            if prior.starts_with(stem)
                && ostree(&[
                    &repo,
                    "show",
                    "--print-metadata-key=alcard.compose-inputs",
                    prev,
                ])
                .is_ok_and(|s| s == format!("'{inputs}'"))
            {
                build.treefile.version = prior;
            }
        }
        fs::write(work.join("auto-inputs"), inputs)?;
        let mut tmp = tempfile::NamedTempFile::new_in(work)?;
        serde_json::to_writer(&mut tmp, &build)?;
        tmp.persist(work.join("compose.json"))?;
    }
    let release = tree.join("usr/lib/os-release");
    let mut contents = String::new();
    for line in fs::read_to_string(&release)?.lines() {
        if build.treefile.mutate_os_release.is_some() && line.starts_with("OSTREE_VERSION=") {
            continue;
        }
        if !line.starts_with("VERSION_ID=") && !line.starts_with("PRETTY_NAME=") {
            if let Some(old) = build
                .treefile
                .mutate_os_release
                .as_deref()
                .filter(|s| !s.is_empty() && line.starts_with("VERSION="))
            {
                contents.push_str(&line.replace(old, &build.treefile.version));
            } else {
                contents.push_str(line);
            }
            contents.push('\n');
        }
    }
    contents.push_str(&format!(
        "VERSION_ID={}\nPRETTY_NAME=\"Alcard {}\"\n",
        build.treefile.version, build.treefile.version
    ));
    if build.treefile.mutate_os_release.is_some() {
        contents.push_str(&format!("OSTREE_VERSION={}\n", build.treefile.version));
    }
    fs::write(release, contents)?;
    exchange(&root, &tree)?;
    fs::write(work.join("postprocessed"), b"1\n")?;
    Ok(())
}

fn exchange(root: &Path, tree: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let old = CString::new(root.as_os_str().as_bytes())?;
    let new = CString::new(tree.as_os_str().as_bytes())?;
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            old.as_ptr(),
            libc::AT_FDCWD,
            new.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn commit(work: &Path, opts: &Options) -> Result<String> {
    let b = load(work)?;
    let tree = work.join("root").canonicalize()?;
    if !work.join("postprocessed").is_file()
        || tree.join("etc").exists()
        || !fs::read_to_string(tree.join("usr/lib/os-release"))?
            .lines()
            .any(|s| s == format!("VERSION_ID={}", b.treefile.version))
    {
        return Err("run compose postprocess before commit".into());
    }
    let pins: PackageLock =
        serde_json::from_reader(fs::File::open(work.join("packages.lock.json"))?)?;
    if pins.base != b.base || pins.packages != inventory(&tree)? {
        return Err("package inventory changed after compose install".into());
    }
    let repo = repository(opts.repo.as_deref().map(Path::new).unwrap_or(&b.repository))?;
    for layer in &opts.layers {
        ostree(&[
            &repo,
            "pull-local",
            "--untrusted",
            layer.to_str().ok_or("invalid layer repository")?,
            &b.base,
        ])?;
    }
    // Subsequent versions on this customization branch descend from its tip.
    let parent = if let Some(p) = opts.parent.as_ref().or(opts.base.as_ref()) {
        if p == "none" {
            p.to_owned()
        } else {
            if !p.split('/').all(component) {
                return Err("invalid parent ref".into());
            }
            ostree(&[&repo, "rev-parse", p])?
        }
    } else if ostree(&[&repo, "refs", "--list", &b.treefile.branch])? == b.treefile.branch {
        ostree(&[&repo, "rev-parse", &b.treefile.branch])?
    } else {
        b.base.clone()
    };
    if let Some(v) = &opts.previous_version {
        if parent == "none" || crate::transaction::version_at(&repo, &parent)? != *v {
            return Err("previous release version differs".into());
        }
    }
    let mut args = vec![
        repo.clone(),
        "commit".into(),
        format!("--tree=dir={}", tree.display()),
        format!("--add-metadata-string=version={}", b.treefile.version),
        format!("--add-metadata-string=alcard.base={}", b.base),
        format!("--subject=Alcard {}", b.treefile.version),
    ];
    if b.treefile.automatic_version_prefix.is_some() {
        let inputs = fs::read_to_string(work.join("auto-inputs"))?;
        if !checksum(&inputs) {
            return Err("invalid automatic release fingerprint".into());
        }
        args.push(format!(
            "--add-metadata-string=alcard.compose-inputs={inputs}"
        ));
    }
    if let Some(inputs) = &b.install_inputs {
        args.push(format!(
            "--add-metadata-string=alcard.install-inputs={inputs}"
        ));
    }
    let mut detached = Vec::new();
    let mut record = |key: &str, mode: &MetadataStorage, value: serde_json::Value| -> Result<()> {
        let json = serde_json::to_string(&value)?;
        match mode {
            MetadataStorage::Inline => args.push(format!("--add-metadata-string={key}={json}")),
            MetadataStorage::Detached => {
                detached.push(format!("--add-detached-metadata-string={key}={json}"))
            }
            MetadataStorage::Disabled => (),
        }
        Ok(())
    };
    let repo_mode = b
        .treefile
        .repo_metadata
        .as_ref()
        .unwrap_or(&MetadataStorage::Inline);
    if !matches!(repo_mode, MetadataStorage::Disabled) {
        let lines = fs::read_to_string(work.join("repositories"))?;
        let repos: Vec<_> = lines
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
            .map(|line| {
                let mut fields = line.split_whitespace();
                let first = fields.next().unwrap();
                let (tag, url) = if first.starts_with('@') {
                    (Some(first), fields.next().unwrap_or(""))
                } else {
                    (None, first)
                };
                let public = url.split(['?', '#']).next().unwrap_or("");
                let name = public
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|name| component(name))
                    .unwrap_or("repository");
                serde_json::json!({"tag":tag,"name":name})
            })
            .collect();
        record("alcard.apk-repos", repo_mode, serde_json::to_value(repos)?)?;
    }
    let advisory_mode = b
        .treefile
        .advisories_metadata
        .as_ref()
        .unwrap_or(&MetadataStorage::Inline);
    if !matches!(advisory_mode, MetadataStorage::Disabled)
        && (b.treefile.advisories_metadata.is_some() || b.treefile.advisories_file.is_some())
    {
        let alpine = fs::read_to_string(tree.join("usr/etc/alpine-release"))?;
        let (release, _) = alpine
            .trim()
            .rsplit_once('.')
            .ok_or("invalid Alpine version")?;
        let branch = format!("v{release}");
        let default_feed = Path::new("/var/cache/apk-ostree").join(format!("{branch}-secdb.json"));
        let feed = b
            .treefile
            .advisories_file
            .as_deref()
            .unwrap_or(&default_feed);
        let report = crate::advisories::fixes(
            feed,
            &branch,
            &b.treefile.arch,
            &fs::read_to_string(tree.join("usr/lib/apk/db/installed"))?,
        )?;
        record("alcard.advisories", advisory_mode, report)?;
    }
    let mut metadata = b.treefile.add_commit_metadata;
    metadata.extend(opts.metadata.clone());
    for (key, value) in metadata {
        if !component(&key)
            || key == "version"
            || key.starts_with("ostree.")
            || key.starts_with("alcard.")
        {
            return Err("invalid or managed commit metadata key".into());
        }
        args.push(format!(
            "--add-metadata={key}={}",
            crate::compose::variant(&value)?
        ));
    }
    if b.treefile.readonly_executables {
        args.push("--mode-ro-executables".into());
    }
    if b.treefile.selinux_label_version > 1 {
        return Err("unsupported SELinux labeling epoch".into());
    }
    if b.treefile.selinux && !opts.disable_selinux {
        if !tree.join("usr/etc/selinux/config").is_file() {
            return Err("selected base has no SELinux policy".into());
        }
        args.extend([
            "--selinux-policy-from-base".into(),
            format!(
                "--selinux-labeling-epoch={}",
                b.treefile.selinux_label_version
            ),
        ]);
    }
    let signature = b.treefile.sign_key.as_ref();
    let mut hash_inputs: Vec<_> = args.iter().map(String::as_str).collect();
    hash_inputs.extend([
        "--orphan",
        "--parent=none",
        "--timestamp=1970-01-01T00:00:00Z",
    ]);
    let tree_sum = ostree(&hash_inputs)?;
    // Only reuse the actual branch tip, after verifying its recorded inputs.
    let tip = ostree(&[&repo, "refs", "--list", &b.treefile.branch])? == b.treefile.branch;
    let unchanged = tip
        && signature.is_none()
        && detached.is_empty()
        && opts.parent.is_none()
        && parent != "none"
        && opts
            .input_hash
            .as_ref()
            .is_none_or(|hash| hash == &tree_sum)
        && ostree(&[&repo, "rev-parse", &b.treefile.branch])? == parent
        && ostree(&[
            &repo,
            "show",
            "--print-metadata-key=alcard.inputhash",
            &parent,
        ])
        .is_ok_and(|value| value == format!("'{tree_sum}'"));
    let created = if unchanged {
        parent
    } else {
        args.extend([
            format!("--branch={}", b.treefile.branch),
            format!("--parent={parent}"),
            format!("--add-metadata-string=alcard.inputhash={tree_sum}"),
        ]);
        args.extend(detached);
        if let Some(key) = signature {
            args.extend([
                "--sign-type=ed25519".into(),
                format!("--sign-from-file={}", key.display()),
            ]);
        }
        ostree(&args.iter().map(String::as_str).collect::<Vec<_>>())?
    };
    if let Some(path) = &opts.commit_id {
        fs::write(path, format!("{created}\n"))?;
    }
    if let Some(path) = &opts.report {
        fs::write(
            path,
            serde_json::to_vec_pretty(
                &serde_json::json!({"commit":created,"inputhash":tree_sum,"version":b.treefile.version,"base":b.base}),
            )?,
        )?;
    }
    if !unchanged {
        touch(opts)?;
    }
    Ok(created)
}

fn touch(opts: &Options) -> Result<()> {
    if let Some(path) = &opts.touch {
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .set_modified(std::time::SystemTime::now())?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let (action, rest) = args.split_first().ok_or(crate::compose::USAGE)?;
    let mut opts = Options::parse(rest)?;
    let mut args = std::mem::take(&mut opts.positional);
    if opts.print {
        let file = args.first().ok_or("missing treefile")?;
        println!(
            "{}",
            serde_json::to_string_pretty(&manifest(Path::new(file))?)?
        );
        return Ok(());
    }
    if matches!(
        action.as_str(),
        "tree" | "install" | "rootfs" | "image" | "extensions"
    ) {
        if let Some(repo) = &opts.repo {
            args.insert(usize::min(1, args.len()), repo.clone());
        }
        if let Some(work) = &opts.work {
            args.insert(usize::min(2, args.len()), work.clone());
        }
        if let Some(dest) = &opts.outfile {
            args.push(dest.clone());
        }
    }
    if opts.download && opts.cache.is_none() {
        return Err("download-only compose needs --cachedir DIRECTORY".into());
    }
    match (action.as_str(), args.as_slice()) {
        (kind @ ("tree" | "install" | "rootfs"), [file, repo, work]) => {
            install(Path::new(file), Path::new(repo), Path::new(work), &opts)?;
            if opts.preview || opts.download {
                return Ok(());
            }
            if kind != "install" || opts.postprocess {
                postprocess(Path::new(work))?;
            }
            if kind == "install"
                && fs::read_to_string(Path::new(work).join("install-changed"))? == "1"
            {
                touch(&opts)?;
            }
            if kind == "tree" {
                println!("{}", commit(Path::new(work), &opts)?);
            }
        }
        ("image", [file, repo, work, dest]) => {
            image::compose(file, repo, work, dest, &mut opts)?;
        }
        ("postprocess", [work]) => postprocess(Path::new(work))?,
        ("commit", [work]) => println!("{}", commit(Path::new(work), &opts)?),
        ("extensions", [file, repo, name, out]) => extensions::build(
            Path::new(file),
            Path::new(repo),
            name,
            Path::new(out),
            &opts,
        )?,
        _ => return Err(crate::compose::USAGE.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
