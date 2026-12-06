use super::*;
use alcard_l10n::Locale;
use alcard_setup_core::Step;
use ratatui::{backend::TestBackend, Terminal};

#[test]
fn all_screens_show_the_current_step_in_three_languages() {
    for locale in Locale::ALL {
        for step in Step::ALL {
            let backend = TestBackend::new(40, 21);
            let mut terminal = Terminal::new(backend).expect("test terminal");
            let mut app = App::new_firstboot();
            app.wizard.locale = locale;
            app.wizard.step = step;
            terminal.draw(|frame| render(frame, &app)).expect("render");
            let buffer = terminal.backend().buffer();
            let heading: String = (0..40).map(|x| buffer[(x, 2)].symbol()).collect();
            assert_eq!(heading.trim_end(), clipped(app.wizard.title(), 40));
        }
    }
}

#[test]
fn undersized_terminal_shows_resize_hint() {
    let backend = TestBackend::new(32, 16);
    let mut terminal = Terminal::new(backend).expect("test terminal");
    let app = App::new_firstboot();
    terminal
        .draw(|frame| render(frame, &app))
        .expect("resize hint");
    let buffer = terminal.backend().buffer();
    let first: String = (0..32).map(|x| buffer[(x, 0)].symbol()).collect();
    assert_eq!(first.trim_end(), tr(app.wizard.locale, "app.too_small"));
}

#[test]
fn clipping_preserves_unicode_character_width() {
    assert_eq!(clipped("абвг", 3), "абв");
}

#[test]
fn wifi_focus_and_password_remain_visible_at_cardputer_size() {
    use alcard_input::Intent;
    let mut app = App::new_firstboot();
    app.wizard.step = Step::Network;
    app.wizard
        .set_network_interfaces(None, Some("wlan0".into()));
    app.wizard.focus = 1;
    app.wizard.handle(Intent::Soft(1));
    app.wizard
        .set_wifi_networks((0..50).map(|i| format!("network-{i:02}")).collect());
    let mut terminal = Terminal::new(TestBackend::new(40, 21)).unwrap();
    for i in 0..50 {
        terminal.draw(|frame| render(frame, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!((2..18).any(|y| (0..40)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>()
            .contains(&format!("▌ network-{i:02}"))));
        if i < 49 {
            app.wizard.handle(Intent::Down);
        }
    }
    app.wizard.handle(Intent::Soft(0));
    app.wizard.handle(Intent::Insert('z'));
    terminal.draw(|frame| render(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let text: String = (2..18)
        .flat_map(|y| (0..40).map(move |x| buffer[(x, y)].symbol()))
        .collect();
    assert!(text.contains("network-49") && text.contains("*_"));
}

#[test]
fn focused_hello_row_keeps_its_marker_and_fill_to_the_right_edge() {
    let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
    let app = App::new_firstboot();
    tty.draw(|f| render(f, &app)).unwrap();
    let buf = tty.backend().buffer();
    let y = (3..18).find(|y| buf[(0, *y)].symbol() == "▌").unwrap();
    assert_eq!(buf[(0, y)].fg, app.appearance.marker().style.fg.unwrap());
    assert_eq!(buf[(39, y)].bg, app.appearance.focus().bg.unwrap());
}
