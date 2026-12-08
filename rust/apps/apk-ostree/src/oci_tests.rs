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
