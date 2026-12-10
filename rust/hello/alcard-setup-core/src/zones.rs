// SPDX-License-Identifier: GPL-3.0-or-later
use alcard_input::{interpret, Intent, Key};
use std::{
    fs,
    path::{Component, Path},
    time::SystemTime,
};

struct Zone {
    name: String,
    label: String,
    offset: Option<i32>,
}

fn utc_offset(name: &str, now: i64) -> Option<i32> {
    let path = Path::new(name);
    if !path.components().all(|p| matches!(p, Component::Normal(_))) {
        return None;
    }
    let bytes = fs::read(Path::new("/usr/share/zoneinfo").join(path)).ok()?;
    tz::TimeZone::from_tz_data(&bytes)
        .ok()?
        .find_local_time_type(now)
        .ok()
        .map(|t| t.ut_offset())
}

pub struct Zones {
    entries: Vec<Zone>,
    visible: Vec<usize>,
    index: usize,
    query: String,
    // Committed query and selected entry when editing began.
    before_edit: Option<(String, Option<usize>)>,
}

impl Zones {
    pub fn new(names: Vec<String>, current: &str) -> Self {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        Self::at(names, current, now)
    }

    fn at(names: Vec<String>, current: &str, now: i64) -> Self {
        let mut entries: Vec<_> = names
            .into_iter()
            .map(|name| {
                let offset = utc_offset(&name, now);
                let label = match offset {
                    Some(seconds) => {
                        let minutes = seconds.unsigned_abs() / 60;
                        let sign = if seconds < 0 { '-' } else { '+' };
                        format!("(UTC{sign}{:02}:{:02}) {name}", minutes / 60, minutes % 60)
                    }
                    None => name.clone(),
                };
                Zone {
                    name,
                    label,
                    offset,
                }
            })
            .collect();
        entries.sort_unstable_by(|a, b| {
            (a.offset.unwrap_or(i32::MAX), &a.name).cmp(&(b.offset.unwrap_or(i32::MAX), &b.name))
        });
        let index = entries.iter().position(|z| z.name == current).unwrap_or(0);
        Self {
            visible: (0..entries.len()).collect(),
            entries,
            index,
            query: String::new(),
            before_edit: None,
        }
    }
    pub fn reset(&mut self, current: &str) {
        self.query.clear();
        self.before_edit = None;
        let selected = self.entries.iter().position(|z| z.name == current);
        self.refilter(selected);
    }
    pub fn index(&self) -> usize {
        self.index
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn editing(&self) -> bool {
        self.before_edit.is_some()
    }
    pub fn input_intent(&self, key: Key) -> Intent {
        match key {
            Key::Pad(_) | Key::CtrlC | Key::Tab if self.editing() => Intent::Ignore,
            Key::Tab => Intent::Soft(3),
            _ => interpret(key, self.editing()),
        }
    }
    pub fn handle(&mut self, intent: Intent) {
        if let Some((_, selected)) = &self.before_edit {
            let selected = *selected;
            match intent {
                Intent::Insert(c) if !c.is_control() && self.query.chars().count() < 80 => {
                    self.query.push(c)
                }
                Intent::Erase => {
                    self.query.pop();
                }
                Intent::CommitEdit => {
                    self.before_edit = None;
                    return;
                }
                Intent::CancelEdit => {
                    self.query = self.before_edit.take().unwrap().0;
                }
                _ => return,
            }
            self.refilter(selected);
        } else {
            let count = self.visible.len();
            match intent {
                Intent::Soft(3) => {
                    self.before_edit =
                        Some((self.query.clone(), self.visible.get(self.index).copied()))
                }
                Intent::Down | Intent::FocusNext if count > 0 => {
                    self.index = (self.index + 1) % count
                }
                Intent::Up if count > 0 => self.index = (self.index + count - 1) % count,
                _ => {}
            }
        }
    }
    fn refilter(&mut self, selected: Option<usize>) {
        let needle = self.query.trim().to_ascii_lowercase().replace(' ', "_");
        self.visible.clear();
        self.visible.extend(
            self.entries
                .iter()
                .enumerate()
                .filter(|(_, z)| z.label.to_ascii_lowercase().contains(&needle))
                .map(|(i, _)| i),
        );
        self.index = self
            .visible
            .iter()
            .position(|&i| Some(i) == selected)
            .unwrap_or(0);
    }
    pub fn name(&self) -> Option<&str> {
        self.visible
            .get(self.index)
            .map(|&i| self.entries[i].name.as_str())
    }
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.visible.iter().map(|&i| self.entries[i].label.as_str())
    }
}

#[cfg(test)]
#[path = "unit_tests/zones.rs"]
mod tests;
