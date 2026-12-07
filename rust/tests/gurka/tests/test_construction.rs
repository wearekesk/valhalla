//! Port of `test/gurka/test_construction.cc`.

use std::sync::{Mutex, MutexGuard};

use baldr::{GraphId, Use};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, NodeLayout, Nodes, Relations, Ways, buildtiles_with, do_action_waypoints, find_edge,
    find_edge_by_nodes,
};
use proto::options::Action;

const WORKDIR: &str = "test/data/construction";

// every test rebuilds the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(layout: &NodeLayout, ways: &Ways, options: &[(&str, &str)]) -> Map {
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        WORKDIR,
        options.iter().copied(),
    )
}

fn reader(map: &Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

/// `IncludeConstructionTest::SetUpTestSuite`.
fn include_construction_fixture() -> (NodeLayout, Ways) {
    let ascii_map = r"
      A---------B--------C
                         |
                         D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "construction", "construction" => "primary"},
        // road under construction with missing 'construction' tag; should be excluded from the graph
        "CD" => {"highway" => "construction"},
    };

    (map_to_coordinates_default(ascii_map, 100.0), ways)
}

#[test]
fn include_construction_test_check_constructions_excluded() {
    let _guard = lock();
    let (layout, ways) = include_construction_fixture();
    // exclude roads under construction
    let map = build(&layout, &ways, &[("mjolnir.include_construction", "false")]);

    let reader = reader(&map);

    let ab = find_edge(&reader, &layout, "AB", "B");
    assert_ne!(ab.0, GraphId::INVALID, "missing valid road AB");

    let bc = find_edge(&reader, &layout, "BC", "C");
    assert_eq!(bc.0, GraphId::INVALID, "constructions should be excluded");

    let cd = find_edge(&reader, &layout, "CD", "D");
    assert_eq!(cd.0, GraphId::INVALID, "constructions should be excluded");
}

#[test]
fn include_construction_test_check_constructions_included() {
    let _guard = lock();
    let (layout, ways) = include_construction_fixture();
    // include roads under construction
    let map = build(&layout, &ways, &[("mjolnir.include_construction", "true")]);

    let reader = reader(&map);

    let ab = find_edge(&reader, &layout, "AB", "B");
    assert_ne!(ab.0, GraphId::INVALID, "missing valid road AB");

    let bc = find_edge(&reader, &layout, "BC", "C");
    assert_ne!(bc.0, GraphId::INVALID, "constructions should be included");
    let bc_edge = bc.1.expect("BC edge");
    assert_eq!(
        bc_edge.use_type(),
        Use::Construction,
        "invalid 'use'-type for construction edge"
    );
    // check that access set to zero for constructions
    assert_eq!(
        bc_edge.forwardaccess(),
        0,
        "access should be turned off for constructions"
    );
    assert_eq!(
        bc_edge.reverseaccess(),
        0,
        "access should be turned off for constructions"
    );

    let cd = find_edge(&reader, &layout, "CD", "D");
    assert_eq!(
        cd.0,
        GraphId::INVALID,
        "constructions with incomplete tags should be excluded"
    );
}

#[test]
fn construction_in_shortcuts_exclude_constructions_from_shortcut() {
    let _guard = lock();
    let ascii_map = r"
                 G                     H
                 |                     |
                 |                     |
      A----------B----------C----------D----------E----------F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "name" => "M1"},
        "BC" => {"highway" => "motorway", "name" => "M1"},
        "DE" => {"highway" => "motorway", "name" => "M1"},
        "EF" => {"highway" => "motorway", "name" => "M1"},

        "CD" => {"highway" => "construction", "construction" => "motorway", "name" => "M1"},

        "BG" => {"highway" => "service"},
        "DH" => {"highway" => "service"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let map = build(
        &layout,
        &ways,
        &[
            ("mjolnir.include_construction", "true"),
            ("mjolnir.shortcuts", "true"),
        ],
    );

    let reader = reader(&map);

    // check that shortcuts exist but they avoid construction edge
    let shortcuts = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ac = find_edge_by_nodes(&reader, &layout, "A", "C");
        assert!(ac.1.is_shortcut());

        let df = find_edge_by_nodes(&reader, &layout, "D", "F");
        assert!(df.1.is_shortcut());
    }));
    assert!(shortcuts.is_ok(), "expected shortcuts were not built");

    // check that road under construction is not a part of any shortcut
    let cd = find_edge_by_nodes(&reader, &layout, "C", "D");
    assert_eq!(
        cd.1.superseded(),
        0,
        "construction can't be part of a shortcut"
    );
}

/// `ConstructionRoutingTest::SetUpTestSuite`.
fn construction_routing_map() -> Map {
    let ascii_map = r"
                  E----------F
                  |          |
                  |          |
      A--1--------B----------C--------2--D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {"highway" => "construction", "construction" => "secondary"},
        "CD" => {"highway" => "secondary"},
        "BE" => {"highway" => "secondary"},
        "EF" => {"highway" => "secondary"},
        "FC" => {"highway" => "secondary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    build(&layout, &ways, &[("mjolnir.include_construction", "true")])
}

fn route(map: &Map, costing: &str, options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["1", "2"],
        costing,
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn construction_routing_test_ignore_construction() {
    let _guard = lock();
    let map = construction_routing_map();
    let result = route(
        &map,
        "auto",
        &[
            ("/costing_options/auto/ignore_construction", "1"),
            ("/costing_options/auto/shortest", "1"),
        ],
    );

    // road under construction "BC" should be used when ignore_construction=true
    // we are using shortest=true as well, because the cost is higher for the construction road
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], "");
}

const COSTING_TYPES: [&str; 9] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "bicycle",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
    "hov",
];

#[test]
fn construction_routing_test_check_avoid_roads_under_construction() {
    let _guard = lock();
    let map = construction_routing_map();
    for costing in COSTING_TYPES {
        let result = route(&map, costing, &[]);
        // road under construction "BC" should be avoided
        gurka::assert::raw::expect_path(&result, &["AB", "BE", "EF", "FC", "CD"], costing);

        let ignore_access = format!("/costing_options/{costing}/ignore_access");
        let result = route(&map, costing, &[(ignore_access.as_str(), "1")]);
        // road under construction "BC" should be avoided despite of ignore_access=true
        gurka::assert::raw::expect_path(&result, &["AB", "BE", "EF", "FC", "CD"], costing);
    }
}
