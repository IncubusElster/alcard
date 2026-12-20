use super::*;

#[test]
fn selected_paths_roundtrip_as_file_uris_including_non_utf8_and_reserved_bytes() {
    assert_eq!(uri(b"/a b/#%?\xff"), "file:///a%20b/%23%25%3F%FF");
    assert_eq!(bytes_path(b"/tmp/a\0".to_vec()), Some("/tmp/a".into()));
    assert_eq!(bytes_path(b"/tmp/a\0b".to_vec()), None);
}

#[test]
fn files_dialog_wire_format_keeps_native_paths() {
    let mut opts = Options::new();
    opts.insert(
        "current_folder".into(),
        OwnedVariant::try_from(Variant::from(vec![47u8, 255, 0])).unwrap(),
    );
    let d = Dialog::new("org.example.Test".into(), "Open".into(), Mode::Open, opts).unwrap();
    assert_eq!(
        serde_json::to_value(d).unwrap(),
        serde_json::json!({
            "app":"org.example.Test","title":"Open","mode":"Open","multiple":false,
            "folder":[47,255],"name":"","files":[]
        })
    );
}
