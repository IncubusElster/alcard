// SPDX-License-Identifier: GPL-3.0-or-later
use super::{
    bundle::{self, Bundle, SOURCES},
    card::{self, Card},
    system,
};
use std::{fs, path::Path};
use tempfile::TempDir;

const LINE: &str = "root=UUID=factory console=tty1";
const DIRECT:&str="[all]\narm_64bit=1\nkernel=vmlinuz-rpi\ninitramfs initramfs-rpi followkernel\ninclude alcard.cfg\n";
struct Fixture {
    tmp: TempDir,
    bundle: Bundle,
}
impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let bundle = build_bundle(root, 1);
        let fat = root.join("fat");
        fs::create_dir(&fat).unwrap();
        for name in [
            "boot.scr",
            "alcard-menu.img",
            "alcard-uboot.bin",
            "vmlinuz-rpi",
            "initramfs-rpi",
            "alcard.cfg",
        ] {
            fs::write(fat.join(name), b"original").unwrap();
        }
        fs::write(fat.join("alcard.cfg"), "[all]\ndtoverlay=alcard-zero-v5\n").unwrap();
        for (name, value) in [
            ("config.txt", card::FACTORY),
            ("tryboot.txt", DIRECT),
            ("config-direct.txt", DIRECT),
            ("cmdline.txt", LINE),
        ] {
            fs::write(fat.join(name), value).unwrap();
        }
        Self { tmp, bundle }
    }
    fn boot<'a>(&'a self, line: &'a str, trial: bool) -> Card<'a> {
        Card {
            fat: self.tmp.path(),
            bundle: &self.bundle,
            cmdline: line,
            trial_boot: trial,
        }
    }
}
fn build_bundle(root: &Path, version: u8) -> Bundle {
    let mut manifest = format!("board v{version}\n{}", format!("{version:x}").repeat(64));
    for (i, path) in SOURCES.iter().enumerate() {
        let p = root.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            format!("{} payload {i}", if i == 3 { 0 } else { version }),
        )
        .unwrap();
        manifest.push('\n');
        manifest.push_str(&bundle::digest(&p).unwrap());
    }
    Bundle::parse(root, &manifest).unwrap()
}
#[test]
fn two_successive_updates_preserve_factory_and_survive_interrupted_promotion() {
    let mut f = Fixture::new();
    let fat = f.tmp.path().join("fat");
    for (version, slot) in [(1, "a"), (2, "b")] {
        f.bundle = build_bundle(f.tmp.path(), version);
        let mut c = f.boot(LINE, false);
        c.fat = &fat;
        let original = fs::read(fat.join("config.txt")).unwrap();
        c.stage(u64::MAX).unwrap();
        c.stage(u64::MAX).unwrap();
        c.trial().unwrap();
        c.trial().unwrap();
        assert!(c.stage(u64::MAX).is_err() && c.confirm().is_err());
        assert_eq!(fs::read(fat.join("config.txt")).unwrap(), original);
        let args = fs::read_to_string(fat.join(format!("alcard-{slot}/cmdline.txt"))).unwrap();
        let trial = format!("{} alcard.menu={slot} alcard.boot=ostree", args.trim());
        c.cmdline = &trial;
        assert!(c.confirm().is_err());
        c.trial_boot = true;
        if version == 1 {
            fs::copy(fat.join("tryboot.txt"), fat.join("config.txt")).unwrap();
        }
        c.confirm().unwrap();
        c.confirm().unwrap();
        assert_eq!(c.active().unwrap(), slot);
        assert_eq!(fs::read_to_string(fat.join("tryboot.txt")).unwrap(), DIRECT);
        assert!(c.stage(u64::MAX).is_err());
        for name in [
            "boot.scr",
            "alcard-uboot.bin",
            "alcard-menu.img",
            "vmlinuz-rpi",
            "initramfs-rpi",
        ] {
            assert_eq!(fs::read(fat.join(name)).unwrap(), b"original");
        }
    }
}
#[test]
fn reject_untrusted_payload_foreign_boot_short_space_and_fallback() {
    let f = Fixture::new();
    let fat = f.tmp.path().join("fat");
    let mut c = f.boot(LINE, false);
    c.fat = &fat;
    assert!(c.stage(0).is_err());
    assert!(!fat.join("boot.scr.uimg").exists());
    fs::write(fat.join("boot.scr.uimg"), "custom").unwrap();
    assert!(c.stage(u64::MAX).is_err());
    fs::remove_file(fat.join("boot.scr.uimg")).unwrap();
    c.stage(u64::MAX).unwrap();
    fs::write(fat.join("tryboot.txt"), "user").unwrap();
    assert!(c.trial().is_err() && c.restore_direct().is_err());
    fs::write(fat.join("tryboot.txt"), DIRECT).unwrap();
    c.trial().unwrap();
    let args = fs::read_to_string(fat.join("alcard-a/cmdline.txt")).unwrap();
    c.trial_boot = true;
    for suffix in [
        "alcard.boot=ext4",
        "alcard.menu=b alcard.boot=ext4",
        "alcard.menu=a alcard.boot=fat",
        "alcard.menu=a alcard.boot=ext4 alcard.slot=a",
    ] {
        let line = format!("{} {suffix}", args.trim());
        let trial = Card {
            cmdline: &line,
            ..c
        };
        assert!(trial.confirm().is_err());
    }
    let line = format!("{} alcard.menu=a alcard.boot=ext4", args.trim());
    c.cmdline = &line;
    fs::write(fat.join("alcard-a/menu.img"), "corrupt").unwrap();
    assert!(c.confirm().is_err());
    assert_eq!(c.active().unwrap(), "factory");
    c.restore_direct().unwrap();
    fs::write(f.bundle.source(2), "broken").unwrap();
    c.cmdline = LINE;
    assert!(c.stage(u64::MAX).is_err());
}
#[test]
fn mailbox_requires_firmware_response_value_not_header_or_trailer() {
    assert_eq!(
        system::parse_flags("0x1c 0x80000000 0x00030064 0x4 0x80000004 0x1 0x0").unwrap(),
        1
    );
    assert!(system::parse_flags("0x1c 0x0 0x00030064 0x4 0x80000004 0x1 0x0").is_err());
}

