// SPDX-License-Identifier: GPL-3.0-or-later
use crate::{
    backend::{at, ostree, Result, SYSTEM_REPO},
    transaction::{checksum, Source},
};
use std::{
    collections::BTreeMap,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[path = "oci_progress.rs"]
mod progress;

fn transport(args: &[&str]) -> Result<()> {
    let helper = Path::new("/usr/libexec/apk-ostree/container");
    let mut cmd = if helper.try_exists()? {
        Command::new(helper)
    } else {
        Command::new("/usr/bin/ostree")
    };
    if !crate::bounded::run(
        cmd.arg("container").args(args),
        std::time::Duration::from_secs(3600),
        || {},
    )?
    .0
    .success()
    {
        return Err("OSTree container operation failed (on Alpine install apk-ostree-oci)".into());
    }
    Ok(())
}

pub fn valid_image(s: &str) -> bool {
    (s.strip_prefix("oci:/").is_some_and(|v| !v.is_empty())
        || s.strip_prefix("registry:").is_some_and(|v| !v.is_empty()))
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:_@/-".contains(&b))
}

pub fn cache_ref(source: &Source<'_>) -> Result<String> {
    let id = format!(
        "{}:{}@{}\n",
        source.remote,
        source.branch,
        source.image.ok_or("missing image")?
    );
    Ok(format!("apk-ostree/images/{}", sha256(id.as_bytes())?))
}

fn sha256(bytes: &[u8]) -> Result<String> {
    let mut digest = Command::new("/usr/bin/sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    digest
        .stdin
        .take()
        .ok_or("missing checksum input")?
        .write_all(bytes)?;
    let out = digest.wait_with_output()?;
    let value = std::str::from_utf8(&out.stdout)?
        .split_whitespace()
        .next()
        .filter(|v| checksum(v))
        .ok_or("invalid SHA-256 output")?;
    if !out.status.success() {
        return Err("SHA-256 failed".into());
    }
    Ok(value.into())
}

fn pinned_registry(registry: &str, digest: &str) -> Result<String> {
    let name = registry.split_once('@').map_or(registry, |(name, _)| name);
    let (prefix, tail) = name
        .rsplit_once('/')
        .ok_or("expected a registry repository path")?;
    let repository = tail.split_once(':').map_or(tail, |(name, _)| name);
    if repository.is_empty() || !checksum(digest) {
        return Err("invalid registry reference or digest".into());
    }
    Ok(format!("docker://{prefix}/{repository}@sha256:{digest}"))
}

/// Published target images identify the signed history commit in their manifest.
fn advertised_commit(raw: &[u8]) -> Result<Option<String>> {
    let manifest: serde_json::Value = serde_json::from_slice(raw)?;
    let Some(value) = manifest.pointer("/annotations/ostree.commit") else {
        return Ok(None);
    };
    let commit = value
        .as_str()
        .filter(|v| checksum(v))
        .ok_or("invalid OSTree commit annotation")?;
    Ok(Some(commit.to_owned()))
}

fn verify_advertised(raw: &[u8], imported: &str) -> Result<()> {
    if advertised_commit(raw)?.is_some_and(|rev| rev != imported) {
        return Err("registry manifest and embedded OSTree commit disagree".into());
    }
    Ok(())
}

#[path = "registry.rs"]
pub mod registry;

pub fn head(source: &Source<'_>, cached: bool) -> Result<String> {
    let key = Path::new("/etc/apk-ostree/keys").join(format!("{}.pub", source.remote));
    let cache = Path::new("/var/cache/apk-ostree/oci");
    head_at(source, cached, SYSTEM_REPO, &key, cache)
}

pub fn head_at(
    source: &Source<'_>,
    cached: bool,
    repo: &str,
    key: &Path,
    cache: &Path,
) -> Result<String> {
    import_at(source, cached, repo, key, cache, None)
}

fn import_at(
    source: &Source<'_>,
    cached: bool,
    repo: &str,
    key: &Path,
    cache: &Path,
    verified: Option<(&str, &[u8])>,
) -> Result<String> {
    let reference = match verified {
        Some((digest, _)) => format!("apk-ostree/oci/{}/{digest}", crate::cli::stateroot()),
        None => cache_ref(source)?,
    };
    if cached {
        let rev = at(repo, &["rev-parse", &reference])?;
        source.verify_at(repo, key, &rev)?;
        return Ok(rev);
    }
    std::fs::create_dir_all(cache)?;
    let image = source.image.ok_or("missing image")?;
    let receipt = cache.join(format!(
        "{}.verified",
        reference.rsplit('/').next().unwrap()
    ));
    let manifest = if image.starts_with("registry:") {
        let (digest, raw) = match verified {
            Some((digest, raw)) => (digest.to_owned(), raw.to_owned()),
            None => {
                let raw = registry_metadata(image)?;
                (sha256(&raw)?, raw)
            }
        };
        if let Ok(saved) = std::fs::read_to_string(&receipt) {
            if let Some((old, rev)) = saved.trim_end().split_once(' ') {
                if digest == old
                    && checksum(rev)
                    && at(repo, &["rev-parse", &reference]).is_ok_and(|r| r == rev)
                {
                    verify_advertised(&raw, rev)?;
                    source.verify_at(repo, key, rev)?;
                    return Ok(rev.to_owned());
                }
            }
        }
        Some((digest, raw))
    } else {
        None
    };
    // A killed worker cannot run TempDir::drop. The next locked import
    // reaps only scratch directories in this private namespace.
    if verified.is_some() {
        registry::reap_imports(cache)?;
    }
    let temp = tempfile::Builder::new()
        .prefix("import-")
        .rand_bytes(16)
        .tempdir_in(cache)?;
    let dest = temp.path().join("repo");
    let destarg = format!("--repo={}", dest.display());
    ostree(&[&destarg, "init", "--mode=bare"])?;
    ostree(&[
        &destarg,
        "remote",
        "add",
        "--no-gpg-verify",
        &format!(
            "--sign-verify=ed25519=file:{}",
            key.canonicalize()?.display()
        ),
        source.remote,
        "file:///",
    ])?;

    let local;
    let image = if let Some(registry) = image.strip_prefix("registry:") {
        // OCI blobs are content-addressed. Skopeo reuses existing blobs when
        // refreshing the tag. Only a verified embedded commit becomes a boot target.
        let digest = reference.rsplit('/').next().ok_or("invalid cache ref")?;
        let dir = cache.join(digest);
        if verified.is_some() {
            progress::reuse(
                cache,
                &dir,
                &manifest.as_ref().ok_or("missing registry manifest")?.1,
            )?;
            registry::collect(cache, Some(digest), None)?;
        }
        std::fs::create_dir_all(&dir)?;
        local = format!("oci:{}:release", dir.display());
        crate::events::phase("Downloading system content");
        let (digest, raw) = manifest.as_ref().ok_or("missing registry manifest")?;
        let progress = progress::Download::new(&dir, raw);
        if let Some(download) = &progress {
            progress::preflight(
                &dir,
                Path::new(repo.trim_start_matches("--repo=")),
                download,
            )?;
        }
        let progress = progress.filter(|_| crate::events::enabled());
        let mut last = None;
        let (status, _) = crate::bounded::run(
            Command::new("/usr/bin/skopeo").args([
                "copy",
                "--preserve-digests",
                &pinned_registry(registry, digest)?,
                &local,
            ]),
            std::time::Duration::from_secs(3600),
            || {
                if let Some(download) = progress.as_ref() {
                    let bytes = download.received();
                    if last != Some(bytes) {
                        crate::events::emit(
                            "transfer",
                            serde_json::json!({"bytes":bytes,"total_bytes":download.total}),
                        );
                        last = Some(bytes);
                    }
                }
            },
        )?;
        if let Some(download) = progress.filter(|_| status.success()) {
            crate::events::emit(
                "transfer",
                serde_json::json!({"bytes":download.total,"total_bytes":download.total}),
            );
        }
        if !status.success() {
            return Err("OCI registry download failed".into());
        }
        local.as_str()
    } else {
        image
    };
    crate::events::phase("Verifying system image");
    let image = format!("ostree-remote-image:{}:{image}", source.remote);
    transport(&["unencapsulate", &destarg, "--write-ref=imported", &image])?;
    let commit = ostree(&[&destarg, "rev-parse", "imported"])?;
    if !checksum(&commit) {
        return Err("invalid embedded OSTree commit".into());
    }
    if let Some((_, raw)) = &manifest {
        verify_advertised(raw, &commit)?;
    }
    at(
        repo,
        &[
            "pull-local",
            "--untrusted",
            dest.to_str().ok_or("invalid import path")?,
            &commit,
        ],
    )?;
    source.verify_at(repo, key, &commit)?;
    at(
        repo,
        &["refs", "--force", &format!("--create={reference}"), &commit],
    )?;
    if let Some((digest, _)) = manifest {
        let mut file = tempfile::NamedTempFile::new_in(cache)?;
        writeln!(file, "{digest} {commit}")?;
        file.persist(receipt)?;
    }
    Ok(commit)
}

// Two transport layers enclose the component layers. Base is always available.
const COMPONENTS: [&str; 8] = [
    "kernel",
    "firmware",
    "share",
    "libraries",
    "programs",
    "initramfs",
    "atomic-tools",
    "release-state",
];

fn component(path: &str) -> &'static str {
    match path {
        p if p.starts_with("/boot/initramfs-")
            || (p.starts_with("/usr/lib/modules/") && p.ends_with("/initramfs.img")) =>
        {
            "initramfs"
        }
        "/usr/bin/apk" | "/usr/bin/apk-ostree" => "atomic-tools",
        p if p.starts_with("/usr/libexec/apk-ostree/wrappers/") => "atomic-tools",
        "/usr/lib/os-release"
        | "/usr/etc/apk/world"
        | "/usr/etc/shadow"
        | "/usr/etc/shadow-"
        | "/var/log/apk.log" => "release-state",
        p if p.starts_with("/usr/lib/apk/db/") || p.starts_with("/var/cache/fontconfig/") => {
            "release-state"
        }
        p if p.starts_with("/boot/") || p.starts_with("/usr/lib/modules/") => "kernel",
        p if p.starts_with("/usr/lib/firmware/") => "firmware",
        p if p.starts_with("/usr/share/") => "share",
        p if p.starts_with("/usr/lib/") => "libraries",
        p if p.starts_with("/usr/bin/") || p.starts_with("/usr/sbin/") => "programs",
        _ => "base",
    }
}

// An OSTree object can have several paths but can only occur in one component.
fn alias_priority(group: &str) -> u8 {
    match group {
        "initramfs" => 3,
        "atomic-tools" => 2,
        "release-state" => 1,
        _ => 0,
    }
}

fn object_components(listing: &str, max: usize) -> Result<BTreeMap<&str, &'static str>> {
    let enabled = &COMPONENTS[..max.saturating_sub(3).min(COMPONENTS.len())];
    let mut mapping = BTreeMap::new();
    for line in listing.lines().filter(|line| !line.starts_with('d')) {
        let offset = line.find(" /").ok_or("missing OSTree object path")?;
        let hash = line[..offset]
            .split_ascii_whitespace()
            .nth(4)
            .filter(|hash| checksum(hash))
            .ok_or("missing OSTree object checksum")?;
        let mut path = &line[offset + 1..];
        if line.starts_with('l') {
            path = path.split_once(" -> ").map_or(path, |(name, _)| name);
        }
        let group = component(path);
        let group = if enabled.contains(&group) {
            group
        } else {
            "base"
        };
        let current = mapping.entry(hash).or_insert(group);
        if alias_priority(group) > alias_priority(current) {
            *current = group;
        }
    }
    Ok(mapping)
}

