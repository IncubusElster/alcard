// SPDX-License-Identifier: GPL-3.0-or-later
use std::{
    fs,
    path::{Component, Path},
    time::SystemTime,
};

pub(super) struct Zones {
    entries: Vec<(String, String)>,
    pub visible: Vec<usize>,
    pub index: usize,
    pub filter: String,
    pub draft: Option<String>,
}

impl Zones {
    pub fn new(names: Vec<String>, current: &str) -> Self {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let entries: Vec<_> = names
            .into_iter()
            .map(|name| {
                let label = zone_label(&name, now);
                (name, label)
            })
            .collect();
        let index = entries
            .iter()
            .position(|(name, _)| name == current)
            .unwrap_or(0);
        Self {
            visible: (0..entries.len()).collect(),
            entries,
            index,
            filter: String::new(),
            draft: None,
        }
    }
    pub fn apply_filter(&mut self) {
        let Some(filter) = self.draft.take() else {
            return;
        };
        let previous = self.visible.get(self.index).copied();
        let query = filter.trim().to_lowercase().replace(' ', "_");
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, (_, label))| label.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        self.index = self
            .visible
            .iter()
            .position(|i| Some(*i) == previous)
            .unwrap_or(0);
        self.filter = filter;
    }
    pub fn name(&self) -> Option<&str> {
        self.visible
            .get(self.index)
            .map(|&i| self.entries[i].0.as_str())
    }
    pub fn labels(&self) -> impl Iterator<Item = &str> {
        self.visible.iter().map(|&i| self.entries[i].1.as_str())
    }
}

fn zone_label(name: &str, timestamp: i64) -> String {
    let path = Path::new(name);
    let offset = (|| {
        if !path.components().all(|p| matches!(p, Component::Normal(_))) {
            return None;
        }
        let bytes = fs::read(Path::new("/usr/share/zoneinfo").join(path)).ok()?;
        let zone = tz::TimeZone::from_tz_data(&bytes).ok()?;
        Some(zone.find_local_time_type(timestamp).ok()?.ut_offset())
    })();
    match offset {
        Some(seconds) => {
            let minutes = seconds.unsigned_abs() / 60;
            format!(
                "(UTC{}{:02}:{:02}) {name}",
                if seconds < 0 { '-' } else { '+' },
                minutes / 60,
                minutes % 60
            )
        }
        None => name.to_owned(),
    }
}
