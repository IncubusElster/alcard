//! Bounded, data-only application icons for the Shell's rendering thread.
//! Semantic Alcard icons take precedence over named assets. Unknown names
//! use a small, deterministic subset of local XDG/hicolor PNG locations.
//! This deliberately does not execute theme code, load SVG, or recurse through
//! directories. Rejected/missing files are negative-cached like valid images.
pub use alcard_ui::artwork::{draw_icon, status_mask};
use alcard_ui::{
    artwork::{self, read_png, valid_absolute_path, MAX_DRAW_SIZE, MAX_PATH_BYTES},
    icons::IconKind,
    theme::Theme,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    env,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

const MAX_NAME_BYTES: usize = 128;
const MAX_DATA_ROOTS: usize = 5;
const MAX_CANDIDATES: usize = 96;
const MAX_ENTRIES: usize = 64;
const MAX_CACHE_BYTES: usize = 512 * 1024;
thread_local! {
    static CACHE: RefCell<Cache> = RefCell::new(Cache::new(SearchRoots::from_environment()));
}

pub fn clear() {
    artwork::clear();
    CACHE.with(|cache| *cache.borrow_mut() = Cache::new(SearchRoots::from_environment()));
}

/// Draw a native semantic icon, a safe local PNG, or a semantic/generic
/// fallback. PNGs retain aspect ratio and transparent padding. Cached results
/// include their draw size; all cache entries are invalidated on theme change.
pub fn draw_application(
    canvas: &mut Pixmap,
    x: i32,
    y: i32,
    size: u32,
    icon: Option<&str>,
    desktop_id: &str,
    theme: &Theme,
) {
    if size == 0 || size > MAX_DRAW_SIZE {
        return;
    }
    if let Some(kind) = icon.and_then(IconKind::from_name) {
        draw_icon(canvas, x, y, size, kind, theme);
        return;
    }
    let loaded = icon.is_some_and(|name| {
        CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some(image) = cache.get(name, size, theme) {
                canvas.draw_pixmap(
                    x,
                    y,
                    image.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                true
            } else {
                false
            }
        })
    });
    if !loaded {
        draw_icon(
            canvas,
            x,
            y,
            size,
            IconKind::from_name(desktop_id).unwrap_or(IconKind::Generic),
            theme,
        );
    }
}

enum IconSource<'a> {
    Absolute(&'a Path),
    Named(&'a str),
}
impl<'a> IconSource<'a> {
    fn parse(value: &'a str) -> Option<Self> {
        if value.is_empty() || value.len() > MAX_PATH_BYTES {
            return None;
        }
        let path = Path::new(value);
        if path.is_absolute() {
            return (valid_absolute_path(path)
                && path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png")))
            .then_some(Self::Absolute(path));
        }
        if value.len() > MAX_NAME_BYTES
            || value.starts_with('.')
            || !value
                .chars()
                .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        {
            return None;
        }
        let extension = value.rsplit('.').next().unwrap_or_default();
        if ["svg", "svgz", "xpm", "jpg", "jpeg", "gif", "bmp", "ico"]
            .iter()
            .any(|suffix| extension.eq_ignore_ascii_case(suffix))
        {
            return None;
        }
        Some(Self::Named(value))
    }
}

#[derive(Default)]
struct SearchRoots {
    icons: Vec<PathBuf>,
    pixmaps: Vec<PathBuf>,
}
impl SearchRoots {
    fn from_environment() -> Self {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| valid_absolute_path(path));
        let user_data = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| valid_absolute_path(path))
            .or_else(|| home.as_ref().map(|path| path.join(".local/share")));
        let dirs = env::var_os("XDG_DATA_DIRS")
            .filter(|dirs| !dirs.is_empty() && dirs.as_bytes().len() <= 8192)
            .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        Self::from_dirs(home, user_data, &dirs)
    }

    fn from_dirs(
        home: Option<PathBuf>,
        user_data: Option<PathBuf>,
        dirs: &std::ffi::OsStr,
    ) -> Self {
        let mut data: Vec<_> = user_data.into_iter().collect();
        for path in env::split_paths(dirs).take(16) {
            if valid_absolute_path(&path) && !data.contains(&path) {
                if data.len() < MAX_DATA_ROOTS {
                    data.push(path);
                } else if path == Path::new("/usr/share") {
                    // Preserve the vendor icon directory in a long session search path.
                    data[MAX_DATA_ROOTS - 1] = path;
                }
            }
        }
        let mut icons = Vec::new();
        if let Some(home) = home {
            icons.push(home.join(".icons"));
        }
        icons.extend(data.iter().map(|path| path.join("icons")));
        Self {
            icons,
            pixmaps: data.into_iter().map(|path| path.join("pixmaps")).collect(),
        }
    }

    fn candidates(&self, source: IconSource<'_>, size: u32) -> Vec<PathBuf> {
        if let IconSource::Absolute(path) = source {
            return vec![path.to_owned()];
        }
        let IconSource::Named(name) = source else {
            unreachable!()
        };
        let filename = if name.to_ascii_lowercase().ends_with(".png") {
            name.to_owned()
        } else {
            format!("{name}.png")
        };
        let native = if size < 20 { [16, 24] } else { [24, 16] };
        let mut candidates = Vec::new();
        let mut add = |path: PathBuf| {
            if candidates.len() < MAX_CANDIDATES
                && valid_absolute_path(&path)
                && !candidates.contains(&path)
            {
                candidates.push(path);
            }
        };
        // Exact 16/24 assets have priority, before any resampling fallback.
        for dimension in native {
            for root in self.icons.iter().take(MAX_DATA_ROOTS + 1) {
                for category in ["apps", "places"] {
                    add(root
                        .join(format!("hicolor/{dimension}x{dimension}/{category}"))
                        .join(&filename));
                }
            }
        }
        for root in self.icons.iter().take(MAX_DATA_ROOTS + 1) {
            add(root.join(&filename));
        }
        for root in self.pixmaps.iter().take(MAX_DATA_ROOTS) {
            add(root.join(&filename));
        }
        for dimension in [32, 48, 64, 128, 256] {
            for root in self.icons.iter().take(MAX_DATA_ROOTS + 1) {
                add(root
                    .join(format!("hicolor/{dimension}x{dimension}/apps"))
                    .join(&filename));
            }
        }
        for root in self.icons.iter().take(MAX_DATA_ROOTS + 1) {
            for category in ["categories", "devices", "status", "mimetypes", "actions"] {
                add(root
                    .join(format!("hicolor/{}x{}/{category}", native[0], native[0]))
                    .join(&filename));
            }
        }
        candidates
    }

    fn load(&self, source: IconSource<'_>, size: u32) -> Option<Pixmap> {
        self.candidates(source, size)
            .into_iter()
            .find_map(|path| read_png(&path).and_then(|image| contain(&image, size)))
    }
}

