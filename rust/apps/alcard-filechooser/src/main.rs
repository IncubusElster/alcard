//! Session-activated FileChooser backend. The frontend and document portal
//! own sandbox identification, document export, and the actual grants.
mod picker;

use futures_lite::StreamExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
use zbus::{fdo, interface, message::Header, Connection, OwnedObjectPath, OwnedVariant, Variant};

const BUS: &str = "org.freedesktop.impl.portal.desktop.alcard";
const PATH: &str = "/org/freedesktop/portal/desktop";
type Options = HashMap<String, OwnedVariant>;
type Reply = (u32, Options);

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
enum Mode {
    Open,
    Directory,
    Save,
    SaveFiles,
}

#[derive(Serialize, Deserialize)]
struct Dialog {
    app: String,
    title: String,
    mode: Mode,
    multiple: bool,
    folder: Vec<u8>,
    name: String,
    files: Vec<Vec<u8>>,
}

fn component(name: &OsStr) -> bool {
    !name.is_empty()
        && name.as_bytes() != b"."
        && name.as_bytes() != b".."
        && !name.as_bytes().iter().any(|&b| b == b'/' || b == 0)
}
fn bytes_path(mut bytes: Vec<u8>) -> Option<PathBuf> {
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    (!bytes.contains(&0)).then(|| PathBuf::from(OsString::from_vec(bytes)))
}
fn uri(path: &[u8]) -> String {
    use std::fmt::Write;
    let mut uri = String::from("file://");
    for &b in path {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            uri.push(char::from(b));
        } else {
            write!(uri, "%{b:02X}").unwrap();
        }
    }
    uri
}
fn option<T: TryFrom<OwnedVariant>>(opts: &mut Options, key: &str) -> fdo::Result<Option<T>> {
    opts.remove(key)
        .map(|v| T::try_from(v).map_err(|_| fdo::Error::InvalidArgs(key.into())))
        .transpose()
}

impl Dialog {
    fn new(app: String, title: String, mut mode: Mode, mut opts: Options) -> fdo::Result<Self> {
        type Choice = (String, String, Vec<(String, String)>, String);
        if option::<Vec<Choice>>(&mut opts, "choices")?.is_some_and(|choices| !choices.is_empty()) {
            return Err(fdo::Error::NotSupported(
                "This chooser has no application-defined controls".into(),
            ));
        }
        let multiple = option::<bool>(&mut opts, "multiple")?.unwrap_or(false);
        if mode == Mode::Open && option::<bool>(&mut opts, "directory")?.unwrap_or(false) {
            mode = Mode::Directory;
        }
        let current = option::<Vec<u8>>(&mut opts, "current_file")?
            .and_then(bytes_path)
            .filter(|p| p.is_absolute());
        let folder = option::<Vec<u8>>(&mut opts, "current_folder")?
            .and_then(bytes_path)
            .or_else(|| {
                current
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_owned)
            })
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        let name = option::<String>(&mut opts, "current_name")?
            .or_else(|| current.as_deref()?.file_name()?.to_str().map(str::to_owned))
            .filter(|v| component(OsStr::new(v)))
            .unwrap_or_default();
        let files = option::<Vec<Vec<u8>>>(&mut opts, "files")?
            .unwrap_or_default()
            .into_iter()
            .map(|v| {
                bytes_path(v)
                    .filter(|p| component(p.as_os_str()))
                    .map(|p| p.into_os_string().into_vec())
                    .ok_or_else(|| fdo::Error::InvalidArgs("files requires basenames".into()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if mode == Mode::SaveFiles && files.is_empty() {
            return Err(fdo::Error::InvalidArgs("files is empty".into()));
        }
        Ok(Self {
            app,
            title,
            mode,
            multiple,
            folder: folder.into_os_string().into_vec(),
            name,
            files,
        })
    }
}

struct Request {
    cancelled: Arc<AtomicBool>,
    owner: String,
}
#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    fn close(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        if header.sender().map(|s| s.as_str()) != Some(&self.owner) {
            return Err(fdo::Error::AccessDenied("Not request owner".into()));
        }
        self.cancelled.store(true, Ordering::Release);
        Ok(())
    }
}