#[test]
fn factory_copy_is_current_only_when_all_three_boot_payloads_match() {
    let f = Fixture::new();
    let fat = f.tmp.path().join("fat");
    let mut card = f.boot(LINE, false);
    card.fat = &fat;
    assert!(!card.current().unwrap());
    for (i, name) in ["alcard-uboot.bin", "boot.scr", "alcard-menu.img"]
        .iter()
        .enumerate()
    {
        fs::copy(f.bundle.source(i), card.fat.join(name)).unwrap();
    }
    assert!(card.current().unwrap());
    fs::write(card.fat.join("alcard-menu.img"), b"older menu").unwrap();
    assert!(!card.current().unwrap());
}

fn add_tree(f: &mut Fixture, revision: u8) {
    let root = f.tmp.path();
    let dir = root.join(crate::tree::DIR);
    fs::create_dir_all(dir.join("overlays")).unwrap();
    let mut index = String::new();
    for (file, payload) in [
        ("alcard.cfg", "[all]\ndtoverlay=alcard-zero-v5\n".to_owned()),
        (crate::tree::DTB, format!("dtb {revision}")),
        ("overlays/overlay_map.dtb", "map".to_owned()),
        (
            "overlays/alcard-zero-v5.dtbo",
            format!("overlay {revision}"),
        ),
    ] {
        let path = dir.join(file);
        fs::write(&path, payload).unwrap();
        index += &format!("{}  {file}\n", bundle::digest(&path).unwrap());
    }
    let path = root.join(crate::tree::INDEX);
    fs::write(&path, index).unwrap();
    // Keep the same loader for DT-only updates.
    let mut text = format!(
        "board v1 tree-sha256={}\n{}",
        bundle::digest(&path).unwrap(),
        format!("{revision:x}").repeat(64)
    );
    for p in SOURCES {
        text += &format!("\n{}", bundle::digest(&root.join(p)).unwrap());
    }
    f.bundle = Bundle::parse(root, &text).unwrap();
}

