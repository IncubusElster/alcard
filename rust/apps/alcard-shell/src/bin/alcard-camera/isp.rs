//! Own a pair of libcamera streams on the capture thread. Frames keep their
//! own immutable GstSample references until Wayland and the JPEG worker finish.
use super::{
    media::Frame,
    still::{self, Settings},
};
use std::{
    ffi::{c_char, c_int, c_void, CString},
    io,
    ptr::{self, NonNull},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn alcard_streams_open(description: *const c_char) -> *mut c_void;
    fn alcard_streams_next(
        streams: *mut c_void,
        photo: *mut *mut c_void,
        preview: *mut *mut c_void,
    ) -> c_int;
    fn alcard_streams_close(streams: *mut c_void);
    fn alcard_sample_release(sample: *mut c_void);
    fn alcard_sample_copy(sample: *mut c_void, w: u32, h: u32, dest: *mut u8, len: usize) -> c_int;
}

pub(super) struct Sample(NonNull<c_void>);
// GstSample references are thread-safe. We only map their buffers for reading.
unsafe impl Send for Sample {}
unsafe impl Sync for Sample {}
impl Drop for Sample {
    fn drop(&mut self) {
        unsafe { alcard_sample_release(self.0.as_ptr()) }
    }
}
impl Sample {
    pub(super) fn copy_i420(&self, w: usize, h: usize) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; w * h * 3 / 2];
        let ok = unsafe {
            alcard_sample_copy(
                self.0.as_ptr(),
                w as u32,
                h as u32,
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        };
        if ok == 0 {
            return Err(io::Error::other("Could not map ISP I420 sample"));
        }
        Ok(bytes)
    }
}

struct Streams(NonNull<c_void>);
impl Drop for Streams {
    fn drop(&mut self) {
        unsafe { alcard_streams_close(self.0.as_ptr()) }
    }
}
impl Streams {
    fn open(description: &str) -> io::Result<Self> {
        let description = CString::new(description)?;
        NonNull::new(unsafe { alcard_streams_open(description.as_ptr()) })
            .map(Self)
            .ok_or_else(|| io::Error::other("Could not start ISP streams"))
    }
    fn next(&mut self) -> io::Result<Option<(Sample, Sample)>> {
        let (mut photo, mut small) = (ptr::null_mut(), ptr::null_mut());
        match unsafe { alcard_streams_next(self.0.as_ptr(), &mut photo, &mut small) } {
            1 => Ok(Some((
                Sample(NonNull::new(photo).unwrap()),
                Sample(NonNull::new(small).unwrap()),
            ))),
            0 => Ok(None),
            _ => Err(io::Error::other("ISP stream ended")),
        }
    }
}

const SINK: &str = "appsink max-buffers=1 enable-last-sample=false sync=false async=false";
fn description() -> String {
    format!("libcamerasrc name=c src::stream-role=video-recording \
        c.src ! video/x-raw,format=I420,width=3280,height=2464,framerate=15/1,colorimetry=bt601 ! {SINK} name=photo \
        c.src_0 ! video/x-raw,format=I420,width=410,height=308,framerate=15/1,colorimetry=bt601 ! {SINK} name=preview")
}

pub(super) struct Worker {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<io::Result<()>>>,
}
impl Worker {
    pub fn start(settings: Settings, latest: Arc<Mutex<Option<Frame>>>) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let thread = thread::spawn(move || {
            let mut streams = Streams::open(&description())?;
            let mut deadline = Instant::now() + Duration::from_secs(5);
            while !stop.load(Ordering::Acquire) {
                if let Some((photo, small)) = streams.next()? {
                    let pixels = small.copy_i420(410, 308)?;
                    let frame = still::isp_frame(settings, photo, &pixels);
                    *latest.lock().unwrap() = Some(frame);
                    deadline = Instant::now() + Duration::from_secs(3);
                } else if Instant::now() > deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "No matched ISP frames",
                    ));
                }
            }
            Ok(())
        });
        Self {
            cancel,
            thread: Some(thread),
        }
    }
    pub fn finished(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| thread.is_finished())
    }
    pub fn join(&mut self) -> io::Result<()> {
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| io::Error::other("ISP worker panicked"))??;
        }
        Ok(())
    }
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
        let _ = self.join();
    }
}

#[cfg(test)]
#[path = "unit_tests/isp.rs"]
mod tests;
