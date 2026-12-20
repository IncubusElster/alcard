//! Keyboard-driven settings frontend. Services run outside the render loop.
use alcard_input::{interpret, Intent};
use alcard_l10n::{tr, Locale};
use alcard_settings_core::pairing;
use alcard_settings_core::{
    preferences,
    settings::{
        self,
        access::{Control, Edit},
        Action, Adjustment, Operation, Page, Row,
    },
};
use crossterm::{
    event::{self, Event, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    layout::{Constraint, Layout},
    style::Style,
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
    DefaultTerminal, Frame,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{
    io,
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use zeroize::Zeroizing;

use alcard_setup_core::zones::Zones;

mod adjustment;
mod networks;

enum Dialog {
    Zones(Zones),
    Ready,
    List,
    Edit {
        prompt: String,
        operation: Operation,
        text: Zeroizing<String>,
        secret: bool,
    },
    Choose {
        prompt: String,
        operation: Operation,
        values: Vec<String>,
        index: usize,
    },
    Confirm {
        prompt: String,
        operation: Operation,
        value: String,
    },
    Detail(String),
    Pair {
        prompt: pairing::Prompt,
        reply: Option<pairing::Reply>,
        text: Zeroizing<String>,
    },
}
enum ResultEvent {
    Rows(io::Result<Vec<Row>>),
    Applied(io::Result<()>),
    Progress(String, Option<u16>),
    Updated(io::Result<&'static str>),
}
struct Browser {
    appearance: crate::appearance::Appearance,
    trail: Vec<(Page, usize)>,
    network: networks::Refresh,
    steps: Option<adjustment::Steps>,
    after_steps: Option<Intent>,
    brightness: Option<(u32, std::time::Instant)>,
    rows: Vec<Row>,
    dialog: Dialog,
    status: String,
    job: Option<Receiver<ResultEvent>>,
    loading: bool,
    updating: bool,
    update_percent: Option<u16>,
    leave_after_apply: bool,
    cancel_job: Option<Arc<AtomicBool>>,
    pairing: Option<pairing::Session>,
    locale: Locale,
}
fn locale() -> Locale {
    preferences::system_language()
        .and_then(Locale::from_code)
        .unwrap_or_else(super::cli_locale)
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}
fn value(locale: Locale, s: &str) -> String {
    match s {
        "on" => tr(locale, "s.on"),
        "off" => tr(locale, "s.off"),
        "en" => tr(locale, "language.en"),
        "ru" => tr(locale, "language.ru"),
        "es" => tr(locale, "language.es"),
        _ => return clean(s),
    }
    .into()
}
fn label(locale: Locale, r: &Row) -> String {
    let name = if r.key.is_empty() {
        ""
    } else {
        tr(locale, r.key)
    };
    let v = if r.key == "s.syslang"
        || matches!(r.action, Action::Apply(_, _) | Action::Confirm(_, _))
    {
        value(locale, &r.value)
    } else {
        clean(&r.value)
    };
    match (name.is_empty(), v.is_empty()) {
        (true, _) => v,
        (_, true) => name.into(),
        _ => format!("{name}  {v}"),
    }
}
fn mode(locale: Locale, v: &str) -> String {
    let key = match v {
        "off" | "none" | "no" => "ac.deny",
        "on" | "yes" => "ac.allow",
        "ro" => "ac.ro",
        "rw" => "ac.rw",
        "create" => "ac.create",
        "block-inherited" => "ac.block",
        "inherit" => "ac.inherit",
        "unreported" => "ac.unreported",
        "no-rule" => "ac.no_rule",
        "see" => "ac.see",
        "talk" => "ac.talk",
        "own" => "ac.own",
        "ask" => "ac.ask",
        "unset" => "ac.unset",
        _ => return clean(v.strip_prefix('=').unwrap_or(v)),
    };
    tr(locale, key).into()
}
fn access_label(locale: Locale, row: &Row, expanded: u8, width: usize) -> String {
    let name = label(locale, row);
    match &row.action {
        Action::Group(i) => format!(
            "{} {name}",
            if expanded & (1 << i) == 0 {
                "▸"
            } else {
                "▾"
            }
        ),
        Action::Inline(control)
            if control.checkbox() && control.options.contains(&control.current.as_str()) =>
        {
            format!(
                "  [{}] {name}",
                if control.current == control.options[1] {
                    "x"
                } else {
                    " "
                }
            )
        }
        Action::Inline(control) => {
            // Keep both the rule name and the mode visible on a 40-column screen.
            let v = mode(locale, &control.current);
            let right = clip(&v, (width / 2).min(16));
            let left = clip(
                &name,
                width.saturating_sub(ratatui::text::Line::from(right.as_str()).width() + 3),
            );
            let occupied = ratatui::text::Line::from(left.as_str()).width()
                + ratatui::text::Line::from(right.as_str()).width()
                + 2;
            format!(
                "  {left}{}{right}",
                " ".repeat(width.saturating_sub(occupied).max(1))
            )
        }
        _ => name,
    }
}
fn clip(s: &str, width: usize) -> String {
    if ratatui::text::Line::from(s).width() <= width {
        return s.into();
    }
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let next = i + c.len_utf8();
        if ratatui::text::Line::from(&s[..next]).width() >= width {
            break;
        }
        end = next;
    }
    format!("{}…", &s[..end])
}
fn rule_detail(locale: Locale, control: &Control) -> String {
    format!(
        "{} · {}\n{}",
        tr(locale, control.origin),
        mode(locale, &control.current),
        clean_detail(&control.detail)
    )
}
fn clean_detail(s: &str) -> String {
    s.lines().map(clean).collect::<Vec<_>>().join("\n")
}
fn worker(f: impl FnOnce() -> ResultEvent + Send + 'static) -> Receiver<ResultEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}
impl Browser {
    fn new() -> Self {
        Self {
            appearance: crate::appearance::Appearance::new(),
            trail: vec![(Page::Home, 0)],
            network: networks::Refresh::default(),
            steps: None,
            after_steps: None,
            brightness: None,
            rows: settings::rows(&Page::Home).expect("static home menu"),
            dialog: Dialog::List,
            status: String::new(),
            job: None,
            loading: false,
            updating: false,
            update_percent: None,
            leave_after_apply: false,
            cancel_job: None,
            pairing: None,
            locale: locale(),
        }
    }
    pub fn editing(&self) -> bool {
        matches!(
            &self.dialog,
            Dialog::Edit { .. }
                | Dialog::Pair {
                    prompt: pairing::Prompt::Pin | pairing::Prompt::Passkey,
                    ..
                }
        ) || matches!(&self.dialog, Dialog::Zones(zones) if zones.editing())
    }
    fn input_intent(&self, key: alcard_input::Key) -> Intent {
        if let Dialog::Zones(zones) = &self.dialog {
            return zones.input_intent(key);
        }
        interpret(key, self.editing())
    }
    fn reload(&mut self) {
        self.network.pause();
        self.steps = None;
        let page = self.trail.last().unwrap().0.clone();
        self.loading = true;
        self.job = Some(worker(move || ResultEvent::Rows(settings::rows(&page))));
    }
    fn poll(&mut self) {
        self.poll_network();
        if self.job.is_none() {
            self.poll_steps();
        }
        if let Some(session) = &self.pairing {
            match session.events.try_recv() {
                Ok(pairing::Event::Prompt(prompt, reply)) => {
                    self.dialog = Dialog::Pair {
                        prompt,
                        reply,
                        text: Zeroizing::default(),
                    }
                }
                Ok(pairing::Event::PromptClosed) => {
                    if matches!(self.dialog, Dialog::Pair { .. }) {
                        self.dialog = Dialog::List;
                    }
                }
                Ok(pairing::Event::Done(result)) => {
                    self.pairing = None;
                    self.dialog = Dialog::List;
                    self.finished(result);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pairing = None;
                    self.dialog = Dialog::List;
                    self.finished(Err(io::Error::other("BlueZ agent closed")));
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(result) = self.job.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(e) => Some(e),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(ResultEvent::Applied(Err(io::Error::other(
                "Worker stopped",
            )))),
        }) else {
            return;
        };
        if let ResultEvent::Progress(message, percent) = result {
            self.update_percent = percent;
            self.status = message;
            return;
        }
        self.updating = false;
        self.job = None;
        self.loading = false;
        self.cancel_job = None;
        match result {
            ResultEvent::Rows(Ok(rows)) => {
                self.rows = rows;
                let (page, current) = self.trail.last_mut().unwrap();
                *current = if *page == Page::Network {
                    self.network.restore(&self.rows)
                } else {
                    (*current).min(self.rows.len().saturating_sub(1))
                };
                if self
                    .rows
                    .get(*current)
                    .is_some_and(|r| matches!(r.action, Action::Caption))
                {
                    *current = next_row(&self.rows, *current, true);
                }
            }
            ResultEvent::Rows(Err(error)) => {
                self.rows.clear();
                self.status = self.problem(error);
            }
            ResultEvent::Updated(Ok(key)) => {
                self.status = tr(self.locale, key).into();
                if key == "s.os_ready" {
                    self.dialog = Dialog::Ready;
                } else {
                    self.reload();
                }
            }
            ResultEvent::Updated(Err(e)) => {
                self.finished(Err(e));
                self.dialog = Dialog::Detail(self.status.clone());
            }
            ResultEvent::Progress(..) => unreachable!(),
            ResultEvent::Applied(r) => self.finished(r),
        }
    }
    fn problem(&self, e: io::Error) -> String {
        format!(
            "{} · {}",
            tr(self.locale, "s.unavailable"),
            clean(&e.to_string())
        )
    }
    fn finished(&mut self, r: io::Result<()>) {
        if r.is_err() {
            self.after_steps = None;
            self.brightness = None;
        }
        if std::mem::take(&mut self.leave_after_apply) && r.is_ok() && self.trail.len() > 1 {
            self.trail.pop();
        }
        self.locale = locale();
        self.status = match r {
            Ok(()) => tr(self.locale, "s.saved").into(),
            Err(e) => self.problem(e),
        };
        self.reload();
    }
    fn execute(
        &mut self,
        op: Operation,
        data: Zeroizing<String>,
        terminal: &mut DefaultTerminal,
    ) -> io::Result<()> {
        self.leave_after_apply = matches!(
            &op,
            Operation::Profile {
                field: "forget",
                ..
            } | Operation::Bluetooth("remove", _)
        );
        if let Operation::Atomic(action) = op {
            let (tx, rx) = mpsc::channel();
            let locale = self.locale;
            self.status = tr(locale, "s.wait").into();
            self.job = Some(rx);
            self.updating = true;
            self.update_percent = None;
            let cancel = Arc::new(AtomicBool::new(false));
            if action == settings::UpdateAction::Check {
                self.cancel_job = Some(cancel.clone());
            }
            thread::spawn(move || {
                let result = action.run(
                    &data,
                    &cancel,
                    |message, percent| {
                        let _ = tx.send(ResultEvent::Progress(message, percent));
                    },
                    locale,
                );
                let _ = tx.send(ResultEvent::Updated(result));
            });
        } else if let Operation::Bluetooth("pair", addr) = op {
            self.pairing = Some(pairing::Session::start(addr));
            self.status = tr(self.locale, "s.wait").into();
        } else if let Some(mut cmd) = match op.terminal_command(&data) {
            Ok(cmd) => cmd,
            Err(e) => {
                self.finished(Err(e));
                return Ok(());
            }
        } {
            let result = external(terminal, &mut cmd);
            if result.is_ok() && matches!(op, Operation::System("language")) {
                settings::reload_shell();
            }
            self.finished(result);
        } else {
            if let Operation::Wifi { iface, ssid } = op {
                let cancel = Arc::new(AtomicBool::new(false));
                self.cancel_job = Some(cancel.clone());
                self.job = Some(worker(move || {
                    ResultEvent::Applied(alcard_settings_core::network::connect_until(
                        &iface, &ssid, &data, &cancel,
                    ))
                }));
                return Ok(());
            }
            self.loading = false;
            self.job = Some(worker(move || ResultEvent::Applied(op.apply(&data))));
        }
        Ok(())
    }
    // Coalesce rapid key presses into one privileged backlight change.
    pub fn flush_adjustments(&mut self, terminal: &mut DefaultTerminal) -> io::Result<bool> {
        if self.job.is_some() || self.steps.is_some() {
            return Ok(false);
        }
        let Some((_, at)) = self.brightness else {
            if let Some(intent) = self.after_steps.take() {
                return self.handle(intent, terminal);
            }
            return Ok(false);
        };
        if self.after_steps.is_none() && at.elapsed() < Duration::from_millis(300) {
            return Ok(false);
        }
        self.brightness = None;
        if let Some(level) = self.rows.iter().find_map(|r| match r.action {
            Action::Adjust(Adjustment::Brightness, level) => Some(level),
            _ => None,
        }) {
            self.execute(
                Operation::System("brightness"),
                Zeroizing::new(level.to_string()),
                terminal,
            )?;
        }
        Ok(false)
    }
    fn adjust(&mut self, forward: bool, terminal: &mut DefaultTerminal) -> io::Result<()> {
        if self.job.is_some() || self.after_steps.is_some() {
            return Ok(());
        }
        let (_, index) = self.trail.last().unwrap();
        if let Some(Row {
            action: Action::Adjust(control, level),
            ..
        }) = self.rows.get_mut(*index)
        {
            if *control == Adjustment::Brightness {
                let next = Adjustment::next_brightness(*level, forward);
                if next != *level {
                    let original = self.brightness.map_or(*level, |(original, _)| original);
                    *level = next;
                    self.brightness =
                        (next != original).then(|| (original, std::time::Instant::now()));
                    self.status.clear();
                }
            } else {
                let target = *control;
                self.queue_step(target, forward);
            }
            return Ok(());
        }
        if let Some(Row {
            action: Action::Inline(control),
            ..
        }) = self.rows.get(*index)
        {
            if !control.checkbox() {
                if let Some(next) = control.step(forward) {
                    let op = Operation::Access(control.edit.clone());
                    self.execute(op, Zeroizing::new(next.into()), terminal)?;
                }
            }
        }
        Ok(())
    }
    fn handle(&mut self, intent: Intent, terminal: &mut DefaultTerminal) -> io::Result<bool> {
        if self.pairing.is_some() {
            if matches!(intent, Intent::Quit | Intent::CancelEdit | Intent::Soft(4)) {
                self.pairing = None;
                self.dialog = Dialog::List;
                self.status = tr(self.locale, "s.cancelled").into();
                self.reload();
            } else if let Dialog::Pair {
                prompt,
                reply,
                text,
            } = &mut self.dialog
            {
                match intent {
                    Intent::Insert(c)
                        if text.len() < 16
                            && (!matches!(prompt, pairing::Prompt::Passkey)
                                || c.is_ascii_digit()) =>
                    {
                        text.push(c)
                    }
                    Intent::Erase => {
                        text.pop();
                    }
                    Intent::CommitEdit | Intent::Soft(0) if reply.is_some() => {
                        let valid = match prompt {
                            pairing::Prompt::Pin => !text.is_empty() && text.len() <= 16,
                            pairing::Prompt::Passkey => !text.is_empty() && text.len() <= 6,
                            pairing::Prompt::Confirm(_) => true,
                            _ => false,
                        };
                        if valid {
                            if let Some(sender) = reply.take() {
                                let _ = sender.try_send(text.to_string());
                            }
                            self.dialog = Dialog::List;
                        }
                    }
                    _ => {}
                }
            }
            return Ok(false);
        }
        if self.job.is_some() {
            if matches!(intent, Intent::Soft(4) | Intent::Quit) {
                if self.loading {
                    self.job = None;
                    self.loading = false;
                    if self.trail.len() > 1 {
                        self.trail.pop();
                        self.reload();
                    } else {
                        return Ok(true);
                    }
                } else if let Some(cancel) = &self.cancel_job {
                    cancel.store(true, Ordering::Release);
                }
            }
            return Ok(false);
        }
        if let Dialog::Zones(zones) = &mut self.dialog {
            if zones.editing() {
                zones.handle(intent);
                return Ok(false);
            }
        }
        // Keep the worker alive until all queued presses have been saved.
        if self.after_steps.is_some() {
            return Ok(false);
        }
        if self.adjusting() && matches!(intent, Intent::Quit | Intent::Soft(4 | 2)) {
            self.after_steps = Some(intent);
            return Ok(false);
        }
        if self.brightness.is_some() && matches!(intent, Intent::Soft(0 | 1)) {
            return Ok(false);
        }
        if intent == Intent::Quit {
            return Ok(true);
        }
        if self.network_list() && self.network_key(intent) {
            return Ok(false);
        }
        let mut execute = None;
        match &mut self.dialog {
            Dialog::List => {
                let (page, index) = self.trail.last_mut().unwrap();
                match intent {
                    Intent::Soft(4) => {
                        if *page == Page::Home {
                            return Ok(true);
                        }
                        self.trail.pop();
                        self.status.clear();
                        self.reload();
                    }
                    Intent::Soft(2) => {
                        self.status.clear();
                        self.reload();
                    }
                    Intent::FocusNext | Intent::Down => *index = next_row(&self.rows, *index, true),
                    Intent::Up => *index = next_row(&self.rows, *index, false),
                    Intent::Soft(3) => {
                        if let Some(Row {
                            action: Action::Inline(c),
                            ..
                        }) = self.rows.get(*index)
                        {
                            if c.reset {
                                execute = Some((
                                    Operation::Access(c.edit.clone()),
                                    Zeroizing::new("inherit".into()),
                                ));
                            }
                        }
                    }
                    Intent::Soft(0) | Intent::Soft(1) => {
                        let Some(r) = self.rows.get(*index) else {
                            if !self.status.is_empty() {
                                self.dialog = Dialog::Detail(self.status.clone());
                            }
                            return Ok(false);
                        };
                        let prompt = label(self.locale, r);
                        self.dialog = match r.action.clone() {
                            Action::Group(group) => {
                                if let Page::Access(_, expanded) = page {
                                    *expanded ^= 1 << group;
                                    self.status.clear();
                                    if *expanded & (1 << group) == 0 {
                                        let start = *index + 1;
                                        let children = self.rows[start..]
                                            .iter()
                                            .take_while(|r| {
                                                !matches!(
                                                    r.action,
                                                    Action::Group(_)
                                                        | Action::Confirm(
                                                            Operation::Access(Edit::Reset(_)),
                                                            _
                                                        )
                                                )
                                            })
                                            .count();
                                        self.rows.drain(start..start + children);
                                    } else {
                                        self.reload();
                                    }
                                }
                                Dialog::List
                            }
                            Action::Inline(c) if intent == Intent::Soft(0) => Dialog::Detail(
                                format!("{prompt}\n{}", rule_detail(self.locale, &c)),
                            ),
                            Action::Inline(c) if c.text => Dialog::Edit {
                                prompt,
                                operation: Operation::Access(c.edit),
                                text: Zeroizing::new(
                                    c.current.strip_prefix('=').unwrap_or("").into(),
                                ),
                                secret: false,
                            },
                            Action::Inline(c) => {
                                if c.checkbox() {
                                    let next = if c.current == c.options[1] {
                                        c.options[0]
                                    } else {
                                        c.options[1]
                                    };
                                    execute = Some((
                                        Operation::Access(c.edit),
                                        Zeroizing::new(next.into()),
                                    ));
                                }
                                Dialog::List
                            }
                            Action::Caption | Action::Connected { .. } | Action::Adjust(..) => {
                                Dialog::List
                            }
                            Action::Read => Dialog::Detail(prompt),
                            Action::Open(next) => {
                                self.trail.push((next, 0));
                                self.rows.clear();
                                self.status.clear();
                                self.reload();
                                Dialog::List
                            }
                            Action::Edit(operation) => Dialog::Edit {
                                prompt: tr(self.locale, r.key).into(),
                                operation,
                                text: Zeroizing::new(r.value.clone()),
                                secret: false,
                            },
                            Action::Password(operation) => Dialog::Edit {
                                prompt: format!("{} · {prompt}", tr(self.locale, "s.password")),
                                operation,
                                text: Zeroizing::new(String::new()),
                                secret: true,
                            },
                            Action::Select(Operation::System("timezone"), values) => {
                                Dialog::Zones(Zones::new(values, &r.value))
                            }
                            Action::Select(operation, values) => {
                                let values =
                                    if matches!(operation, Operation::Preference(None, "theme")) {
                                        preferences::ConfigSource::from_environment(
                                            Default::default(),
                                        )
                                        .theme_names()
                                    } else {
                                        values
                                    };
                                let index = values.iter().position(|v| v == &r.value).unwrap_or(0);
                                Dialog::Choose {
                                    prompt,
                                    operation,
                                    values,
                                    index,
                                }
                            }
                            Action::Apply(op, data) => {
                                execute = Some((op, Zeroizing::new(data)));
                                Dialog::List
                            }
                            Action::Confirm(operation, value) => Dialog::Confirm {
                                prompt,
                                operation,
                                value,
                            },
                        };
                    }
                    _ => {}
                }
            }
            Dialog::Ready => match intent {
                Intent::Soft(0) => {
                    self.dialog = Dialog::List;
                    execute = Some((Operation::Reboot, Zeroizing::default()));
                }
                Intent::Soft(4) => {
                    self.dialog = Dialog::List;
                    self.status.clear();
                    self.reload();
                }
                _ => {}
            },
            Dialog::Zones(zones) => match intent {
                Intent::Soft(0) => {
                    if let Some(name) = zones.name() {
                        execute =
                            Some((Operation::System("timezone"), Zeroizing::new(name.into())));
                        self.dialog = Dialog::List;
                    }
                }
                Intent::Soft(4) => self.dialog = Dialog::List,
                other => zones.handle(other),
            },
            Dialog::Edit {
                operation, text, ..
            } => match intent {
                Intent::Insert(c) if text.len() + c.len_utf8() <= 4096 => text.push(c),
                Intent::Erase => {
                    text.pop();
                }
                Intent::CommitEdit => {
                    if matches!(operation, Operation::Access(Edit::Rule(..))) {
                        text.insert(0, '=');
                    }
                    execute = Some((operation.clone(), std::mem::take(text)));
                    self.dialog = Dialog::List;
                }
                Intent::CancelEdit => self.dialog = Dialog::List,
                _ => {}
            },
            Dialog::Choose {
                operation,
                values,
                index,
                ..
            } => match intent {
                Intent::FocusNext | Intent::Down => *index = (*index + 1) % values.len(),
                Intent::Up => {
                    *index = if *index == 0 {
                        values.len() - 1
                    } else {
                        *index - 1
                    }
                }
                Intent::Soft(0) => {
                    execute = Some((operation.clone(), Zeroizing::new(values[*index].clone())));
                    self.dialog = Dialog::List;
                }
                Intent::Soft(4) => self.dialog = Dialog::List,
                _ => {}
            },
            Dialog::Confirm {
                operation, value, ..
            } => match intent {
                Intent::Soft(0) => {
                    execute = Some((operation.clone(), Zeroizing::new(std::mem::take(value))));
                    self.dialog = Dialog::List;
                }
                Intent::Soft(4) => self.dialog = Dialog::List,
                _ => {}
            },
            Dialog::Detail(_) => self.dialog = Dialog::List,
            Dialog::Pair { .. } => {}
        }
        if let Some((op, data)) = execute {
            self.execute(op, data, terminal)?;
        }
        Ok(false)
    }
    fn render(&self, frame: &mut Frame<'_>) {
        let style = &self.appearance;
        let palette = &style.theme;
        let area = frame.area();
        frame.buffer_mut().set_style(area, style.base());
        let t = |k| tr(self.locale, k);
        let (page, index) = self.trail.last().unwrap();
        let [title, body, status, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .areas(area);
        frame.render_widget(
            Paragraph::new(match page {
                Page::Access(install, _) => format!("{} · {}", t(page.title()), install.app_id()),
                _ => t(page.title()).into(),
            })
            .style(Style::default().fg(style.color(palette.text))),
            title,
        );
        if self.updating {
            let [phase, bar] =
                Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(body);
            frame.render_widget(
                Paragraph::new(self.status.as_str()).wrap(Wrap { trim: false }),
                phase,
            );
            frame.render_widget(
                Paragraph::new(update_bar(bar.width as usize, self.update_percent))
                    .style(Style::default().fg(style.color(palette.accent))),
                bar,
            );
            frame.render_widget(
                Paragraph::new(t(if self.cancel_job.is_some() {
                    "s.cancel_nav"
                } else {
                    "s.update_active"
                }))
                .style(Style::default().fg(style.color(palette.muted))),
                footer,
            );
            return;
        }
        let footer_key = match &self.dialog {
            Dialog::Ready => {
                frame.render_widget(
                    Paragraph::new(t("s.os_ready")).wrap(Wrap { trim: false }),
                    body,
                );
                "s.reboot_nav"
            }
            Dialog::Zones(zones) => {
                frame.render_stateful_widget(
                    List::new(zones.labels())
                        .highlight_symbol(style.marker())
                        .highlight_style(style.focus()),
                    body,
                    &mut ListState::default().with_selected(zones.name().map(|_| zones.index())),
                );
                if zones.editing() {
                    "s.edit_nav"
                } else {
                    "s.filter_nav"
                }
            }
            Dialog::List => {
                let items = self.rows.iter().map(|r| {
                    if let Action::Adjust(control, level) = r.action {
                        return ListItem::new(adjustment::label(
                            self.locale,
                            r.key,
                            control,
                            level,
                            usize::from(body.width.saturating_sub(2)),
                        ));
                    }
                    ListItem::new(match page {
                        Page::Access(_, mask) => access_label(
                            self.locale,
                            r,
                            *mask,
                            usize::from(body.width.saturating_sub(2)),
                        ),
                        _ => label(self.locale, r),
                    })
                });
                frame.render_stateful_widget(
                    List::new(items)
                        .highlight_symbol(style.marker())
                        .highlight_style(style.focus()),
                    body,
                    &mut ListState::default().with_selected(
                        self.rows
                            .get(*index)
                            .filter(|r| !matches!(r.action, Action::Caption))
                            .map(|_| *index),
                    ),
                );
                if self.cancel_job.is_some() || self.pairing.is_some() {
                    "s.cancel_nav"
                } else if let Some(Action::Adjust(control, _)) =
                    self.rows.get(*index).map(|r| &r.action)
                {
                    if control.seconds() {
                        "s.timer_nav"
                    } else {
                        "s.volume_nav"
                    }
                } else if *page == Page::Network {
                    match self.rows.get(*index).map(|row| &row.action) {
                        Some(Action::Connected { .. }) => "s.net_nav",
                        Some(Action::Confirm(..) | Action::Password(_)) => "s.net_join_nav",
                        _ => "s.net_open_nav",
                    }
                } else if let Page::Access(_, _) = page {
                    match self.rows.get(*index).map(|r| &r.action) {
                        Some(Action::Group(_)) => "ac.nav_group",
                        Some(Action::Inline(c)) if c.text => "ac.nav_env",
                        Some(Action::Inline(c)) if c.checkbox() => "ac.nav_toggle",
                        Some(Action::Inline(c)) if c.options.is_empty() => "ac.nav_read",
                        Some(Action::Inline(_)) => "ac.nav_cycle",
                        _ => "s.nav",
                    }
                } else {
                    "s.nav"
                }
            }
            Dialog::Edit {
                prompt,
                text,
                secret,
                ..
            } => {
                let shown = if *secret {
                    "•".repeat(text.chars().count())
                } else {
                    text.to_string()
                };
                frame.render_widget(
                    Paragraph::new(format!("{prompt}\n\n{shown}▏")).wrap(Wrap { trim: false }),
                    body,
                );
                "s.edit_nav"
            }
            Dialog::Choose {
                prompt,
                values,
                index,
                ..
            } => {
                let [heading, list] =
                    Layout::vertical([Constraint::Length(2), Constraint::Min(1)]).areas(body);
                frame.render_widget(Paragraph::new(prompt.as_str()), heading);
                frame.render_stateful_widget(
                    List::new(values.iter().map(|s| value(self.locale, s)))
                        .highlight_symbol(style.marker())
                        .highlight_style(style.focus()),
                    list,
                    &mut ListState::default().with_selected(Some(*index)),
                );
                "s.pick_nav"
            }
            Dialog::Confirm { prompt, .. } => {
                frame.render_widget(
                    Paragraph::new(format!("{}\n\n{prompt}", t("s.confirm")))
                        .wrap(Wrap { trim: false }),
                    body,
                );
                "s.edit_nav"
            }
            Dialog::Pair { prompt, text, .. } => {
                let shown = match prompt {
                    pairing::Prompt::Confirm(code) => {
                        format!("{}\n{}", t("s.btconfirm"), clean(code))
                    }
                    pairing::Prompt::Pin | pairing::Prompt::Passkey => {
                        format!("{}\n{}▏", t("s.btpin"), "•".repeat(text.chars().count()))
                    }
                    pairing::Prompt::Display(code) => {
                        format!("{}\n{}", t("s.btshow"), clean(code))
                    }
                };
                frame.render_widget(Paragraph::new(shown).wrap(Wrap { trim: false }), body);
                if matches!(prompt, pairing::Prompt::Display(_)) {
                    "s.cancel_nav"
                } else {
                    "s.edit_nav"
                }
            }
            Dialog::Detail(text) => {
                frame.render_widget(
                    Paragraph::new(text.as_str()).wrap(Wrap { trim: false }),
                    body,
                );
                "s.back_nav"
            }
        };
        // On the 40-column device a translated label can hide most of its value.
        let mut hint = t(footer_key).to_owned();
        let mut status_text = self.status.clone();
        if let Dialog::Zones(zones) = &self.dialog {
            status_text = if zones.editing() {
                format!("{}: {}▏", t("s.filter"), zones.query())
            } else if zones.name().is_none() {
                t("s.none").into()
            } else {
                zones.query().to_owned()
            };
        } else if matches!(self.dialog, Dialog::Ready) {
            status_text.clear();
        } else if self.job.is_some() {
            status_text = t("s.wait").into();
        } else if matches!(self.dialog, Dialog::List) {
            if let Some(row) = self.rows.get(*index) {
                if matches!(row.action, Action::Group(_)) && status_text.is_empty() {
                    status_text = t("ac.user_scope").into();
                }
                if let Action::Inline(c) = &row.action {
                    if c.reset {
                        hint.push_str("  ");
                        hint.push_str(t("ac.key_reset"));
                    }
                    if !status_text.is_empty() {
                        status_text.push('\n');
                    }
                    status_text.push_str(tr(self.locale, c.origin));
                    if c.detail == "pulseaudio" {
                        status_text.push_str(" · ");
                        status_text.push_str(t("ac.microphone"));
                    }
                }
                let label = ratatui::text::Line::from(label(self.locale, row));
                if label.width() + 2 > usize::from(body.width) && !row.value.is_empty() {
                    if !status_text.is_empty() {
                        status_text.push('\n');
                    }
                    status_text.push_str(&clean(&row.value));
                }
            }
        }
        frame.render_widget(
            Paragraph::new(status_text)
                .style(Style::default().fg(style.color(palette.muted)))
                .wrap(Wrap { trim: false }),
            status,
        );
        frame.render_widget(
            Paragraph::new(hint).style(Style::default().fg(style.color(palette.muted))),
            footer,
        );
    }
}
fn next_row(rows: &[Row], index: usize, forward: bool) -> usize {
    let len = rows.len();
    (1..=len)
        .map(|step| (index + if forward { step } else { len - step }) % len)
        .find(|&i| !matches!(rows[i].action, Action::Caption))
        .unwrap_or(index)
}
fn update_bar(width: usize, percent: Option<u16>) -> String {
    let Some(percent) = percent else {
        return String::new();
    };
    let label = format!(" {percent}%");
    let width = width.saturating_sub(label.len() + 2);
    let filled = width * usize::from(percent.min(100)) / 100;
    format!(
        "[{}{}]{label}",
        "█".repeat(filled),
        "─".repeat(width - filled)
    )
}

fn external(terminal: &mut DefaultTerminal, cmd: &mut Command) -> io::Result<()> {
    disable_raw_mode()?;
    execute!(io::stdout(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    // A Ctrl+C at an authentication prompt belongs to that foreground command.
    // Caught signal handlers reset to the default in the child at exec.
    extern "C" fn interrupted(_: libc::c_int) {}
    let mut old = std::mem::MaybeUninit::<libc::sigaction>::uninit();
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = interrupted as *const () as usize;
    action.sa_flags = libc::SA_RESTART;
    let changed = unsafe { libc::sigaction(libc::SIGINT, &action, old.as_mut_ptr()) } == 0;
    let result = cmd.status();
    if changed {
        unsafe {
            libc::sigaction(libc::SIGINT, old.as_ptr(), std::ptr::null_mut());
        }
    }

    enable_raw_mode()?;
    execute!(io::stdout(), EnterAlternateScreen)?;
    terminal.hide_cursor()?;
    let area = terminal.get_frame().area();
    terminal.resize(area)?;
    let status = result?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(status.to_string()))
    }
}
pub fn run(terminal: &mut DefaultTerminal) -> io::Result<()> {
    let mut browser = Browser::new();
    loop {
        browser.poll();
        if browser.flush_adjustments(terminal)? {
            return Ok(());
        }
        terminal.draw(|f| browser.render(f))?;
        let busy = browser.job.is_some() || browser.pairing.is_some();
        if !browser.appearance.wait_for_input(if browser.adjusting() {
            Some(Duration::from_millis(40))
        } else if busy {
            Some(Duration::from_millis(120))
        } else {
            browser.network_list().then_some(Duration::from_millis(500))
        })? {
            continue;
        }
        let Event::Key(k) = event::read()? else {
            continue;
        };
        if k.kind == KeyEventKind::Release {
            continue;
        }
        if matches!(
            browser.trail.last(),
            Some((Page::Access(..) | Page::Sound | Page::Power, _))
        ) && matches!(browser.dialog, Dialog::List)
        {
            use event::KeyCode;
            let forward = match k.code {
                KeyCode::Left | KeyCode::Char('z' | 'я') => Some(false),
                KeyCode::Right | KeyCode::Char('c' | 'с')
                    if !k.modifiers.contains(event::KeyModifiers::CONTROL) =>
                {
                    Some(true)
                }
                _ => None,
            };
            if let Some(forward) = forward {
                browser.adjust(forward, terminal)?;
                continue;
            }
        }
        if let Some(key) = super::map_key(k) {
            let intent = browser.input_intent(key);
            if browser.handle(intent, terminal)? {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
#[path = "unit_tests/settings.rs"]
mod tests;
