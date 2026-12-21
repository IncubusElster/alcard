// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn distinguish_explicit_layers_from_already_satisfied_requests() {
    let requests = Requests {
        packages: [
            ("openssh", "openssh"),
            ("local", "file:digest"),
            ("base", "base=1"),
            ("ssh-client", "ssh-client"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into(),
        ..Default::default()
    };
    let base =
        "P:base\nV:1\n\nP:openssh-client-default\nV:1\np:ssh-client=1\n\nP:local\nV:1\nC:old\n";
    let installed = format!(
        "{}\nP:openssh\nV:2\n\nP:dependency\nV:1\n",
        base.replace("C:old", "C:new")
    );
    let status = requests.classify_packages(base, &installed).unwrap();
    assert_eq!(status.packages, ["local", "openssh"]);
    assert_eq!(status.inactive_requests, ["base=1", "ssh-client"]);
    assert_eq!(
        status.requested_packages,
        ["base=1", "local", "openssh", "ssh-client"]
    );
}

#[test]
fn overrides_are_exclusive_and_permissions_do_not_persist() {
    let mut r = Requests::default();
    r.packages.insert("foo".into(), "foo".into());
    r.removals.insert("foo".into());
    assert!(r.validate().is_err());
    r.removals.clear();
    r.replacements.insert("foo".into(), "foo=1".into());
    assert!(r.validate().is_err());
    r.packages.clear();
    assert!(r.validate().is_ok());
    r.force_replacefiles = true;
    let mut data = serde_json::to_value(&r).unwrap();
    assert!(data.get("force_replacefiles").is_none());
    data["force_replacefiles"] = true.into();
    assert!(
        !serde_json::from_value::<Requests>(data)
            .unwrap()
            .force_replacefiles
    );
}