#[cfg(test)]
#[path = "oci_tests.rs"]
mod tests;

pub fn export_with(
    repository: &str,
    revision: &str,
    destination: &str,
    chunked: bool,
    options: &[String],
) -> Result<()> {
    let mut extra = Vec::new();
    let mut max = usize::MAX;
    let mut metadata_out = None;
    let mut previous_file = None;
    let mut previous_image = None;
    let mut compare = None;
    let mut architecture = None;
    let mut it = options.iter();
    while let Some(arg) = it.next() {
        let (op, value) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
        let v = value
            .or_else(|| it.next().map(String::as_str))
            .ok_or("missing OCI export option value")?;
        match op {
            "--label" | "-l" | "--authfile" | "--cmd" | "--copymeta" | "--copymeta-opt" => {
                extra.extend([op, v])
            }
            "--image-config" => extra.extend(["--config", v]),
            "--write-contentmeta-json" => metadata_out = Some(v),
            "--max-layers" => {
                max = v.parse()?;
                if max == 0 {
                    return Err("expected at least one layer".into());
                }
            }
            "--arch" => architecture = Some(v),
            "--format-version" if v == "1" => (),
            "--format-version" if v == "2" => extra.push("--tar-create-parent-dirs"),
            "--previous-build-manifest" => previous_file = Some(v),
            "--previous-build" => previous_image = Some(v),
            "--compare-with-build" => compare = Some(v),
            _ => return Err(format!("unsupported OCI export option {op}={v}").into()),
        }
    }
    if !valid_image(destination) {
        return Err("expected oci:/absolute/path:tag or registry:host/repository:tag".into());
    }
    let repo_arg = format!("--repo={}", Path::new(repository).canonicalize()?.display());
    if !revision.split('/').all(crate::transaction::component) {
        return Err("invalid source ref".into());
    }
    let commit = ostree(&[&repo_arg, "rev-parse", revision])?;
    let arch = ostree(&[&repo_arg, "cat", &commit, "/usr/etc/apk/arch"])?;
    let oci_arch = match arch.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => return Err("unsupported APK architecture".into()),
    };
    if architecture.is_some_and(|v| v != arch && v != oci_arch) {
        return Err("OCI architecture differs from the committed APK architecture".into());
    }
    if architecture.is_some() || arch != std::env::consts::ARCH {
        extra.extend(["--architecture", oci_arch]);
    }
    let mut previous = tempfile::NamedTempFile::new()?;
    if let Some(img) = previous_image {
        if previous_file.is_some() {
            return Err("choose one previous build".into());
        }
        previous.write_all(&image_manifest(img)?)?;
        previous_file = Some(previous.path().to_str().ok_or("invalid manifest path")?);
    }
    if let Some(path) = previous_file {
        extra.extend(["--previous-manifest", path]);
    }
    let mut args = vec!["encapsulate", &repo_arg, &commit, destination];
    let mut metadata = tempfile::NamedTempFile::new()?;
    let arg;
    if (chunked && max > 1) || metadata_out.is_some() {
        let listing = ostree(&[&repo_arg, "ls", "-RC", &commit, "/"])?;
        let mapping = object_components(&listing, if chunked { max } else { 1 })?;
        let mut layers = BTreeMap::new();
        for layer in mapping.values() {
            layers.insert(*layer, *layer);
        }
        serde_json::to_writer(
            &mut metadata,
            &serde_json::json!({"version":1,"layers":layers,"mapping":mapping}),
        )?;
        metadata.flush()?;
        arg = format!("--contentmeta={}", metadata.path().display());
        if let Some(path) = metadata_out {
            std::fs::copy(metadata.path(), path)?;
        }
        // The pinned encoder requires at least four bins to pack components.
        if chunked && layers.len() + 1 >= 4 && max >= 4 {
            args.push(&arg);
        }
    }
    args.extend(extra);
    transport(&args)?;
    if let Some(other) = compare {
        let a = layers(other)?;
        let b = layers(destination)?;
        let unchanged = b.keys().filter(|digest| a.contains_key(*digest)).count();
        let bytes: u64 = b
            .iter()
            .filter(|(digest, _)| !a.contains_key(*digest))
            .map(|(_, size)| *size)
            .sum();
        println!(
            "{}",
            serde_json::json!({"previous_layers":a.len(),"layers":b.len(),"reused_layers":unchanged,"new_bytes":bytes})
        );
    }
    Ok(())
}

