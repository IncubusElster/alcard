// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use serde_json::{Map, Value};
use std::{collections::BTreeSet, os::unix::fs::symlink, path::Component, process::Stdio};

fn merge(result: &mut Map<String, Value>, incoming: Map<String, Value>) {
    for (key, val) in incoming {
        match (result.get_mut(&key), val) {
            (Some(Value::Array(old)), Value::Array(extra)) => old.extend(extra),
            (Some(Value::Object(old)), Value::Object(extra)) => merge(old, extra),
            (_, val) => {
                result.insert(key, val);
            }
        }
    }
}

type Fields = Map<String, Value>;
fn list(v: Value) -> Vec<Value> {
    if let Value::Array(items) = v {
        items
    } else {
        vec![v]
    }
}
fn condition(expr: &str, vars: &Fields) -> Result<bool> {
    let (name, rest) = expr
        .trim()
        .split_once(char::is_whitespace)
        .ok_or("invalid condition")?;
    let (op, rhs) = rest
        .trim_start()
        .split_once(char::is_whitespace)
        .ok_or("missing comparison")?;
    let expected: Value = serde_json::from_str(rhs.trim())?;
    let actual = vars
        .get(name)
        .ok_or_else(|| format!("undefined variable {name}"))?;
    if std::mem::discriminant(actual) != std::mem::discriminant(&expected) {
        return Err("condition type mismatch".into());
    }
    match op {
        "==" => Ok(actual == &expected),
        "!=" => Ok(actual != &expected),
        _ => {
            let a = actual
                .as_u64()
                .ok_or("ordering needs nonnegative integers")?;
            let b = expected
                .as_u64()
                .ok_or("ordering needs nonnegative integers")?;
            match op {
                ">" => Ok(a > b),
                ">=" => Ok(a >= b),
                "<" => Ok(a < b),
                "<=" => Ok(a <= b),
                _ => Err("invalid condition operator".into()),
            }
        }
    }
}
fn substitute(value: &mut Value, vars: &Fields) {
    match value {
        Value::Array(a) => a.iter_mut().for_each(|v| substitute(v, vars)),
        Value::Object(o) => o.values_mut().for_each(|v| substitute(v, vars)),
        Value::String(s) => {
            for (key, v) in vars {
                let needle = ["$", "{", key, "}"].concat();
                *s = s.replace(
                    &needle,
                    &v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()),
                );
            }
        }
        _ => (),
    }
}
pub(super) fn load(file: &Path, ancestors: &mut BTreeSet<PathBuf>) -> Result<Fields> {
    read(file, ancestors, &Fields::new())
}
fn read(file: &Path, ancestors: &mut BTreeSet<PathBuf>, vars: &Fields) -> Result<Fields> {
    let file = file.canonicalize()?;
    if ancestors.len() >= 32 || !ancestors.insert(file.clone()) {
        return Err("treefile include loop or excessive depth".into());
    }
    let data = if file.extension().is_some_and(|e| e == "ks") {
        kickstart(&fs::read_to_string(&file)?)?
    } else if matches!(
        file.extension().and_then(|s| s.to_str()),
        Some("yaml" | "yml")
    ) {
        let out = Command::new("/usr/bin/yq")
            .args(["eval", "--output-format=json", "."])
            .arg(&file)
            .output()
            .map_err(|e| format!("YAML treefiles need yq-go in the compose builder: {e}"))?;
        if !out.status.success() {
            return Err("invalid YAML treefile".into());
        }
        serde_json::from_slice(&out.stdout)?
    } else {
        serde_json::from_reader(fs::File::open(&file)?)?
    };
    let dir = file.parent().unwrap();
    let mut result = expand(data, dir, vars, ancestors, 0)?;
    if result.get("edition").and_then(Value::as_str) == Some("2024")
        && dir.join("finalize.d").is_dir()
    {
        let mut hooks = Vec::new();
        for entry in fs::read_dir(dir.join("finalize.d"))? {
            let entry = entry?;
            use std::os::unix::fs::PermissionsExt;
            if entry.file_type()?.is_file() && entry.metadata()?.permissions().mode() & 0o111 != 0 {
                hooks.push(entry.path());
            }
        }
        hooks.sort();
        let values = result
            .entry("finalizers")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or("expected compose finalizers")?;
        for hook in hooks {
            let value = serde_json::to_value(hook)?;
            if !values.contains(&value) {
                values.push(value);
            }
        }
    }
    ancestors.remove(&file);
    Ok(result)
}
fn kickstart(text: &str) -> Result<Fields> {
    let mut input = Fields::new();
    let mut packages = Vec::new();
    let mut excludes = Vec::new();
    let mut includes = Vec::new();
    let mut section = false;
    for line in text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
    {
        let words: Vec<_> = line.split_whitespace().collect();
        match words.as_slice() {
            ["%include", path]
                if !section
                    && Path::new(path)
                        .components()
                        .all(|part| matches!(part, Component::Normal(_))) =>
            {
                includes.push(*path)
            }
            ["%packages"] if !section => section = true,
            ["%packages", "--exclude-weakdeps"] if !section => {
                section = true;
                input.insert("recommends".into(), false.into());
            }
            ["%end"] if section => section = false,
            [single] if section => {
                if let Some(exclude) = single.strip_prefix('-') {
                    excludes.push(exclude);
                } else {
                    packages.push(*single);
                }
            }
            _ => return Err(format!("unsupported kickstart line {line}").into()),
        }
    }
    if section {
        return Err("unterminated kickstart packages section".into());
    }
    for (key, values) in [
        ("packages", packages),
        ("exclude-packages", excludes),
        ("include", includes),
    ] {
        input.insert(key.into(), serde_json::to_value(values)?);
    }
    Ok(input)
}

