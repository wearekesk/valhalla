use baldr::*;

#[test]
fn access_restrictions_sizeof_check() {
    assert_eq!(std::mem::size_of::<AccessRestriction>(), 16);
}
