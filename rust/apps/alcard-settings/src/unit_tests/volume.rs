// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ratatui::{backend::TestBackend, Terminal};

fn sound(level: u16) -> Browser {
    let mut browser = Browser::new();
    browser.trail.push((Page::Sound, 0));
    browser.rows = vec![
        Row {
            key: "s.volume",
            value: String::new(),
            action: Action::Volume(level),
        },
        Row {
            key: "s.mute",
            value: "off".into(),
            action: Action::Apply(Operation::Mute, "on".into()),
        },
    ];
    browser
}

#[test]
fn volume_is_right_aligned_on_the_handheld() {
    for locale in Locale::ALL {
        for level in [0, 45, 100] {
            let mut b = sound(level);
            b.locale = locale;
            let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
            tty.draw(|f| b.render(f)).unwrap();
            let line = |y| {
                (0..40)
                    .map(|x| tty.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            };
            assert!(line(1).contains(tr(locale, "s.volume")));
            assert!(line(1).ends_with(&format!("< {level}% >")));
            assert!(line(20).contains(tr(locale, "s.volume_nav")));
        }
    }
}

#[test]
fn fast_presses_stay_ordered_and_readback_updates_only_volume() {
    let mut b = sound(98);
    let (input, rx) = mpsc::channel();
    let (tx, levels) = mpsc::channel();
    b.volume = Some(Steps {
        input,
        levels,
        pending: 0,
    });
    for up in [true, true, false] {
        b.adjust_volume(up);
    }
    assert_eq!(rx.try_iter().collect::<Vec<_>>(), [true, true, false]);
    b.trail.last_mut().unwrap().1 = 1;
    tx.send(Ok(100)).unwrap();
    b.poll();
    assert!(b.adjusting_volume());
    assert!(matches!(b.rows[0].action, Action::Volume(100)));
    tx.send(Ok(100)).unwrap();
    tx.send(Ok(95)).unwrap();
    b.poll();
    assert!(!b.adjusting_volume());
    assert!(matches!(b.rows[0].action, Action::Volume(95)));
    assert_eq!(b.rows[1].value, "off");
    assert_eq!(b.trail.last().unwrap().1, 1);
}
