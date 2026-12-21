// SPDX-License-Identifier: GPL-3.0-or-later
mod automatic;
mod bundle;
mod card;
mod system;
mod tree;
use bundle::Bundle;
use card::Card;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, ExitCode},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn check(ok: bool, msg: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(msg.to_owned().into())
    }
}
fn command(name: &str) -> Command {
    let mut cmd = Command::new(name);
    cmd.env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C");
    cmd
}
fn output(name: &str, args: &[&str]) -> Result<String> {
    let out = command(name).args(args).output()?;
    if !out.status.success() {
        return Err(format!(
            "{name}: {} ({})",
            String::from_utf8_lossy(&out.stderr).trim(),
            out.status
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().into())
}
fn property(name: &str) -> Option<Vec<u8>> {
    fs::read(Path::new("/proc/device-tree").join(name)).ok()
}
const USAGE: &str = "alcard-bootctl status [--json] | stage | trial [--reboot] | confirm | cancel | prepare-system BASE DEPLOYMENT | finish-system";
fn recovery_cancel(action: &str, line: &str) -> bool {
    action == "cancel"
        && card::token(line, "alcard.boot") == Some("fat")
        && card::token(line, "ostree") == Some("/ostree/alcard-factory")
}
fn run(args: &[String]) -> Result<()> {
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(&args[..], ["--help" | "-h"]) {
        println!("{USAGE}");
        return Ok(());
    }
    check(
        matches!(
            &args[..],
            ["status" | "stage" | "trial" | "confirm" | "cancel"]
                | ["status", "--json"]
                | ["prepare-system" | "verify-system", _, _]
                | ["finish-system"]
                | ["cancel-system", _]
                | ["trial", "--reboot"]
        ),
        USAGE,
    )?;
    let action = args[0];
    let root = unsafe { libc::geteuid() } == 0;
    if action == "status" && !root {
        if Path::new("/run/ostree-booted").exists() {
            if let Ok(out) = output(
                "/usr/bin/dbus-send",
                &[
                    "--system",
                    "--print-reply=literal",
                    "--dest=org.alcard.ApkOstree1",
                    "/org/alcard/ApkOstree1",
                    "org.alcard.ApkOstree1.BootStatus",
                ],
            ) {
                return display(&serde_json::from_str(&out)?, args.len() == 2);
            }
        }
        if let Ok(out) = output(
            "/usr/bin/doas",
            &["-n", "/usr/bin/alcard-bootctl", "status", "--json"],
        ) {
            return display(&serde_json::from_str(&out)?, args.len() == 2);
        }
    }
    if action == "finish-system" && !automatic::marker().try_exists()? {
        return Ok(());
    }
    let scratch;
    let bundle = if action == "prepare-system" {
        check(root, "System updates require administrator privileges")?;
        scratch = tempfile::tempdir_in("/run")?;
        automatic::export(args[1], scratch.path())?
    } else {
        Bundle::installed()?
    };
    let board = if output("apk", &["info", "--exists", "alcard-board-zero-v5-lite"]).is_ok() {
        "v5-lite"
    } else if output("apk", &["info", "--exists", "alcard-board-zero-v5"]).is_ok() {
        "v5"
    } else {
        "unknown"
    };
    let cmdline = fs::read_to_string("/proc/cmdline")?;
    let version = property("chosen/u-boot,version")
        .and_then(|v| String::from_utf8(v).ok())
        .map(|s| s.trim_end_matches('\0').to_owned());
    let trial_boot = property("chosen/bootloader/tryboot").as_deref() == Some(&[0, 0, 0, 1]);
    let mut status = json!({"board":board,"running":version,"trial_boot":trial_boot,"fat":null,"candidate":null});
    if board == "v5" {
        status["candidate"] = json!({"version":bundle.version,"digest":bundle.id});
    }
    if action == "status" && (!root || board != "v5") {
        return display(&status, args.len() == 2);
    }
    check(root, "Run this operation as administrator")?;
    check(
        board == "v5",
        "Boot updates require standard v5; Lite uses direct firmware boot",
    )?;
    check(
        property("compatible").is_some_and(|v| {
            v.split(|x| *x == 0)
                .any(|s| s == b"raspberrypi,0-compute-module")
        }),
        "Cardputer CM0 device tree required",
    )?;
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open("/run/alcard-bootctl.lock")?;
    lock.try_lock()
        .map_err(|_| "Another boot partition operation is running")?;
    if action != "status" && !recovery_cancel(action, &cmdline) {
        check(
            version.is_some()
                && matches!(
                    card::token(&cmdline, "alcard.boot"),
                    Some("ostree" | "ext4")
                ),
            "Boot normally through U-Boot before changing BOOT",
        )?;
    }
    system::with_fat(!matches!(action, "status" | "verify-system"), |fat| {
        let card = Card {
            fat,
            bundle: &bundle,
            cmdline: &cmdline,
            trial_boot,
        };
        match action {
            "prepare-system" => {
                if !bundle.permits_update_from(version.as_deref().unwrap_or(""))? {
                    check(
                        !automatic::marker().try_exists()?,
                        "Finish the previous system trial",
                    )?;
                    println!("Keeping the newer running U-Boot");
                    return Ok(());
                }
                automatic::prepare(&card, args[2])
            }
            "stage" => card.stage(system::free_space(fat)?),
            "trial" => card.trial(),
            "confirm" | "finish-system" => {
                check(
                    (action == "finish-system" && !trial_boot)
                        || version.as_deref() == Some(bundle.firmware_version()?),
                    "Running U-Boot version differs from the signed candidate",
                )?;
                if action == "finish-system" {
                    automatic::finish(&card)
                } else {
                    card.confirm()
                }
            }
            "cancel" | "cancel-system" => {
                if action == "cancel-system" {
                    if !automatic::marker().try_exists()? {
                        return Ok(());
                    }
                    let marker = fs::read_to_string(automatic::marker())?;
                    check(
                        marker.split_whitespace().next() == Some(args[1]),
                        "Different system trial pending",
                    )?;
                }
                if card.trial_slot()?.is_none() && !automatic::marker().try_exists()? {
                    return Err("No managed trial to cancel".into());
                }
                system::set_trial(false)?;
                card.restore_direct()?;
                if automatic::marker().try_exists()? {
                    fs::remove_file(automatic::marker())?;
                }
                Ok(())
            }
            _ => {
                status["fat"] = card.inventory()?;
                status["tryboot_armed"] = system::flags().ok().map(|flags| flags & 1 != 0).into();
                if automatic::marker().try_exists()? {
                    status["system_trial"] = fs::read_to_string(automatic::marker())?.into();
                }
                status["fat"]["update_available"] = (status["fat"]["current"] == false
                    && version
                        .as_deref()
                        .map(|v| bundle.permits_update_from(v))
                        .transpose()?
                        .unwrap_or(false))
                .into();
                Ok(())
            }
        }
    })?;
    if action == "verify-system" {
        check(
            bundle::is_digest(args[1]) && bundle::is_digest(args[2]),
            "Invalid system trial identity",
        )?;
        let manifest = output(
            "ostree",
            &[
                "--repo=/sysroot/ostree/repo",
                "cat",
                args[1],
                automatic::MANIFEST,
            ],
        )?;
        let digest = manifest
            .lines()
            .nth(1)
            .filter(|d| bundle::is_digest(d))
            .ok_or("Missing signed bundle digest")?;
        automatic::validate_trial(&status, args[2], digest)?;
        return display(&status, true);
    }
    if action == "status" {
        return display(&status, args.len() == 2);
    }
    if action == "prepare-system" && automatic::marker().try_exists()? {
        system::set_trial(true)?;
    }
    if action == "trial" {
        system::set_trial(true)?;
        if args.len() == 2 {
            output("reboot", &[])?;
        } else {
            println!("Trial armed for the next reboot. Confirm after a successful normal boot.");
        }
    } else {
        println!("{action}: OK");
    }
    Ok(())
}
fn display(s: &Value, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string(s)?);
    } else {
        let field = |v: &Value| v.as_str().unwrap_or("—").to_owned();
        println!(
            "Board: {}\nRunning U-Boot: {}\nBoot mode: {}",
            field(&s["board"]),
            field(&s["running"]),
            if s["board"] == "v5-lite" {
                "direct firmware"
            } else if s["trial_boot"] == true {
                "tryboot"
            } else {
                "normal"
            }
        );
        if !s["candidate"].is_null() {
            println!(
                "Candidate: {}\nBundle SHA256: {}",
                field(&s["candidate"]["version"]),
                field(&s["candidate"]["digest"])
            );
            if s["fat"].is_null() {
                println!("Use administrator access for the FAT inventory.");
            } else {
                let fat = &s["fat"];
                println!(
                    "Default: {}\nStaged candidate: {}\nTrial configuration: {}",
                    field(&fat["active"]),
                    fat["staged"],
                    field(&fat["trial"])
                );
                if let Some(files) = fat["files"].as_object() {
                    for (name, hash) in files {
                        println!("  {}  {name}", field(hash));
                    }
                }
            }
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("alcard-bootctl: {e}");
            ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod unit_tests;
