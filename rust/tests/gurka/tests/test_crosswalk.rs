//! Port of `test/gurka/test_crosswalk.cc`.

use std::sync::{Mutex, MutexGuard};

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Ways, assert, buildtiles, do_action_waypoints};
use proto::options::Action;
use proto::trip_leg::Use;

const NO_OPTS: [(&str, &str); 0] = [];

static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(ascii_map: &str, ways: &Ways) -> Map {
    let layout = map_to_coordinates_default(ascii_map, 50.0);
    buildtiles(
        &layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/crosswalk",
    )
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "pedestrian",
        NO_OPTS,
        None,
        None,
        "break",
        None,
    )
}

fn directions_routes(result: &proto::Api) -> &[proto::DirectionsRoute] {
    result
        .directions
        .as_ref()
        .map_or(&[][..], |d| &d.routes[..])
}

fn node_edge_use(result: &proto::Api, node: usize) -> i32 {
    let leg = &result.trip.as_ref().unwrap().routes[0].legs[0];
    leg.node[node].edge.as_ref().unwrap().r#use
}

#[test]
fn crosswalk_crosswalk_instructions() {
    let _guard = lock();
    let ascii_map = r"
        A----B----E
             |
             |
             C
             |
             |
             D
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "BC" => {"name" => "", "highway" => "footway", "footway" => "crossing"},
        "CD" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "BE" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
    };
    let map = build(ascii_map, &ways);
    let result = route(&map, "A", "D");

    assert_eq!(directions_routes(&result).len(), 1);
    assert_eq!(directions_routes(&result)[0].legs.len(), 1);
    assert::raw::expect_path(&result, &["", "", ""], "");

    assert_eq!(
        node_edge_use(&result, 1),
        Use::KPedestrianCrossingUse as i32
    );

    let maneuver_index = 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto the crosswalk.",
        "Turn right.",
        "Turn right onto the crosswalk.",
        "Turn right onto the crosswalk.",
        "Continue for 300 meters.",
    );
}

// This test ensures that we don't call out crosswalks if there is a straight path.
#[test]
fn crosswalk_straight_route() {
    let _guard = lock();
    let ascii_map = r"
        A----B----C----D----E-----F
             |    |    |
             |    |    |
             G    I    H

    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "BC" => {"name" => "", "highway" => "footway", "footway" => "crossing"},
        "CD" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "DE" => {"name" => "", "highway" => "footway", "footway" => "crossing"},
        "EF" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "BG" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "CI" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
        "DI" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
    };
    let map = build(ascii_map, &ways);
    let result = route(&map, "A", "F");

    assert_eq!(directions_routes(&result).len(), 1);
    assert_eq!(directions_routes(&result)[0].legs.len(), 1);

    // verify there are only two maneuvers (start and end)
    assert_eq!(directions_routes(&result)[0].legs[0].maneuver.len(), 2);

    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        0,
        "Walk east on the walkway.",
        "Walk east.",
        "",
        "Walk east on the walkway.",
        "Continue for 1.5 kilometers.",
    );

    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "You have arrived at your destination.",
        "",
        "You will arrive at your destination.",
        "You have arrived at your destination.",
        "",
    );
}

// This test ensures we don't call out crosswalks when turning from a non-footway.
#[test]
fn crosswalk_transition_from_non_footways() {
    let _guard = lock();
    let ascii_map = r"
        A----B----E---F
             |
             |
             C
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "", "highway" => "footway", "footway" => "crossing"},
        "CB" => {"name" => "", "highway" => "secondary"},
        "BE" => {"name" => "", "highway" => "footway", "footway" => "crossing"},
        "EF" => {"name" => "", "highway" => "footway", "footway" => "sidewalk"},
    };
    let map = build(ascii_map, &ways);
    let result = route(&map, "C", "F");

    assert_eq!(directions_routes(&result).len(), 1);
    assert_eq!(directions_routes(&result)[0].legs.len(), 1);

    // Ensure the first right turn edge is a crosswalk
    assert_eq!(
        node_edge_use(&result, 1),
        Use::KPedestrianCrossingUse as i32
    );

    // verify there are only three maneuvers (start, turn and end)
    assert_eq!(directions_routes(&result)[0].legs[0].maneuver.len(), 3);

    // Ensure the first right turn instruction does not call out crosswalk even though the edge use
    // is TripLeg_Use_kPedestrianCrossingUse
    let maneuver_index = 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto the walkway.",
        "Turn right.",
        "Turn right onto the walkway.",
        "Turn right onto the walkway.",
        "Continue for 500 meters.",
    );
}
