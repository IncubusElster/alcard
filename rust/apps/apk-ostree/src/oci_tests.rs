// SPDX-License-Identifier: GPL-3.0-or-later
use super::{component, object_components};

#[test]
fn classifies_release_payloads_without_matching_neighbours() {
    for (path, expected) in [
        ("/boot/initramfs-rpi", "initramfs"),
        ("/usr/lib/modules/abi with space/initramfs.img", "initramfs"),
        ("/usr/lib/modules/abi/kernel/foo.ko", "kernel"),
        ("/usr/bin/apk", "atomic-tools"),
        ("/usr/bin/apk-ostree", "atomic-tools"),
        ("/usr/bin/apk-helper", "programs"),
        ("/usr/libexec/apk-ostree/wrappers/apk", "atomic-tools"),
        ("/usr/lib/apk/db/installed", "release-state"),
        ("/usr/lib/apk/db-backup/foo", "libraries"),
    ] {
        assert_eq!(component(path), expected);
    }
}

#[test]
fn shared_objects_prefer_specialised_components_in_either_order() {
    let hash = "a".repeat(64);
    let entries = [
        format!("-00644 0 0 1 {hash} /usr/share/example"),
        format!("l00777 0 0 1 {hash} /usr/bin/apk -> ../target with spaces"),
        format!("-00644 0 0 1 {hash} /usr/lib/modules/abi with space/initramfs.img"),
    ];
    for lines in [
        entries.join("\n"),
        entries.into_iter().rev().collect::<Vec<_>>().join("\n"),
    ] {
        assert_eq!(
            object_components(&lines, 11).unwrap()[hash.as_str()],
            "initramfs"
        );
        assert_eq!(object_components(&lines, 3).unwrap()[hash.as_str()], "base");
    }
}

#[test]
fn registry_progress_counts_missing_compressed_blobs_and_live_writes() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let blob =
        |digest: &str, size| serde_json::json!({"digest":format!("sha256:{digest}"),"size":size});
    let manifest =
        serde_json::json!({"config":blob(&a,3),"layers":[blob(&b,12),blob(&b,12)]}).to_string();
    let blobs = dir.join("blobs/sha256");
    fs::create_dir_all(&blobs).unwrap();
    fs::write(blobs.join(&a), b"123").unwrap();
    fs::write(dir.join("oci-put-blob-old"), [0; 30]).unwrap();
    let meter = super::progress::Download::new(dir, manifest.as_bytes()).unwrap();
    assert_eq!((meter.received(), meter.total), (0, 12));
    let live = dir.join("oci-put-blob-live");
    fs::write(&live, [0; 5]).unwrap();
    assert_eq!(meter.received(), 5);
    fs::write(&live, [0; 12]).unwrap();
    fs::rename(live, blobs.join(&b)).unwrap();
    assert_eq!(meter.received(), 12);
    assert_eq!(
        super::progress::Download::new(dir, manifest.as_bytes())
            .unwrap()
            .total,
        0
    );
    assert!(super::progress::Download::new(dir, br#"{"manifests":[]}"#).is_none());
}

#[test]
fn registry_check_uses_only_a_valid_commit_annotation() {
    let commit = "ab".repeat(32);
    let manifest = serde_json::json!({"annotations":{"ostree.commit":commit}}).to_string();
    assert_eq!(
        super::advertised_commit(manifest.as_bytes())
            .unwrap()
            .as_deref(),
        Some(commit.as_str())
    );
    assert!(super::verify_advertised(manifest.as_bytes(), &commit).is_ok());
    assert!(super::verify_advertised(manifest.as_bytes(), &"cd".repeat(32)).is_err());
    assert!(super::advertised_commit(br#"{"annotations":{"ostree.commit":"stable"}}"#).is_err());
    assert!(super::advertised_commit(b"{}").unwrap().is_none());
}

#[test]
fn reuse_only_authenticated_matching_blobs_across_manifests() {
    use std::fs;
    let work = tempfile::tempdir().unwrap();
    let old = work.path().join("a".repeat(64)).join("blobs/sha256");
    let new = work.path().join("b".repeat(64));
    fs::create_dir_all(&old).unwrap();
    fs::create_dir(&new).unwrap();
    let hash = super::sha256(b"unit").unwrap();
    let raw =
        serde_json::json!({"config":{"digest":format!("sha256:{hash}"),"size":4},"layers":[]})
            .to_string();
    fs::write(old.join(&hash), b"evil").unwrap();
    super::progress::reuse(work.path(), &new, raw.as_bytes()).unwrap();
    assert_eq!(
        super::progress::Download::new(&new, raw.as_bytes())
            .unwrap()
            .total,
        4
    );
    fs::write(old.join(&hash), b"unit").unwrap();
    super::progress::reuse(work.path(), &new, raw.as_bytes()).unwrap();
    fs::remove_dir_all(&old).unwrap();
    assert_eq!(
        super::progress::Download::new(&new, raw.as_bytes())
            .unwrap()
            .total,
        0
    );
    assert_eq!(super::progress::budget(10, 100), 410);
    assert_eq!(super::progress::budget(10, u64::MAX), u64::MAX);
}

#[test]
fn bounded_helper_terminates_a_hung_group() {
    use std::{
        process::Command,
        time::{Duration, Instant},
    };
    let now = Instant::now();
    let err = crate::bounded::run(
        Command::new("/bin/sh").args(["-c", "sleep 20 & wait"]),
        Duration::from_millis(150),
        || {},
    )
    .unwrap_err();
    assert!(err.to_string().contains("timed out"));
    assert!(now.elapsed() < Duration::from_secs(4));
}
