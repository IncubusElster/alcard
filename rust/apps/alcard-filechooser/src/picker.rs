use super::{component, Dialog, Mode};
use alcard_l10n::{tr, Locale};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::{Constraint, Layout},
    style::{Color, Style},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

fn visible(s: &OsStr) -> String {
    s.to_string_lossy()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                '�'
            } else {
                c
            }
        })
        .collect()
}

enum Screen {
    Browse,
    Name,
    Replace(PathBuf),
    SaveSet(Vec<PathBuf>, u16),
}

struct Picker {
    dialog: Dialog,
    locale: Locale,
    folder: PathBuf,
    entries: Vec<(OsString, bool)>,
    index: usize,
    marked: BTreeSet<PathBuf>,
    screen: Screen,
    error: String,
}

impl Picker {
    fn new(dialog: Dialog) -> io::Result<Self> {
        let folder = PathBuf::from(OsString::from_vec(dialog.folder.clone()));
        let mut picker = Self {
            dialog,
            locale: Locale::detect(),
            folder: folder.clone(),
            entries: Vec::new(),
            index: 0,
            marked: BTreeSet::new(),
            screen: Screen::Browse,
            error: String::new(),
        };
        if let Err(e) = picker.enter(&folder) {
            let home = std::env::var_os("HOME").ok_or(e)?;
            picker.enter(Path::new(&home))?;
        }
        Ok(picker)
    }
    fn enter(&mut self, folder: &Path) -> io::Result<()> {
        let folder = folder.canonicalize()?;
        let mut entries = vec![];
        for entry in fs::read_dir(&folder)? {
            let e = entry?;
            // The final choice is checked again; a symlink can change while browsing.
            let Ok(meta) = fs::metadata(e.path()) else {
                continue;
            };
            if meta.is_dir()
                || (meta.is_file() && matches!(self.dialog.mode, Mode::Open | Mode::Save))
            {
                entries.push((e.file_name(), meta.is_dir()));
            }
        }
        entries.sort_by(|(a, ad), (b, bd)| bd.cmp(ad).then_with(|| a.cmp(b)));
        if folder.parent().is_some() {
            entries.insert(0, ("..".into(), true));
        }
        self.entries = entries;
        self.folder = folder;
        self.index = 0;
        self.error.clear();
        Ok(())
    }
    fn selected(&self) -> Option<PathBuf> {
        self.entries
            .get(self.index)
            .map(|(n, _)| self.folder.join(n))
    }
    fn toggle(&mut self) {
        if let Some(path) = self.selected() {
            let valid = match self.dialog.mode {
                Mode::Open => path.is_file(),
                Mode::Directory => path.is_dir() && !path.ends_with(".."),
                _ => false,
            };
            if valid && !self.marked.remove(&path) {
                self.marked.insert(path);
            }
        }
    }
    fn save(&mut self) -> io::Result<Option<Vec<PathBuf>>> {
        if !component(OsStr::new(&self.dialog.name)) {
            return Err(io::Error::other(tr(self.locale, "fp.bad_name")));
        }
        let path = self.folder.join(&self.dialog.name);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {
                self.screen = Screen::Replace(path);
                Ok(None)
            }
            Ok(_) => Err(io::Error::other(tr(self.locale, "fp.bad_target"))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Some(vec![path])),
            Err(e) => Err(e),
        }
    }
    fn accept(&mut self) -> io::Result<Option<Vec<PathBuf>>> {
        if self.dialog.multiple && !self.marked.is_empty() {
            for p in &self.marked {
                if !(if self.dialog.mode == Mode::Directory {
                    p.is_dir()
                } else {
                    p.is_file()
                }) {
                    return Err(io::Error::other(tr(self.locale, "fp.bad_target")));
                }
            }
            return Ok(Some(self.marked.iter().cloned().collect()));
        }
        match self.dialog.mode {
            Mode::Directory => Ok(Some(vec![self.folder.clone()])),
            Mode::SaveFiles => {
                self.screen = Screen::SaveSet(save_names(&self.folder, &self.dialog.files)?, 0);
                Ok(None)
            }
            Mode::Save => {
                self.screen = Screen::Name;
                Ok(None)
            }
            Mode::Open => Ok(self.selected().filter(|p| p.is_file()).map(|p| vec![p])),
        }
    }
    fn activate(&mut self) -> io::Result<Option<Vec<PathBuf>>> {
        if let Some(path) = self.selected() {
            if path.is_dir() {
                self.enter(&path)?;
                return Ok(None);
            }
            if self.dialog.mode == Mode::Save {
                self.dialog.name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
            }
        }
        self.accept()
    }
    fn render(&self, f: &mut Frame<'_>) {
        let t = |k| tr(self.locale, k);
        let title = if self.dialog.app.is_empty() {
            t("fp.title")
        } else {
            &self.dialog.app
        };
        let footer = match self.screen {
            Screen::Name | Screen::Replace(_) | Screen::SaveSet(..) => t("fp.confirm_nav"),
            Screen::Browse if self.dialog.multiple => t("fp.multi_nav"),
            Screen::Browse if self.dialog.mode == Mode::Save => t("fp.save_nav"),
            Screen::Browse if matches!(self.dialog.mode, Mode::Directory | Mode::SaveFiles) => {
                t("fp.dir_nav")
            }
            _ => t("fp.open_nav"),
        };
        let [heading, path, body, status, nav] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(2),
            Constraint::Length(1),
        ])
        .areas(f.area());
        f.render_widget(
            Paragraph::new(visible(OsStr::new(title))).style(Style::default().fg(Color::Cyan)),
            heading,
        );
        f.render_widget(
            Paragraph::new(visible(self.folder.as_os_str())).wrap(Wrap { trim: false }),
            path,
        );
        match &self.screen {
            Screen::Browse => {
                let items = self.entries.iter().map(|(n, dir)| {
                    let marker = if self.marked.contains(&self.folder.join(n)) {
                        "* "
                    } else {
                        ""
                    };
                    ListItem::new(format!(
                        "{marker}{}{}",
                        visible(n),
                        if *dir { "/" } else { "" }
                    ))
                });
                f.render_stateful_widget(
                    List::new(items)
                        .highlight_symbol("› ")
                        .highlight_style(Style::default().fg(Color::Yellow)),
                    body,
                    &mut ListState::default().with_selected(Some(self.index)),
                );
            }
            Screen::Name => f.render_widget(
                Paragraph::new(format!(
                    "{}\n{}▏",
                    t("fp.name"),
                    visible(self.dialog.name.as_ref())
                ))
                .wrap(Wrap { trim: false }),
                body,
            ),
            Screen::SaveSet(paths, scroll) => {
                let names: Vec<_> = paths.iter().map(|p| visible(p.as_os_str())).collect();
                f.render_widget(
                    Paragraph::new(names.join("\n"))
                        .wrap(Wrap { trim: false })
                        .scroll((*scroll, 0)),
                    body,
                );
            }
            Screen::Replace(p) => f.render_widget(
                Paragraph::new(format!("{}\n{}", t("fp.overwrite"), visible(p.as_os_str())))
                    .wrap(Wrap { trim: false }),
                body,
            ),
        }
        let hint = if self.error.is_empty() {
            visible(self.dialog.title.as_ref())
        } else {
            self.error.clone()
        };
        f.render_widget(Paragraph::new(hint).wrap(Wrap { trim: false }), status);
        f.render_widget(
            Paragraph::new(footer).style(Style::default().fg(Color::Cyan)),
            nav,
        );
    }
}

