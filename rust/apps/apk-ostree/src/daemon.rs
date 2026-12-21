// SPDX-License-Identifier: GPL-3.0-or-later
//! System bus interface. A worker uses exactly the same lock and transactions as the CLI.
use crate::backend::Result;
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Read},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
};
use zbus::{fdo, interface, message::Header, Connection};

const NAME: &str = "org.alcard.ApkOstree1";
const PATH: &str = "/org/alcard/ApkOstree1";
const LOG_SIZE: usize = 65536;

fn failure(e: impl std::fmt::Display) -> fdo::Error {
    fdo::Error::Failed(e.to_string())
}

async fn authorize(conn: &Connection, header: &Header<'_>) -> fdo::Result<()> {
    let sender = header
        .sender()
        .ok_or_else(|| fdo::Error::AccessDenied("missing bus sender".into()))?;
    let proxy = fdo::DBusProxy::new(conn).await?;
    let uid = proxy
        .get_connection_unix_user(sender.clone().into())
        .await?;
    if uid != 0 && !hello_admin(uid) {
        return Err(fdo::Error::AccessDenied(
            "administrator privileges required".into(),
        ));
    }
    Ok(())
}

// Hello grants the account a named, root-owned administrative rule (also on rc2).
// Check it on every mutation so removing the grant takes effect on existing buses.
fn hello_admin(uid: u32) -> bool {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let Ok(mut file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open("/etc/doas.d/alcard.conf")
    else {
        return false;
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0 && m.len() <= 128)
    {
        return false;
    }
    let mut text = String::new();
    if file.read_to_string(&mut text).is_err() {
        return false;
    }
    let Some(name) = text
        .strip_prefix("permit persist ")
        .and_then(|s| s.strip_suffix(" as root\n"))
    else {
        return false;
    };
    let Ok(passwd) = fs::read_to_string("/etc/passwd") else {
        return false;
    };
    passwd.lines().any(|line| {
        let mut cols = line.split(':');
        cols.next() == Some(name) && cols.nth(1).and_then(|id| id.parse::<u32>().ok()) == Some(uid)
    })
}

struct Worker {
    id: String,
    title: String,
    sender: String,
    child: Child,
    output: Arc<Mutex<VecDeque<u8>>>,
    readers: Vec<thread::JoinHandle<()>>,
    events: Arc<Mutex<BTreeMap<String, serde_json::Value>>>,
}

fn collect(
    mut source: impl Read + Send + 'static,
    output: Arc<Mutex<VecDeque<u8>>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n) = source.read(&mut buf) {
            if n == 0 {
                break;
            }
            let Ok(mut output) = output.lock() else {
                break;
            };
            let discard = (output.len() + n).saturating_sub(LOG_SIZE);
            output.drain(..discard);
            output.extend(&buf[..n]);
        }
    })
}

impl Worker {
    fn snapshot(&mut self) -> fdo::Result<serde_json::Value> {
        let exit = self
            .child
            .try_wait()
            .map_err(failure)?
            .map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)));
        if exit.is_some() {
            for reader in self.readers.drain(..) {
                reader
                    .join()
                    .map_err(|_| failure("cannot collect worker output"))?;
            }
        }
        let events = self.events.lock().map_err(failure)?;
        let mut output = self.output.lock().map_err(failure)?;
        Ok(
            serde_json::json!({"id":self.id,"command":self.title,"initiator":self.sender,"exit":exit,"events":&*events,"output":String::from_utf8_lossy(output.make_contiguous())}),
        )
    }
}

#[derive(Default)]
struct State {
    worker: Option<Worker>,
    finished: VecDeque<serde_json::Value>,
    clients: BTreeMap<String, String>,
    last_use: Option<std::time::Instant>,
}
#[derive(Default)]
struct Service(Arc<Mutex<State>>);
impl Service {
    fn state(&self) -> fdo::Result<std::sync::MutexGuard<'_, State>> {
        let mut state = self.0.lock().map_err(failure)?;
        state.last_use = Some(std::time::Instant::now());
        Ok(state)
    }
}

