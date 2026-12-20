// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

// A burst of key presses shares one worker. Relative adjustments must reach
// WirePlumber in order, including reversals near 0% and 100%.
pub(super) struct Steps {
    input: mpsc::Sender<bool>,
    levels: Receiver<io::Result<u16>>,
    pending: usize,
}

impl Steps {
    fn start() -> Self {
        let (input, steps) = mpsc::channel();
        let (tx, levels) = mpsc::channel();
        thread::spawn(move || {
            for up in steps {
                let level = settings::step_volume(up);
                let failed = level.is_err();
                if tx.send(level).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            input,
            levels,
            pending: 0,
        }
    }
}

impl Browser {
    pub fn adjusting_volume(&self) -> bool {
        self.volume.is_some()
    }

    pub(super) fn adjust_volume(&mut self, up: bool) {
        let steps = self.volume.get_or_insert_with(Steps::start);
        if steps.input.send(up).is_ok() {
            steps.pending += 1;
            self.status.clear();
        }
    }

    pub(super) fn poll_volume(&mut self) {
        let Some(steps) = &mut self.volume else {
            return;
        };
        while steps.pending > 0 {
            match steps.levels.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok(level)) => {
                    if let Some(row) = self
                        .rows
                        .iter_mut()
                        .find(|r| matches!(r.action, Action::Volume(_)))
                    {
                        row.action = Action::Volume(level);
                    }
                    steps.pending -= 1;
                }
                result => {
                    let error = match result {
                        Ok(Err(e)) => e,
                        _ => io::Error::other("Volume worker stopped"),
                    };
                    self.finished(Err(error));
                    return;
                }
            }
        }
        self.volume = None;
    }
}

pub(super) fn label(locale: Locale, level: u16, width: usize) -> String {
    let right = format!("< {level}% >");
    let left = tr(locale, "s.volume");
    let space = width.saturating_sub(right.len());
    format!("{:<space$}{right}", clip(left, space.saturating_sub(1)))
}

#[cfg(test)]
#[path = "../unit_tests/volume.rs"]
mod tests;
