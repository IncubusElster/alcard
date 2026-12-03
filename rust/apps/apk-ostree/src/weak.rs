// SPDX-License-Identifier: GPL-3.0-or-later
//! APK computes reverse weak dependencies using install_if. Ask its solver
//! whether each newly selected conditional package can actually be omitted.
use crate::backend::Result;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs,
    path::Path,
    process::Command,
};

fn command(original: &Command) -> Command {
    let mut cmd = Command::new(original.get_program());
    for (key, value) in original.get_envs() {
        if let Some(v) = value {
            cmd.env(key, v);
        } else {
            cmd.env_remove(key);
        }
    }
    cmd.env("LC_ALL", "C")
        .args(["--no-progress", "--no-pretty-print"]);
    cmd
}

#[derive(Deserialize)]
struct Candidate {
    name: String,
    version: String,
    #[serde(default, rename = "install-if")]
    conditions: Vec<String>,
}

pub fn constrain(add: &mut Command, root: &Path, recommends: bool) -> Result<BTreeSet<String>> {
    let mut excluded = BTreeSet::new();
    if !recommends {
        let args: Vec<_> = add.get_args().collect();
        let split = args
            .iter()
            .position(|a| *a == OsStr::new("add"))
            .ok_or("expected APK add")?;
        // apk add resolves the last direct request for a name, so appending
        // !foo after an explicit foo would silently discard the user's intent.
        let mut tested: BTreeSet<String> = fs::read_to_string(root.join("etc/apk/world"))?
            .lines()
            .map(|s| crate::layer::dependency_name(s).to_owned())
            .collect();
        for arg in args.iter().skip_while(|a| **a != "--").skip(1) {
            let arg = arg.to_str().ok_or("expected UTF-8 package operand")?;
            let name = if arg.ends_with(".apk") {
                crate::layer::local_name(Path::new(arg))?
            } else {
                crate::layer::dependency_name(arg).into()
            };
            tested.insert(name);
        }
        loop {
            let simulate = |negative: &BTreeSet<String>| {
                command(add)
                    .arg("--simulate")
                    .args(&args)
                    .args(negative)
                    .output()
            };
            let plan = simulate(&excluded)?;
            if !plan.status.success() {
                return Err(format!(
                    "APK dependency resolution failed: {}",
                    String::from_utf8_lossy(&plan.stderr)
                )
                .into());
            }
            let mut selected = BTreeMap::new();
            for line in std::str::from_utf8(&plan.stdout)?.lines() {
                if let Some((_, row)) = line.split_once(") Installing ") {
                    let (name, version) = row
                        .split_once(" (")
                        .ok_or("unexpected APK installation plan")?;
                    selected.insert(
                        name.to_owned(),
                        version
                            .strip_suffix(')')
                            .ok_or("invalid APK version")?
                            .to_owned(),
                    );
                }
            }
            if selected.is_empty() {
                break;
            }
            let out = command(add)
                .args(args[..split].iter().filter(|a| **a != "--simulate"))
                .args([
                    "query",
                    "--from",
                    "repositories",
                    "--all-matches",
                    "--fields",
                    "name,version,install-if",
                    "--format",
                    "json",
                    "--",
                ])
                .args(selected.keys())
                .output()?;
            if !out.status.success() {
                return Err(format!(
                    "cannot inspect APK conditional dependencies: {}",
                    String::from_utf8_lossy(&out.stderr)
                )
                .into());
            }
            let candidates: Vec<Candidate> = serde_json::from_slice(&out.stdout)?;
            let mut changed = false;
            for c in candidates {
                if c.conditions.is_empty()
                    || selected.get(&c.name) != Some(&c.version)
                    || !tested.insert(c.name.clone())
                {
                    continue;
                }
                let negative = format!("!{}", c.name);
                excluded.insert(negative.clone());
                if simulate(&excluded)?.status.success() {
                    changed = true;
                } else {
                    excluded.remove(&negative);
                }
            }
            if !changed {
                break;
            }
        }
    }
    add.args(&excluded);
    Ok(excluded)
}

pub fn run(add: &mut Command, root: &Path, recommends: bool, preview: bool) -> Result<()> {
    let excluded = constrain(add, root, recommends)?;
    if !add.status()?.success() {
        return Err("APK could not compose the requested package set".into());
    }
    if !preview && !excluded.is_empty() {
        let world = root.join("etc/apk/world");
        let keep: String = fs::read_to_string(&world)?
            .lines()
            .filter(|s| !excluded.contains(*s))
            .map(|s| format!("{s}\n"))
            .collect();
        fs::write(world, keep)?;
    }
    Ok(())
}
