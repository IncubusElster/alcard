// SPDX-License-Identifier: GPL-3.0-or-later
mod active;
mod advisories;
mod automation;
mod backend;
mod boot;
mod bounded;
mod cleanup;
mod cli;
mod compose;
mod container;
mod daemon;
mod db;
mod deployment;
mod download;
mod events;
mod initramfs;
mod kargs;
mod layer;
mod live;
mod oci;
mod offline;
mod prepared;
mod repositories;
mod system_update;
mod target;
mod transaction;
mod treefile;
mod var_seed;
mod weak;

use backend::Result;
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

fn usage() -> String {
    format!(
        "Usage: apk-ostree status|history [--json]\napk-ostree automatic|daemon\napk-ostree apply-live [--reset|--allow-replacement]\n{}\n{}\n{}\n{}\n{}",
        transaction::USAGE,
        layer::USAGE,
        db::USAGE,
        kargs::USAGE,
        compose::USAGE
    )
}

fn status(args: &[String]) -> Result<()> {
    let mut status = deployment::read_status()?;
    let mut json = false;
    let mut path = None;
    let mut advisory = false;
    let mut verbose = false;
    let mut exit77 = false;
    let pending = status.prepared.is_some() || status.deployments.iter().any(|d| d.pending);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--jsonpath" | "-J" => {
                path = Some(args.next().ok_or("missing JSONPath")?.as_str());
                json = true;
            }
            s if s.starts_with("--jsonpath=") => {
                path = Some(&s[11..]);
                json = true;
            }
            "--advisories" | "-a" => advisory = true,
            "--json" => json = true,
            "--booted" | "-b" => status.deployments.retain(|d| d.booted),
            "--pending-exit-77" => exit77 = true,
            "--verbose" | "-v" => verbose = true,
            _ => {
                return Err(
                    "expected status [--json] [--booted] [--verbose] [--pending-exit-77]".into(),
                )
            }
        }
    }
    status.load_details()?;
    if status.busy() {
        status.transaction = daemon::active_summary();
    }
    let mut out = io::stdout().lock();
    if json {
        let mut value = status.json()?;
        if verbose {
            for (entry, d) in value["deployments"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(&status.deployments)
            {
                let source = transaction::origin(d)?;
                if let Some((url, description)) = transaction::origin_label(&source)? {
                    entry["custom_origin"] =
                        serde_json::json!({"url":url,"description":description});
                }
                if entry.get("custom_origin").is_none() {
                    if let Ok(raw) = backend::repo(&[
                        "cat",
                        &d.checksum,
                        "/usr/lib/apk-ostree/origin-label.json",
                    ]) {
                        entry["custom_origin"] = serde_json::from_str(&raw)?;
                    }
                }
                entry["origin"] = source.into();
                entry["requests"] = serde_json::to_value(layer::Requests::load(d)?)?;
            }
        }
        if advisory {
            for (entry, d) in value["deployments"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(&status.deployments)
            {
                entry["advisories"] = advisories::report(backend::SYSTEM_REPO, &d.checksum)?;
            }
        }
        if let Some(expression) = path {
            let path = serde_json_path::JsonPath::parse(expression)?;
            serde_json::to_writer(&mut out, &path.query(&value).all())?;
        } else {
            serde_json::to_writer(&mut out, &value)?;
        }
        writeln!(out)?;
    } else {
        status.print(&mut out)?;
        if advisory {
            for d in &status.deployments {
                let report = advisories::report(backend::SYSTEM_REPO, &d.checksum)?;
                writeln!(out, "{}", report)?;
            }
        }
        if verbose {
            for d in &status.deployments {
                writeln!(out, "Deployment {}.{}", d.checksum, d.serial)?;
                writeln!(
                    out,
                    "  Base signature and branch: {}",
                    if d.base_signature_verified {
                        "verified"
                    } else {
                        "unverified"
                    }
                )?;
                let requests = layer::Requests::load(d)?;
                requests.print_details(&mut out)?;
            }
        }
    }
    if exit77 && pending {
        return Err(transaction::Unchanged.into());
    }
    Ok(())
}

fn main() -> ExitCode {
    events::init();
    let args: std::result::Result<Vec<_>, _> =
        env::args_os().skip(1).map(|s| s.into_string()).collect();
    let Ok(args) = args else {
        eprintln!("apk-ostree: expected UTF-8 arguments");
        return ExitCode::from(2);
    };
    let global = match cli::Global::parse(args) {
        Ok(global) => global,
        Err(e) => {
            eprintln!("apk-ostree: {e}");
            return ExitCode::from(2);
        }
    };
    if global.help {
        println!("{}", cli::help(&global.args));
        return ExitCode::SUCCESS;
    }
    if global.version {
        println!("apk-ostree {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let Some((cmd, args)) = global.args.split_first() else {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    };
    let (cmd, args) = if cmd == "ex" {
        match args.split_first() {
            Some((sub, rest))
                if matches!(
                    sub.as_str(),
                    "rebuild"
                        | "history"
                        | "apply-live"
                        | "livefs"
                        | "initramfs-etc"
                        | "deploy-from-self"
                ) =>
            {
                (sub, rest)
            }
            _ => {
                eprintln!("{}", usage());
                return ExitCode::from(2);
            }
        }
    } else {
        (cmd, args)
    };
    let cmd = match cmd.as_str() {
        "pkg-add" => "install",
        "pkg-remove" | "remove" => "uninstall",
        "makecache" => "refresh-md",
        "start-daemon" => "daemon",
        "rpm" | "rpmdb" | "apkdb" => "db",
        "unlock" => "usroverlay",
        "livefs" => "apply-live",
        c => c,
    };
    if let Err(e) = global.configure(cmd, args) {
        eprintln!("apk-ostree: {e}");
        return ExitCode::FAILURE;
    }
    let read_only = match cmd {
        "repos" => args.first().is_some_and(|s| s == "list"),
        "initramfs" | "initramfs-etc" => args.is_empty(),
        "kargs" => {
            args.is_empty()
                || (args.len() == 2 && args[0] == "--deploy-index")
                || (args.len() == 1 && args[0].starts_with("--deploy-index="))
        }
        "reload" => true,
        _ => false,
    };
    if !read_only
        && daemon::supported(cmd)
        && !cli::offline()
        && !container::in_build()
        && unsafe { libc::geteuid() } != 0
    {
        return daemon::cli_transaction(cmd, args).unwrap_or_else(|error| {
            eprintln!("apk-ostree: {error}");
            ExitCode::FAILURE
        });
    }
    let result = match cmd {
        c if cli::offline()
            && !offline::worker()
            && !matches!(c, "status" | "db" | "history" | "boot-config" | "rollback") =>
        {
            offline::enter(c, args)
        }
        "rollback" if cli::offline() => deployment::offline_rollback(args),
        "status" => status(args),
        "reload" if args.is_empty() => automation::reload(),
        "daemon" if args.is_empty() => daemon::serve(),
        "history" => automation::history(args),
        "target" => target::query(args),
        "repos" => repositories::run(args),
        "countme" if args.is_empty() => automation::countme(),
        "automatic" if args.is_empty() => automation::automatic(),
        "system-update" => transaction::run(cmd, args),
        "finish-platform-boot"
            if args.is_empty() && !cli::offline() && unsafe { libc::geteuid() } == 0 =>
        {
            system_update::finish()
        }
        "sync-boot-repos" if args.is_empty() && unsafe { libc::geteuid() } == 0 => {
            var_seed::initialize().and_then(|_| repositories::sync_booted())
        }
        "boot-config" => kargs::boot_config(args),
        "kargs" => kargs::run(args),
        "apply-live" => live::run(args),
        "usroverlay" => live::unlock(args),
        "compose-checkout" if args.len() == 1 => {
            layer::checkout_worker(std::path::Path::new(&args[0]))
        }
        "compose" => compose::run(args),
        "deploy-from-self" => container::deploy_from_self(args),
        "install" | "uninstall" if container::in_build() => container::packages(cmd, args),
        "rebuild" | "initramfs" | "initramfs-etc" | "install" | "uninstall" | "override"
        | "reset" => layer::run(cmd, args),
        "db" | "search" | "whatprovides" | "refresh-md" => db::run(cmd, args),
        "deploy"
        | "upgrade"
        | "update"
        | "rebase"
        | "rollback"
        | "cleanup"
        | "cancel"
        | "finalize-deployment" => transaction::run(cmd, args),
        _ => {
            eprintln!("{}", usage());
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is::<transaction::Unchanged>() => ExitCode::from(77),
        Err(e) => {
            eprintln!("apk-ostree: {e}");
            ExitCode::FAILURE
        }
    }
}
