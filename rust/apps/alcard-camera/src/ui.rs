use super::media::{gallery, save_photo, Frame, Media, Space, Task};
use super::preferences::Preferences;
use super::still::{Photo, Settings};
use super::thumbnails::{Thumbnails, COLUMNS, ROWS, VISIBLE};
use alcard_l10n::Locale;
use alcard_ui::artwork::status_mask;
use alcard_ui::{chrome, font, theme::Theme};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Screen {
    Live,
    Settings { hd: bool, photo: Settings },
    Gallery,
    Viewer,
    ConfirmDelete,
    Confirm,
}
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}
pub struct Camera {
    top_row: usize,
    thumbnails: Thumbnails,
    screen: Screen,
    prefs: Preferences,
    config: Option<PathBuf>,
    choice: usize,
    entries: Vec<PathBuf>,
    media: Option<Media>,
    frame: Option<Frame>,
    displayed: Option<std::sync::Arc<Photo>>,
    save: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    quit_after: bool,
    pub exit: bool,
    pub dirty: bool,
    locale: Locale,
    theme: Theme,
    notice: Option<(String, Instant)>,
    battery: Option<u8>,
    charging: bool,
    battery_read: Option<Instant>,
}
impl Camera {
    pub fn new(locale: Locale, theme: Theme, config: Option<PathBuf>) -> Self {
        Self {
            top_row: 0,
            thumbnails: Thumbnails::default(),
            screen: Screen::Live,
            prefs: Preferences::load(config.as_deref()),
            config,
            choice: 0,
            entries: vec![],
            media: None,
            frame: None,
            displayed: None,
            save: None,
            quit_after: false,
            exit: false,
            dirty: true,
            locale,
            theme,
            notice: None,
            battery: None,
            charging: false,
            battery_read: None,
        }
    }
    fn tr(&self, en: &'static str, ru: &'static str, es: &'static str) -> &'static str {
        self.locale.text(en, ru, es)
    }
    fn notify(&mut self, msg: &str) {
        self.notice = Some((msg.into(), Instant::now()));
        self.dirty = true;
    }
    fn start(&mut self, task: Task<'_>) {
        self.frame = None;
        self.displayed = None;
        self.media.take();
        self.dirty = true;
        let capture = matches!(task, Task::Record(_));
        match Media::start(task) {
            Ok(m) => self.media = Some(m),
            Err(e) => {
                eprintln!("Camera: {e}");
                if capture {
                    self.live();
                }
                let msg = if e.kind() == std::io::ErrorKind::StorageFull {
                    self.tr(
                        "Not enough storage",
                        "Недостаточно места",
                        "Espacio insuficiente",
                    )
                } else {
                    self.tr("Cannot open media", "Ошибка открытия", "Error al abrir")
                };
                self.notify(msg);
            }
        }
    }
    pub fn presented(&mut self) {
        self.displayed = self.frame.as_ref().and_then(|f| f.still.clone());
    }
    pub(super) fn live(&mut self) {
        self.screen = Screen::Live;
        self.start(if self.prefs.video {
            Task::VideoPreview
        } else {
            Task::PhotoPreview(self.prefs.photo)
        });
    }
    fn recording(&self) -> bool {
        self.media.as_ref().is_some_and(|m| m.recording)
    }
    fn busy(&self) -> bool {
        self.save.is_some() || self.media.as_ref().is_some_and(Media::stopping)
    }
    fn load_gallery(&mut self) {
        self.frame = None;
        self.displayed = None;
        self.media.take();
        self.screen = Screen::Gallery;
        self.choice = 0;
        self.top_row = 0;
        self.notice = None;
        match gallery() {
            Ok(files) => self.entries = files,
            Err(e) => {
                eprintln!("{e}");
                self.entries.clear();
                self.notify(self.tr(
                    "Gallery unavailable",
                    "Галерея недоступна",
                    "Galería no disponible",
                ));
            }
        }
    }
    fn delete_selected(&mut self) {
        self.screen = Screen::Gallery;
        let Some(path) = self.entries.get(self.choice) else {
            return;
        };
        if let Err(error) = fs::remove_file(path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("Cannot delete {}: {error}", path.display());
                self.notify(self.tr(
                    "Could not delete file",
                    "Не удалось удалить файл",
                    "No se pudo borrar el archivo",
                ));
                return;
            }
        }
        self.entries.remove(self.choice);
        self.choice = self.choice.min(self.entries.len().saturating_sub(1));
        self.top_row = self
            .top_row
            .min(self.entries.len().div_ceil(COLUMNS).saturating_sub(ROWS));
    }
    pub fn close(&mut self) {
        if self.recording() {
            self.screen = Screen::Confirm;
            self.dirty = true;
        } else if self.save.is_none() {
            self.exit = true;
        }
    }
    pub fn navigate(&mut self, direction: Direction) {
        match self.screen {
            Screen::Gallery if !self.entries.is_empty() => {
                let last = self.entries.len() - 1;
                self.choice = match direction {
                    Direction::Up if self.choice >= COLUMNS => self.choice - COLUMNS,
                    Direction::Down if self.choice / COLUMNS < last / COLUMNS => {
                        (self.choice + COLUMNS).min(last)
                    }
                    Direction::Left => self.choice.saturating_sub(1),
                    Direction::Right => (self.choice + 1).min(last),
                    _ => self.choice,
                };
                let row = self.choice / COLUMNS;
                self.top_row = self.top_row.clamp((row + 1).saturating_sub(ROWS), row);
            }
            Screen::Settings {
                ref mut hd,
                ref mut photo,
            } => match direction {
                Direction::Up => self.choice = 0,
                Direction::Down => self.choice = usize::from(!self.prefs.video),
                Direction::Left | Direction::Right => {
                    if self.prefs.video {
                        *hd = !*hd;
                    } else if self.choice == 0 {
                        photo.wide = !photo.wide;
                    } else {
                        photo.full = !photo.full;
                    }
                }
            },
            _ => return,
        }
        self.dirty = true;
    }
    // Return true when the viewfinder needs to be restarted.
    fn preference_key(&mut self, key: usize) -> bool {
        match (self.screen, key) {
            (Screen::Live, 3) if !self.recording() => self.prefs.video = !self.prefs.video,
            (Screen::Settings { hd, photo }, 0) => {
                self.prefs.hd = hd;
                self.prefs.photo = photo;
            }
            (Screen::Settings { .. }, 4) => return true,
            _ => return false,
        }
        if let Err(err) = self.prefs.save(self.config.as_deref()) {
            eprintln!("Camera: cannot save settings: {err}");
            self.notify(self.tr(
                "Could not save settings",
                "Не удалось сохранить настройки",
                "Error al guardar ajustes",
            ));
        }
        true
    }
    pub fn key(&mut self, key: usize) {
        self.dirty = true;
        if self.busy() {
            return;
        }
        if self.preference_key(key) {
            self.live();
            return;
        }
        match (self.screen, key) {
            (Screen::Live, 0) if self.recording() => self.media.as_mut().unwrap().stop(),
            (Screen::Live, 0) if self.prefs.video => self.start(Task::Record(self.prefs.hd)),
            (Screen::Live, 0) => {
                if self.media.is_none() {
                    self.live();
                } else if let Some(raw) = self.displayed.clone() {
                    self.save = Some(std::thread::spawn(move || save_photo(raw)));
                } else {
                    self.notify(self.tr("Starting camera", "Запуск камеры", "Iniciando cámara"));
                }
            }
            (Screen::Live, 4) => self.close(),
            (Screen::Live, _) if self.recording() => (),
            (Screen::Live, 1) => {
                self.frame = None;
                self.displayed = None;
                self.media.take();
                self.notice = None;
                self.screen = Screen::Settings {
                    hd: self.prefs.hd,
                    photo: self.prefs.photo,
                };
                self.choice = 0;
            }
            (Screen::Live, 2) => self.load_gallery(),
            (Screen::Confirm, 0) => {
                self.quit_after = true;
                self.media.as_mut().unwrap().stop();
            }
            (Screen::Confirm, 4) => self.screen = Screen::Live,
            (Screen::Gallery, 0) => {
                if let Some(path) = self.entries.get(self.choice).cloned() {
                    self.screen = Screen::Viewer;
                    self.start(Task::Show(&path));
                }
            }
            (Screen::Gallery, 2) if !self.entries.is_empty() => {
                self.notice = None;
                self.screen = Screen::ConfirmDelete;
            }
            (Screen::ConfirmDelete, 0) => self.delete_selected(),
            (Screen::ConfirmDelete, 4) => self.screen = Screen::Gallery,
            (Screen::Viewer, 0) => {
                if let Some(path) = self.entries.get(self.choice).cloned() {
                    self.start(Task::Show(&path));
                }
            }
            (Screen::Viewer, 4) => {
                self.media.take();
                self.frame = None;
                self.screen = Screen::Gallery;
            }
            (Screen::Gallery, 4) => self.live(),
            (Screen::Settings { .. } | Screen::Gallery, 1) => self.navigate(Direction::Left),
            (Screen::Settings { .. } | Screen::Gallery, 3) => self.navigate(Direction::Right),
            _ => (),
        }
    }
    pub fn tick(&mut self) {
        if self
            .battery_read
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.battery_read = Some(Instant::now());
            let path = std::path::Path::new("/sys/class/power_supply/bq27220-0");
            self.battery = fs::read_to_string(path.join("capacity"))
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .filter(|v| *v <= 100);
            self.charging =
                fs::read_to_string(path.join("status")).is_ok_and(|s| s.trim() == "Charging");
            self.dirty = true;
        }
        if self.notice.as_ref().is_some_and(|(_, t)| {
            (self.media.is_some() || self.screen == Screen::Gallery)
                && t.elapsed() > Duration::from_secs(4)
        }) {
            self.notice = None;
            self.dirty = true;
        }
        if self.save.as_ref().is_some_and(|job| job.is_finished()) {
            let result = self
                .save
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(std::io::Error::other("JPEG worker stopped")));
            let msg = match result {
                Ok(()) => self.tr("Saved", "Сохранено", "Guardado"),
                Err(e) => {
                    eprintln!("Camera: {e}");
                    if e.kind() == std::io::ErrorKind::StorageFull {
                        self.tr(
                            "Not enough storage",
                            "Недостаточно места",
                            "Espacio insuficiente",
                        )
                    } else {
                        self.tr("Photo not saved", "Снимок не сохранён", "Foto no guardada")
                    }
                }
            };
            self.notify(msg);
            self.dirty = true;
        }
        if self.screen == Screen::Gallery {
            let start = self.top_row * COLUMNS;
            self.dirty |= self
                .thumbnails
                .update(&self.entries[start..self.entries.len().min(start + VISIBLE)]);
        }
        let Some(m) = self.media.as_mut() else { return };
        if let Some(frame) = m.frame() {
            self.frame = Some(frame);
            self.dirty = true;
        }
        let rec = m.recording;
        match m.complete() {
            Ok(false) => return,
            Ok(true) => {
                // A still image may arrive while the child is exiting.
                if let Some(frame) = m.frame() {
                    self.frame = Some(frame);
                }
                let space = m.space;
                self.media.take();
                if rec {
                    if self.quit_after {
                        self.exit = true;
                    } else {
                        self.live();
                        let msg = match space {
                            Space::Critical => self.tr(
                                "Saved: low storage",
                                "Сохранено. Мало места",
                                "Guardado. Poco espacio",
                            ),
                            Space::Unknown => self.tr(
                                "Saved: storage check failed",
                                "Сохранено. Не удалось проверить место",
                                "Guardado. Error al comprobar espacio",
                            ),
                            _ => self.tr("Saved", "Сохранено", "Guardado"),
                        };
                        self.notify(msg);
                    }
                }
            }
            Err(e) => {
                eprintln!("Camera pipeline: {e}");
                self.media.take();
                let full = e.kind() == std::io::ErrorKind::StorageFull;
                self.quit_after = false;
                if self.screen == Screen::Confirm {
                    self.screen = Screen::Live;
                }
                let msg = if full {
                    self.tr(
                        "Not saved: storage full",
                        "Не сохранено. Нет места",
                        "Sin guardar. Espacio agotado",
                    )
                } else if rec {
                    self.tr(
                        "Check microphone and camera",
                        "Проверьте микрофон и камеру",
                        "Revise el micrófono y la cámara",
                    )
                } else {
                    self.tr(
                        "Capture or playback failed",
                        "Ошибка камеры или просмотра",
                        "Error de cámara o reproducción",
                    )
                };
                self.notify(msg);
                if rec {
                    self.live();
                }
            }
        }
        self.dirty = true;
    }
    fn paint_gallery(&self, image: &mut Pixmap) {
        let t = &self.theme;
        font::text(
            image,
            4,
            4,
            self.tr("Gallery", "Галерея", "Galería"),
            t.accent,
            32,
        );
        if self.entries.is_empty() {
            font::text(
                image,
                4,
                32,
                self.tr("No captures", "Нет снимков и видео", "Sin capturas"),
                t.muted,
                36,
            );
            return;
        }
        let start = self.top_row * COLUMNS;
        for (slot, path) in self.entries.iter().skip(start).take(VISIBLE).enumerate() {
            let x = 2 + (slot % COLUMNS) as i32 * 78;
            let y = 17 + (slot / COLUMNS) as i32 * 45;
            let active = start + slot == self.choice;
            chrome::rounded(
                image,
                (x, y, 76, 44),
                2,
                if active { t.accent } else { t.surface },
            );
            let video = path.extension().is_some_and(|ext| ext == "mp4");
            if let Some(pix) = self.thumbnails.get(path) {
                image.draw_pixmap(
                    x + 2,
                    y + 2,
                    pix.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
                if video {
                    chrome::rounded(image, (x + 3, y + 3, 9, 9), 2, t.surface);
                    for dx in 0..3 {
                        chrome::rounded(image, (x + 5 + dx, y + 5 + dx, 1, 5 - dx * 2), 0, t.text);
                    }
                }
            } else {
                font::centered(
                    image,
                    x + 38,
                    y + 18,
                    if video { "MP4" } else { "JPG" },
                    if active { t.background } else { t.muted },
                    3,
                );
            }
        }
        let total = self.entries.len().div_ceil(COLUMNS);
        if total > ROWS {
            let track = 132;
            let height = (track * ROWS / total).max(5);
            let pos = (track - height) * self.top_row / (total - ROWS);
            chrome::rounded(image, (316, 17, 3, track as i32), 1, t.surface);
            chrome::rounded(image, (316, 17 + pos as i32, 3, height as i32), 1, t.accent);
        }
    }
    pub fn paint(&self, image: &mut Pixmap) {
        let t = &self.theme;
        image.fill(chrome::rgb(t.background));
        if let Some(frame) = self.frame.as_ref().map(|f| &f.preview) {
            image.draw_pixmap(
                (320 - frame.width() as i32) / 2,
                5,
                frame.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        let back = self.tr("Back", "Назад", "Atrás");
        let select = self.tr("Select", "Выбрать", "Elegir");
        let delete = self.tr("Delete", "Удалить", "Borrar");
        let labels = match self.screen {
            Screen::Live => {
                let rec = self.recording();
                if let Some(m) = self.media.as_ref().filter(|m| m.recording) {
                    let sec = m.started.elapsed().as_secs();
                    chrome::rounded(image, (2, 2, 76, 14), 2, t.surface);
                    chrome::rounded(image, (5, 6, 6, 6), 3, t.error);
                    font::text(
                        image,
                        15,
                        5,
                        &format!("{:02}:{:02}", sec / 60, sec % 60),
                        t.text,
                        7,
                    );
                } else {
                    font::text(
                        image,
                        4,
                        4,
                        if self.save.is_some() {
                            self.tr("Saving", "Сохранение", "Guardando")
                        } else if self.prefs.video {
                            self.tr("Video", "Видео", "Vídeo")
                        } else {
                            self.tr("Photo", "Фото", "Foto")
                        },
                        t.text,
                        9,
                    );
                }
                [
                    if self.save.is_some() {
                        "…"
                    } else if rec {
                        self.tr("Stop", "Стоп", "Parar")
                    } else if self.prefs.video {
                        self.tr("Record", "Запись", "Grabar")
                    } else {
                        self.tr("Shoot", "Снять", "Foto")
                    },
                    if rec {
                        ""
                    } else if self.prefs.video {
                        if self.prefs.hd {
                            "1080p"
                        } else {
                            "720p"
                        }
                    } else if self.prefs.photo.wide {
                        "16:9"
                    } else {
                        "4:3"
                    },
                    if rec {
                        ""
                    } else {
                        self.tr("Gallery", "Альбом", "Álbum")
                    },
                    if rec {
                        ""
                    } else if self.prefs.video {
                        self.tr("Photo", "Фото", "Foto")
                    } else {
                        self.tr("Video", "Видео", "Vídeo")
                    },
                    self.tr("Exit", "Выход", "Salir"),
                ]
            }
            Screen::Gallery => {
                self.paint_gallery(image);
                [
                    select,
                    "←",
                    if self.entries.is_empty() { "" } else { delete },
                    "→",
                    back,
                ]
            }
            Screen::ConfirmDelete => {
                self.paint_gallery(image);
                chrome::panel(image, (6, 52, 308, 48), t.surface, t.border);
                font::centered(
                    image,
                    160,
                    60,
                    self.tr(
                        "Delete this file?",
                        "Удалить этот файл?",
                        "¿Borrar este archivo?",
                    ),
                    t.text,
                    36,
                );
                if let Some(name) = self.entries.get(self.choice).and_then(|p| p.file_name()) {
                    font::centered(image, 160, 80, &name.to_string_lossy(), t.muted, 36);
                }
                [delete, "", "", "", self.tr("Cancel", "Отмена", "Volver")]
            }
            Screen::Settings { hd, photo } => {
                image.fill(chrome::rgb(t.background));
                let title = if self.prefs.video {
                    self.tr("Video mode", "Режим видео", "Modo de vídeo")
                } else {
                    self.tr("Photo mode", "Режим фото", "Modo de foto")
                };
                font::text(image, 5, 4, title, t.accent, 34);
                let first = if self.prefs.video {
                    (
                        self.tr("Quality", "Качество", "Calidad"),
                        if hd { "1080p" } else { "720p" },
                    )
                } else {
                    (
                        self.tr("Aspect ratio", "Формат", "Formato"),
                        if photo.wide { "16:9" } else { "4:3" },
                    )
                };
                let detail = (
                    self.tr("Resolution", "Разрешение", "Resolución"),
                    if photo.full {
                        self.tr("8 MP", "8 Мп", "8 MP")
                    } else {
                        self.tr("2 MP", "2 Мп", "2 MP")
                    },
                );
                for (i, (label, value)) in std::iter::once(first)
                    .chain((!self.prefs.video).then_some(detail))
                    .enumerate()
                {
                    let y = 24 + i as i32 * 18;
                    if i == self.choice {
                        chrome::selection(image, (3, y - 3, 314, 16), t);
                    }
                    font::text(image, 7, y, label, t.text, 23);
                    font::centered(image, 267, y, &format!("← {value} →"), t.text, 11);
                }
                [self.tr("Apply", "Принять", "Aplicar"), "←", "", "→", back]
            }
            Screen::Viewer => [self.tr("Replay", "Снова", "Repetir"), "", "", "", back],
            Screen::Confirm => {
                chrome::panel(image, (9, 56, 302, 36), t.surface, t.border);
                font::centered(
                    image,
                    160,
                    69,
                    self.tr(
                        "Save video and exit?",
                        "Сохранить видео и выйти?",
                        "¿Guardar el vídeo y salir?",
                    ),
                    t.text,
                    36,
                );
                [self.tr("Save", "Да", "Sí"), "", "", "", back]
            }
        };
        const BATTERY_X: i32 = 294;
        let color = if self.battery.is_some_and(|v| v <= 15) {
            t.warning
        } else {
            t.accent
        };
        status_mask(image, "battery-frame", BATTERY_X, 1, t.text, &t.id);
        if let Some(v) = self.battery {
            chrome::rounded(
                image,
                (BATTERY_X + 2, 7, i32::from(v) * 18 / 100, 5),
                0,
                color,
            );
        }
        if self.charging {
            status_mask(image, "battery-charging", BATTERY_X, 1, t.text, &t.id);
        }
        let storage_notice = self.media.as_ref().and_then(|m| match m.space {
            Space::Low => Some(self.tr("Low storage", "Мало места на карте", "Poco espacio")),
            Space::Critical => Some(self.tr(
                "Low storage. Saving…",
                "Мало места. Сохранение…",
                "Poco espacio. Guardando…",
            )),
            Space::Unknown => Some(self.tr(
                "Storage unavailable. Saving…",
                "Карта недоступна. Сохранение…",
                "Error de almacenamiento. Guardando…",
            )),
            Space::Enough => None,
        });
        if let Some(msg) = storage_notice.or_else(|| self.notice.as_ref().map(|(s, _)| s.as_str()))
        {
            chrome::panel(image, (2, 133, 316, 19), t.surface, t.border);
            font::centered(
                image,
                160,
                138,
                msg,
                if storage_notice.is_some() {
                    t.warning
                } else {
                    t.text
                },
                38,
            );
        }
        chrome::bar(image, (0, 154, 320, 16), t);
        for (i, label) in labels.iter().enumerate() {
            if !label.is_empty() {
                let x = i as i32 * 64;
                chrome::rounded(
                    image,
                    (x + 2, 156, 60, 12),
                    2,
                    if i == 0 { t.selected } else { t.surface },
                );
                font::centered(image, x + 32, 158, label, t.text, 7);
            }
        }
    }
}

#[cfg(test)]
#[path = "unit_tests/settings.rs"]
mod tests;
