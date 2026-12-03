// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[derive(Deserialize, Serialize, Default)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Check {
    #[default]
    None,
    Previous,
    File {
        filename: PathBuf,
    },
    Data {
        entries: BTreeMap<String, serde_json::Value>,
    },
}

fn entries(text: &str, group: bool) -> Result<BTreeMap<String, Vec<u32>>> {
    let mut result = BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let parts: Vec<_> = line.split(':').collect();
        let uid = parts.get(2).ok_or("incomplete account record")?.parse()?;
        let mut ids = vec![uid];
        if !group {
            ids.push(parts.get(3).ok_or("missing account GID")?.parse()?);
        }
        if result.insert(parts[0].to_owned(), ids).is_some() {
            return Err("duplicate account".into());
        }
    }
    Ok(result)
}

impl Check {
    fn reference(&self, repo: &str, prev: &str, file: &str) -> Result<Option<String>> {
        match self {
            Self::Previous => Ok(Some(ostree(&[
                repo,
                "cat",
                prev,
                &format!("/usr/etc/{file}"),
            ])?)),
            Self::File { filename } => Ok(Some(fs::read_to_string(filename)?)),
            _ => Ok(None),
        }
    }
}

pub(super) fn check(
    t: &Treefile,
    tree: &Path,
    repo: &str,
    previous: &str,
    preserve: bool,
) -> Result<()> {
    for (file, policy, ignored) in [
        ("passwd", &t.check_passwd, &t.ignore_removed_users),
        ("group", &t.check_groups, &t.ignore_removed_groups),
    ] {
        let group = file == "group";
        let path = tree.join("etc").join(file);
        let mut data = fs::read_to_string(&path)?;
        let current = entries(&data, group)?;
        let reference = policy.reference(repo, previous, file)?;
        if preserve {
            if t.preserve_passwd {
                let records = match reference {
                    Some(s) => s,
                    None => ostree(&[repo, "cat", previous, &format!("/usr/etc/{file}")])?,
                };
                for row in records.lines() {
                    if let Some((name, _)) = row.split_once(':') {
                        if !current.contains_key(name) {
                            if !data.ends_with('\n') {
                                data.push('\n');
                            }
                            data.push_str(row);
                            data.push('\n');
                        }
                    }
                }
                fs::write(path, data)?;
            }
            continue;
        }
        let desired = if let Check::Data { entries: values } = policy {
            let mut desired = BTreeMap::new();
            for (name, v) in values {
                let ids: Vec<u32> = if v.is_number() {
                    vec![serde_json::from_value(v.clone())?]
                } else {
                    serde_json::from_value(v.clone())?
                };
                if ids.is_empty() || ids.len() > if group { 1 } else { 2 } {
                    return Err("invalid expected UID/GID".into());
                }
                desired.insert(name.clone(), ids);
            }
            desired
        } else if let Some(text) = reference {
            entries(&text, group)?
        } else {
            continue;
        };
        for (name, ids) in desired {
            match current.get(&name) {
                Some(actual) if actual.starts_with(&ids) => (),
                None if ignored.contains(&name) || ignored.iter().any(|s| s == "*") => (),
                _ => return Err(format!("unexpected or missing {file} identity: {name}").into()),
            }
        }
    }
    Ok(())
}
