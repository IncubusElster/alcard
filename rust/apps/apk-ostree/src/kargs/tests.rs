// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn repeatable_arguments_keep_position_and_require_disambiguation() {
    let mut v = vec!["quiet".into(), "console=tty0".into(), "console=tty1".into()];
    assert!(edit(&mut v, "--delete", "console").is_err());
    edit(&mut v, "--replace", "console=tty0=tty2").unwrap();
    edit(&mut v, "--append-if-missing", "console=tty3").unwrap();
    edit(&mut v, "--delete", "console=tty1").unwrap();
    edit(&mut v, "--delete-if-present", "missing").unwrap();
    assert_eq!(v, ["quiet", "console=tty2"]);
}

#[test]
fn reject_boot_selector_and_multiple_arguments() {
    for arg in [
        "ostree=/x",
        "alcard.version=fake",
        "quiet panic=5",
        "=value",
        "foo=\n",
    ] {
        assert!(edit(&mut vec![], "--append", arg).is_err());
    }
}

#[test]
fn quoted_kernel_values_round_trip_and_do_not_hide_selectors() {
    let line = r#"quiet alcard.caption="rc with spaces" ostree=/ostree/boot.0/kernel/0"#;
    assert_eq!(tokens(line).unwrap().join(" "), line);
    assert!(editable(r#"alcard.caption="rc with spaces""#));
    assert!(!editable(r#"alcard.caption="rc ostree=/other""#));
    assert!(tokens(r#"a="unterminated"#).is_err());
}
