// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::os::unix::fs::symlink;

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

fn fixture(root: &Path, serial: u32, suffix: &str) -> String {
    let target = root
        .join("ostree/deploy/alcard/deploy")
        .join(format!("{}.{serial}", "a".repeat(64)));
    fs::create_dir_all(&target).unwrap();
    let link = format!("ostree/boot.0/alcard/kernel/{serial}");
    fs::create_dir_all(root.join(&link).parent().unwrap()).unwrap();
    symlink(target, root.join(&link)).unwrap();
    format!("bootargs{suffix}=quiet ostree=/{link}\nkernel_image{suffix}=/kernel\nramdisk_image{suffix}=/initrd\n")
}

#[test]
fn reserve_boot_and_menu_order_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let menu = fixture(dir.path(), 0, "") + &fixture(dir.path(), 1, "2");
    let mut input = inventory();
    input.deployments.reverse();
    let status = from_inventory(dir.path(), input, &menu).unwrap();
    let booted = &status.deployments[0];
    assert!(booted.booted && !booted.default);
    assert_eq!(booted.menu_entry, Some(1));
    assert!(status.deployments[1].default && status.deployments[1].pending);
}

#[test]
fn single_entry_can_coexist_with_a_staged_deployment() {
    let dir = tempfile::tempdir().unwrap();
    let mut input = inventory();
    input.deployments[0].staged = true;
    let status = from_inventory(dir.path(), input, &fixture(dir.path(), 1, "")).unwrap();
    assert_eq!(status.deployments[0].menu_entry, None);
    assert!(status.deployments[1].default && status.deployments[1].booted);
}

#[test]
fn reject_broken_menu_or_ambiguous_boot() {
    let dir = tempfile::tempdir().unwrap();
    let menu = fixture(dir.path(), 1, "");
    assert!(from_inventory(dir.path(), inventory(), "").is_err());
    assert!(from_inventory(
        dir.path(),
        inventory(),
        &menu.replace("/kernel/1", "/kernel/9")
    )
    .is_err());
    let mut input = inventory();
    input.deployments[0].booted = true;
    assert!(from_inventory(dir.path(), input, &menu).is_err());
}

#[test]
fn text_marks_the_running_checkout_and_distinguishes_its_signed_base() {
    let dir = tempfile::tempdir().unwrap();
    let menu = fixture(dir.path(), 0, "") + &fixture(dir.path(), 1, "2");
    let mut status = from_inventory(dir.path(), inventory(), &menu).unwrap();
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
    let menu = fixture(root, 0, "") + &fixture(root, 1, "2");
    let mut input = inventory();
    let mut factory = inventory().deployments.remove(0);
    factory.serial = 2;
    factory.pinned = true;
    factory.pending = false;
    factory.rollback = true;
    let path = root
        .join("ostree/deploy/alcard/deploy")
        .join(format!("{}.2", factory.checksum));
    fs::create_dir(&path).unwrap();
    symlink(path, root.join("ostree/alcard-factory")).unwrap();
    input.deployments.push(factory);
    let status = from_inventory(root, input, &menu).unwrap();
    assert!(status.reboot_required && status.deployments[1].rollback);
    assert!(status.deployments[2].factory_recovery && !status.deployments[2].rollback);
}
