//! Port of `test/streetname.cc`.

use baldr::wave1::streetname::StreetName;

fn try_ctor(text: &str, is_route_number: bool) {
    let street_name = StreetName::new(text, is_route_number, None);
    assert_eq!(text, street_name.value());
    assert_eq!(is_route_number, street_name.is_route_number());
}

fn try_equals(text: &str, is_route_number: bool) {
    let lhs = StreetName::new(text, is_route_number, None);
    let rhs = StreetName::new(text, is_route_number, None);
    assert_eq!(lhs, rhs);
}

fn try_starts_with(street_name: &StreetName, prefix: &str) {
    assert!(
        street_name.starts_with(prefix),
        "{}: Incorrect StartsWith",
        street_name.value()
    );
}

fn try_ends_with(street_name: &StreetName, suffix: &str) {
    assert!(
        street_name.ends_with(suffix),
        "{}: Incorrect EndsWith",
        street_name.value()
    );
}

fn try_get_pre_dir(street_name: &StreetName, pre_dir: &str) {
    assert_eq!(
        pre_dir,
        street_name.get_pre_dir(),
        "{}: Incorrect GetPreDir",
        street_name.value()
    );
}

fn try_get_post_dir(street_name: &StreetName, post_dir: &str) {
    assert_eq!(
        post_dir,
        street_name.get_post_dir(),
        "{}: Incorrect GetPostDir",
        street_name.value()
    );
}

fn try_get_post_cardinal_dir(street_name: &StreetName, post_dir: &str) {
    assert_eq!(
        post_dir,
        street_name.get_post_cardinal_dir(),
        "{}: Incorrect GetPostCardinalDir",
        street_name.value()
    );
}

fn try_get_base_name(street_name: &StreetName, base_name: &str) {
    assert_eq!(
        base_name,
        street_name.get_base_name(),
        "{}: Incorrect GetBaseName",
        street_name.value()
    );
}

fn try_has_same_base_name(street_name: &StreetName, rhs: &StreetName) {
    assert!(
        street_name.has_same_base_name(rhs),
        "{}: Incorrect HasSameBaseName",
        street_name.value()
    );
}

#[test]
fn streetname_test_ctor() {
    // Street name
    try_ctor("Main Street", false);
    // Ref
    try_ctor("PA 743", true);
    // Ref with post modifier
    try_ctor("US 220 Business", true);
    // Ref with directional
    try_ctor("I 81 South", true);
}

#[test]
fn streetname_test_equals() {
    try_equals("Main Street", false);
    try_equals("PA 743", true);
    try_equals("US 220 Business", true);
    try_equals("I 81 South", true);
    try_equals("Mittelstraße", false);
}

#[test]
fn streetname_test_starts_with() {
    try_starts_with(&StreetName::new("I 81 South", true, None), "I ");
    try_starts_with(&StreetName::new("North Main Street", false, None), "North");
}

#[test]
fn streetname_test_ends_with() {
    try_ends_with(&StreetName::new("I 81 South", true, None), "South");
    try_ends_with(&StreetName::new("Main Street", false, None), "Street");
}

#[test]
fn streetname_test_get_pre_dir() {
    try_get_pre_dir(&StreetName::new("North Main Street", false, None), "");
    try_get_pre_dir(&StreetName::new("Main Street", false, None), "");
}

#[test]
fn streetname_test_get_post_dir() {
    try_get_post_dir(&StreetName::new("I 81 South", true, None), "");
    try_get_post_dir(&StreetName::new("Main Street", true, None), "");
}

#[test]
fn streetname_test_get_post_cardinal_dir() {
    try_get_post_cardinal_dir(&StreetName::new("US 220 North", true, None), "");
    try_get_post_cardinal_dir(&StreetName::new("Main Street", false, None), "");
}

#[test]
fn streetname_test_get_base_name() {
    try_get_base_name(
        &StreetName::new("North Main Street", false, None),
        "North Main Street",
    );
    try_get_base_name(&StreetName::new("Main Street", false, None), "Main Street");
    try_get_base_name(&StreetName::new("Broadway", false, None), "Broadway");
    try_get_base_name(&StreetName::new("", false, None), "");
}

#[test]
fn streetname_test_has_same_base_name() {
    try_has_same_base_name(
        &StreetName::new("North Main Street", false, None),
        &StreetName::new("North Main Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new("I 81 South", true, None),
        &StreetName::new("I 81 South", true, None),
    );
    try_has_same_base_name(
        &StreetName::new("PA 283 West", true, None),
        &StreetName::new("PA 283 West", true, None),
    );
    try_has_same_base_name(
        &StreetName::new("Constitution Avenue Northeast", false, None),
        &StreetName::new("Constitution Avenue Northeast", false, None),
    );
    try_has_same_base_name(
        &StreetName::new("Main Street", false, None),
        &StreetName::new("Main Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new("Broadway", false, None),
        &StreetName::new("Broadway", false, None),
    );
    try_has_same_base_name(
        &StreetName::new("Mittelstraße", false, None),
        &StreetName::new("Mittelstraße", false, None),
    );
    try_has_same_base_name(
        &StreetName::new("", false, None),
        &StreetName::new("", false, None),
    );
}
