//! Port of `test/streetname_us.cc`.

use baldr::wave1::streetname::StreetName;

fn try_ctor(text: &str, is_route_number: bool) {
    let street_name = StreetName::new_us(text, is_route_number, None);
    assert_eq!(text, street_name.value());
    assert_eq!(is_route_number, street_name.is_route_number());
}

fn try_equals(text: &str, is_route_number: bool) {
    let lhs = StreetName::new_us(text, is_route_number, None);
    let rhs = StreetName::new_us(text, is_route_number, None);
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
fn streetname_us_test_ctor() {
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
fn streetname_us_test_equals() {
    try_equals("Main Street", false);
    try_equals("PA 743", true);
    try_equals("US 220 Business", true);
    try_equals("I 81 South", true);
}

#[test]
fn streetname_us_test_starts_with() {
    try_starts_with(&StreetName::new_us("I 81 South", true, None), "I ");
    try_starts_with(
        &StreetName::new_us("North Main Street", false, None),
        "North",
    );
}

#[test]
fn streetname_us_test_ends_with() {
    try_ends_with(&StreetName::new_us("I 81 South", true, None), "South");
    try_ends_with(&StreetName::new_us("Main Street", false, None), "Street");
}

#[test]
fn streetname_us_test_get_pre_dir() {
    try_get_pre_dir(
        &StreetName::new_us("North Main Street", false, None),
        "North ",
    );
    try_get_pre_dir(
        &StreetName::new_us("East Chestnut Avenue", false, None),
        "East ",
    );
    try_get_pre_dir(
        &StreetName::new_us("South Main Street", false, None),
        "South ",
    );
    try_get_pre_dir(
        &StreetName::new_us("West 26th Street", false, None),
        "West ",
    );
    try_get_pre_dir(&StreetName::new_us("Main Street", false, None), "");
}

#[test]
fn streetname_us_test_get_post_dir() {
    try_get_post_dir(&StreetName::new_us("US 220 North", true, None), " North");
    try_get_post_dir(&StreetName::new_us("US 22 East", true, None), " East");
    try_get_post_dir(&StreetName::new_us("I 81 South", true, None), " South");
    try_get_post_dir(&StreetName::new_us("PA 283 West", true, None), " West");
    try_get_post_dir(
        &StreetName::new_us("Constitution Avenue Northeast", false, None),
        " Northeast",
    );
    try_get_post_dir(
        &StreetName::new_us("Constitution Avenue Northwest", false, None),
        " Northwest",
    );
    try_get_post_dir(
        &StreetName::new_us("Independence Avenue Southeast", false, None),
        " Southeast",
    );
    try_get_post_dir(
        &StreetName::new_us("Independence Avenue Southwest", false, None),
        " Southwest",
    );
    try_get_post_dir(&StreetName::new_us("Main Street", false, None), "");
}

#[test]
fn streetname_us_test_get_post_cardinal_dir() {
    try_get_post_cardinal_dir(&StreetName::new_us("US 220 North", true, None), " North");
    try_get_post_cardinal_dir(&StreetName::new_us("US 22 East", true, None), " East");
    try_get_post_cardinal_dir(&StreetName::new_us("I 81 South", true, None), " South");
    try_get_post_cardinal_dir(&StreetName::new_us("PA 283 West", true, None), " West");
    try_get_post_cardinal_dir(&StreetName::new_us("Main Street", false, None), "");
}

#[test]
fn streetname_us_test_get_base_name() {
    try_get_base_name(
        &StreetName::new_us("North Main Street", false, None),
        "Main Street",
    );
    try_get_base_name(
        &StreetName::new_us("East Chestnut Avenue", false, None),
        "Chestnut Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("South Main Street", false, None),
        "Main Street",
    );
    try_get_base_name(
        &StreetName::new_us("West 26th Street", false, None),
        "26th Street",
    );
    try_get_base_name(&StreetName::new_us("US 220 North", true, None), "US 220");
    try_get_base_name(&StreetName::new_us("US 22 East", true, None), "US 22");
    try_get_base_name(&StreetName::new_us("I 81 South", true, None), "I 81");
    try_get_base_name(&StreetName::new_us("PA 283 West", true, None), "PA 283");
    try_get_base_name(
        &StreetName::new_us("Constitution Avenue Northeast", false, None),
        "Constitution Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("Constitution Avenue Northwest", false, None),
        "Constitution Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("Independence Avenue Southeast", false, None),
        "Independence Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("Independence Avenue Southwest", false, None),
        "Independence Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("North South Street Northwest", false, None),
        "South Street",
    );
    try_get_base_name(
        &StreetName::new_us("East North Avenue Southwest", false, None),
        "North Avenue",
    );
    try_get_base_name(
        &StreetName::new_us("Main Street", false, None),
        "Main Street",
    );
    try_get_base_name(&StreetName::new_us("Broadway", false, None), "Broadway");
    try_get_base_name(&StreetName::new_us("", false, None), "");
}

#[test]
fn streetname_us_test_has_same_base_name() {
    try_has_same_base_name(
        &StreetName::new_us("North Main Street", false, None),
        &StreetName::new_us("Main Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("East Chestnut Avenue", false, None),
        &StreetName::new_us("Chestnut Avenue", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("South Main Street", false, None),
        &StreetName::new_us("Main Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("West 26th Street", false, None),
        &StreetName::new_us("East 26th Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("I 695 West", true, None),
        &StreetName::new_us("I 695 South", true, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("US 220 North", true, None),
        &StreetName::new_us("US 220", true, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("US 22 East", true, None),
        &StreetName::new_us("US 22", true, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("I 81 South", true, None),
        &StreetName::new_us("I 81", true, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("PA 283 West", true, None),
        &StreetName::new_us("PA 283", true, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Constitution Avenue Northeast", false, None),
        &StreetName::new_us("Constitution Avenue", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Constitution Avenue Northwest", false, None),
        &StreetName::new_us("Constitution Avenue", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Constitution Avenue Northwest", false, None),
        &StreetName::new_us("Constitution Avenue Northeast", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Independence Avenue Southeast", false, None),
        &StreetName::new_us("Independence Avenue", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Independence Avenue Southwest", false, None),
        &StreetName::new_us("Independence Avenue", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Independence Avenue Southwest", false, None),
        &StreetName::new_us("Independence Avenue Southeast", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Main Street", false, None),
        &StreetName::new_us("Main Street", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("Broadway", false, None),
        &StreetName::new_us("Broadway", false, None),
    );
    try_has_same_base_name(
        &StreetName::new_us("", false, None),
        &StreetName::new_us("", false, None),
    );
}
