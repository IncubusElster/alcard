// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[derive(Default)]
pub(super) struct Options {
    pub positional: Vec<String>,
    pub repo: Option<String>,
    pub work: Option<String>,
    pub outfile: Option<String>,
    pub cache: Option<PathBuf>,
    pub offline: bool,
    pub fresh: bool,
    pub preview: bool,
    pub print: bool,
    pub download: bool,
    pub lock: Option<PathBuf>,
    pub write_lock: Option<PathBuf>,
    pub source: Option<PathBuf>,
    pub proxy: Option<String>,
    pub parent: Option<String>,
    pub base: Option<String>,
    pub previous_version: Option<String>,
    pub input_hash: Option<String>,
    pub touch: Option<PathBuf>,
    pub commit_id: Option<PathBuf>,
    pub report: Option<PathBuf>,
    pub metadata: BTreeMap<String, serde_json::Value>,
    pub layers: Vec<PathBuf>,
    pub postprocess: bool,
    pub oci: Vec<String>,
    pub image_format: Option<String>,
    pub initialize: Option<String>,
    pub retries: u32,
    pub disable_selinux: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut o = Self::default();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let (key, v) = arg
                .split_once('=')
                .map_or((arg.as_str(), None), |(k, v)| (k, Some(v)));
            let mut value = || {
                v.or_else(|| it.next().map(String::as_str))
                    .ok_or_else(|| format!("missing value for {key}"))
            };
            match key {
                "--repo" | "-r" => o.repo = Some(value()?.into()),
                "--workdir" => o.work = Some(value()?.into()),
                "--output-dir" => o.outfile = Some(value()?.into()),
                "--cachedir" => o.cache = Some(value()?.into()),
                "--cache-only" | "--offline" => o.offline = true,
                "--force-nocache" => o.fresh = true,
                "--dry-run" => o.preview = true,
                "--print-only" => o.print = true,
                "--download-only" | "--download-only-rpms" => o.download = true,
                "--ex-lockfile" | "--lockfile" => {
                    o.lock = Some(Path::new(value()?).canonicalize()?)
                }
                "--ex-write-lockfile-to" | "--write-lockfile-to" => {
                    o.write_lock = Some(value()?.into())
                }
                "--lockfile-strict" | "--ex-lockfile-strict" | "--unified-core" => (), // Alcard always verifies the complete lock.
                "--source-root" | "--source-root-rw" | "--rootfs" => {
                    o.source = Some(Path::new(value()?).canonicalize()?)
                }
                "--proxy" => o.proxy = Some(value()?.into()),
                "--no-parent" => o.parent = Some("none".into()),
                "--parent" => o.parent = Some(value()?.into()),
                "--previous-commit" | "--base-rev" => o.base = Some(value()?.into()),
                "--previous-version" => o.previous_version = Some(value()?.into()),
                "--previous-inputhash" => o.input_hash = Some(value()?.into()),
                "--touch-if-changed" => o.touch = Some(value()?.into()),
                "--write-commitid-to" => o.commit_id = Some(value()?.into()),
                "--write-composejson-to" => o.report = Some(value()?.into()),
                "--postprocess" => o.postprocess = true,
                "--layer-repo" => o.layers.push(Path::new(value()?).canonicalize()?),
                "--add-metadata-string" => {
                    let (k, v) = value()?.split_once('=').ok_or("expected KEY=VALUE")?;
                    o.metadata.insert(k.into(), v.into());
                }
                "--add-metadata-from-json" => {
                    let m: BTreeMap<String, serde_json::Value> =
                        serde_json::from_reader(fs::File::open(value()?)?)?;
                    o.metadata.extend(m);
                }
                "--format" => {
                    let v = value()?;
                    if !matches!(v, "oci" | "ociarchive" | "registry") {
                        return Err("expected oci, ociarchive or registry".into());
                    }
                    o.image_format = Some(v.into());
                }
                "--initialize" | "-i" => o.initialize = Some("always".into()),
                "--initialize-mode" => {
                    let v = value()?;
                    if !matches!(v, "always" | "if-not-exists" | "never" | "query") {
                        return Err("invalid OCI initialization mode".into());
                    }
                    o.initialize = Some(v.into());
                }
                "--copy-retry-times" => o.retries = value()?.parse()?,
                "--disable-selinux" => o.disable_selinux = true,
                "--authfile" | "--label" | "-l" | "--image-config" | "--max-layers" => {
                    o.oci.extend([key.to_owned(), value()?.into()]);
                }
                s if s.starts_with('-') => return Err(format!("unknown compose option {s}").into()),
                _ => o.positional.push(arg.clone()),
            }
        }
        if o.offline && o.fresh {
            return Err("cannot refresh an offline cache".into());
        }
        Ok(o)
    }

    pub fn apk(&self, cmd: &mut Command) -> Result<()> {
        // APK would append a wall-clock timestamp to /var/log/apk.log in the
        // checkout, giving identical declarative inputs a different release.
        cmd.arg("--logfile=no");
        if let Some(cache) = &self.cache {
            fs::create_dir_all(cache)?;
            cmd.arg("--cache-dir")
                .arg(cache.canonicalize()?)
                .arg("--cache-packages");
        }
        if self.offline {
            cmd.arg("--no-network");
        }
        if self.fresh {
            cmd.arg("--force-refresh");
        }
        if let Some(proxy) = &self.proxy {
            cmd.env("https_proxy", proxy).env("http_proxy", proxy);
        }
        Ok(())
    }
}
