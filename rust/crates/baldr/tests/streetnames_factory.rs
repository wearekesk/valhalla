//! Port of `test/streetnames_factory.cc`. The C++ test compares the RTTI name of the created
//! object; the Rust equivalent is the container's locale tag.

use baldr::wave1::streetname::{NameLocale, StreetNamesFactory};

fn try_create(country_code: &str, names: &[(&str, bool)], expected: NameLocale) {
    let street_names = StreetNamesFactory::create(country_code, names.iter().copied());
    assert_eq!(street_names.locale(), expected, "Incorrect object type");
    assert!(street_names.iter().all(|n| n.locale() == expected));
}

#[test]
fn streetnames_factory_create() {
    // US - should be StreetNamesUs
    try_create("US", &[("Main Street", false)], NameLocale::Us);
    try_create(
        "US",
        &[("Hershey Road", false), ("PA 743 North", true)],
        NameLocale::Us,
    );

    // DE - should be default StreetNames
    try_create("DE", &[("Mittelstraße", false)], NameLocale::Generic);
    try_create(
        "DE",
        &[("Unter den Linden", false), ("B 2", true), ("B 5", true)],
        NameLocale::Generic,
    );
}
