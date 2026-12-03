use super::*;

#[test]
fn horizontal_keys_edit_the_value_on_the_selected_row() {
    let mut camera = Camera::new(Locale::Ru, Theme::classic());
    camera.key(1);
    camera.navigate(Direction::Right);
    camera.navigate(Direction::Down);
    camera.navigate(Direction::Left);
    assert!(matches!(
        camera.screen,
        Screen::Settings {
            hd: false,
            photo: Settings {
                wide: true,
                full: true
            }
        }
    ));
    assert!(!camera.photo.wide && !camera.photo.full);
    camera.video = true;
    camera.screen = Screen::Live;
    camera.key(1);
    camera.navigate(Direction::Down);
    assert_eq!(camera.choice, 0);
    camera.navigate(Direction::Right);
    assert!(matches!(camera.screen, Screen::Settings { hd: true, .. }));
    camera.navigate(Direction::Left);
    assert!(matches!(camera.screen, Screen::Settings { hd: false, .. }));
}
