//! Port of test/turnlanes.cc.

mod common;

use baldr::turn_lanes::TurnLanes;
use odin::MarkupFormatter;
use odin::directions_builder::DirectionsBuilder;
use odin::enhanced_trip_path::{EnhancedTripLeg, EnhancedTripLegEdge};

// Expected size is 8 bytes. We want to alert if somehow any change grows
// this structure size as that indicates incompatible tiles.
const K_TURN_LANES_EXPECTED_SIZE: usize = 8;

#[test]
fn turnlanes_test_sizeof() {
    assert_eq!(std::mem::size_of::<TurnLanes>(), K_TURN_LANES_EXPECTED_SIZE);
}

#[test]
fn turnlanes_test_access() {
    let tl = TurnLanes::new(32, 1234);
    assert_eq!(tl.edgeindex(), 32);
    assert_eq!(tl.text_offset(), 1234);
}

fn round_trip(osm_turn_lanes: &str) -> String {
    let val_internal = TurnLanes::get_turn_lane_string(osm_turn_lanes);
    let masks = TurnLanes::lanemasks(&val_internal).unwrap();
    TurnLanes::turnlane_string(&masks)
}

#[test]
fn turnlanes_test_static_methods() {
    for osm_turn_lanes in [
        "left|through;right|",
        "|through;right||none|slight_left|left",
        "merge_to_left||reverse|merge_to_right",
        "none||none||none|",
    ] {
        assert_eq!(round_trip(osm_turn_lanes), osm_turn_lanes);
    }

    // Test invalid values
    assert_eq!(round_trip("|blah||none||none|"), "|||none||none|");
    assert_eq!(round_trip("blah|blah|"), "||");
}

fn test_turn_lanes(
    filename: &str,
    expected_routes_size: usize,
    expected_legs_size: usize,
    expected_maneuvers_size: usize,
    maneuver_index: usize,
    expected_turn_lanes: &str,
) {
    let path_bytes = common::load_pinpoint(filename);
    assert_ne!(path_bytes.len(), 0);

    let mut request = common::decode_api(&path_bytes);

    DirectionsBuilder::build(&mut request, &MarkupFormatter::default()).unwrap();

    let directions = request.directions.as_ref().unwrap();
    assert_eq!(directions.routes.len(), expected_routes_size);
    assert_eq!(directions.routes[0].legs.len(), expected_legs_size);
    assert_eq!(
        directions.routes[0].legs[0].maneuver.len(),
        expected_maneuvers_size
    );

    // Validate turn lanes - get turn lanes from the prev edge of the specified maneuver index
    let begin_path_index = directions.routes[0].legs[0].maneuver[maneuver_index].begin_path_index;
    let etl = &request.trip.as_ref().unwrap().routes[0].legs[0];
    let prev_edge = etl
        .get_prev_edge(i32::try_from(begin_path_index).unwrap())
        .unwrap();
    assert_eq!(prev_edge.turn_lanes_to_string(), expected_turn_lanes);
}

#[test]
fn turnlanes_validate_turn_lanes() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let mut expected_maneuvers_size = 3;
    let maneuver_index = 1;

    let cases_3 = [
        // Test right active
        (
            "test/pinpoints/turn_lanes/right_active_pinpoint.pbf",
            "[ left | through | through;*right* ACTIVE ]",
        ),
        // Test left active
        (
            "test/pinpoints/turn_lanes/left_active_pinpoint.pbf",
            "[ *left* ACTIVE | through | through;right ]",
        ),
        // Test right most slight left active
        (
            "test/pinpoints/turn_lanes/right_most_slight_left_active_pinpoint.pbf",
            "[ *slight_left* VALID | *slight_left* ACTIVE | slight_right | right ]",
        ),
        // Test slight right active
        (
            "test/pinpoints/turn_lanes/slight_right_active_pinpoint.pbf",
            "[ slight_left | slight_left | *slight_right* ACTIVE | right ]",
        ),
        // Test left most left u-turn active
        (
            "test/pinpoints/turn_lanes/left_most_left_uturn_active_pinpoint.pbf",
            "[ *left* ACTIVE | left | left | through | through;right ]",
        ),
        // Test left reverse active
        (
            "test/pinpoints/turn_lanes/left_reverse_active_pinpoint.pbf",
            "[ *reverse* ACTIVE | through | through | right ]",
        ),
    ];
    for (file, expected) in cases_3 {
        test_turn_lanes(
            file,
            expected_routes_size,
            expected_legs_size,
            expected_maneuvers_size,
            maneuver_index,
            expected,
        );
    }

    expected_maneuvers_size = 4;
    let cases_4 = [
        // Test right most left active
        (
            "test/pinpoints/turn_lanes/right_most_left_active_pinpoint.pbf",
            "[ *left* VALID | *left*;through ACTIVE | through;right ]",
        ),
        // Test both left active
        (
            "test/pinpoints/turn_lanes/both_left_active_pinpoint.pbf",
            "[ *left* ACTIVE | *left*;through ACTIVE | through;right ]",
        ),
        // Test left most left active
        (
            "test/pinpoints/turn_lanes/left_most_left_active_pinpoint.pbf",
            "[ *left* ACTIVE | *left*;through VALID | through;right ]",
        ),
    ];
    for (file, expected) in cases_4 {
        test_turn_lanes(
            file,
            expected_routes_size,
            expected_legs_size,
            expected_maneuvers_size,
            maneuver_index,
            expected,
        );
    }
}
