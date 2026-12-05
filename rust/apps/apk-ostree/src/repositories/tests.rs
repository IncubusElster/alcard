// SPDX-License-Identifier: GPL-3.0-or-later
use super::managed_for_release;
#[test]
fn migrate_only_managed_urls_preserving_custom_entries_and_comments() {
    let repos="https://dl-cdn.alpinelinux.org/alpine/v3.24/main\n@project https://alcard.166-1-227-122.sslip.io/apk/v3.24/alcard/ # enabled\nhttps://other.test/alpine/v3.24/main\n";
    let new = managed_for_release(repos, "3.25.0-rc1");
    assert!(new.starts_with("https://dl-cdn.alpinelinux.org/alpine/v3.25/main\n"));
    assert!(new
        .contains("@project https://alcard.166-1-227-122.sslip.io/apk/v3.25/alcard/ # enabled\n"));
    assert!(new.ends_with("https://other.test/alpine/v3.24/main\n"));
    assert_eq!(managed_for_release(&new, "3.24.4-rc13"), repos);
    assert_eq!(managed_for_release(repos, "test"), repos);
}