fn monitor(state: Arc<Mutex<State>>, conn: Connection, id: String) {
    thread::spawn(move || {
        let mut last = serde_json::Value::Null;
        loop {
            let snapshot = {
                let Ok(mut state) = state.lock() else { return };
                if let Some(w) = state.worker.as_mut().filter(|w| w.id == id) {
                    let Ok(s) = w.snapshot() else { return };
                    s
                } else if let Some(s) = state.finished.iter().find(|s| s["id"] == id) {
                    s.clone()
                } else {
                    return;
                }
            };
            if last != snapshot {
                let _ = zbus::block_on(conn.emit_signal(
                    None::<&str>,
                    PATH,
                    NAME,
                    "Changed",
                    &(id.as_str(), snapshot.to_string()),
                ));
                if let Some(code) = snapshot["exit"].as_i64() {
                    let _ = zbus::block_on(conn.emit_signal(
                        None::<&str>,
                        PATH,
                        NAME,
                        "Finished",
                        &(id.as_str(), code as i32),
                    ));
                    return;
                }
                last = snapshot;
            }
            thread::sleep(std::time::Duration::from_millis(100));
        }
    });
}

pub fn supported(cmd: &str) -> bool {
    matches!(
        cmd,
        "deploy"
            | "rebase"
            | "system-update"
            | "upgrade"
            | "update"
            | "rollback"
            | "cleanup"
            | "rebuild"
            | "install"
            | "uninstall"
            | "override"
            | "reset"
            | "repos"
            | "refresh-md"
            | "finalize-deployment"
            | "cancel"
            | "automatic"
            | "initramfs"
            | "initramfs-etc"
            | "apply-live"
            | "usroverlay"
            | "reload"
            | "countme"
            | "kargs"
    )
}

impl Service {
    fn spawn_transaction(
        &self,
        args: Vec<String>,
        cwd: &str,
        streams: Option<[zbus::OwnedFd; 3]>,
        conn: &Connection,
        header: &Header<'_>,
    ) -> fdo::Result<String> {
        let parsed = crate::cli::Global::parse(args.clone()).map_err(failure)?;
        if args
            .iter()
            .any(|a| a.split('=').next() == Some("--sysroot"))
            || parsed
                .selection()
                .is_some_and(|s| s != crate::cli::stateroot())
        {
            return Err(failure("transaction must target the daemon stateroot"));
        }
        let title = args.first().ok_or_else(|| failure("missing command"))?;
        if !supported(title) {
            return Err(failure("unsupported transaction"));
        }
        let mut state = self.state()?;
        if let Some(worker) = state.worker.as_mut() {
            if worker.child.try_wait().map_err(failure)?.is_none() {
                return Err(failure("another transaction is running"));
            }
            let snapshot = worker.snapshot()?;
            if state.finished.len() >= 16 {
                state.finished.pop_front();
            }
            state.finished.push_back(snapshot);
        }
        let id = fs::read_to_string("/proc/sys/kernel/random/uuid")
            .map_err(failure)?
            .trim()
            .to_owned();
        let (incoming, outgoing) = std::os::unix::net::UnixStream::pair().map_err(failure)?;
        let mut command = Command::new("/usr/bin/apk-ostree");
        command
            .args(&args)
            .current_dir(cwd)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        if let Some([input, output, error]) = streams {
            command
                .stdin(std::os::fd::OwnedFd::from(input))
                .stdout(std::os::fd::OwnedFd::from(output))
                .stderr(std::os::fd::OwnedFd::from(error));
        }
        crate::events::child_channel(&mut command, &outgoing);
        let mut child = command.spawn().map_err(failure)?;
        drop(outgoing);
        let events = Arc::new(Mutex::new(BTreeMap::new()));
        let data = events.clone();
        let receiver = thread::spawn(move || {
            for line in BufReader::new(incoming)
                .lines()
                .map_while(std::result::Result::ok)
            {
                let Ok(e) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if let Some(k) = e["kind"]
                    .as_str()
                    .filter(|k| matches!(*k, "phase" | "task" | "transfer" | "signature" | "check"))
                {
                    if let Ok(mut map) = data.lock() {
                        if k == "phase" {
                            map.remove("transfer");
                        }
                        map.insert(k.to_owned(), e["data"].clone());
                    }
                }
            }
        });
        let output = Arc::new(Mutex::new(VecDeque::new()));
        let mut readers = vec![receiver];
        if let Some(stdout) = child.stdout.take() {
            readers.push(collect(stdout, output.clone()));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(collect(stderr, output.clone()));
        }
        let sender = header
            .sender()
            .ok_or_else(|| failure("missing sender"))?
            .as_str();
        let sender = state
            .clients
            .get(sender)
            .cloned()
            .unwrap_or_else(|| sender.to_owned());
        state.worker = Some(Worker {
            sender,
            id: id.clone(),
            title: title.clone(),
            child,
            events,
            readers,
            output,
        });
        monitor(self.0.clone(), conn.clone(), id.clone());
        Ok(id)
    }
}
#[interface(name = "org.alcard.ApkOstree1")]
impl Service {
    #[zbus(signal)]
    async fn changed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: &str,
        snapshot: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn finished(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        id: &str,
        code: i32,
    ) -> zbus::Result<()>;