#[test]
fn dt_only_updates_verify_each_slot_and_preserve_factory_recovery() {
    let mut f = Fixture::new();
    let fat = f.tmp.path().join("fat");
    fs::write(fat.join(crate::tree::DTB), "factory tree").unwrap();
    for (rev, slot) in [(1, "a"), (2, "b")] {
        add_tree(&mut f, rev);
        let mut c = f.boot(LINE, false);
        c.fat = &fat;
        assert!(!c.current().unwrap());
        c.stage(u64::MAX).unwrap();
        let staged = fat.join(format!("alcard-{slot}"));
        fs::write(staged.join("overlays/alcard-zero-v5.dtbo"), "bad").unwrap();
        assert!(c.trial().is_err());
        assert_eq!(c.trial_slot().unwrap(), None);
        c.stage(u64::MAX).unwrap();
        c.trial().unwrap();
        let selector = fs::read_to_string(fat.join("tryboot.txt")).unwrap();
        for setting in [
            format!("device_tree=alcard-{slot}/{}", crate::tree::DTB),
            format!("overlay_prefix=alcard-{slot}/overlays/"),
            format!("include alcard-{slot}/alcard.cfg"),
        ] {
            assert!(selector.lines().any(|l| l == setting));
        }
        let args = fs::read_to_string(staged.join("cmdline.txt")).unwrap();
        let trial = format!("{} alcard.menu={slot} alcard.boot=ostree", args.trim());
        c.trial_boot = true;
        c.cmdline = &trial;
        fs::write(staged.join(crate::tree::DTB), "broken").unwrap();
        assert!(c.confirm().is_err());
        fs::write(staged.join(crate::tree::DTB), format!("dtb {rev}")).unwrap();
        c.confirm().unwrap();
        assert!(c.current().unwrap());
        assert_eq!(fs::read_to_string(fat.join("tryboot.txt")).unwrap(), DIRECT);
        assert_eq!(
            fs::read_to_string(fat.join(crate::tree::DTB)).unwrap(),
            "factory tree"
        );
    }
}

#[test]
fn rc7_trial_remains_legacy_until_a_separate_dt_trial() {
    let mut f = Fixture::new();
    let fat = f.tmp.path().join("fat");
    let mut c = f.boot(LINE, false);
    c.fat = &fat;
    c.stage(u64::MAX).unwrap();
    c.trial().unwrap();
    let legacy = fs::read_to_string(fat.join("tryboot.txt")).unwrap();
    let args = fs::read_to_string(fat.join("alcard-a/cmdline.txt")).unwrap();
    let trial = format!("{} alcard.menu=a alcard.boot=ostree", args.trim());
    add_tree(&mut f, 1);
    let mut booted = f.boot(&trial, true);
    booted.fat = &fat;
    booted.confirm().unwrap();
    assert_eq!(fs::read_to_string(fat.join("config.txt")).unwrap(), legacy);
    assert!(!booted.current().unwrap());
    booted.stage(u64::MAX).unwrap();
    booted.trial().unwrap();
    assert_eq!(booted.trial_slot().unwrap(), Some("b"));
}

#[test]
fn cancel_from_recovery_only_on_the_factory_link() {
    assert!(super::recovery_cancel(
        "cancel",
        "alcard.boot=fat ostree=/ostree/alcard-factory"
    ));
    assert!(!super::recovery_cancel(
        "stage",
        "alcard.boot=fat ostree=/ostree/alcard-factory"
    ));
    assert!(!super::recovery_cancel(
        "cancel",
        "alcard.boot=fat ostree=/ostree/other"
    ));
}

#[test]
fn trial_must_match_selected_serial_and_bundle() {
    let d = serde_json::json!({"checksum":"c","serial":2,"stateroot":"alcard"});
    let binding = serde_json::json!({"deployment":d,"platform":{"system_trial":"c b a boot\n","tryboot_armed":true}});
    assert!(super::automatic::bound(&binding, &d, "c b a boot\n"));
    let mut other = d.clone();
    other["serial"] = 1.into();
    assert!(!super::automatic::bound(&binding, &other, "c b a boot\n"));
    assert!(!super::automatic::bound(&binding, &d, "c x a boot\n"));
}

#[test]
fn reject_unknown_protocol_before_any_fat_write() {
    let fixture = Fixture::new();
    let mut manifest = format!("board protocol=999\n{}", fixture.bundle.id);
    for i in 0..4 {
        manifest.push_str(&format!(
            "\n{}",
            bundle::digest(&fixture.bundle.source(i)).unwrap()
        ));
    }
    assert!(Bundle::parse(fixture.tmp.path(), &manifest).is_err());
}

#[test]
fn firmware_readback_and_trial_receipt_must_agree() {
    use super::automatic::validate_trial;
    let c = "c".repeat(64);
    let b = "b".repeat(64);
    let mut status = serde_json::json!({"tryboot_armed":true,"fat":{"trial":"a"},"system_trial":format!("{c} {b} a boot\n")});
    assert!(validate_trial(&status, &c, &b).is_ok());
    assert!(validate_trial(&status, &b, &c).is_err());
    status["tryboot_armed"] = false.into();
    assert!(validate_trial(&status, &c, &b).is_err());
}
