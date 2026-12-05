// SPDX-License-Identifier: GPL-3.0-or-later
// Build inside the upstream workspace so the transport uses its pinned dependencies.
use ostree_ext::{gio, glib, ostree, prelude::*};

fn pull(args: &[String]) -> anyhow::Result<()> {
    let [repository, remote, revision, mode] = args else {
        anyhow::bail!("expected REPO REMOTE REVISION MODE")
    };
    let sysroot = ostree::Sysroot::new(None::<&gio::File>);
    sysroot.initialize_with_mount_namespace(gio::Cancellable::NONE)?;
    sysroot.lock()?;
    let repo = ostree::Repo::new(&gio::File::for_path(repository));
    repo.open(gio::Cancellable::NONE)?;
    let options = glib::VariantDict::new(None);
    options.insert("refs", &[revision.as_str()][..]);
    options.insert("n-network-retries", 0u32);
    options.insert("low-speed-limit-bytes", 1u32);
    options.insert("low-speed-time-seconds", 20u32);
    match mode.as_str() {
        "metadata" => {
            options.insert("flags", ostree::RepoPullFlags::COMMIT_ONLY.bits() as i32);
            options.insert("depth", -1i32);
        }
        "database" | "solver-config" => {
            options.insert("disable-static-deltas", true);
            options.insert(
                "subdir",
                if mode == "database" {
                    "/usr/lib/apk/db/installed"
                } else {
                    "/usr/etc/apk"
                },
            );
        }
        "all" => (),
        _ => anyhow::bail!("invalid pull mode"),
    }
    let progress = ostree::AsyncProgress::new();
    let start = std::time::Instant::now();
    let report = move |p: &ostree::AsyncProgress| {
        let elapsed = start.elapsed().as_millis() as u64;
        let bytes = p.uint64("bytes-transferred");
        let requested = p.uint("requested");
        let fetched = p.uint("fetched");
        println!(
            "{}",
            serde_json::json!({
                "elapsed_ms":elapsed,"bytes":bytes,"bytes_per_second":bytes.saturating_mul(1000)/elapsed.max(1),
                "outstanding_fetches":p.uint("outstanding-fetches"),"outstanding_writes":p.uint("outstanding-writes"),
                "metadata_scanned":p.uint("scanned-metadata"),"metadata_fetched":p.uint("metadata-fetched"),
                "outstanding_metadata":p.uint("outstanding-metadata-fetches"),
                "delta_parts":p.uint("total-delta-parts"),"delta_fetched":p.uint("fetched-delta-parts"),
                "delta_superblocks":p.uint("total-delta-superblocks"),"delta_bytes":p.uint64("total-delta-part-size"),
                "objects_requested":requested,"objects_fetched":fetched,
                "percent":(requested>0).then(||u64::from(fetched)*100/u64::from(requested.max(1)))
            })
        );
    };
    progress.connect_changed(report);
    repo.pull_with_options(
        remote,
        &options.to_variant(),
        Some(&progress),
        gio::Cancellable::NONE,
    )?;
    progress.finish();
    report(&progress);
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|s| s == "alcard-capabilities") {
        println!("pull-progress bounded-pull-progress");
        return Ok(());
    }
    if args.get(1).is_some_and(|s| s == "pull-progress") {
        return pull(&args[2..]);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(ostree_ext::cli::run_from_iter(std::env::args_os()))
}
