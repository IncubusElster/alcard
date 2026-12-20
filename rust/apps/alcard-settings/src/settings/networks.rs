// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use std::time::Instant;

const SCAN_INTERVAL: Duration = Duration::from_secs(15);

#[derive(PartialEq)]
enum Target {
    Link(String),
    Ethernet(String),
    Wifi(String, String),
    Radio,
}

fn target(row: &Row) -> Option<Target> {
    match &row.action {
        Action::Connected { active_path, .. } => Some(Target::Link(active_path.clone())),
        Action::Confirm(Operation::ActivateDevice(iface), _) => {
            Some(Target::Ethernet(iface.clone()))
        }
        Action::Password(Operation::Wifi { iface, ssid })
        | Action::Confirm(Operation::Wifi { iface, ssid }, _) => {
            Some(Target::Wifi(iface.clone(), ssid.clone()))
        }
        Action::Apply(Operation::Radio, _) => Some(Target::Radio),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Refresh {
    next: Option<Instant>,
    pending: Option<Receiver<ResultEvent>>,
    focus: Option<Target>,
}

impl Refresh {
    pub(super) fn pause(&mut self) {
        // Dropping the receiver also invalidates a result already queued by the worker.
        self.pending = None;
    }

    pub(super) fn restore(&mut self, rows: &[Row]) -> usize {
        self.focus
            .take()
            .and_then(|id| {
                rows.iter()
                    .position(|row| target(row).as_ref() == Some(&id))
            })
            .unwrap_or(0)
    }
}

impl Browser {
    pub(super) fn network_list(&self) -> bool {
        matches!(self.trail.last(), Some((Page::Network, _))) && matches!(self.dialog, Dialog::List)
    }

    pub(super) fn poll_network(&mut self) {
        if !self.network_list() || self.job.is_some() {
            self.network.pause();
            return;
        }
        let now = Instant::now();
        if let Some(rx) = &self.network.pending {
            let result = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                result => result,
            };
            self.network.pending = None;
            self.network.next = Some(now + SCAN_INTERVAL);
            let index = &mut self.trail.last_mut().unwrap().1;
            match result {
                Ok(ResultEvent::Rows(Ok(rows))) => {
                    self.network.focus = self.rows.get(*index).and_then(target);
                    *index = self.network.restore(&rows);
                    self.rows = rows;
                    if self.status == tr(self.locale, "s.unavailable") {
                        self.status.clear();
                    }
                }
                _ => self.status = tr(self.locale, "s.unavailable").into(),
            }
        } else if self.network.next.is_none_or(|next| now >= next) {
            // Also limit retries if a dialog discards an in-flight result.
            self.network.next = Some(now + SCAN_INTERVAL);
            self.network.pending = Some(worker(|| ResultEvent::Rows(settings::refresh_networks())));
        }
    }

    // Called only on the network list. The edit/confirmation dialog owns an
    // immutable copy of its operation, never an index into the refreshed list.
    pub(super) fn network_key(&mut self, intent: Intent) -> bool {
        let index = self.trail.last().unwrap().1;
        let row = self.rows.get(index);
        if intent == Intent::Soft(4) {
            self.network = Refresh::default();
            return false;
        }
        let connected = matches!(row.map(|r| &r.action), Some(Action::Connected { .. }));
        let slot = match intent {
            Intent::FocusNext if connected => 3,
            Intent::Soft(slot @ 0..=3) => slot,
            _ => return false,
        };
        if !connected && matches!(slot, 1 | 3) {
            // Blank keys must neither activate a network nor interrupt a scan.
            return true;
        }
        self.network.focus = row.and_then(target);
        if slot < 2 {
            self.network.pause();
        }
        let Some(Row {
            action:
                Action::Connected {
                    iface,
                    uuid,
                    active_path,
                    wifi,
                },
            value,
            ..
        }) = row
        else {
            return false;
        };
        let page = match slot {
            0 => Page::Profile(uuid.clone()),
            1 => {
                self.dialog = Dialog::Confirm {
                    prompt: format!("{} · {}", tr(self.locale, "s.disconnect"), clean(value)),
                    operation: Operation::Disconnect {
                        active_path: active_path.clone(),
                    },
                    value: String::new(),
                };
                return true;
            }
            2 => Page::NetworkMenu {
                uuid: uuid.clone(),
                wifi: *wifi,
            },
            3 => Page::Device(iface.clone()),
            _ => unreachable!(),
        };
        self.trail.push((page, 0));
        self.rows.clear();
        self.status.clear();
        self.reload();
        true
    }
}