fn expand(
    mut data: Fields,
    dir: &Path,
    parent: &Fields,
    ancestors: &mut BTreeSet<PathBuf>,
    depth: usize,
) -> Result<Fields> {
    if depth >= 32 {
        return Err("excessive inline include depth".into());
    }
    let mut vars: Fields = serde_json::from_value(
        data.remove("variables")
            .unwrap_or_else(|| serde_json::json!({})),
    )?;
    if vars
        .keys()
        .any(|k| !component(k) || matches!(k.as_str(), "basearch" | "releasever"))
        || vars
            .values()
            .any(|v| !(v.is_string() || v.is_boolean() || v.is_u64()))
    {
        return Err("invalid or reserved treefile variable".into());
    }
    if let Some(v) = data.remove("releasever") {
        vars.insert("releasever".into(), v);
    }
    let arch = data
        .get("arch")
        .or_else(|| data.get("basearch"))
        .cloned()
        .unwrap_or_else(|| device_arch().into());
    vars.insert("basearch".into(), arch);
    vars.extend(parent.clone());
    let arch = vars["basearch"]
        .as_str()
        .ok_or("invalid base architecture")?;
    let mut includes = data.remove("include").map(list).unwrap_or_default();
    if let Some(v) = data.remove("arch-include") {
        if let Some(inc) = v.as_object().ok_or("invalid arch-include")?.get(arch) {
            includes.extend(list(inc.clone()));
        }
    }
    if let Some(v) = data.remove("conditional-include") {
        for row in list(v) {
            let mut enabled = true;
            for cond in list(row.get("if").ok_or("missing condition")?.clone()) {
                enabled &= condition(cond.as_str().ok_or("invalid condition")?, &vars)?;
            }
            if enabled {
                includes.extend(list(
                    row.get("include")
                        .ok_or("missing conditional include")?
                        .clone(),
                ));
            }
        }
    }
    let mut result = Fields::new();
    for mut inc in includes {
        let input = match &mut inc {
            Value::String(_) => {
                substitute(&mut inc, &vars);
                read(&dir.join(inc.as_str().unwrap()), ancestors, &vars)?
            }
            Value::Object(m) => expand(std::mem::take(m), dir, &vars, ancestors, depth + 1)?,
            _ => return Err("invalid include".into()),
        };
        merge(&mut result, input);
    }
    for (k, v) in &mut data {
        if k != "postprocess" {
            substitute(v, &vars);
        }
    }
    for key in ["bootstrap-packages".into(), format!("packages-{arch}")] {
        if let Some(val) = data.remove(&key) {
            merge(
                &mut data,
                Fields::from_iter([("packages".into(), Value::Array(list(val)))]),
            );
        }
    }
    for other in ["aarch64", "x86_64"] {
        data.remove(&format!("packages-{other}"));
    }
    for key in ["check-passwd", "check-groups"] {
        if let Some(v) = data.get_mut(key).and_then(|c| c.get_mut("filename")) {
            *v = serde_json::to_value(
                dir.join(v.as_str().ok_or("expected account file")?)
                    .canonicalize()?,
            )?;
        }
    }
    for key in [
        "repositories",
        "lock",
        "postprocess-script",
        "sign-key",
        "gpg-key",
        "image-key",
        "advisories-file",
    ] {
        if let Some(v) = data.get_mut(key) {
            *v = serde_json::to_value(
                dir.join(v.as_str().ok_or("expected input path")?)
                    .canonicalize()?,
            )?;
        }
    }
    for kind in [
        "packages-local",
        "packages-local-fileoverride",
        "override-replace-local",
    ] {
        if let Some(v) = data.get_mut(kind) {
            for p in v
                .as_array_mut()
                .ok_or("expected an array of signed APK paths")?
            {
                *p = serde_json::to_value(
                    dir.join(p.as_str().ok_or("expected an APK path")?)
                        .canonicalize()?,
                )?;
            }
        }
    }
    if let Some(files) = data.get_mut("add-files") {
        for pair in files.as_array_mut().ok_or("expected add-files array")? {
            let values = pair
                .as_array_mut()
                .filter(|a| a.len() == 2)
                .ok_or("expected source and destination")?;
            values[0] = serde_json::to_value(
                dir.join(values[0].as_str().ok_or("invalid file source")?)
                    .canonicalize()?,
            )?;
        }
    }
    merge(&mut result, data);
    Ok(result)
}