struct Entry {
    name: String,
    size: u32,
    image: Option<Pixmap>,
}
impl Entry {
    fn bytes(&self) -> usize {
        self.image.as_ref().map_or(0, |image| image.data().len())
    }
}
struct Cache {
    roots: SearchRoots,
    entries: VecDeque<Entry>,
    bytes: usize,
    theme: Option<Theme>,
}
impl Cache {
    fn new(roots: SearchRoots) -> Self {
        Self {
            roots,
            entries: VecDeque::new(),
            bytes: 0,
            theme: None,
        }
    }
    fn get(&mut self, name: &str, size: u32, theme: &Theme) -> Option<&Pixmap> {
        if size == 0 || size > MAX_DRAW_SIZE {
            return None;
        }
        let source = IconSource::parse(name)?;
        if self.theme.as_ref() != Some(theme) {
            self.entries.clear();
            self.bytes = 0;
            self.theme = Some(theme.clone());
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.name == name && entry.size == size)
        {
            let entry = self.entries.remove(index)?;
            self.entries.push_back(entry);
        } else {
            let entry = Entry {
                name: name.to_owned(),
                size,
                image: self.roots.load(source, size),
            };
            let bytes = entry.bytes();
            while self.entries.len() >= MAX_ENTRIES || self.bytes + bytes > MAX_CACHE_BYTES {
                let oldest = self.entries.pop_front()?;
                self.bytes -= oldest.bytes();
            }
            self.bytes += bytes;
            self.entries.push_back(entry);
        }
        self.entries.back().and_then(|entry| entry.image.as_ref())
    }
}

fn contain(source: &Pixmap, size: u32) -> Option<Pixmap> {
    if size == 0 || size > MAX_DRAW_SIZE {
        return None;
    }
    let (width, height) = (source.width(), source.height());
    let (target_width, target_height) = if width >= height {
        (size, ((height * size + width / 2) / width).max(1))
    } else {
        (((width * size + height / 2) / height).max(1), size)
    };
    let mut target = Pixmap::new(size, size)?;
    target.draw_pixmap(
        0,
        0,
        source.as_ref(),
        &PixmapPaint {
            quality: if target_width == width && target_height == height {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            ..PixmapPaint::default()
        },
        Transform::from_row(
            target_width as f32 / width as f32,
            0.0,
            0.0,
            target_height as f32 / height as f32,
            ((size - target_width) / 2) as f32,
            ((size - target_height) / 2) as f32,
        ),
        None,
    );
    Some(target)
}

#[cfg(test)]
#[path = "unit_tests/icon_cache.rs"]
mod tests;
