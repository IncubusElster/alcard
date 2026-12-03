// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn source_names_cannot_escape_remote_key_directory() {
    for invalid in [
        "../key:stable",
        "r:../a",
        "r:a//b",
        "r:a:b",
        "unsigned",
        "r:-b",
        "r:a'",
    ] {
        assert!(Source::parse(invalid).is_err(), "{invalid}");
    }
    assert_eq!(
        Source::parse("trial-1:releases/v5").unwrap().branch,
        "releases/v5"
    );
}

#[test]
fn cached_offline_staging_and_flag_conflicts() {
    let args = ["--cache-only", "remote:branch", "--lock-finalization"].map(str::to_owned);
    let (op, m) = Mode::parse(&args).unwrap();
    assert_eq!(op, ["remote:branch"]);
    assert!(m.cached && m.stage && m.locked);
    for pair in [
        ["--download-only", "--stage"],
        ["--lock-finalization", "--reboot"],
        ["--preview", "--download-only"],
    ] {
        assert!(Mode::parse(&pair.map(str::to_owned)).is_err());
    }
}
