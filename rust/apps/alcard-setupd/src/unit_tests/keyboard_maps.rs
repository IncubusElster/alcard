use super::{KeyboardMaps, Path};

#[test]
fn alpine_and_cardputer_use_their_own_console_and_xkb_layouts() {
    let layouts = ["us", "ru", "de", "es"];
    for layout in layouts {
        assert_eq!(
            KeyboardMaps::Alpine.console(layout),
            Path::new(&format!("/usr/share/bkeymaps/{layout}/{layout}.bmap.gz"))
        );
        assert_eq!(
            KeyboardMaps::Cardputer.console(layout),
            Path::new(&format!(
                "/usr/share/alcard/keyboard/console/{layout}.bmap.gz"
            ))
        );
    }
    assert_eq!(
        KeyboardMaps::Alpine.xkb(&layouts),
        ("us,ru,de,es".into(), String::new())
    );
    assert_eq!(
        KeyboardMaps::Cardputer.xkb(&layouts),
        ("alcard,alcard,alcard,alcard".into(), "us,ru,de,es".into())
    );
}
