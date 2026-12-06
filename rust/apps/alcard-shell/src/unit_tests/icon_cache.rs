use super::*;
use std::{
    ffi::CString,
    fs,
    os::unix::fs::symlink,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = env::temp_dir().join(format!(
            "alcard-icons-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn roots(&self) -> SearchRoots {
        SearchRoots {
            icons: vec![self.0.join("icons")],
            pixmaps: vec![self.0.join("pixmaps")],
        }
    }
    fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rgba(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&color.repeat(width as usize * height as usize))
        .unwrap();
    writer.finish().unwrap();
    data
}

#[test]
fn scaled_icon_preserves_aspect_and_transparent_padding() {
    let mut image = Pixmap::new(8, 4).unwrap();
    image.fill(tiny_skia::Color::from_rgba8(200, 100, 50, 128));
    let scaled = contain(&image, 16).unwrap();
    for y in 0..16 {
        for x in 0..16 {
            let pixel = scaled.pixels()[y * 16 + x];
            assert_eq!(pixel.alpha(), if (4..12).contains(&y) { 128 } else { 0 });
            assert!(
                pixel.red() <= pixel.alpha()
                    && pixel.green() <= pixel.alpha()
                    && pixel.blue() <= pixel.alpha()
            );
        }
    }
}

#[test]
fn paths_files_and_fifo_are_rejected_without_blocking() {
    for name in [
        "",
        "../escape",
        "icons/entry",
        "./entry",
        "https://host/icon.png",
        "file:///icon.png",
        "/tmp/../icon.png",
        "thing.svg",
        "thing.svgz",
        "a\0b",
        ".hidden",
    ] {
        assert!(IconSource::parse(name).is_none(), "{name:?}");
    }
    assert!(IconSource::parse(&"n".repeat(MAX_NAME_BYTES + 1)).is_none());
    assert!(IconSource::parse(&format!("/{}.png", "n".repeat(MAX_PATH_BYTES))).is_none());
    let temp = Temp::new();
    let valid = temp.write("valid.png", &rgba(1, 1, [1, 2, 3, 255]));
    assert!(read_png(&valid).is_some());
    let linked = temp.0.join("link.png");
    symlink(&valid, &linked).unwrap();
    assert!(read_png(&linked).is_some());
    assert!(read_png(&temp.0.join("missing.png")).is_none());
    let loop_link = temp.0.join("loop.png");
    symlink("loop.png", &loop_link).unwrap();
    assert!(read_png(&loop_link).is_none());
    assert!(read_png(&temp.0).is_none());
    let huge = temp.0.join("huge.png");
    fs::File::create(&huge)
        .unwrap()
        .set_len(256 * 1024 + 1)
        .unwrap();
    assert!(read_png(&huge).is_none());

    let fifo = temp.0.join("pipe.png");
    let fifo_link = temp.0.join("linked-fifo.png");
    symlink(&fifo, &fifo_link).unwrap();
    let c_path = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    // SAFETY: c_path is a valid, NUL-terminated temporary path; mkfifo
    // creates only this test's FIFO with owner-only permissions.
    assert_eq!(unsafe { nix::libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let _ = send.send(read_png(&fifo).is_none() && read_png(&fifo_link).is_none());
    });
    assert!(receive
        .recv_timeout(Duration::from_secs(2))
        .expect("icon FIFO open blocked"));
}

#[test]
fn native_size_lookup_negative_cache_and_theme_invalidation_are_real() {
    let temp = Temp::new();
    temp.write(
        "icons/hicolor/16x16/apps/unusual.png",
        &rgba(16, 16, [255, 0, 0, 255]),
    );
    temp.write(
        "icons/hicolor/24x24/apps/unusual.png",
        &rgba(24, 24, [0, 0, 255, 255]),
    );
    temp.write("pixmaps/unusual.png", &rgba(32, 32, [0, 255, 0, 255]));
    let theme = Theme::classic();
    let mut cache = Cache::new(temp.roots());
    assert_eq!(
        cache.get("unusual", 16, &theme).unwrap().pixels()[0].red(),
        255
    );
    assert_eq!(
        cache.get("unusual", 24, &theme).unwrap().pixels()[0].blue(),
        255
    );

    assert!(cache.get("appears-later", 24, &theme).is_none());
    let path = temp.write(
        "pixmaps/appears-later.png",
        &rgba(24, 24, [90, 180, 40, 255]),
    );
    assert!(
        cache.get("appears-later", 24, &theme).is_none(),
        "negative cache did a fresh lookup"
    );
    let mut changed = theme.clone();
    changed.accent ^= 1;
    assert!(cache.get("appears-later", 24, &changed).is_some());
    fs::remove_file(path).unwrap();
    assert!(
        cache.get("appears-later", 24, &changed).is_some(),
        "positive cache reloaded the removed file"
    );
    assert!(
        cache.get("appears-later", 24, &theme).is_none(),
        "theme change kept an old image"
    );
}

#[test]
fn cache_entries_bytes_keys_and_lookup_candidates_stay_bounded() {
    let temp = Temp::new();
    let theme = Theme::classic();
    let mut cache = Cache::new(temp.roots());
    for index in 0..MAX_ENTRIES + 20 {
        assert!(cache.get(&format!("missing-{index}"), 24, &theme).is_none());
        assert!(cache.entries.len() <= MAX_ENTRIES);
    }
    assert_eq!(cache.bytes, 0);
    let valid = temp.write("pixmaps/base.png", &rgba(1, 1, [2, 30, 200, 255]));
    for index in 0..MAX_ENTRIES {
        fs::hard_link(&valid, temp.0.join(format!("pixmaps/positive-{index}.png"))).unwrap();
        assert!(cache
            .get(&format!("positive-{index}"), MAX_DRAW_SIZE, &theme)
            .is_some());
        assert!(cache.entries.len() <= MAX_ENTRIES);
        assert!(cache.bytes <= MAX_CACHE_BYTES);
    }
    assert_eq!(cache.bytes, MAX_CACHE_BYTES);
    assert!(cache
        .entries
        .iter()
        .any(|entry| entry.name == format!("positive-{}", MAX_ENTRIES - 1)));
    assert!(!cache.entries.iter().any(|entry| entry.name == "positive-0"));
    let count = cache.entries.len();
    assert!(cache
        .get(&"n".repeat(MAX_PATH_BYTES * 2), 24, &theme)
        .is_none());
    assert!(cache.get("valid", MAX_DRAW_SIZE + 1, &theme).is_none());
    assert_eq!(cache.entries.len(), count);

    let many_roots = SearchRoots {
        icons: (0..100)
            .map(|index| temp.0.join(format!("icons-{index}")))
            .collect(),
        pixmaps: (0..100)
            .map(|index| temp.0.join(format!("pixmaps-{index}")))
            .collect(),
    };
    let candidates = many_roots.candidates(IconSource::parse("unusual").unwrap(), 24);
    assert!(candidates.len() <= MAX_CANDIDATES);
    assert!(candidates.iter().all(|path| path.starts_with(&temp.0)));
}

#[test]
fn flatpak_export_and_system_camera_survive_the_session_search_order() {
    let temp = Temp::new();
    let exports = temp.0.join("flatpak/exports/share");
    let user = temp.0.join("user");
    let system = temp.0.join("usr/share");
    let dirs = std::env::join_paths([
        exports.clone(),
        temp.0.join("system-flatpak"),
        temp.0.join("usr/local/share"),
        system.clone(),
    ])
    .unwrap();
    let roots = SearchRoots::from_dirs(None, Some(user), &dirs);
    let camera = temp.write(
        "usr/share/icons/hicolor/24x24/apps/alcard-camera.png",
        &rgba(24, 24, [20, 40, 80, 255]),
    );
    assert!(camera.is_file());
    temp.write(
        "flatpak/app/release/icon.png",
        &rgba(32, 32, [24, 64, 128, 255]),
    );
    let export = exports.join("icons/hicolor/32x32/apps");
    fs::create_dir_all(&export).unwrap();
    symlink(
        "../../../../../../app/release/icon.png",
        export.join("local.opengalaxy.OpenGalaxy.png"),
    )
    .unwrap();
    assert!(roots.load(IconSource::Named("alcard-camera"), 24).is_some());
    let icon = roots
        .load(IconSource::Named("local.opengalaxy.OpenGalaxy"), 16)
        .unwrap();
    assert_eq!(icon.pixels()[0].blue(), 128);
}
