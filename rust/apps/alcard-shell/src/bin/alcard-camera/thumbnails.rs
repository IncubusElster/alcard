//! Decode only visible gallery items. One worker and three screens of cached
//! previews bound decoder load and memory on the board.
use super::media::file_uri;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Command,
    thread::{self, JoinHandle},
};
use tiny_skia::{IntSize, Pixmap};

pub const COLUMNS: usize = 4;
pub const ROWS: usize = 3;
pub const VISIBLE: usize = COLUMNS * ROWS;

#[derive(Default)]
pub struct Thumbnails {
    cache: VecDeque<(PathBuf, Option<Pixmap>)>,
    pending: Option<JoinHandle<(PathBuf, Option<Pixmap>)>>,
}

impl Thumbnails {
    pub fn get(&self, path: &Path) -> Option<&Pixmap> {
        self.cache.iter().find(|(p, _)| p == path)?.1.as_ref()
    }

    pub fn update(&mut self, visible: &[PathBuf]) -> bool {
        let mut changed = false;
        if self.pending.as_ref().is_some_and(|job| job.is_finished()) {
            if let Ok(entry) = self.pending.take().unwrap().join() {
                if self.cache.len() >= 3 * VISIBLE {
                    self.cache.pop_front();
                }
                self.cache.push_back(entry);
                changed = true;
            }
        }
        if self.pending.is_none() {
            if let Some(path) = visible
                .iter()
                .find(|path| !self.cache.iter().any(|(p, _)| p == *path))
            {
                let path = path.clone();
                self.pending = Some(thread::spawn(move || {
                    let pixels = Command::new("timeout")
                        .args([
                            "-k",
                            "1",
                            "6",
                            "/usr/libexec/alcard/camera-pipeline",
                            "thumbnail",
                        ])
                        .arg(file_uri(&path))
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .and_then(|o| {
                            Pixmap::from_vec(o.stdout, IntSize::from_wh(72, 40).unwrap())
                        });
                    (path, pixels)
                }));
            }
        }
        changed
    }
}
