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
