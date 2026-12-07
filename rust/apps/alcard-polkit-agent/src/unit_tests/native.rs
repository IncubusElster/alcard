use super::*;
#[test]
fn authentication_requires_the_login_uid_in_a_valid_authority_list() {
    let make = |uid: u32| {
        (
            "unix-user".into(),
            HashMap::from([("uid".into(), uid.to_variant())]),
        )
    };
    assert!(login_identity(vec![make(0), make(1000)], 1000).is_some());
    assert!(login_identity(vec![make(1000), make(0)], 1000).is_some());
    assert!(login_identity(vec![make(0)], 1000).is_none());
    assert!(login_identity(vec![make(1000), make(1000)], 1000).is_none());
    assert!(login_identity(
        vec![make(1000), ("unix-group".into(), HashMap::new())],
        1000
    )
    .is_none());
    assert!(login_identity(Vec::new(), 1000).is_none());
}
