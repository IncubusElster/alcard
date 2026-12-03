// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

fn skopeo(opts: &Options, operation: &str) -> Command {
    let mut cmd = Command::new("/usr/bin/skopeo");
    cmd.arg(operation);
    for v in opts.oci.windows(2).filter(|v| v[0] == "--authfile") {
        cmd.args(v);
    }
    cmd
}

pub(super) fn compose(
    file: &str,
    repo: &str,
    work: &str,
    dest: &str,
    opts: &mut Options,
) -> Result<()> {
    let dest = match opts.image_format.as_deref() {
        Some("registry") => format!("docker://{}", dest.trim_start_matches("registry:")),
        Some("ociarchive") => format!("oci-archive:{}", dest.trim_start_matches("oci-archive:")),
        Some("oci") => format!("oci:{}", dest.trim_start_matches("oci:")),
        _ if dest.starts_with("oci:") || dest.starts_with("oci-archive:") => dest.into(),
        _ if dest.starts_with("registry:") => format!("docker://{}", &dest[9..]),
        _ => format!("oci-archive:{dest}"),
    };
    if opts.offline && dest.starts_with("docker://") {
        return Err("offline compose requires a local image destination".into());
    }
    let prior = skopeo(opts, "inspect").args(["--raw", &dest]).output()?;
    let mode = opts.initialize.as_deref().unwrap_or("query");
    if prior.status.success() && mode == "never" {
        return Err("target image already exists".into());
    }
    if !prior.status.success() && mode != "always" {
        let msg = String::from_utf8_lossy(&prior.stderr).to_ascii_lowercase();
        let missing = [
            "file not found",
            "no such file",
            "manifest unknown",
            "name unknown",
            "no descriptor found",
            "no image found",
        ]
        .iter()
        .any(|s| msg.contains(s));
        if mode != "query" && !missing {
            return Err(format!("cannot inspect target image: {msg}").into());
        }
    }
    if !prior.status.success() && mode == "query" {
        return Err(format!(
            "existing image required: {}",
            String::from_utf8_lossy(&prior.stderr)
        )
        .into());
    }
    let work = Path::new(work);
    install(Path::new(file), Path::new(repo), work, opts)?;
    if opts.preview || opts.download {
        return Ok(());
    }
    postprocess(work)?;
    let stamp = opts.touch.take();
    let rev = commit(work, opts)?;
    opts.touch = stamp;
    let mut image_options = opts.oci.clone();
    let b = load(work)?;
    if let Some(desc) = &b.treefile.rojig {
        for (label, value) in [
            ("title", &desc.name),
            (
                "description",
                desc.description.as_ref().unwrap_or(&desc.summary),
            ),
            ("licenses", &desc.license),
        ] {
            image_options.extend([
                "--label".into(),
                format!("org.opencontainers.image.{label}={value}"),
            ]);
        }
    }
    if !b.treefile.container_cmd.is_empty() {
        let mut config = serde_json::json!({});
        let existing = image_options
            .windows(2)
            .position(|v| v[0] == "--image-config");
        if let Some(i) = existing {
            config = serde_json::from_reader(fs::File::open(&image_options[i + 1])?)?;
            image_options.drain(i..=i + 1);
        }
        config["Cmd"] = serde_json::to_value(&b.treefile.container_cmd)?;
        let path = work.join("image-config.json");
        fs::write(&path, serde_json::to_vec(&config)?)?;
        image_options.extend([
            "--image-config".to_owned(),
            path.to_str().ok_or("invalid config path")?.to_owned(),
        ]);
    }
    let dir = tempfile::tempdir_in(work)?;
    let staged = format!("oci:{}:alcard", dir.path().canonicalize()?.display());
    crate::oci::export_with(repo, &rev, &staged, true, &image_options)?;
    let built = skopeo(opts, "inspect").args(["--raw", &staged]).output()?;
    if !built.status.success() {
        return Err("cannot read composed image".into());
    }
    let changed = !prior.status.success() || prior.stdout != built.stdout;
    if changed || opts.initialize.as_deref() == Some("always") {
        // skopeo writes archives in place. Stage on the destination filesystem
        // so a failing copy cannot truncate the previous bootable release.
        let mut archive = None;
        let mut target = dest.clone();
        if let Some(spec) = dest.strip_prefix("oci-archive:") {
            let (path, tag) = spec.split_once(':').unwrap_or((spec, ""));
            let path = Path::new(path);
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let dir = tempfile::tempdir_in(parent)?;
            let staged = dir.path().join("release.tar");
            target = format!("oci-archive:{}", staged.display());
            if !tag.is_empty() {
                target.push(':');
                target.push_str(tag);
            }
            archive = Some((dir, staged, path, parent));
        }
        if !skopeo(opts, "copy")
            .args([
                "--retry-times",
                &opts.retries.to_string(),
                "--preserve-digests",
                &staged,
                &target,
            ])
            .status()?
            .success()
        {
            return Err("image publication failed".into());
        }
        if let Some((_dir, staged, path, parent)) = archive {
            fs::File::open(&staged)?.sync_all()?;
            if opts.initialize.as_deref() == Some("never") {
                // Both names are on the same filesystem. Fail if another
                // publisher created the archive after our initial inspection.
                fs::hard_link(&staged, path)?;
            } else {
                fs::rename(staged, path)?;
            }
            fs::File::open(parent)?.sync_all()?;
        }
    }
    if changed {
        touch(opts)?;
    }
    Ok(())
}
