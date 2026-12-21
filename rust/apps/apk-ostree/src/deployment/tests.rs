// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::{fs, os::unix::fs::symlink};

fn inventory() -> Inventory {
    // Two checkouts of the same commit. Only the serial distinguishes them.
    let deployments = (0..2)
        .map(|serial| Deployment {
            index: serial as usize,
            stateroot: "alcard".into(),
            checksum: "a".repeat(64),
            serial,
            booted: serial == 1,
            version: Some("3.24.4-rc2".into()),
            pending: serial == 0,
            rollback: false,
            pinned: false,
            factory_recovery: false,
            staged: false,
            menu_entry: None,
            default: false,
            package_status: Default::default(),
            origin: None,
            digest: String::new(),
            base_digest: String::new(),
            base_signature_verified: false,
        })
        .collect();
    Inventory { deployments }
}

#[test]
fn default_and_running_checkout_differ_only_by_serial() {
    let dir = tempfile::tempdir().unwrap();
    let status = from_inventory(dir.path(), inventory()).unwrap();
    assert!(status.deployments[0].default && status.deployments[0].pending);
    assert!(status.deployments[1].booted && status.deployments[1].rollback);
}

#[test]
fn single_entry_can_coexist_with_a_staged_deployment() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = inventory();
    input.deployments[0].staged = true;
    let status = from_inventory(dir.path(), input).unwrap();
    assert_eq!(status.deployments[0].menu_entry, None);
    assert!(status.deployments[1].default && status.deployments[1].booted);
    assert!(!status.deployments[1].rollback);
}

#[test]
fn reject_unpublished_or_ambiguous_boot() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = inventory();
    input.deployments[0].booted = true;
    assert!(from_inventory(dir.path(), input).is_err());
    let mut input = inventory();
    for d in &mut input.deployments {
        d.staged = true;
    }
    assert!(from_inventory(dir.path(), input).is_err());
}

#[test]
fn rollback_never_crosses_stateroots() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = inventory();
    input.deployments[1].stateroot = "other".into();
    let status = from_inventory(dir.path(), input).unwrap();
    assert!(!status.deployments.iter().any(|d| d.rollback));
}

#[test]
fn text_marks_the_running_checkout_and_distinguishes_its_signed_base() {
    let dir = tempfile::tempdir().unwrap();
    let mut status = from_inventory(dir.path(), inventory()).unwrap();
    status.state = "idle";
    let booted = &mut status.deployments[1];
    booted.origin = Some("trial:releases/v5/alcard-shell".into());
    booted.base_signature_verified = true;
    booted.base_digest = format!("sha256:{}", "b".repeat(64));
    booted.digest = format!("sha256:{}", booted.checksum);
    booted.package_status.packages = vec!["openssh".into()];
    let mut bytes = Vec::new();
    status.print(&mut bytes).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("State: idle\nReboot required: yes\nDeployments:\n  ostree: alcard"));
    assert!(text.contains("● ostree-image-signed: trial:releases/v5/alcard-shell"));
    assert!(text.contains("Deployment: 1 [booted]"));
    assert!(text.contains(&format!("Digest: sha256:{}", "a".repeat(64))));
    assert!(text.contains(&format!("BaseCommit: {}", "b".repeat(64))));
    assert!(text.contains("Version: 3.24.4-rc2"));
    assert!(text.contains("LayeredPackages: openssh"));
    assert!(text.contains("LayeredPackages: (none)"));
}

#[test]
fn pinned_factory_outside_the_menu_is_not_the_reserve() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut input = inventory();
    let mut factory = inventory().deployments.remove(0);
    factory.serial = 2;
    factory.index = 2;
    factory.pinned = true;
    factory.pending = false;
    factory.rollback = true;
    let path = root
        .join("ostree/deploy/alcard/deploy")
        .join(format!("{}.2", factory.checksum));
    fs::create_dir_all(&path).unwrap();
    symlink(path, root.join("ostree/alcard-factory")).unwrap();
    input.deployments.push(factory);
    let status = from_inventory(root, input).unwrap();
    assert!(status.reboot_required && status.deployments[1].rollback);
    assert!(status.deployments[2].factory_recovery && !status.deployments[2].rollback);
}

#[test]
fn selected_default_is_not_global_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = inventory();
    input.deployments[0].stateroot = "other".into();
    let status = from_inventory(dir.path(), input).unwrap();
    assert!(status.deployments[1].default);
    assert!(!status.deployments[0].default);
}

#[test]
fn reject_peer_and_search_override() {
    assert!(crate::cli::Global::parse(vec!["--peer".into()]).is_err());
    for option in ["--releasever=3.24", "--disablerepo=*", "--enablerepo=main"] {
        assert!(crate::db::run("search", &[option.into(), "musl".into()])
            .unwrap_err()
            .to_string()
            .contains("unsupported"));
    }
}

#[test]
fn apk_build_identity_matters() {
    let db = |a: &str, c: &str| {
        crate::db::parse_inventory(&format!("P:example\nV:1-r0\nA:{a}\nC:{c}\n")).unwrap()
    };
    let first = db("aarch64", "Q1a");
    assert_ne!(first, db("aarch64", "Q1b"));
    assert_ne!(first, db("x86_64", "Q1a"));
}
