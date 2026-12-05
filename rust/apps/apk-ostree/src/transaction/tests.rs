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

#[test]
fn channels_preserve_profile_and_enforce_release_type() {
    for profile in ["alcard-shell", "alcard-console", "alcard-base"] {
        for prefix in [
            "releases/v5",
            "releases/v5/alpine-3.25",
            "releases/v5/channels/dev",
        ] {
            let source = format!("vendor:{prefix}/{profile}");
            assert_eq!(
                channel_ref(&source, "stable").unwrap(),
                format!("vendor:releases/v5/channels/stable/{profile}")
            );
        }
    }
    assert!(channel_ref("factory:releases/v5/alcard-shell", "dev")
        .unwrap()
        .starts_with("alcard-rc:"));
    assert!(channel_ref("x:custom/alcard-shell", "stable").is_err());
    assert!(channel_ref("x:releases/v5/alcard-shell", "../dev").is_err());
    for (channel, accepted, denied) in [
        ("dev", "3.25.0-rc2", "3.25.0-r1"),
        ("stable", "3.26.0-r1", "3.25.0-rc2"),
        ("3.25", "3.25.12-r2", "3.26.0-r1"),
    ] {
        assert!(channel_accepts(channel, accepted));
        assert!(!channel_accepts(channel, denied));
        assert!(!channel_accepts(channel, "3.25.0-r0"));
    }
}
