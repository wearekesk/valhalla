//! Port of `test/gurka/test_multimodal_astar.cc`.

use std::sync::{Mutex, MutexGuard};

use baldr::NodeType;
use gurka::assert::raw::{expect_maneuvers, expect_path};
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, NodeLayout, Relations, buildtiles, do_action_waypoints, find_node};
use proto::TravelMode;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

// several tests rebuild the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn workdir(name: &str) -> String {
    format!("{}/test/data/{name}", test_utils::build_dir().display())
}

fn route(map: &Map, waypoints: &[&str]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto_pedestrian",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

/// `gurka::do_action` returning the error it throws.
fn try_route(map: &Map, waypoints: &[&str]) -> Result<Vec<u8>, worker::Error> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        "auto_pedestrian",
        Vec::<(String, String)>::new(),
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    actor.route(&request, None, None)
}

fn expect_parking(map: &Map, layout: &NodeLayout, node_name: &str) {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let node = find_node(&reader, layout, node_name);
    let nodeinfo = reader.nodeinfo(node, &mut None).unwrap();

    assert_eq!(
        nodeinfo.node_type(),
        NodeType::Parking,
        "Expected parking, got {:?}",
        nodeinfo.node_type()
    );
    assert_eq!(
        nodeinfo.access(),
        2047,
        "Expected vehicular and pedestrian access , got {}",
        nodeinfo.access()
    );
}

fn expect_travel_modes(result: &proto::Api) {
    // travel mode changes along the route
    let leg = &result.directions.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.maneuver[0].travel_mode(), TravelMode::KDrive);
    assert_eq!(
        leg.maneuver[leg.maneuver.len() - 1].travel_mode(),
        TravelMode::KPedestrian
    );
}

#[test]
fn standalone_simple_route() {
    let _guard = lock();
    let ascii_map = r"
      A--------------B-----------C-----------D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let nodes = gurka::nodes! {"B" => {"amenity" => "parking"}};

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &workdir("gurka_parking"),
    );

    expect_parking(&map, &layout, "B");

    let result = route(&map, &["A", "D"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KParkVehicle,
            ManeuverType::KDestination,
        ],
    );

    expect_travel_modes(&result);

    // don't allow more than 2 locations
    assert!(try_route(&map, &["A", "D", "B"]).is_err());
}

#[test]
fn standalone_choose_optimal_path() {
    let _guard = lock();
    // 1 and 2 are parking nodes, A->D should
    // yield a parking maneuver at 2, which is the
    // closer parking spot
    let ascii_map = r"
      A--------------B-----------C-----------D
                     |           |
                     |           |
                     |     Z     |
                     |     |     |
                     E-1---X     |
                           |     |
                           Y--2--F
                           |
                           U
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
        "E1XY2F" => {"highway" => "residential"},
        "FC" => {"highway" => "residential"},
        "XZ" => {"highway" => "residential"},
        "YU" => {"highway" => "residential"},
    };

    // create two parking nodes
    let nodes = gurka::nodes! {
        "1" => {"amenity" => "parking"},
        "2" => {"amenity" => "parking"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &workdir("gurka_parking"),
    );

    for n in ["1", "2"] {
        expect_parking(&map, &layout, n);
    }

    let result = route(&map, &["A", "D"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KLeft,
            ManeuverType::KRight,
            ManeuverType::KLeft,
            ManeuverType::KParkVehicle,
            ManeuverType::KLeft,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );

    expect_travel_modes(&result);
    expect_path(
        &result,
        &[
            "AB", "BE", "E1XY2F", "E1XY2F", "E1XY2F", "E1XY2F", "E1XY2F", "FC", "CD",
        ],
        "",
    );
}

#[test]
fn standalone_trivial_route() {
    let _guard = lock();
    let ascii_map = r"
      A------2---1---B-----------C-----------D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let nodes = gurka::nodes! {"B" => {"amenity" => "parking"}};

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &workdir("gurka_parking"),
    );

    expect_parking(&map, &layout, "B");

    let result = route(&map, &["1", "2"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KParkVehicle,
            ManeuverType::KDestination,
        ],
    );

    expect_travel_modes(&result);
}

/// Make sure the right costing is used in loki for
/// start and end locations
#[test]
fn stand_alone_locate() {
    let ascii_map = r"
      A--1----B----C---D---2---E
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "footway"},
        "DE" => {"highway" => "footway"},
    };

    let nodes = gurka::nodes! {"B" => {"amenity" => "parking"}};

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &workdir("gurka_multimodal_snap"),
    );
    expect_parking(&map, &layout, "B");

    let result = route(&map, &["1", "2"]);

    expect_path(&result, &["AB", "BC", "CD", "DE"], "");
}
