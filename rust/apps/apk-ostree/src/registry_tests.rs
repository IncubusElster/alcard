// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use serde_json::{json, Value};

fn image() -> Value {
    json!({"schemaVersion":2,"layers":[],"annotations":{
        "ostree.commit":"a".repeat(64),
        "org.alcairn.target":"board",
        "org.alcairn.architecture":"aarch64",
        "org.alcairn.branch":"releases/v5/channels/dev/shell",
        "org.opencontainers.image.version":"3.25.1-rc10",
        "org.alcairn.history":json!([
            {"version":"3.25.1-rc9","commit":"b".repeat(64),"digest":"c".repeat(64)},
            {"version":"3.25.1-rc2","commit":"d".repeat(64)}
        ]).to_string()
    }})
}
fn parse(image: Value) -> Result<Manifest> {
    let target = Target::parse(json!({
        "name":"board","os_id":"alpine","architecture":"aarch64","board":"v5",
        "desktop":"shell","boot":"uboot","recovery":"fat","stateroot":"board","remote":"vendor",
        "key":"/etc/apk-ostree/keys/vendor.pub","history_url":"https://example.org/history/",
        "apk_url":"https://example.org/apk","factory_ref":"releases/v5/shell",
        "channels":{"dev":{"branch":"releases/v5/channels/dev/shell","image":"registry:example.org/os:dev"}}
    }).to_string().as_bytes())?;
    let source =
        Source::parse("vendor:releases/v5/channels/dev/shell@registry:example.org/os:dev")?;
    Manifest::parse(
        serde_json::to_vec(&image)?,
        "0".repeat(64),
        &target,
        &source,
    )
}

#[test]
fn accepts_skipped_updates_but_rejects_forks_and_rewinds() {
    let m = parse(image()).unwrap();
    assert!(m.check_upgrade(&"d".repeat(64), "3.25.1-rc2", true).is_ok());
    assert!(m
        .check_upgrade(&"e".repeat(64), "3.25.1-rc2", true)
        .is_err());
    assert!(m
        .check_upgrade(&"b".repeat(64), "3.25.1-rc11", true)
        .is_err());
    assert!(m
        .check_upgrade(&"f".repeat(64), "3.25.1-rc10", false)
        .is_ok());
    assert!(m
        .check_upgrade(&"f".repeat(64), "3.25.2-rc1", false)
        .is_err());
}
#[test]
fn rejects_foreign_and_inconsistent_signed_metadata() {
    for (name, wrong) in [
        ("org.alcairn.target", "board-lite"),
        ("org.alcairn.architecture", "x86_64"),
        ("org.alcairn.branch", "releases/v5/channels/stable/shell"),
        ("org.opencontainers.image.version", "3.25.1-r1"),
        ("org.opencontainers.image.version", "3.25.1-rc8"),
        ("org.alcairn.history", "{}"),
        ("ostree.commit", "invalid"),
    ] {
        let mut m = image();
        m["annotations"][name] = json!(wrong);
        assert!(parse(m).is_err(), "{name}");
    }
}
#[test]
fn pinning_preserves_port_and_discards_mutable_tag() {
    let d = "a".repeat(64);
    assert_eq!(
        pinned_registry("host:5000/os/release:dev", &d).unwrap(),
        format!("docker://host:5000/os/release@sha256:{d}")
    );
}

#[test]
fn signed_page_boundary_is_exact_and_acyclic() {
    let mut raw = image();
    let mut page = image();
    page["annotations"]["org.alcairn.history"] =
        json!([{"version":"3.25.1-rc1","commit":"d".repeat(64)}])
            .to_string()
            .into();
    raw["annotations"]["org.opencontainers.image.version"] = "3.25.1-rc11".into();
    raw["annotations"]["ostree.commit"] = "e".repeat(64).into();
    raw["annotations"]["org.alcairn.history"] =
        json!([{"version":"3.25.1-rc10","commit":"a".repeat(64),"digest":"0".repeat(64)}])
            .to_string()
            .into();
    let mut head = parse(raw).unwrap();
    head.extend(parse(page.clone()).unwrap()).unwrap();
    assert!(head
        .check_upgrade(&"d".repeat(64), "3.25.1-rc1", true)
        .is_ok());
    assert!(head.extend(parse(page).unwrap()).is_err());
}

#[test]
fn transfer_reserves_space_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    assert!(super::super::progress::check_capacity(dir.path(), u64::MAX).is_err());
}

#[test]
fn rotation_has_separate_history_and_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("cosign.pub"), "active").unwrap();
    let (_, legacy) = trust(root, false).unwrap();
    fs::write(root.join("previous.pub"), "previous").unwrap();
    let mut policy = json!({"schema":1,"epoch":4,"active":["cosign.pub"],"history":["previous.pub"],"revoked":[]});
    fs::write(root.join("trust.json"), policy.to_string()).unwrap();
    assert_eq!(trust(root, true).unwrap().0.len(), 2);
    assert_eq!(trust(root, false).unwrap().0.len(), 1);
    assert_ne!(trust(root, false).unwrap().1, legacy);
    policy["revoked"] = json!([sha256(b"previous").unwrap()]);
    fs::write(root.join("trust.json"), policy.to_string()).unwrap();
    assert_eq!(trust(root, true).unwrap().0.len(), 1);
    policy["active"] = json!(["../cosign.pub"]);
    fs::write(root.join("trust.json"), policy.to_string()).unwrap();
    assert!(trust(root, false).is_err());
}
