// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::os::unix::fs::symlink;

#[test]
fn include_substitution_and_kickstart_restrictions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    fs::write(
        path.join("packages.ks"),
        "%packages --exclude-weakdeps\njq\n-tcpdump\n%end\n",
    )
    .unwrap();
    fs::write(path.join("repositories"), "").unwrap();
    let release = path.join("release.json");
    fs::write(&release, r#"{"include":"packages.ks","variables":{"series":"rc"},"base":"os/base","ref":"os/test","version":"3.24.4-${series}2","repositories":"repositories"}"#).unwrap();
    let t = manifest(&release).unwrap();
    assert_eq!(t.version, "3.24.4-rc2");
    assert_eq!(t.packages, ["jq"]);
    assert_eq!(t.exclude_packages, ["tcpdump"]);
    assert!(!t.recommends);
    for line in [
        "%include ../packages.ks",
        "%include /etc/passwd",
        "%packages\njq",
    ] {
        fs::write(path.join("packages.ks"), line).unwrap();
        assert!(manifest(&release).is_err());
    }
}

#[test]
fn customization_does_not_follow_escaping_parent() {
    let root = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    symlink(external.path(), root.path().join("external")).unwrap();
    assert!(customize::destination(root.path(), Path::new("external/data")).is_err());
    assert!(!external.path().join("data").exists());
    assert!(customize::destination(root.path(), Path::new("../external")).is_err());
}

#[test]
fn typed_metadata_preserves_shape_and_quotes() {
    let json = serde_json::json!({"active":true,"notes":["l'été","\\"]});
    let encoded = crate::compose::variant(&json).unwrap();
    assert!(encoded.contains("'active': <true>"));
    assert!(encoded.contains(r#"<@av [<'l\'été'>, <'\\'>]>"#));
    assert!(crate::compose::variant(&"nul\0byte".into()).is_err());
}

#[test]
fn refreshing_a_hardlinked_kernel_layout_preserves_boot_payloads() {
    let input = tempfile::tempdir().unwrap();
    let root = input.path().join("root");
    let modules = root.join("usr/lib/modules/6.1.1-virt");
    fs::create_dir_all(&modules).unwrap();
    fs::create_dir_all(root.join("boot")).unwrap();
    for (installed, boot) in [
        ("vmlinuz", "vmlinuz-virt"),
        ("initramfs.img", "initramfs-virt"),
    ] {
        let file = root.join("boot").join(boot);
        fs::write(&file, boot).unwrap();
        fs::hard_link(file, modules.join(installed)).unwrap();
    }
    fs::write(input.path().join("repos"), "").unwrap();
    let manifest_file = input.path().join("manifest.json");
    fs::write(&manifest_file,r#"{"base":"base","ref":"tree","version":"3.24.4-r1","repositories":"repos","boot-location":"kernel-install"}"#).unwrap();
    let t = manifest(&manifest_file).unwrap();
    layout::apply(&t, &root, input.path()).unwrap();
    assert_eq!(fs::read(modules.join("vmlinuz")).unwrap(), b"vmlinuz-virt");
    assert_eq!(
        fs::read(root.join("boot/initramfs-virt")).unwrap(),
        b"initramfs-virt"
    );
}
