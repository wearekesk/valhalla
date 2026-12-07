//! Port of test/alternates.cc (utrecht fixture). The C++ also narrates with odin and checks the
//! serialized json; here the trip routes are checked.
#![allow(
    clippy::doc_markdown,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::map_unwrap_or,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]

mod common;
mod route_support;

use std::collections::HashSet;

use proto::costing::Type;
use route_support::{RouteTester, fixture_dir, make_config, route_request};

fn test_alternates(num_alternates: u32) {
    let dir = fixture_dir("utrecht_tiles");
    assert!(dir.exists(), "fixture {} is missing", dir.display());
    let mut tester = RouteTester::new(&make_config(&dir));
    let request = route_request(
        &[(52.111893, 5.125282), (52.113731, 5.091155)],
        Type::Auto,
        Some(num_alternates),
    );
    let response = tester.test(request).unwrap();
    let routes = &response.trip.as_ref().unwrap().routes;
    assert_eq!(routes.len(), num_alternates as usize + 1);

    let shapes: HashSet<&str> = routes.iter().map(|r| r.legs[0].shape.as_str()).collect();
    assert_eq!(shapes.len(), num_alternates as usize + 1);
    // C++ also checks the json: a "trip", "alternates" iff num_alternates > 0, each with a
    // "trip" (tyr serializer)
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn alternates_test_zero_alternates() {
    test_alternates(0);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn alternates_test_one_alternate() {
    test_alternates(1);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn alternates_test_two_alternates() {
    test_alternates(2);
}
