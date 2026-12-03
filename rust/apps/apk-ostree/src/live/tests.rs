// SPDX-License-Identifier: GPL-3.0-or-later
use super::only_usr;

#[test]
fn live_diff_must_exclude_boot_configuration_and_modules() {
    assert!(only_usr("A    /usr/bin/jq\nM    /usr/lib/apk/db/installed"));
    for path in [
        "/usr/lib/modules/x/vmlinuz",
        "/usr/etc/profile",
        "/bin/sh",
        "/boot/kernel",
        "/var/lib/service",
    ] {
        assert!(!only_usr(&format!("M    {path}")));
    }
}
