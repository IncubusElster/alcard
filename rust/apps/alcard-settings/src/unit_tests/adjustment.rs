// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use ratatui::{backend::TestBackend, Terminal};

fn sound(level: u32) -> Browser {
    let mut browser = Browser::new();
    browser.trail.push((Page::Sound, 0));
    browser.rows = vec![
        Row {
            key: "s.volume",
            value: String::new(),
            action: Action::Adjust(Adjustment::Volume, level),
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
    b.steps = Some(Steps {
        input,
        levels,
        pending: 0,
    });
    for up in [true, true, false] {
        b.queue_step(Adjustment::Volume, up);
    }
    assert_eq!(
        rx.try_iter()
            .map(|(control, up)| {
                assert_eq!(control, Adjustment::Volume);
                up
            })
            .collect::<Vec<_>>(),
        [true, true, false]
    );
    b.trail.last_mut().unwrap().1 = 1;
    tx.send(Ok((Adjustment::Volume, 100))).unwrap();
    b.poll();
    assert!(b.adjusting());
    assert!(matches!(
        b.rows[0].action,
        Action::Adjust(Adjustment::Volume, 100)
    ));
    tx.send(Ok((Adjustment::Volume, 100))).unwrap();
    tx.send(Ok((Adjustment::Volume, 95))).unwrap();
    b.poll();
    assert!(!b.adjusting());
    assert!(matches!(
        b.rows[0].action,
        Action::Adjust(Adjustment::Volume, 95)
    ));
    assert_eq!(b.rows[1].value, "off");
    assert_eq!(b.trail.last().unwrap().1, 1);
}

fn power() -> Browser {
    use Adjustment::*;
    let mut b = Browser::new();
    b.trail.push((Page::Power, 0));
    b.rows = [
        ("s.brightness", Brightness, 75),
        ("s.lock", Lock, 300),
        ("s.screenoff", ScreenOff, 86400),
        ("s.low", Low, 20),
        ("s.critical", Critical, 5),
    ]
    .into_iter()
    .map(|(key, control, value)| Row {
        key,
        value: String::new(),
        action: Action::Adjust(control, value),
    })
    .collect();
    b
}

#[test]
fn handheld_power_rows_fit_and_use_the_correct_units() {
    let mut b = power();
    b.trail.last_mut().unwrap().1 = 1;
    for locale in Locale::ALL {
        b.locale = locale;
        let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
        tty.draw(|f| b.render(f)).unwrap();
        let line = |y| {
            (0..40)
                .map(|x| tty.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        };
        let unit = locale.text("s", "с", "s");
        for (i, suffix) in [
            "75%".to_owned(),
            format!("300 {unit}"),
            format!("86400 {unit}"),
            "20%".into(),
            "5%".into(),
        ]
        .into_iter()
        .enumerate()
        {
            let actual = line(i as u16 + 1);
            assert!(actual.contains(tr(locale, b.rows[i].key)), "{actual}");
            assert!(actual.ends_with(&format!("< {suffix} >")), "{actual}");
        }
        assert!(line(20).contains(tr(locale, "s.timer_nav")));
    }
}