fn run_dialog(dialog: Dialog, cancelled: &AtomicBool) -> io::Result<Option<Vec<String>>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .ok_or_else(|| io::Error::other("No session runtime directory"))?;
    let dir = tempfile::Builder::new()
        .prefix("alcard-filechooser-")
        .tempdir_in(runtime)?;
    fs::write(dir.path().join("request"), serde_json::to_vec(&dialog)?)?;
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    let mut child = Command::new("/usr/bin/foot")
        .args([
            "--config=/etc/alcard/foot.ini",
            "--app-id=alcard-filechooser",
            "--title=Alcard FileChooser",
            "--",
        ])
        .arg(std::env::current_exe()?)
        .arg("--dialog")
        .arg(dir.path())
        .spawn()?;
    loop {
        if cancelled.load(Ordering::Acquire) {
            let _ = child.kill();
            child.wait()?;
            return Ok(None);
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                return Err(io::Error::other(format!("foot {status}")));
            }
            break;
        }
        thread::sleep(Duration::from_millis(80));
    }
    match fs::read(dir.path().join("selection")) {
        Ok(data) => {
            let paths: Vec<Vec<u8>> = serde_json::from_slice(&data)?;
            Ok(Some(paths.iter().map(|p| uri(p)).collect()))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

struct Chooser;
impl Chooser {
    async fn show(
        &self,
        conn: &Connection,
        header: &Header<'_>,
        handle: OwnedObjectPath,
        dialog: Dialog,
    ) -> fdo::Result<Reply> {
        let proxy = zbus::Proxy::new(
            conn,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .await?;
        let owner: String = proxy
            .call("GetNameOwner", &("org.freedesktop.portal.Desktop",))
            .await?;
        if header.sender().map(|s| s.as_str()) != Some(owner.as_str()) {
            return Err(fdo::Error::AccessDenied("Expected desktop portal".into()));
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        if conn
            .object_server()
            .at(
                handle.clone(),
                Request {
                    cancelled: cancelled.clone(),
                    owner,
                },
            )
            .await?
            .is_some()
        {
            return Err(fdo::Error::InvalidArgs("Request already active".into()));
        }
        let (tx, rx) = async_channel::bounded(1);
        let flag = cancelled.clone();
        thread::spawn(move || {
            let _ = tx.send_blocking(run_dialog(dialog, &flag));
        });
        let result = rx.recv().await;
        conn.object_server().remove::<Request, _>(handle).await?;
        let mut results = Options::new();
        let code = match result {
            Ok(Ok(Some(paths))) if !cancelled.load(Ordering::Acquire) => {
                results.insert("uris".into(), OwnedVariant::try_from(Variant::from(paths))?);
                0
            }
            Ok(Ok(_)) => 1,
            Ok(Err(e)) => {
                eprintln!("Alcard FileChooser: {e}");
                2
            }
            Err(_) => 2,
        };
        Ok((code, results))
    }
}

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl Chooser {
    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Options)> {
        self.show(
            conn,
            &header,
            handle,
            Dialog::new(app_id, title, Mode::Open, options)?,
        )
        .await
    }
    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Options)> {
        self.show(
            conn,
            &header,
            handle,
            Dialog::new(app_id, title, Mode::Save, options)?,
        )
        .await
    }
    #[zbus(out_args("response", "results"))]
    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        options: Options,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<(u32, Options)> {
        self.show(
            conn,
            &header,
            handle,
            Dialog::new(app_id, title, Mode::SaveFiles, options)?,
        )
        .await
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [flag, dir] = args.as_slice() {
        if flag == "--dialog" {
            return Ok(picker::run(Path::new(dir))?);
        }
    }
    if !args.is_empty() {
        return Err("Invalid FileChooser arguments".into());
    }
    zbus::block_on(async {
        let conn = zbus::connection::Builder::session()
            .name(BUS)
            .serve_at(PATH, Chooser)
            .build()
            .await?;
        let mut stream = zbus::MessageStream::from(&conn);
        while let Some(Ok(_)) = stream.next().await {}
        Ok::<_, zbus::Error>(())
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "unit_tests.rs"]
mod tests;
