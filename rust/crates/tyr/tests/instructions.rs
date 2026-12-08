//! The `validate_osrm_*` tests of `test/instructions.cc`: odin's directions of a pinpoint,
//! serialized by `serializeDirections` in the osrm format. The others are in odin's tests.

use std::path::PathBuf;

use odin::MarkupFormatter;
use odin::directions_builder::DirectionsBuilder;
use proto::options::Format;
use serde_json::Value;

fn osrm_json(filename: &str) -> Value {
    let path_bytes = std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(filename),
    )
    .unwrap();
    assert_ne!(path_bytes.len(), 0);

    let mut request: proto::Api = proto::lenient::decode(&path_bytes).unwrap();
    request.options.get_or_insert_with(Default::default).format = Format::Osrm as i32;

    DirectionsBuilder::build(&mut request, &MarkupFormatter::default()).unwrap();

    let json = tyr::serialize_directions(&mut request);
    serde_json::from_slice(&json).expect("Parse JSON error")
}

fn get_string(doc: &Value, path: &str) -> String {
    doc.pointer(path)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{path} is not a string"))
        .to_owned()
}

fn test_osrm_maneuver(
    filename: &str,
    routes_index: usize,
    legs_index: usize,
    steps_index: usize,
    expected_maneuver_type: &str,
    expected_maneuver_modifier: &str,
) {
    let doc = osrm_json(filename);
    let maneuver_path =
        format!("/routes/{routes_index}/legs/{legs_index}/steps/{steps_index}/maneuver");
    assert_eq!(
        get_string(&doc, &format!("{maneuver_path}/type")),
        expected_maneuver_type,
        "{filename}"
    );
    assert_eq!(
        get_string(&doc, &format!("{maneuver_path}/modifier")),
        expected_maneuver_modifier,
        "{filename}"
    );
}

fn test_osrm_destinations(
    filename: &str,
    routes_index: usize,
    legs_index: usize,
    steps_index: usize,
    expected_destinations: &str,
) {
    let doc = osrm_json(filename);
    let destinations_path =
        format!("/routes/{routes_index}/legs/{legs_index}/steps/{steps_index}/destinations");
    assert_eq!(
        get_string(&doc, &destinations_path),
        expected_destinations,
        "{filename}"
    );
}

const DIR: &str = "test/pinpoints/instructions/";

#[test]
fn instructions_validate_osrm_turn_destinations() {
    let pinpoint = |name: &str| format!("{DIR}{name}");
    test_osrm_destinations(
        &pinpoint("turn_right_guide_sign.pbf"),
        0,
        0,
        1,
        "A 95: München",
    );
    test_osrm_destinations(
        &pinpoint("turn_left_guide_sign.pbf"),
        0,
        0,
        1,
        "Germering, Planegg",
    );
    test_osrm_destinations(
        &pinpoint("bear_right_guide_sign.pbf"),
        0,
        0,
        1,
        "Hersheypark, Arena, Stadium, Giant Center",
    );
    test_osrm_destinations(
        &pinpoint("bear_left_guide_sign.pbf"),
        0,
        0,
        1,
        "US 50 West: Fairfax",
    );
    test_osrm_destinations(
        &pinpoint("roundabout_and_bear_right_guide_sign.pbf"),
        0,
        0,
        3,
        "A20: Dover, Channel Tunnel",
    );
}

#[test]
fn instructions_validate_osrm_roundabout_destinations() {
    let (enter, exit) = (1, 2);
    for (name, expected) in [
        ("roundabout_guide_sign_1.pbf", "Kürten, Dhünn"),
        ("roundabout_guide_sign_2.pbf", "Hückeswagen"),
        (
            "roundabout_guide_sign_3.pbf",
            "A 1: Remscheid, Wermelskirchen",
        ),
        ("roundabout_and_bear_right_guide_sign.pbf", "Bexley"),
    ] {
        let file = format!("{DIR}{name}");
        test_osrm_destinations(&file, 0, 0, enter, expected);
        test_osrm_destinations(&file, 0, 0, exit, expected);
    }
}

#[test]
fn instructions_validate_osrm_ramp_maneuver() {
    test_osrm_maneuver(
        &format!("{DIR}ramp_take_toward_driving_side_right.pbf"),
        0,
        0,
        1,
        "on ramp",
        "slight right",
    );
    test_osrm_maneuver(
        &format!("{DIR}ramp_take_toward_driving_side_left.pbf"),
        0,
        0,
        1,
        "on ramp",
        "slight left",
    );
}

#[test]
fn instructions_validate_osrm_exit_maneuver() {
    for (name, modifier) in [
        ("exit_left_driving_side_right.pbf", "slight left"),
        ("exit_left_driving_side_left.pbf", "slight left"),
        ("exit_right_nonmotorway_pa.pbf", "slight right"),
        ("exit_right_nonmotorway_va.pbf", "slight right"),
    ] {
        test_osrm_maneuver(&format!("{DIR}{name}"), 0, 0, 1, "off ramp", modifier);
    }
}
