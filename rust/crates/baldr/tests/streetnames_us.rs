//! Port of `test/streetnames_us.cc`.

use baldr::wave1::streetname::StreetNames;

fn try_list_ctor(names: &[(&str, bool)]) {
    let street_names = StreetNames::from_pairs_us(names.iter().copied());
    for (x, street_name) in street_names.iter().enumerate() {
        assert_eq!(names[x].0, street_name.value());
        assert_eq!(names[x].1, street_name.is_route_number());
    }
}

fn try_find_common_street_names(lhs: &StreetNames, rhs: &StreetNames, expected: &StreetNames) {
    let computed = lhs.find_common_street_names(rhs);
    assert_eq!(
        computed.to_string_default(),
        expected.to_string_default(),
        "Incorrect street names returned from FindCommonStreetNames"
    );
}

fn try_find_common_base_names(lhs: &StreetNames, rhs: &StreetNames, expected: &StreetNames) {
    let computed = lhs.find_common_base_names(rhs);
    assert_eq!(
        computed.to_string_default(),
        expected.to_string_default(),
        "Incorrect street names returned from FindCommonBaseNames"
    );
}

fn try_get_route_numbers(street_names: &StreetNames, expected: &StreetNames) {
    let computed = street_names.get_route_numbers();
    assert_eq!(
        computed.to_string_default(),
        expected.to_string_default(),
        "Incorrect values returned from GetRouteNumbers"
    );
}

fn try_get_non_route_numbers(street_names: &StreetNames, expected: &StreetNames) {
    let computed = street_names.get_non_route_numbers();
    assert_eq!(
        computed.to_string_default(),
        expected.to_string_default(),
        "Incorrect values returned from GetNonRouteNumbers"
    );
}

#[test]
fn streetnames_us_test_list_ctor() {
    try_list_ctor(&[("Main Street", false)]);
    try_list_ctor(&[("Hershey Road", false), ("PA 743 North", true)]);
}

#[test]
fn streetnames_us_test_find_common_street_names() {
    try_find_common_street_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("PA 743 North", true)]),
    );
    try_find_common_street_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743", true)]),
        &StreetNames::new_us(),
    );
    try_find_common_street_names(
        &StreetNames::from_pairs_us([
            ("Capital Beltway", false),
            ("I 95 South", true),
            ("I 495 South", true),
        ]),
        &StreetNames::from_pairs_us([("I 95 South", true)]),
        &StreetNames::from_pairs_us([("I 95 South", true)]),
    );
}

#[test]
fn streetnames_us_test_find_common_base_names() {
    try_find_common_base_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("PA 743 North", true)]),
    );
    try_find_common_base_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743", true)]),
        &StreetNames::from_pairs_us([("PA 743 North", true)]),
    );
    try_find_common_base_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("PA 743 North", true)]),
    );
    try_find_common_base_names(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743", true)]),
        &StreetNames::from_pairs_us([("Fishburn Road", false), ("PA 743", true)]),
        &StreetNames::from_pairs_us([("PA 743", true)]),
    );
    try_find_common_base_names(
        &StreetNames::from_pairs_us([
            ("Capital Beltway", false),
            ("I 95 South", true),
            ("I 495 South", true),
        ]),
        &StreetNames::from_pairs_us([("I 95 South", true)]),
        &StreetNames::from_pairs_us([("I 95 South", true)]),
    );
}

#[test]
fn streetnames_us_test_get_route_numbers() {
    try_get_route_numbers(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("PA 743 North", true)]),
    );
    try_get_route_numbers(
        &StreetNames::from_pairs_us([("Unter den Linden", false), ("B 2", true), ("B 5", true)]),
        &StreetNames::from_pairs_us([("B 2", true), ("B 5", true)]),
    );
    try_get_route_numbers(
        &StreetNames::from_pairs_us([("I 95 South", true)]),
        &StreetNames::from_pairs_us([("I 95 South", true)]),
    );
    try_get_route_numbers(
        &StreetNames::from_pairs_us([("Sheridan Circle", false)]),
        &StreetNames::new_us(),
    );
    try_get_route_numbers(
        &StreetNames::from_pairs_us([
            ("Capital Beltway", false),
            ("I 95 South", true),
            ("I 495 South", true),
        ]),
        &StreetNames::from_pairs_us([("I 95 South", true), ("I 495 South", true)]),
    );
}

#[test]
fn streetnames_us_test_get_non_route_numbers() {
    try_get_non_route_numbers(
        &StreetNames::from_pairs_us([("Hershey Road", false), ("PA 743 North", true)]),
        &StreetNames::from_pairs_us([("Hershey Road", false)]),
    );
    try_get_non_route_numbers(
        &StreetNames::from_pairs_us([("Unter den Linden", false), ("B 2", true), ("B 5", true)]),
        &StreetNames::from_pairs_us([("Unter den Linden", false)]),
    );
    try_get_non_route_numbers(
        &StreetNames::from_pairs_us([("I 95 South", true)]),
        &StreetNames::new_us(),
    );
    try_get_non_route_numbers(
        &StreetNames::from_pairs_us([("Sheridan Circle", false)]),
        &StreetNames::from_pairs_us([("Sheridan Circle", false)]),
    );
    try_get_non_route_numbers(
        &StreetNames::from_pairs_us([
            ("Capital Beltway", false),
            ("I 95 South", true),
            ("I 495 South", true),
        ]),
        &StreetNames::from_pairs_us([("Capital Beltway", false)]),
    );
}
