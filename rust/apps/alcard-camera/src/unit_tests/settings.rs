use super::*;

#[test]
fn horizontal_keys_edit_the_value_on_the_selected_row() {
    let mut camera = Camera::new(Locale::Ru, Theme::classic(), None);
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
    assert!(!camera.prefs.photo.wide && !camera.prefs.photo.full);
    camera.prefs.video = true;
    camera.screen = Screen::Live;
    camera.key(1);
    camera.navigate(Direction::Down);
    assert_eq!(camera.choice, 0);
    camera.navigate(Direction::Right);
    assert!(matches!(camera.screen, Screen::Settings { hd: true, .. }));
    camera.navigate(Direction::Left);
    assert!(matches!(camera.screen, Screen::Settings { hd: false, .. }));
}

#[test]
fn confirmed_choices_and_mode_survive_restarts_without_recording() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alcard/camera.toml");
    let open = || Camera::new(Locale::Ru, Theme::classic(), Some(path.clone()));
    let mut camera = open();
    assert!(camera.prefs == Preferences::default());
    camera.key(1);
    camera.navigate(Direction::Right);
    camera.navigate(Direction::Down);
    camera.navigate(Direction::Left);
    assert!(!path.exists());
    assert!(camera.preference_key(0));
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let mut camera = open();
    assert!(camera.prefs.photo.wide && camera.prefs.photo.full);
    assert!(!camera.prefs.video && !camera.prefs.hd);
    assert!(camera.preference_key(3));
    let mut camera = open();
    assert!(camera.prefs.video && !camera.recording());
    camera.key(1);
    camera.navigate(Direction::Right);
    assert!(camera.preference_key(0));

    let mut camera = open();
    assert!(camera.prefs.video && camera.prefs.hd && !camera.recording());
    assert!(camera.preference_key(3));
    let camera = open();
    assert!(!camera.prefs.video && camera.prefs.hd);
    assert!(camera.prefs.photo.wide && camera.prefs.photo.full);
}

#[test]
fn discard_leaves_both_memory_and_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("camera.toml");
    let partial = "[photo]\nwide = true\n";
    fs::write(&path, partial).unwrap();
    let mut camera = Camera::new(Locale::Ru, Theme::classic(), Some(path.clone()));
    camera.key(1);
    camera.navigate(Direction::Left);
    assert!(camera.preference_key(4));
    assert!(camera.prefs.photo.wide && !camera.prefs.photo.full);
    assert_eq!(fs::read_to_string(path).unwrap(), partial);
}

#[test]
fn invalid_config_falls_back_and_failed_save_keeps_session_choices() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("camera.toml");
    for data in [
        "video_mode = 42".to_owned(),
        "video_mode = true\n".to_owned() + &" ".repeat(4096),
    ] {
        fs::write(&path, data).unwrap();
        assert!(Preferences::load(Some(&path)) == Preferences::default());
    }
    let mut camera = Camera::new(Locale::Ru, Theme::classic(), Some(path.join("impossible")));
    assert!(camera.preference_key(3));
    assert!(camera.prefs.video && camera.notice.is_some());
    assert!(path.is_file());
}
