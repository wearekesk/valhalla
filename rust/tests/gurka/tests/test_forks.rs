//! Port of `test/gurka/test_forks.cc`.

use std::sync::{Mutex, MutexGuard};

use gurka::assert::raw::expect_instructions_at_maneuver_index;
use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, Ways, buildtiles_with, do_action_waypoints};
use proto::options::Action;

// every test rebuilds the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build_and_route(
    ascii_map: &str,
    gridsize: f64,
    ways: &Ways,
    from: &str,
    to: &str,
) -> proto::Api {
    let nodes = Nodes::new();
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles_with(
        &layout,
        ways,
        &nodes,
        &Relations::new(),
        "test/data/ForkTest",
        Vec::<(String, String)>::new(),
    );
    let _reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    do_action_waypoints(
        Action::Route,
        &map,
        &[from, to],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn expect_maneuver_count(result: &proto::Api, count: usize) {
    let directions = result.directions.as_ref().unwrap();
    assert_eq!(directions.routes.len(), 1);
    assert_eq!(directions.routes[0].legs.len(), 1);
    assert_eq!(directions.routes[0].legs[0].maneuver.len(), count);
}

fn expect_arrival(result: &proto::Api, maneuver_index: i32) {
    expect_instructions_at_maneuver_index(
        result,
        maneuver_index,
        "You have arrived at your destination.",
        "",
        "You will arrive at your destination.",
        "You have arrived at your destination.",
        "",
    );
}

//------------------------------------------------------------------
// We detect the deceleration lane and do not call out "Keep left to stay on A92."
//------------------------------------------------------------------
#[test]
fn fork_test_standard_deceleration_lane_dont_call_keep_left() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
    A-------B--------------------C----------------------------------------------------------D
                                        E
                                          F
  ";

    let ways = gurka::ways! {
        // we start out with two lanes
        "AB" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "A92",
            "maxspeed" => "120",
        },
        // BC is three lanes because it "grew" a deceleration lane.  length = 200 m
        "BC" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "A92",
            "maxspeed" => "120",
        },
        // now back to two lanes
        "CD" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "A92",
            "maxspeed" => "120",
        },
        // this ramp forms a small angle ~15 deg
        "CE" => {"highway" => "motorway_link", "oneway" => "yes", "lanes" => "2", "name" => "A92 link"},
        "EF" => {"highway" => "motorway_link", "oneway" => "yes", "lanes" => "2", "name" => "A92 link"},
    };

    let result = build_and_route(ascii_map, gridsize, &ways, "A", "D");

    expect_maneuver_count(&result, 2);

    expect_instructions_at_maneuver_index(
        &result,
        0,
        "Drive east on A92.",
        "Drive east. Then, in 900 meters, You will arrive at your destination.",
        "",
        "Drive east on A92. Then, in 900 meters, You will arrive at your destination.",
        "Continue for 900 meters.",
    );

    expect_arrival(&result, 1);
}

//------------------------------------------------------------------
// We detect the deceleration lane and do not call out "Keep right to stay on M1."
//------------------------------------------------------------------
#[test]
fn fork_test_standard_deceleration_lane_dont_call_keep_right() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
                                          F
                                        E
    A-------B--------------------C----------------------------------------------------------D
  ";

    let ways = gurka::ways! {
        // we start out with two lanes
        "AB" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "M1",
            "driving_side" => "left",
            "maxspeed" => "120",
        },
        // BC is three lanes because it "grew" a deceleration lane.  length = 200 m
        "BC" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "M1",
            "driving_side" => "left",
            "maxspeed" => "120",
        },
        // now back to two lanes
        "CD" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "M1",
            "driving_side" => "left",
            "maxspeed" => "120",
        },
        // this ramp forms a small angle ~15 deg
        "CE" => {
            "highway" => "motorway_link",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D5",
            "driving_side" => "left",
        },
        "EF" => {
            "highway" => "motorway_link",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D5",
            "driving_side" => "left",
        },
    };

    let result = build_and_route(ascii_map, gridsize, &ways, "A", "D");

    expect_maneuver_count(&result, 2);

    expect_instructions_at_maneuver_index(
        &result,
        0,
        "Drive east on M1.",
        "Drive east. Then, in 900 meters, You will arrive at your destination.",
        "",
        "Drive east on M1. Then, in 900 meters, You will arrive at your destination.",
        "Continue for 900 meters.",
    );

    expect_arrival(&result, 1);
}

