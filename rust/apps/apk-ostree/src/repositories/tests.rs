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

#[test]
fn disabled_tagged_entries_follow_release_without_activation() {
    let config = "# apk-ostree disabled: @testing https://cdn.alpinelinux.org/v3.24/main # keep\n";
    assert_eq!(
        super::managed_for_release(config, "3.25.1-r3"),
        config.replace("v3.24", "v3.25")
    );
}

#[test]
fn file_repositories_are_not_copied_to_the_apk_network_cache() {
    let config="/var/repo\n@old file:///var/archive\n# apk-ostree disabled: /var/off\nhttps://example.com/main\n";
    let actual = super::local_indexes(config, "aarch64").collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            std::path::Path::new("/var/repo/aarch64/APKINDEX.tar.gz"),
            std::path::Path::new("/var/archive/aarch64/APKINDEX.tar.gz")
        ]
    );
}
