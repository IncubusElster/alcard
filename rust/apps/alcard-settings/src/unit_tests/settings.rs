use super::*;
use ratatui::{backend::TestBackend, Terminal};
#[test]
fn all_sections_and_navigation_fit_the_device_in_every_language() {
    for locale in Locale::ALL {
        let mut app = Browser::new();
        app.locale = locale;
        let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
        tty.draw(|frame| app.render(frame)).unwrap();
        let screen = tty.backend().buffer();
        let line = |y| (0..40).map(|x| screen[(x, y)].symbol()).collect::<String>();
        assert_eq!(
            app.rows.len(),
            8 + usize::from(std::path::Path::new("/usr/bin/flatpak").is_file())
        );
        for (i, row) in app.rows.iter().enumerate() {
            assert!(line(i as u16 + 1).contains(tr(locale, row.key)));
        }
        assert!(line(20).contains(tr(locale, "s.nav")));
    }
}
#[test]
fn password_is_masked_on_every_frame() {
    let mut app = Browser::new();
    app.dialog = Dialog::Edit {
        prompt: "Wi-Fi".into(),
        operation: Operation::Wifi {
            iface: "wlan0".into(),
            ssid: "fixture".into(),
        },
        text: Zeroizing::new("only-fixture".into()),
        secret: true,
    };
    let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
    tty.draw(|f| app.render(f)).unwrap();
    let buffer = tty.backend().buffer();
    let screen: String = buffer.content().iter().map(|c| c.symbol()).collect();
    assert!(screen.contains("••••••••••••"));
    assert!(!screen.contains("only-fixture"));
}

#[test]
fn a_long_ipv4_value_remains_visible_on_the_device() {
    let mut app = Browser::new();
    app.rows = vec![Row {
        key: "s.address",
        value: "192.168.100.100/24".into(),
        action: Action::Read,
    }];
    let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
    tty.draw(|frame| app.render(frame)).unwrap();
    let buffer = tty.backend().buffer();
    let status: String = (0..40).map(|x| buffer[(x, 17)].symbol()).collect();
    assert!(status.contains("192.168.100.100/24"));
}

#[test]
fn update_progress_remains_visible_while_the_worker_is_running() {
    let mut browser = Browser::new();
    browser.trail.push((Page::Updates, 0));
    browser.updating = true;
    let (tx, rx) = mpsc::channel();
    browser.job = Some(rx);
    tx.send(ResultEvent::Progress("2.5 MiB".into(), Some(42)))
        .unwrap();
    browser.poll();
    let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
    tty.draw(|f| browser.render(f)).unwrap();
    let buffer = tty.backend().buffer();
    let screen: String = buffer.content().iter().map(|c| c.symbol()).collect();
    assert!(screen.contains("2.5 MiB") && screen.contains("42%"));
    assert!(update_bar(40, None).is_empty());
    assert!(browser.job.is_some());
}

#[test]
fn inline_permissions_keep_a_long_name_and_its_value_visible_in_40_columns() {
    use settings::access::{Control, Edit};
    let r = Row {
        key: "",
        value: "org.example.a.very.long.session.service".into(),
        action: Action::Inline(Control {
            edit: Edit::Decision {
                app: "org.example.App".into(),
                table: "test".into(),
                id: "test".into(),
            },
            current: "talk".into(),
            options: &["none", "see", "talk", "own"],
            origin: "ac.personal",
            detail: "org.example.a.very.long.session.service".into(),
            reset: true,
            text: false,
        }),
    };
    for lang in Locale::ALL {
        let text = access_label(lang, &r, 1, 38);
        assert_eq!(ratatui::text::Line::from(text.as_str()).width(), 38);
        assert!(text.contains("org.example") && text.ends_with(tr(lang, "ac.talk")));
    }
}

#[test]
fn settings_uses_the_same_focus_marker_and_row_fill_as_hello() {
    let browser = Browser::new();
    let mut tty = Terminal::new(TestBackend::new(40, 21)).unwrap();
    tty.draw(|f| browser.render(f)).unwrap();
    let buf = tty.backend().buffer();
    assert_eq!(buf[(0, 1)].symbol(), "▌");
    assert_eq!(
        buf[(0, 1)].fg,
        browser.appearance.marker().style.fg.unwrap()
    );
    assert_eq!(buf[(39, 1)].bg, browser.appearance.focus().bg.unwrap());
}
