//! One capture or playback pipeline at a time. The frame reader never blocks
//! GStreamer on a slow Wayland surface: only the newest complete frame is kept.
use super::still::{Photo, Settings};
use chrono::Local;
use nix::{
    sys::signal::{kill, Signal},
    unistd::Pid,
};
use std::{
    fs,
    io::{self, BufReader, Read},
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tiny_skia::{IntSize, Pixmap};

const PIPELINE: &str = "/usr/libexec/alcard/camera-pipeline";

pub fn file_uri(path: &Path) -> String {
    use std::fmt::Write;
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
            uri.push(b as char)
        } else {
            write!(uri, "%{b:02X}").unwrap();
        }
    }
    uri
}

pub fn directory(photo: bool) -> io::Result<PathBuf> {
    let output = Command::new("xdg-user-dir")
        .arg(if photo { "PICTURES" } else { "VIDEOS" })
        .output()?;
    let bytes = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
    let base = Path::new(std::ffi::OsStr::from_bytes(bytes));
    if !output.status.success() || !base.is_absolute() {
        return Err(io::Error::other("Invalid XDG media directory"));
    }
    Ok(base.join("Camera"))
}

pub fn gallery() -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for photo in [true, false] {
        let dir = directory(photo)?;
        if !dir.exists() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file()
                || path.extension().and_then(|v| v.to_str())
                    != Some(if photo { "jpg" } else { "mp4" })
            {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.len() > 0 {
                files.push((meta.modified()?, path));
            }
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files.into_iter().map(|(_, p)| p).collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Space {
    Enough,
    Low,
    Critical,
    Unknown,
}

fn storage_level(path: &Path, elapsed: Duration) -> io::Result<Space> {
    let fs = nix::sys::statvfs::statvfs(path)?;
    let available = fs.blocks_available().saturating_mul(fs.fragment_size());
    // Leave room for queued buffers, filesystem activity and the final MP4
    // sample tables. Their size grows with both audio and video sample counts.
    let reserve = (64_u64 << 20).saturating_add(elapsed.as_secs().saturating_mul(2048));
    Ok(if available <= reserve {
        Space::Critical
    } else if available <= reserve.saturating_add(64 << 20) {
        Space::Low
    } else {
        Space::Enough
    })
}

struct Capture {
    dir: PathBuf,
    dest: PathBuf,
    photo: bool,
}
impl Capture {
    fn new(photo: bool) -> io::Result<Self> {
        let base = directory(photo)?;
        fs::create_dir_all(&base)?;
        if storage_level(&base, Duration::ZERO)? == Space::Critical {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let stamp = Local::now().format("%Y%m%d-%H%M%S-%6f");
        let name = format!("IMX219-{stamp}-{}", std::process::id());
        let dir = base.join(format!(".{name}"));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self {
            dir,
            dest: base.join(format!("{name}.{}", if photo { "jpg" } else { "mp4" })),
            photo,
        })
    }
    fn publish(&self) -> io::Result<()> {
        let file = if self.photo {
            self.dir.join("photo.jpg")
        } else {
            self.dir.join("record.mp4")
        };
        if fs::metadata(&file)?.len() == 0 {
            return Err(io::Error::other("Empty capture"));
        }
        fs::hard_link(file, &self.dest)
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub enum Task<'a> {
    PhotoPreview(Settings),
    VideoPreview,
    Record(bool),
    Show(&'a Path),
}
pub struct Frame {
    pub preview: Pixmap,
    pub still: Option<Arc<Photo>>,
}

pub fn save_photo(photo: Arc<Photo>) -> io::Result<()> {
    let capture = Capture::new(true)?;
    let (width, height) = photo.dimensions();
    let mut encoder = Command::new("/bin/setpriv")
        .args(["--pdeathsig", "TERM", PIPELINE, "photo"])
        .arg(format!("{width}x{height}"))
        .current_dir(&capture.dir)
        .stdin(Stdio::piped())
        .spawn()?;
    let written = photo.write_i420(encoder.stdin.take().unwrap());
    let result = encoder.wait()?;
    written?;
    if !result.success() {
        return Err(io::Error::other(format!("JPEG encoder: {result}")));
    }
    capture.publish()
}

enum Producer {
    Pipeline(Child),
    Hardware {
        settings: Settings,
        worker: super::isp::Worker,
    },
}

pub struct Media {
    producer: Producer,
    reader: Option<thread::JoinHandle<()>>,
    frame: Arc<Mutex<Option<Frame>>>,
    capture: Option<Capture>,
    pub started: Instant,
    stop_at: Option<Instant>,
    pub recording: bool,
    pub space: Space,
    last_space_check: Option<Instant>,
}
impl Media {
    pub fn start(task: Task<'_>) -> io::Result<Self> {
        if let Task::PhotoPreview(settings) = task {
            if settings.full {
                let frame = Arc::new(Mutex::new(None));
                let worker = super::isp::Worker::start(settings, Arc::clone(&frame));
                return Ok(Self::new(
                    Producer::Hardware { settings, worker },
                    frame,
                    None,
                    None,
                ));
            }
        }
        Self::pipeline(task)
    }

    fn pipeline(task: Task<'_>) -> io::Result<Self> {
        let mut cmd = Command::new("/bin/setpriv");
        cmd.args(["--pdeathsig", "TERM", PIPELINE]);
        let recording = matches!(task, Task::Record(_));
        let capture = if recording {
            Some(Capture::new(false)?)
        } else {
            None
        };
        if let Some(asset) = &capture {
            cmd.current_dir(&asset.dir);
        }
        let still = match task {
            Task::PhotoPreview(settings) => {
                let (width, height) = settings.source();
                cmd.arg("view-photo").arg(format!("{width}x{height}"));
                Some(settings)
            }
            Task::VideoPreview => {
                cmd.arg("view-video");
                None
            }
            Task::Record(hd) => {
                cmd.arg(if hd { "1080p" } else { "720p" });
                None
            }
            Task::Show(path) => {
                let uri = file_uri(path);
                cmd.args(["show", &uri]);
                None
            }
        };
        let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let frame = Arc::new(Mutex::new(None));
        let latest = Arc::clone(&frame);
        let reader = child.stdout.take().map(|mut pipe| {
            thread::spawn(move || {
                if let Some(settings) = still {
                    let mut input = BufReader::new(pipe);
                    if let Err(error) = super::still::header(&mut input, settings) {
                        eprintln!("Camera preview: {error}");
                        return;
                    }
                    while let Ok(frame) = super::still::read(&mut input, settings) {
                        *latest.lock().unwrap() = Some(frame);
                    }
                } else {
                    loop {
                        let mut bytes = vec![0; 256 * 144 * 4];
                        if pipe.read_exact(&mut bytes).is_err() {
                            break;
                        }
                        let preview =
                            Pixmap::from_vec(bytes, IntSize::from_wh(256, 144).unwrap()).unwrap();
                        *latest.lock().unwrap() = Some(Frame {
                            preview,
                            still: None,
                        });
                    }
                }
            })
        });
        Ok(Self::new(Producer::Pipeline(child), frame, reader, capture))
    }
    fn new(
        producer: Producer,
        frame: Arc<Mutex<Option<Frame>>>,
        reader: Option<thread::JoinHandle<()>>,
        capture: Option<Capture>,
    ) -> Self {
        let recording = capture.is_some();
        Self {
            producer,
            reader,
            frame,
            capture,
            recording,
            space: Space::Enough,
            last_space_check: None,
            started: Instant::now(),
            stop_at: None,
        }
    }
    pub fn frame(&self) -> Option<Frame> {
        self.frame.lock().unwrap().take()
    }
    pub fn stopping(&self) -> bool {
        self.stop_at.is_some()
    }
    pub fn stop(&mut self) {
        if self.stop_at.is_none() {
            match &self.producer {
                Producer::Hardware { worker, .. } => worker.stop(),
                Producer::Pipeline(child) => {
                    let _ = kill(Pid::from_raw(child.id() as i32), Signal::SIGINT);
                }
            }
            self.stop_at = Some(Instant::now());
        }
    }
    pub fn complete(&mut self) -> io::Result<bool> {
        if self.recording
            && !self.stopping()
            && self
                .last_space_check
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.last_space_check = Some(Instant::now());
            let capture = self.capture.as_ref().expect("recording has a destination");
            self.space =
                storage_level(&capture.dir, self.started.elapsed()).unwrap_or(Space::Unknown);
            if matches!(self.space, Space::Critical | Space::Unknown) {
                self.stop();
            }
        }
        let child = match &mut self.producer {
            Producer::Hardware { worker, settings } => {
                if !worker.finished() {
                    return Ok(false);
                }
                if let Err(error) = worker.join() {
                    eprintln!("Camera: {error}, switching to single-stream photo preview");
                    let settings = *settings;
                    *self = Self::pipeline(Task::PhotoPreview(settings))?;
                    return Ok(false);
                }
                return Ok(true);
            }
            Producer::Pipeline(child) => child,
        };
        if let Some(status) = child.try_wait()? {
            if let Some(reader) = self.reader.take() {
                reader
                    .join()
                    .map_err(|_| io::Error::other("Preview reader failed"))?;
            }
            if !status.success() {
                if self.capture.as_ref().is_some_and(|c| {
                    matches!(
                        storage_level(&c.dir, self.started.elapsed()),
                        Ok(Space::Critical)
                    )
                }) {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                return Err(io::Error::other(format!("GStreamer: {status}")));
            }
            if let Some(asset) = self.capture.take() {
                asset.publish()?;
            }
            return Ok(true);
        }
        if self
            .stop_at
            .is_some_and(|t| t.elapsed() > Duration::from_secs(12))
        {
            return Err(io::Error::other("Timed out saving movie"));
        }
        Ok(false)
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        let Producer::Pipeline(child) = &mut self.producer else {
            self.frame.lock().unwrap().take();
            return;
        };
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        // Let libcamera stream off and release its contiguous buffers before
        // the next pipeline asks Unicam for a full-resolution buffer.
        self.stop();
        let timeout = Duration::from_secs(if self.recording { 12 } else { 1 });
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.complete() {
                Ok(true) => return,
                Err(_) => break,
                Ok(false) => thread::sleep(Duration::from_millis(20)),
            }
        }
        if let Producer::Pipeline(child) = &mut self.producer {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