//------------------------------------------------------------------
// The deceleration lane is too short. Have to call out "Keep right".
//------------------------------------------------------------------
#[test]
fn fork_test_deceleration_lane_too_short() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
    A---------------------------B------------C----------------------------------------------------------D
                                                    E
                                                       F
  ";

    let ways = gurka::ways! {
        // we start out with two lanes
        "AB" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // BC just "grew" a third lane.  length = 130 m.
        // This is too short to be considered a standard deceleration lane.
        "BC" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // now back to two lanes - but wait this is a different highway.
        // turn angle is ~15 deg.
        "CD" => {
            "highway" => "motorway_link",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D2",
            "maxspeed" => "120",
        },
        // this is the continuation of D4
        "CE" => {"highway" => "motorway", "oneway" => "yes", "lanes" => "2", "name" => "D4"},
        "EF" => {"highway" => "motorway", "oneway" => "yes", "lanes" => "2", "name" => "D4"},
    };

    let result = build_and_route(ascii_map, gridsize, &ways, "A", "F");

    expect_maneuver_count(&result, 3);

    expect_instructions_at_maneuver_index(
        &result,
        0,
        "Drive east on D4.",
        "Drive east. Then Keep right to stay on D4.",
        "",
        "Drive east on D4. Then Keep right to stay on D4.",
        "Continue for 400 meters.",
    );

    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Keep right to stay on D4.",
        "",
        "Keep right to stay on D4.",
        "Keep right to stay on D4. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );

    expect_arrival(&result, 2);
}

//------------------------------------------------------------------
// The deceleration lane is too long (so not really a deceleration lane).
// Have to call out "Keep right".
//------------------------------------------------------------------
#[test]
fn fork_test_deceleration_lane_too_long() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
    Z------------A-----------------B-----------------C----------------D
                                                            E
                                                               F
  ";

    let ways = gurka::ways! {
        // we start out with two lanes
        "ZA" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // grow a lane
        "AB" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // AB & BC combined are too long to be considered a deceleration lane
        "BC" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // now back to two lanes - but wait this is a different highway.
        // turn angle is ~15 deg.
        "CD" => {
            "highway" => "motorway_link",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D2",
            "maxspeed" => "120",
        },
        // this is the continuation of D4
        "CE" => {"highway" => "motorway", "oneway" => "yes", "lanes" => "2", "name" => "D4"},
        "EF" => {"highway" => "motorway", "oneway" => "yes", "lanes" => "2", "name" => "D4"},
    };

    let result = build_and_route(ascii_map, gridsize, &ways, "A", "F");

    expect_maneuver_count(&result, 3);

    expect_instructions_at_maneuver_index(
        &result,
        0,
        "Drive east on D4.",
        "Drive east. Then Keep right to stay on D4.",
        "",
        "Drive east on D4. Then Keep right to stay on D4.",
        "Continue for 400 meters.",
    );

    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Keep right to stay on D4.",
        "",
        "Keep right to stay on D4.",
        "Keep right to stay on D4. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );

    expect_arrival(&result, 2);
}

//------------------------------------------------------------------
// The route starts on what might be a deceleration lane. However,
// the deceleration-lane-detection logic cannot walk backwards far
// enough to make the determination. Therefore the logic calls out
// the intermediate maneuver to "keep left...".
//------------------------------------------------------------------
#[test]
fn fork_test_route_starts_on_possible_decel_lane() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
    B------------------C----------------------------------------------------------D
                              E
                                 F
  ";

    let ways = gurka::ways! {
        // BC is three lanes. it is long enough to be considered a deceleration
        // lane, but the route starts at B so we cannot assess with certainty
        // that it is one.
        "BC" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "3",
            "name" => "D4",
            "maxspeed" => "120",
        },
        // now back to two lanes - but wait this is a different highway.
        // turn angle is ~15 deg.
        "CD" => {
            "highway" => "motorway",
            "oneway" => "yes",
            "lanes" => "2",
            "name" => "D4",
            "maxspeed" => "120",
        },
        "CE" => {"highway" => "motorway_link", "oneway" => "yes", "lanes" => "2", "name" => "D5"},
        "EF" => {"highway" => "motorway_link", "oneway" => "yes", "lanes" => "2", "name" => "D5"},
    };

    let result = build_and_route(ascii_map, gridsize, &ways, "B", "D");

    expect_maneuver_count(&result, 3);

    expect_instructions_at_maneuver_index(
        &result,
        0,
        "Drive east on D4.",
        "Drive east. Then Keep left to stay on D4.",
        "",
        "Drive east on D4. Then Keep left to stay on D4.",
        "Continue for 200 meters.",
    );

    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Keep left to stay on D4.",
        "",
        "Keep left to stay on D4.",
        "Keep left to stay on D4.",
        "Continue for 600 meters.",
    );

    expect_arrival(&result, 2);
}