pub(super) fn destination(tree: &Path, path: &Path) -> Result<PathBuf> {
    let path = path.strip_prefix("/").unwrap_or(path);
    if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("expected path inside compose root".into());
    }
    let root = tree.canonicalize()?;
    let mut parent = root.clone();
    for part in path.parent().unwrap().components() {
        parent.push(part);
        if parent.symlink_metadata().is_ok() {
            parent = parent.canonicalize()?;
        } else {
            fs::create_dir(&parent)?;
        }
        if !parent.starts_with(&root) {
            return Err("compose path leaves checkout".into());
        }
    }
    Ok(parent.join(path.file_name().ok_or("missing file name")?))
}

fn remove(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => fs::remove_file(path)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    Ok(())
}

pub(super) fn apply(t: &Treefile, tree: &Path) -> Result<()> {
    for name in &t.remove_files {
        remove(&destination(tree, name)?)?;
    }
    for (src, dest) in &t.add_files {
        let dest = destination(tree, dest)?;
        if !src.is_file() {
            return Err("expected a regular source for add-files".into());
        }
        remove(&dest)?;
        fs::copy(src, &dest)?;
    }
    if !t.documentation {
        for dir in [
            "usr/share/doc",
            "usr/share/man",
            "usr/share/info",
            "usr/share/gtk-doc",
        ] {
            remove(&destination(tree, Path::new(dir))?)?;
        }
    }
    if let Some(langs) = &t.install_langs {
        let dir = destination(tree, Path::new("usr/share/locale"))?;
        if dir.is_dir() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_str().ok_or("invalid locale name")?;
                if entry.file_type()?.is_dir()
                    && !langs.iter().any(|l| {
                        l == "*"
                            || l == name
                            || l.split_once('_').is_some_and(|(base, _)| base == name)
                    })
                {
                    remove(&entry.path())?;
                }
            }
        }
    }
    let mut runlevels = t.runlevels.clone();
    for unit in &t.units {
        runlevels
            .entry("default".into())
            .or_default()
            .push(unit.strip_suffix(".service").unwrap_or(unit).to_owned());
    }
    if let Some(level) = &t.default_target {
        let level = match level.as_str() {
            "multi-user.target" | "graphical.target" => "default",
            s => s.strip_suffix(".target").unwrap_or(s),
        };
        if !component(level) || !tree.join("etc/runlevels").join(level).is_dir() {
            return Err("missing OpenRC runlevel".into());
        }
        let file = tree.join("etc/inittab");
        let input = fs::read_to_string(&file)?;
        if !input.lines().any(|l| l.ends_with("/sbin/openrc default")) {
            return Err("cannot identify default OpenRC entry".into());
        }
        fs::write(
            file,
            input.replace("/sbin/openrc default", &format!("/sbin/openrc {level}")),
        )?;
    }
    if let Some(compat) = t.machineid_compat {
        let file = destination(tree, Path::new("etc/machine-id"))?;
        remove(&file)?;
        if compat {
            fs::write(file, b"")?;
        }
    }
    if !t.etc_group_members.is_empty() {
        let groups = fs::read_to_string(tree.join("etc/group"))?;
        for name in &t.etc_group_members {
            if !groups.lines().any(|l| l.split(':').next() == Some(name)) {
                return Err(format!("missing group {name}").into());
            }
        }
    }
    for (level, services) in &runlevels {
        if !component(level) {
            return Err("invalid OpenRC runlevel".into());
        }
        for service in services {
            if !component(service) || !tree.join("etc/init.d").join(service).is_file() {
                return Err(format!("missing OpenRC service {service}").into());
            }
            let p = destination(tree, &Path::new("etc/runlevels").join(level).join(service))?;
            let target = Path::new("../../init.d").join(service);
            if p.read_link().ok().as_ref() != Some(&target) {
                remove(&p)?;
                symlink(target, p)?;
            }
        }
    }
    if let Some(names) = &t.cliwrap_binaries {
        if names.iter().any(|s| s != "apk") {
            return Err("Alcard supports the apk shell wrapper".into());
        }
    }
    if t.cliwrap && t.cliwrap_binaries.as_ref().is_none_or(|v| !v.is_empty()) {
        crate::cli::wrapper_profile(&tree.join("etc"), true)?;
    }
    let run = |cmd: &mut Command| -> Result<()> {
        if !cmd
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .status()?
            .success()
        {
            return Err("treefile postprocessing script failed".into());
        }
        Ok(())
    };
    for script in &t.postprocess {
        run(Command::new("/usr/sbin/chroot")
            .arg(tree)
            .args(["/bin/sh", "-eu", "-c", script]))?;
    }
    if let Some(script) = &t.postprocess_script {
        run(Command::new("/usr/sbin/chroot")
            .arg(tree)
            .args(["/bin/sh", "-eu"])
            .stdin(Stdio::from(fs::File::open(script)?)))?;
    }
    Ok(())
}
