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

#[test]
fn readiness_binds_serial_root_and_trial_state() {
    use super::*;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ready");
    let ready = Ready {
        deployment: Identity {
            stateroot: "primary".into(),
            checksum: "a".repeat(64),
            serial: 0,
        },
        platform: Some(serde_json::json!({"trial":"A"})),
    };
    write_state(&path, &ready).unwrap();
    let mut read: Ready = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(ready, read);
    read.deployment.serial = 1;
    assert_ne!(ready, read);
    read.deployment.serial = 0;
    read.deployment.stateroot = "other".into();
    assert_ne!(ready, read);
    read.deployment.stateroot = "primary".into();
    read.platform = None;
    assert_ne!(ready, read);
    remove_state(&path).unwrap();
    remove_state(&path).unwrap();
}
