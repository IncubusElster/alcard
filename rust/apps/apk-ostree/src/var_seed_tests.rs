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