fn registry_metadata(image: &str) -> Result<Vec<u8>> {
    crate::events::phase("Checking release metadata");
    let manifest = image_manifest(image)?;
    crate::events::emit("transfer", serde_json::json!({"bytes": manifest.len()}));
    Ok(manifest)
}

fn image_manifest(image: &str) -> Result<Vec<u8>> {
    if !valid_image(image) {
        return Err("expected an OCI or registry image".into());
    }
    let source = image
        .strip_prefix("registry:")
        .map(|s| format!("docker://{s}"))
        .unwrap_or_else(|| image.to_owned());
    // Registry input is untrusted until its digest has been authenticated.
    let (status, data) = crate::bounded::run(
        Command::new("/usr/bin/skopeo")
            .args(["inspect", "--raw", &source])
            .stdout(Stdio::piped()),
        std::time::Duration::from_secs(90),
        || {},
    )?;
    if !status.success() {
        return Err("cannot read image manifest".into());
    }
    Ok(data)
}

fn layers(image: &str) -> Result<BTreeMap<String, u64>> {
    #[derive(serde::Deserialize)]
    struct Layer {
        digest: String,
        size: u64,
    }
    #[derive(serde::Deserialize)]
    struct Manifest {
        layers: Vec<Layer>,
    }
    let m: Manifest = serde_json::from_slice(&image_manifest(image)?)?;
    Ok(m.layers.into_iter().map(|l| (l.digest, l.size)).collect())
}

