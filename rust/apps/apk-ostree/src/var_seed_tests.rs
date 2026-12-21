// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
#[test]
fn first_boot_preserves_modified_state_across_new_and_old_seeds() {
    let work = tempfile::tempdir().unwrap();
    let p = work.path();
    let active = p.join("var");
    fs::create_dir(&active).unwrap();
    for v in ["one", "two"] {
        let seed = p.join(v);
        fs::create_dir_all(seed.join("lib/tool")).unwrap();
        fs::write(seed.join("lib/tool/config"), v).unwrap();
        fs::write(seed.join("lib/tool").join(v), v).unwrap();
        fs::create_dir_all(seed.join("cache")).unwrap();
        merge(&seed, &active, true).unwrap();
        if v == "one" {
            assert_eq!(
                fs::read_to_string(active.join("lib/tool/config")).unwrap(),
                "one"
            );
            fs::write(active.join("lib/tool/config"), "mine").unwrap();
        }
    }
    merge(&p.join("one"), &active, true).unwrap();
    assert_eq!(
        fs::read_to_string(active.join("lib/tool/config")).unwrap(),
        "mine"
    );
    assert!(active.join("lib/tool/two").is_file());
    assert!(!active.join("cache").exists());
    let other = p.join("other");
    fs::create_dir(&other).unwrap();
    fs::create_dir(p.join("one/link")).unwrap();
    fs::write(p.join("one/link/escape"), "x").unwrap();
    std::os::unix::fs::symlink(&other, active.join("link")).unwrap();
    merge(&p.join("one"), &active, true).unwrap();
    assert!(!other.join("escape").exists());
}

#[test]
fn preserves_symlinks_permissions_and_user_attributes() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("seed");
    let dest = tmp.path().join("var");
    fs::create_dir_all(src.join("lib")).unwrap();
    fs::create_dir(&dest).unwrap();
    fs::set_permissions(src.join("lib"), fs::Permissions::from_mode(0o751)).unwrap();
    std::os::unix::fs::symlink("data", src.join("lib/current")).unwrap();
    let data = fs::File::create(src.join("lib/data")).unwrap();
    let supported = unsafe {
        libc::fsetxattr(
            data.as_raw_fd(),
            c"user.seed".as_ptr(),
            b"value".as_ptr().cast(),
            5,
            0,
        )
    } == 0;
    merge(&src, &dest, true).unwrap();
    merge(&src, &dest, true).unwrap();
    assert_eq!(
        dest.join("lib/current").read_link().unwrap(),
        Path::new("data")
    );
    assert_eq!(dest.join("lib").metadata().unwrap().mode() & 0o777, 0o751);
    if supported {
        let copy = fs::File::open(dest.join("lib/data")).unwrap();
        assert_eq!(
            unsafe {
                libc::fgetxattr(
                    copy.as_raw_fd(),
                    c"user.seed".as_ptr(),
                    std::ptr::null_mut(),
                    0,
                )
            },
            5
        );
    }
}