    fn moo(&self, utf8: bool) -> &'static str {
        if utf8 {
            "🐄"
        } else {
            "Moo!"
        }
    }

    async fn download_packages(
        &self,
        queries: Vec<String>,
        source: &str,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<Vec<zbus::OwnedFd>> {
        authorize(conn, &header).await?;
        drop(self.state()?);
        let tag = if source.is_empty() {
            None
        } else {
            Some(
                source
                    .strip_prefix("repo=")
                    .ok_or_else(|| failure("expected repo=TAG"))?,
            )
        };
        let (_dir, files) = crate::download::packages(&queries, tag, false).map_err(failure)?;
        queries
            .iter()
            .map(|q| {
                let (name, _) = crate::layer::constraint(q).map_err(failure)?;
                let fd: std::os::fd::OwnedFd =
                    fs::File::open(&files[&name]).map_err(failure)?.into();
                Ok(fd.into())
            })
            .collect()
    }

    fn register_client(&self, name: &str, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        if name.len() > 128 || !crate::transaction::component(name) {
            return Err(failure("invalid client name"));
        }
        let sender = header
            .sender()
            .ok_or_else(|| failure("no sender"))?
            .to_string();
        let mut state = self.state()?;
        if state.clients.len() >= 128 && !state.clients.contains_key(&sender) {
            return Err(failure("client limit reached"));
        }
        state.clients.insert(sender, name.to_owned());
        Ok(())
    }
    fn unregister_client(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.state()?.clients.remove(
            header
                .sender()
                .ok_or_else(|| failure("no sender"))?
                .as_str(),
        );
        Ok(())
    }

    fn query(&self, args: Vec<String>) -> fdo::Result<String> {
        drop(self.state()?);
        let Some((cmd, rest)) = args.split_first() else {
            return Err(failure("missing query"));
        };
        if args.len() > 64
            || args.iter().any(|s| s.len() > 4096)
            || !matches!(
                cmd.as_str(),
                "boot-config" | "repos" | "db" | "search" | "whatprovides" | "history" | "status"
            )
            || (cmd == "repos" && rest.first().is_none_or(|s| s != "list"))
            || rest.iter().any(|s| {
                s.starts_with('-')
                    && !matches!(
                        s.as_str(),
                        "--json"
                            | "--json-v2"
                            | "--booted"
                            | "--verbose"
                            | "--base"
                            | "--all"
                            | "--advisories"
                    )
            })
        {
            return Err(failure("unsupported query"));
        }
        let out = Command::new("/usr/bin/apk-ostree")
            .args(&args)
            .current_dir("/")
            .stdin(Stdio::null())
            .output()
            .map_err(failure)?;
        if !out.status.success() {
            return Err(failure(String::from_utf8_lossy(&out.stderr)));
        }
        String::from_utf8(out.stdout).map_err(failure)
    }

    async fn boot_status(
        &self,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<String> {
        authorize(conn, &header).await?;
        let Some(adapter) = crate::system_update::adapter().map_err(|e| failure(e.to_string()))?
        else {
            return Ok(r#"{"supported":false}"#.to_owned());
        };
        let out = Command::new(adapter)
            .arg("status")
            .current_dir("/")
            .output()
            .map_err(failure)?;
        if !out.status.success() {
            return Err(failure(String::from_utf8_lossy(&out.stderr).trim()));
        }
        String::from_utf8(out.stdout).map_err(failure)
    }

    fn status(&self) -> fdo::Result<String> {
        drop(self.state()?);
        let mut st = crate::deployment::read_status().map_err(failure)?;
        st.load_details().map_err(failure)?;
        if st.busy() {
            st.transaction =
                transaction_summary(&serde_json::from_str(&self.progress()?).map_err(failure)?);
        }
        serde_json::to_string(&st.json().map_err(failure)?).map_err(failure)
    }

    async fn start(
        &self,
        args: Vec<String>,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<String> {
        authorize(conn, &header).await?;
        self.spawn_transaction(args, "/", None, conn, &header)
    }

    async fn start_cli(
        &self,
        args: Vec<String>,
        cwd: &str,
        streams: Vec<zbus::OwnedFd>,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<String> {
        authorize(conn, &header).await?;
        let streams: [zbus::OwnedFd; 3] = streams
            .try_into()
            .map_err(|_| failure("expected three streams"))?;
        if !std::path::Path::new(cwd).is_absolute() {
            return Err(failure("expected absolute working directory"));
        }
        self.spawn_transaction(args, cwd, Some(streams), conn, &header)
    }

    fn progress(&self) -> fdo::Result<String> {
        let mut state = self.state()?;
        state
            .worker
            .as_mut()
            .map(Worker::snapshot)
            .transpose()
            .map(|s| s.unwrap_or_default().to_string())
    }
    fn progress_for(&self, id: &str) -> fdo::Result<String> {
        let mut state = self.state()?;
        if let Some(w) = state.worker.as_mut().filter(|w| w.id == id) {
            return Ok(w.snapshot()?.to_string());
        }
        state
            .finished
            .iter()
            .find(|s| s["id"] == id)
            .map(|s| s.to_string())
            .ok_or_else(|| failure("unknown transaction"))
    }

    async fn cancel(
        &self,
        id: &str,
        #[zbus(connection)] conn: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        authorize(conn, &header).await?;
        let mut active = self.state()?;
        let worker = active
            .worker
            .as_mut()
            .filter(|w| w.id == id)
            .ok_or_else(|| failure("unknown transaction"))?;
        let _gate = crate::active::publication_guard().map_err(failure)?;
        if worker.child.try_wait().map_err(failure)?.is_none() {
            // SAFETY: the unreaped child is leader of the process group we spawned above.
            if unsafe { libc::kill(-(worker.child.id() as i32), libc::SIGTERM) } < 0 {
                return Err(failure(std::io::Error::last_os_error()));
            }
        }
        Ok(())
    }
}

pub fn serve() -> Result<()> {
    crate::automation::record_boot()?;
    let service = Service::default();
    let state = service.0.clone();
    state
        .lock()
        .map_err(|_| "daemon state unavailable")?
        .last_use = Some(std::time::Instant::now());
    let conn = zbus::block_on(
        zbus::connection::Builder::system()
            .name(NAME)
            .serve_at(PATH, service)
            .build(),
    )?;
    let proxy = zbus::block_on(fdo::DBusProxy::new(&conn))?;
    let mut last = crate::automation::Config::default();
    let mut config_error = false;
    loop {
        thread::sleep(std::time::Duration::from_secs(1));
        match crate::automation::config() {
            Ok(valid) => {
                last = valid;
                config_error = false;
            }
            Err(e) if !config_error => {
                eprintln!("automatic.json: {e}. Automatic changes suspended");
                config_error = true;
            }
            Err(_) => {}
        }
        let timeout = last.idle_exit_seconds;
        let clients: Vec<_> = state
            .lock()
            .map_err(|_| "daemon state unavailable")?
            .clients
            .keys()
            .cloned()
            .collect();
        for client in clients {
            if !zbus::block_on(proxy.name_has_owner(client.as_str().try_into()?))? {
                state
                    .lock()
                    .map_err(|_| "daemon state unavailable")?
                    .clients
                    .remove(&client);
            }
        }
        let mut current = state.lock().map_err(|_| "daemon state unavailable")?;
        let idle_worker = match current.worker.as_mut() {
            Some(w) => w.child.try_wait()?.is_some(),
            None => true,
        };
        if timeout > 0
            && current.clients.is_empty()
            && current
                .last_use
                .is_some_and(|t| t.elapsed().as_secs() >= timeout)
            && idle_worker
        {
            drop(current);
            drop(proxy);
            zbus::block_on(conn.graceful_shutdown());
            return Ok(());
        }
    }
}

fn transaction_summary(snapshot: &serde_json::Value) -> Option<serde_json::Value> {
    if snapshot.is_null() || !snapshot["exit"].is_null() {
        return None;
    }
    Some(
        serde_json::json!({"id": snapshot["id"], "command": snapshot["command"], "phase": snapshot["events"]["phase"], "bytes": snapshot["events"]["transfer"]["bytes"]}),
    )
}

pub fn active_summary() -> Option<serde_json::Value> {
    let conn = zbus::block_on(Connection::system()).ok()?;
    let proxy = zbus::block_on(zbus::Proxy::new(&conn, NAME, PATH, NAME)).ok()?;
    let raw: String = zbus::block_on(proxy.call("Progress", &())).ok()?;
    transaction_summary(&serde_json::from_str(&raw).ok()?)
}

pub fn cli_transaction(cmd: &str, args: &[String]) -> Result<std::process::ExitCode> {
    use std::{io, os::fd::AsFd, process::ExitCode};
    let conn = zbus::block_on(Connection::system())?;
    let proxy = zbus::block_on(zbus::Proxy::new(&conn, NAME, PATH, NAME))?;
    if cmd == "cancel"
        && args.is_empty()
        && crate::cli::stateroot()
            == crate::target::Target::installed()?
                .as_ref()
                .map_or("alcard", |t| t.stateroot.as_str())
    {
        let snapshot: String = zbus::block_on(proxy.call("Progress", &()))?;
        let snapshot: serde_json::Value = serde_json::from_str(&snapshot)?;
        if let Some(id) = snapshot["id"]
            .as_str()
            .filter(|_| snapshot["exit"].is_null())
        {
            let _: () = zbus::block_on(proxy.call("Cancel", &(id,)))?;
            return Ok(ExitCode::SUCCESS);
        }
    }
    let streams: Vec<zbus::OwnedFd> = [
        io::stdin().as_fd().try_clone_to_owned()?,
        io::stdout().as_fd().try_clone_to_owned()?,
        io::stderr().as_fd().try_clone_to_owned()?,
    ]
    .into_iter()
    .map(Into::into)
    .collect();
    let mut command = vec![
        cmd.to_owned(),
        format!("--stateroot={}", crate::cli::stateroot()),
    ];
    command.extend_from_slice(args);
    if crate::cli::quiet() {
        command.push("--quiet".into());
    }
    let cwd = std::env::current_dir()?;
    let id: String = zbus::block_on(proxy.call(
        "StartCli",
        &(command, cwd.to_str().ok_or("expected UTF-8 path")?, streams),
    ))?;
    loop {
        let snapshot: String = zbus::block_on(proxy.call("ProgressFor", &(id.as_str(),)))?;
        let snapshot: serde_json::Value = serde_json::from_str(&snapshot)?;
        if let Some(code) = snapshot["exit"].as_u64() {
            return Ok(ExitCode::from(u8::try_from(code)?));
        }
        thread::sleep(std::time::Duration::from_millis(250));
    }
}
