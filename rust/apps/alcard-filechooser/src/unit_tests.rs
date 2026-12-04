use super::*;

#[test]
fn selected_paths_roundtrip_as_file_uris_including_non_utf8_and_reserved_bytes() {
    assert_eq!(uri(b"/a b/#%?\xff"), "file:///a%20b/%23%25%3F%FF");
    assert_eq!(bytes_path(b"/tmp/a\0".to_vec()), Some("/tmp/a".into()));
    assert_eq!(bytes_path(b"/tmp/a\0b".to_vec()), None);
}

#[test]
fn suggested_batch_names_cannot_escape_or_overwrite_other_files() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["/file", "dir/file", ".", "..", ""] {
        assert!(picker::save_names(folder.path(), &[name.as_bytes().to_vec()]).is_err());
    }
    fs::write(folder.path().join("file.txt"), "original").unwrap();
    let names = vec![b"file.txt".to_vec(); 2];
    let paths = picker::save_names(folder.path(), &names).unwrap();
    assert_eq!(
        paths,
        [
            folder.path().join("file (1).txt"),
            folder.path().join("file (2).txt")
        ]
    );
    assert!(paths.iter().all(|p| !p.exists()));
    assert_eq!(
        fs::read(folder.path().join("file.txt")).unwrap(),
        b"original"
    );
}
