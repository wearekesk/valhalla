//! Port of `test/gurka/test_service_turn.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles, buildtiles_with, find_edge_by_nodes};
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn route<K: AsRef<str>, V: AsRef<str>>(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn standalone_avoid_service() {
    // Test to make sure bicycle routes do not use highway:service to cut
    // corners near intersections
    let ascii_map = r"
    A----B----C
         |    |
         D----E
              |
              F";

    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"}, "BC" => {"highway" => "secondary"},
        "CE" => {"highway" => "tertiary"},  "EF" => {"highway" => "tertiary"},
        "BD" => {"highway" => "service"},   "DE" => {"highway" => "service"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoid_service",
    );

    let result = route(&map, &["A", "F"], "bicycle", NO_OPTIONS);

    // Make sure the path doesn't take service road "B-D-E"
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CE", "EF"], "");
}

fn validate_path(result: &proto::Api, expected_names: &[&str]) {
    assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
    gurka::assert::raw::expect_path(result, expected_names, "");
}

const COSTING: [&str; 7] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "motorcycle",
    "motor_scooter",
    "pedestrian",
];

fn service_streets_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A-1----B--------E-----2-F
           |        |       |
           |        |       |
           |        |       G
           |        |
           |        |
           C--------D
                     \
                      I
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "secondary"}, "BE" => {"highway" => "service"},
            "EF" => {"highway" => "secondary"}, "FG" => {"highway" => "secondary"},
            "BC" => {"highway" => "secondary"}, "CD" => {"highway" => "secondary"},
            "DE" => {"highway" => "secondary"}, "DI" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_service_streets",
        )
    })
}

#[test]
fn service_roads_test_test_default_value() {
    let map = service_streets_map();
    for c in COSTING {
        if c == "motor_scooter" || c == "pedestrian" {
            // For current example and with these costings route is not affected
            validate_path(&route(map, &["1", "2"], c, NO_OPTIONS), &["AB", "BE", "EF"]);
        } else {
            validate_path(
                &route(map, &["1", "2"], c, NO_OPTIONS),
                &["AB", "BC", "CD", "DE", "EF"],
            );
        }
    }
}

#[test]
fn service_roads_test_test_use_service_roads() {
    let map = service_streets_map();
    // favor service roads
    for c in COSTING {
        let mut options = vec![
            (format!("/costing_options/{c}/service_penalty"), "0"),
            (format!("/costing_options/{c}/service_factor"), "0.1"),
        ];
        if c == "truck" {
            // truck is also impacted by 'low_class_penalty' option which is non-zero by default
            options.push((format!("/costing_options/{c}/low_class_penalty"), "0"));
        }
        validate_path(&route(map, &["1", "2"], c, options), &["AB", "BE", "EF"]);
    }
}

#[test]
fn service_roads_test_test_avoid_service_roads() {
    let map = service_streets_map();
    // avoid service roads
    for c in COSTING {
        validate_path(
            &route(
                map,
                &["1", "2"],
                c,
                [
                    (format!("/costing_options/{c}/service_penalty"), "300"),
                    (format!("/costing_options/{c}/service_factor"), "8"),
                ],
            ),
            &["AB", "BC", "CD", "DE", "EF"],
        );
    }
}

#[test]
fn standalone_service_and_internal() {
    let ascii_map = r"
    A----B----C
         |    |
    D----E----F
   ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "trunk", "oneway" => "yes"},
        "BC" => {"highway" => "trunk", "oneway" => "yes"},
        "FE" => {"highway" => "trunk", "oneway" => "yes"},
        "ED" => {"highway" => "trunk", "oneway" => "yes"},
        "CF" => {"highway" => "trunk_link", "oneway" => "yes"},
        "BE" => {"highway" => "service", "internal_intersection" => "true", "oneway" => "yes"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    // BE is an internal and service edge.
    {
        let map = buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_service_and_internal_0",
            [(
                "mjolnir.data_processing.infer_internal_intersections",
                "false",
            )],
        );

        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, "B", "E");
        assert!(edge.internal());

        let result = route(&map, &["A", "D"], "auto", NO_OPTIONS);
        gurka::assert::raw::expect_path(&result, &["AB", "BE", "ED"], "");
    }
    // BE is a service edge.
    {
        let map = buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_service_and_internal_1",
            [(
                "mjolnir.data_processing.infer_internal_intersections",
                "true",
            )],
        );

        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, "B", "E");
        assert!(!edge.internal());

        let result = route(&map, &["A", "D"], "auto", NO_OPTIONS);
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CF", "FE", "ED"], "");
    }
}

fn junction_intersection_ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {"highway" => "trunk", "oneway" => "yes"},
        "BC" => {"highway" => "trunk", "oneway" => "yes"},
        "FE" => {"highway" => "trunk", "oneway" => "yes"},
        "ED" => {"highway" => "trunk", "oneway" => "yes"},
        "CF" => {"highway" => "trunk_link", "oneway" => "yes"},
        "BE" => {"highway" => "service", "junction" => "intersection", "oneway" => "yes"},
        "FG" => {"highway" => "trunk", "oneway" => "yes"},
    }
}

const JUNCTION_INTERSECTION_MAP: &str = r"
    A----B----C
         |    |
    D----E----F----G
   ";

// Makes sure '"junction=intersection" forces the edges
// without influence of the infer_internal_intersection
#[test]
fn standalone_junction_intersection_tag_infer_enabled() {
    let layout = map_to_coordinates_default(JUNCTION_INTERSECTION_MAP, 100.0);

    let map = buildtiles_with(
        &layout,
        &junction_intersection_ways(),
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_tagged_internal_intersection_0",
        [(
            "mjolnir.data_processing.infer_internal_intersections",
            "true",
        )],
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, "B", "E");
    assert!(edge.internal());

    let result = route(&map, &["A", "D"], "auto", NO_OPTIONS);
    gurka::assert::raw::expect_path(&result, &["AB", "BE", "ED"], "");
}

#[test]
fn standalone_junction_intersection_tag_infer_disabled() {
    let layout = map_to_coordinates_default(JUNCTION_INTERSECTION_MAP, 100.0);

    let map = buildtiles_with(
        &layout,
        &junction_intersection_ways(),
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_tagged_intersection_0",
        [(
            "mjolnir.data_processing.infer_internal_intersections",
            "false",
        )],
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, "B", "E");
    assert!(edge.internal());

    let result = route(&map, &["A", "D"], "auto", NO_OPTIONS);
    gurka::assert::raw::expect_path(&result, &["AB", "BE", "ED"], "");
}