// SaveFiles returns unoccupied names without modifying the filesystem.
pub(super) fn save_names(folder: &Path, names: &[Vec<u8>]) -> io::Result<Vec<PathBuf>> {
    let mut selected = Vec::new();
    for raw in names {
        let original = Path::new(OsStr::from_bytes(raw));
        if !component(original.as_os_str()) {
            return Err(io::Error::other("Invalid basename"));
        }
        let mut path = folder.join(original);
        let mut n = 1;
        loop {
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound && !selected.contains(&path) => break,
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            let mut name = original.file_stem().unwrap_or_default().to_owned();
            name.push(format!(" ({n})"));
            if let Some(ext) = original.extension() {
                name.push(".");
                name.push(ext);
            }
            path = folder.join(name);
            n += 1;
        }
        selected.push(path);
    }
    Ok(selected)
}

fn choose(p: &mut Picker) -> io::Result<Option<Vec<PathBuf>>> {
    let mut terminal = ratatui::try_init()?;
    let result = (|| loop {
        terminal.draw(|f| p.render(f))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Ok(None);
        }
        p.error.clear();
        let action = match &mut p.screen {
            Screen::Name => match key.code {
                KeyCode::Esc => {
                    p.screen = Screen::Browse;
                    continue;
                }
                KeyCode::Enter => p.save(),
                KeyCode::Backspace => {
                    p.dialog.name.pop();
                    continue;
                }
                KeyCode::Char(c) if !c.is_control() && c != '/' && p.dialog.name.len() < 255 => {
                    p.dialog.name.push(c);
                    continue;
                }
                _ => continue,
            },
            Screen::SaveSet(paths, scroll) => match key.code {
                KeyCode::Enter | KeyCode::Char('4') => return Ok(Some(paths.clone())),
                KeyCode::Esc | KeyCode::Char('8') => {
                    p.screen = Screen::Browse;
                    continue;
                }
                KeyCode::Down | KeyCode::Char('x' | 'ч') => {
                    *scroll = scroll.saturating_add(1);
                    continue;
                }
                KeyCode::Up | KeyCode::Char('f' | 'а') => {
                    *scroll = scroll.saturating_sub(1);
                    continue;
                }
                _ => continue,
            },
            Screen::Replace(path) => match key.code {
                KeyCode::Enter | KeyCode::Char('4') => return Ok(Some(vec![path.clone()])),
                KeyCode::Esc | KeyCode::Char('8') => {
                    p.screen = Screen::Name;
                    continue;
                }
                _ => continue,
            },
            Screen::Browse => match key.code {
                KeyCode::Esc | KeyCode::Char('8') => return Ok(None),
                KeyCode::Up | KeyCode::Char('f' | 'а') => {
                    p.index = p.index.saturating_sub(1);
                    continue;
                }
                KeyCode::Down | KeyCode::Char('x' | 'ч') => {
                    p.index = (p.index + 1).min(p.entries.len().saturating_sub(1));
                    continue;
                }
                KeyCode::Backspace => {
                    let parent = p.folder.parent().map(Path::to_owned);
                    if let Some(path) = parent {
                        if let Err(e) = p.enter(&path) {
                            p.error = e.to_string()
                        }
                    }
                    continue;
                }
                KeyCode::Enter | KeyCode::Char('4') => p.activate(),
                KeyCode::Char('5' | ' ') if p.dialog.multiple => {
                    p.toggle();
                    continue;
                }
                KeyCode::Char('6') => p.accept(),
                _ => continue,
            },
        };
        match action {
            Ok(Some(paths)) => return Ok(Some(paths)),
            Ok(None) => {}
            Err(e) => p.error = e.to_string(),
        }
    })();
    ratatui::restore();
    result
}
pub fn run(dir: &Path) -> io::Result<()> {
    let dialog = serde_json::from_slice(&fs::read(dir.join("request"))?)?;
    if let Some(paths) = choose(&mut Picker::new(dialog)?)? {
        let bytes: Vec<_> = paths.iter().map(|p| p.as_os_str().as_bytes()).collect();
        fs::write(dir.join("selection"), serde_json::to_vec(&bytes)?)?;
    }
    Ok(())
}
