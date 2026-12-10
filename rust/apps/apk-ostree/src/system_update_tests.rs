// SPDX-License-Identifier: GPL-3.0-or-later
use super::select;
use std::{fs, os::unix::fs::PermissionsExt};

#[test]
fn required_optional_disabled_and_legacy_adapters() {
    let dir = tempfile::tempdir().unwrap();
    let helper = dir.path().join("platform-boot");
    assert!(select(&helper, Some(true)).is_err());
    assert!(select(&helper, None).unwrap().is_none());
    for (exit, expected) in [(0, Some(true)), (77, Some(false)), (1, None)] {
        fs::write(
            &helper,
            format!("#!/bin/sh\n[ \"$1\" = applicable ] || exit 2\nexit {exit}\n"),
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(select(&helper, Some(false)).unwrap().is_none());
        assert_eq!(select(&helper, None).ok().map(|p| p.is_some()), expected);
    }
}

#[test]
fn required_platform_accepts_only_a_matching_abi() {
    let dir = tempfile::tempdir().unwrap();
    let helper = dir.path().join("platform-boot");
    for version in [1, 2] {
        fs::write(&helper, format!("#!/bin/sh\ncase $1 in applicable) exit 0;; abi-version) echo {version};; *) exit 2;; esac\n")).unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(select(&helper, Some(true)).is_ok(), version == 2);
    }
}
