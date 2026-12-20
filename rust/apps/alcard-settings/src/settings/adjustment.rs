// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

// Each key press carries its own target even when focus moves while saving.
pub(super) struct Steps {
    input: mpsc::Sender<(Adjustment, bool)>,
    levels: Receiver<io::Result<(Adjustment, u32)>>,
    pending: usize,
}

impl Steps {
    fn start() -> Self {
        let (input, steps) = mpsc::channel::<(Adjustment, bool)>();
        let (tx, levels) = mpsc::channel();
        thread::spawn(move || {
            for (control, up) in steps {
                let level = control.step(up).map(|value| (control, value));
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
    pub fn adjusting(&self) -> bool {
        self.steps.is_some() || self.brightness.is_some()
    }

    pub(super) fn queue_step(&mut self, control: Adjustment, up: bool) {
        let steps = self.steps.get_or_insert_with(Steps::start);
        if steps.input.send((control, up)).is_ok() {
            steps.pending += 1;
            self.status.clear();
        }
    }

    pub(super) fn poll_steps(&mut self) {
        let Some(steps) = &mut self.steps else {
            return;
        };
        while steps.pending > 0 {
            match steps.levels.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Ok((control, level))) => {
                    if let Some(row) = self.rows.iter_mut().find(
                        |r| matches!(r.action, Action::Adjust(target, _) if target == control),
                    ) {
                        row.action = Action::Adjust(control, level);
                    }
                    steps.pending -= 1;
                }
                result => {
                    let error = match result {
                        Ok(Err(e)) => e,
                        _ => io::Error::other("Adjustment worker stopped"),
                    };
                    self.finished(Err(error));
                    return;
                }
            }
        }
        self.steps = None;
    }
}

pub(super) fn label(
    locale: Locale,
    key: &str,
    control: Adjustment,
    level: u32,
    width: usize,
) -> String {
    let unit = if control.seconds() {
        locale.text(" s", " с", " s")
    } else {
        "%"
    };
    let right = format!("< {level}{unit} >");
    let left = tr(locale, key);
    let space = width.saturating_sub(right.chars().count());
    format!("{:<space$}{right}", clip(left, space.saturating_sub(1)))
}

#[cfg(test)]
#[path = "../unit_tests/adjustment.rs"]
mod tests;
