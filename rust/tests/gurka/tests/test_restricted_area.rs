//! Port of `test/gurka/test_restricted_area.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations};
use proto::options::{Action, Format};
use serde_json::Value;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
          H       I       J       O
          |       |       |       |
      A---B---C---D---E---F---G---N---P
              |       |       |
              K       L       M
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary", "access" => "private"},
            "CD" => {"highway" => "primary"},
            "DE" => {"highway" => "primary"},
            "EF" => {"highway" => "primary"},
            "FG" => {"highway" => "primary"},
            "GN" => {"highway" => "primary"},
            "NP" => {"highway" => "primary"},
            "CK" => {"highway" => "motorway"},
            "DI" => {"highway" => "primary", "access" => "delivery"},
            "EL" => {"highway" => "primary", "access" => "destination"},
            "FJ" => {"highway" => "primary", "access" => "customers"},
            "GM" => {"highway" => "primary", "access" => "permit"},
            "NO" => {"highway" => "primary", "access" => "residents"},
        };
        let layout = map_to_coordinates_default(ascii_map, 10.0);
        gurka::buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_intersections_class_restricted",
        )
    })
}

fn osrm_steps(from: &str, to: &str) -> Vec<Value> {
    let mut raw_result = gurka::do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    );
    let response = gurka::convert_to_json(&mut raw_result, Format::Osrm).unwrap();
    response["routes"][0]["legs"][0]["steps"]
        .as_array()
        .expect("steps")
        .clone()
}

/// The first step has no classes on its single intersection, the second one is restricted.
fn expect_restricted_second_step(from: &str, to: &str) {
    let steps = osrm_steps(from, to);
    let first = steps[0]["intersections"].as_array().unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].get("classes").is_none());

    let second = steps[1]["intersections"].as_array().unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0]["classes"][0].as_str(), Some("restricted"));
}

#[test]
fn restricted_test_access_private() {
    let steps = osrm_steps("A", "K");
    // First step, should have 2 intersections, with the second one having a
    // single "restricted" class
    let first = steps[0]["intersections"].as_array().unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(first[1]["classes"][0].as_str(), Some("restricted"));

    // Intersection on last step should have the motoroway class
    let second = steps[1]["intersections"].as_array().unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0]["classes"][0].as_str(), Some("motorway"));
}

#[test]
fn restricted_test_access_delivery() {
    expect_restricted_second_step("C", "I");
}

#[test]
fn restricted_test_access_destination() {
    expect_restricted_second_step("D", "L");
}

#[test]
fn restricted_test_access_customers() {
    expect_restricted_second_step("E", "J");
}

#[test]
fn restricted_test_access_permit() {
    expect_restricted_second_step("F", "M");
}

#[test]
fn restricted_test_access_residents() {
    expect_restricted_second_step("G", "O");
}