/// Accept a repository revision, an Alcard rootfs, or a flattened build image.
pub fn compose(args: &[String], chunked: bool) -> Result<()> {
    let mut values = Vec::new();
    let mut options = Vec::new();
    let mut repository = None;
    let mut output = None;
    let mut rootfs = None;
    let mut image = None;
    let mut key = None;
    let mut branch = "releases/v5";
    let mut bootable = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let (op, v) = arg
            .split_once('=')
            .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
        if !op.starts_with('-') {
            values.push(arg.as_str());
            continue;
        }
        if op == "--bootc" {
            bootable = true;
            continue;
        }
        let val = v
            .or_else(|| it.next().map(String::as_str))
            .ok_or("missing OCI option value")?;
        match op {
            "--repo" => repository = Some(val),
            "--rootfs" => rootfs = Some(val),
            "--from" => image = Some(val),
            "--output" => output = Some(val),
            "--sign-commit" => key = Some(val),
            "--reference" => branch = val,
            _ => options.extend([op.to_owned(), val.to_owned()]),
        }
    }
    if rootfs.is_none() && image.is_none() {
        if let Some(repo) = repository {
            values.insert(0, repo);
        }
        if let Some(out) = output {
            values.push(out);
        }
        let [repo, rev, out] = values.as_slice() else {
            return Err(crate::compose::USAGE.into());
        };
        if bootable {
            validate_bootable(repo, rev)?;
            options.extend(["--label".into(), "org.alcard.bootable=1".into()]);
        }
        return export_with(repo, rev, out, chunked, &options);
    }
    if !chunked
        || rootfs.is_some() == image.is_some()
        || !values.is_empty()
        || !branch.split('/').all(crate::transaction::component)
    {
        return Err("choose one source rootfs or OCI image and a valid output branch".into());
    }
    let output = output.ok_or("missing OCI output")?;
    let work = tempfile::tempdir()?;
    let checkout = if let Some(p) = rootfs {
        let root = Path::new(p).canonicalize()?;
        if root == Path::new("/") || !root.join("usr/lib/os-release").is_file() {
            return Err("expected an Alcard rootfs directory".into());
        }
        let copy = work.path().join("root");
        if !Command::new("/bin/cp")
            .args(["-a", "--reflink=auto", "--one-file-system"])
            .arg(root)
            .arg(&copy)
            .status()?
            .success()
        {
            return Err("cannot copy source rootfs".into());
        }
        copy
    } else {
        let src = image.unwrap();
        if !valid_image(src) {
            return Err("expected oci: or registry: input".into());
        }
        let source = src
            .strip_prefix("registry:")
            .map(|s| format!("docker://{s}"))
            .unwrap_or_else(|| src.to_string());
        let layout = work.path().join("oci");
        let tag = format!("{}:source", layout.display());
        if !Command::new("/usr/bin/skopeo")
            .args(["copy", &source, &format!("oci:{tag}")])
            .status()?
            .success()
        {
            return Err("cannot copy source OCI image".into());
        }
        let bundle = work.path().join("bundle");
        if !Command::new("/usr/bin/umoci")
            .args(["unpack", "--image", &tag])
            .arg(&bundle)
            .status()?
            .success()
        {
            return Err("unpacking source OCI image failed".into());
        }
        bundle.join("rootfs")
    };
    // Native images may expose configuration at /etc and embed the source repo
    // for deploy-from-self. The new commit contains the flattened OS payload.
    let inside = |p: &Path| -> Result<()> {
        if !p.canonicalize()?.starts_with(&checkout) {
            return Err("source rootfs path escapes the checkout".into());
        }
        Ok(())
    };
    inside(&checkout.join("usr/lib/os-release"))?;
    if checkout.join("etc").is_dir() && !checkout.join("usr/etc").exists() {
        inside(&checkout.join("etc"))?;
        inside(&checkout.join("usr"))?;
        std::fs::rename(checkout.join("etc"), checkout.join("usr/etc"))?;
    }
    let repo = repository
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| work.path().join("repo"));
    let repoarg = format!("--repo={}", std::path::absolute(&repo)?.display());
    if !repo.join("config").exists() {
        ostree(&[&repoarg, "init", "--mode=archive"])?;
    }
    let os = std::fs::read_to_string(checkout.join("usr/lib/os-release"))?;
    let version = os
        .lines()
        .find_map(|s| s.strip_prefix("VERSION_ID="))
        .map(|s| s.trim_matches('"'))
        .filter(|s| crate::transaction::component(s))
        .ok_or("invalid release in source rootfs")?;
    let skip = work.path().join("exclude");
    let mut excluded = Vec::new();
    for relative in ["ostree/repo", "sysroot/ostree/repo"] {
        let path = checkout.join(relative);
        if path.is_dir() {
            inside(&path)?;
            // A symlinked parent is stored as a link by OSTree; only an actual
            // directory entry in the tree is eligible for its strict skip-list.
            if path.canonicalize()? == path {
                excluded.push(format!("/{relative}"));
            }
        }
    }
    std::fs::write(&skip, excluded.join("\n"))?;
    let mut commit = vec![
        repoarg.clone(),
        "commit".into(),
        format!("--branch={branch}"),
        format!("--tree=dir={}", checkout.display()),
        format!("--skip-list={}", skip.display()),
        format!("--subject=Alcard {version}"),
        format!("--add-metadata-string=version={version}"),
    ];
    if let Some(file) = key {
        commit.extend([
            "--sign-type=ed25519".into(),
            format!(
                "--sign-from-file={}",
                Path::new(file).canonicalize()?.display()
            ),
        ]);
    }
    let rev = ostree(&commit.iter().map(String::as_str).collect::<Vec<_>>())?;
    if bootable {
        validate_bootable(repo.to_str().ok_or("invalid repo path")?, &rev)?;
        options.extend(["--label".into(), "org.alcard.bootable=1".into()]);
    }
    export_with(
        repo.to_str().ok_or("invalid path")?,
        &rev,
        output,
        true,
        &options,
    )
}

fn validate_bootable(repo: &str, revision: &str) -> Result<()> {
    let repo = format!("--repo={}", Path::new(repo).canonicalize()?.display());
    let os = ostree(&[&repo, "cat", revision, "/usr/lib/os-release"])?;
    let target = crate::target::from_commit(&repo, revision)?;
    if !crate::target::os_matches(&os, target.as_ref().map_or("alcard", |t| &t.os_id)) {
        return Err("bootable OS identity differs from target".into());
    }
    let listing = ostree(&[&repo, "ls", revision, "/usr/lib/modules"])?;
    let abis: Vec<_> = listing
        .lines()
        .filter(|s| s.starts_with('d'))
        .filter_map(|s| s.split_whitespace().last())
        .filter(|p| p.starts_with("/usr/lib/modules/"))
        .collect();
    let [abi] = abis.as_slice() else {
        return Err("expected exactly one kernel ABI in bootable export".into());
    };
    for file in ["vmlinuz", "initramfs.img"] {
        ostree(&[&repo, "ls", revision, &format!("{abi}/{file}")])?;
    }
    Ok(())
}
