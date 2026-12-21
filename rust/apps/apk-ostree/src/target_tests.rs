// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use serde_json::json;

fn descriptor() -> serde_json::Value {
    json!({"name":"board-lite","os_id":"alpine","architecture":"aarch64","board":"board-lite",
        "desktop":"shell","boot":"uboot","recovery":"fat","stateroot":"board","remote":"release",
        "key":"/etc/apk-ostree/keys/release.pub","history_url":"https://example.org/history/",
        "apk_url":"https://example.org/apk","factory_ref":"releases/lite/shell",
        "channels":{"dev":{"branch":"releases/lite/channels/dev/shell","image":"registry:example.org/lite:dev"}}})
}

#[test]
fn migrate_native_and_factory_origins_only_within_target() {
    let t = Target::parse(descriptor().to_string().as_bytes()).unwrap();
    for old in [
        "factory:releases/lite/shell",
        "release:releases/lite/alpine-3.25/shell",
        "release:releases/lite/channels/dev/shell",
    ] {
        let value = t.switch(&Source::parse(old).unwrap(), "dev").unwrap();
        assert_eq!(t.channel(&Source::parse(&value).unwrap()), Some("dev"));
    }
    for wrong in [
        "factory:releases/full/shell",
        "foreign:releases/lite/channels/dev/shell",
        "release:releases/lite/channels/dev/shell@registry:example.org/full:dev",
    ] {
        assert!(t.switch(&Source::parse(wrong).unwrap(), "dev").is_err());
    }
    assert!(t
        .switch(
            &Source::parse("factory:releases/lite/shell").unwrap(),
            "beta"
        )
        .is_err());
}

#[test]
fn malformed_descriptor_never_becomes_an_unmanaged_target() {
    let mut value = descriptor();
    value["channels"]["dev"]["branch"] = json!("releases/full/channels/dev/shell");
    assert!(Target::parse(value.to_string().as_bytes()).is_err());
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("target.json");
    assert!(Target::at(&p).unwrap().is_none());
    std::os::unix::fs::symlink("missing", &p).unwrap();
    assert!(Target::at(&p).is_err());
}

#[test]
fn explicit_factory_transport_never_falls_back_on_failure() {
    let device = Target::parse(descriptor().to_string().as_bytes()).unwrap();
    let old = Source::parse("factory:releases/lite/shell").unwrap();
    assert_eq!(
        device.factory_source(&old, "dev", "ostree").unwrap(),
        "release:releases/lite/channels/dev/shell"
    );
    assert!(device
        .factory_source(&old, "dev", "oci")
        .unwrap()
        .contains("@registry:"));
    assert!(device.factory_source(&old, "dev", "auto").is_err());
}
