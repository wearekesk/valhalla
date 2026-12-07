//! Port of `test/gurka/test_match.cc`.

#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use baldr::{
    K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK, K_PREDICTED_FLOW_MASK,
};
use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles, buildtiles_with,
    do_action_waypoints, node_member, way_member,
};
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn trace_route(
    map: &Map,
    waypoints: &[&str],
    options: &[(&str, &str)],
    stop_type: &str,
) -> proto::Api {
    do_action_waypoints(
        Action::TraceRoute,
        map,
        waypoints,
        "auto",
        options.iter().copied(),
        None,
        None,
        stop_type,
        None,
    )
}

fn leg_shape(result: &proto::Api) -> Vec<PointLL> {
    midgard::encoded::decode_default(&result.trip.as_ref().unwrap().routes[0].legs[0].shape)
        .unwrap()
}

#[test]
fn standalone_basic_match() {
    let ascii_map = r"
      1
    A---2B-3-4C
              |
              |5
              D
         ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };

    let gridsize = 10.0;
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/basic_match",
    );

    let mut result = trace_route(&map, &["1", "2", "3", "4", "5"], &[], "via");

    gurka::assert::osrm::expect_match(&mut result, &["AB", "CD"], true);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], "");
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );

    gurka::assert::raw::expect_path_length(&result, 0.100, 0.001);
}

#[test]
fn standalone_uturn_match() {
    let ascii_map = "A--1--2--B";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/uturn_match",
    );
    for (stop_type, length) in [
        ("break", 90.0f32),
        ("via", 90.0),
        ("through", 210.0),
        ("break_through", 210.0),
    ] {
        let mut result = trace_route(
            &map,
            &["1", "2", "1", "2"],
            &[("/trace_options/penalize_immediate_uturn", "0")],
            stop_type,
        );

        // throughs or vias will make a uturn without a destination notification (left hand
        // driving)
        let mut expected_maneuvers = vec![
            ManeuverType::KStart,
            ManeuverType::KUturnRight,
            ManeuverType::KUturnRight,
            ManeuverType::KDestination,
        ];
        let mut expected_names = vec!["AB", "AB", "AB"];

        // break will have destination at the trace point
        if stop_type == "break" {
            expected_maneuvers = vec![
                ManeuverType::KStart,
                ManeuverType::KDestination,
                ManeuverType::KStart,
                ManeuverType::KDestination,
                ManeuverType::KStart,
                ManeuverType::KDestination,
            ];
            expected_names = vec!["AB", "AB", "AB"];
        }
        // break through will have destinations at the trace points but will have to make uturns
        else if stop_type == "break_through" {
            expected_maneuvers = vec![
                ManeuverType::KStart,
                ManeuverType::KDestination,
                ManeuverType::KStart,
                ManeuverType::KUturnRight,
                ManeuverType::KDestination,
                ManeuverType::KStart,
                ManeuverType::KUturnRight,
                ManeuverType::KDestination,
            ];
            expected_names = vec!["AB", "AB", "AB", "AB", "AB"];
        }

        gurka::assert::osrm::expect_match(&mut result, &["AB"], true);
        gurka::assert::raw::expect_path(&result, &expected_names, stop_type);
        gurka::assert::raw::expect_maneuvers(&result, &expected_maneuvers);
        gurka::assert::raw::expect_path_length(&result, length / 1000.0, 0.001);
    }
}

#[test]
fn standalone_uturn_trimming_asan() {
    let ascii_map = r"
A--1--2--B
         |
         |
D--3--4--C--5--6--E";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "DCE" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/uturn_asan",
    );

    let result = trace_route(
        &map,
        &["2", "6", "3"],
        &[("/trace_options/penalize_immediate_uturn", "0")],
        "via",
    );

    let shape = leg_shape(&result);
    let n = &map.nodes;
    let expected_shape = [n["2"], n["B"], n["C"], n["6"], n["C"], n["3"]];
    assert_eq!(shape.len(), expected_shape.len());
    for (actual, expected) in shape.iter().zip(&expected_shape) {
        assert!(actual.approximately_equal(expected));
    }
}

#[test]
fn map_match_node_snap_fix() {
    let ascii_map = r"
      B-C------------1----F---------D
  ";

    // The challenge posed by this case is that the gps point "B" is exactly the
    // lat/lon as the point "B" in the graph.
    let layout = map_to_coordinates_default(ascii_map, 10.0);

    // To expose the issue and prove the fix, the ways must be declared in this
    // manner. This results in a routing solution along two edges.
    let ways = gurka::ways! {
        "BC" => {"highway" => "primary"},
        "CF" => {"highway" => "primary"},
        "FD" => {"highway" => "primary"},
    };

    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/mapmatch_node_snapping",
    );

    let result = trace_route(&map, &["B", "1", "F"], &[], "via");

    let shape = leg_shape(&result);
    let n = &map.nodes;
    let expected_shape = [n["B"], n["C"], n["F"]];
    assert_eq!(shape.len(), expected_shape.len());
    for (actual, expected) in shape.iter().zip(&expected_shape) {
        assert!(actual.approximately_equal(expected));
    }
}

/// `TrafficBasedTest::SetUpTestSuite`: the map and the current, historical, constrained and
/// free flow speeds of its last edge.
fn traffic_based_set_up() -> (Map, u32, u32, u32, u32) {
    let ascii_map = r"
      b----1----c----2----d
      |         |         |
      |         |         |
      |         |         |
      |         |         |
      3         4         5
      |         |         |
      |         |         |
      |         |         |
      |         |         |
      a----6----f----7----e
      |         |         |
      |         |         |
      |         |         |
      |         |         |
      8         9         0
      |         |         |
      |         |         |
      |         |         |
      |         |         |
      g----A----h----B----i
    ";

    let ways = gurka::ways! {
        "abcdefaghie" => {"highway" => "residential"},
        "cfh" => {"highway" => "tertiary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let tz = test_utils::resolve("test/data/tz.sqlite");
    let mut map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/match_timedep",
        [
            ("mjolnir.shortcuts", "false"),
            ("mjolnir.timezone", tz.as_str()),
        ],
    );
    map.config
        .put(
            "mjolnir.traffic_extract",
            &test_utils::resolve("test/data/match_timedep/traffic.tar"),
        )
        .unwrap();

    // add live traffic
    test_utils::build_live_traffic_data_default(&map.config);
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
        traffic_speed.set_overall_encoded_speed(50 >> 1);
        traffic_speed.set_encoded_speed1(50 >> 1);
        traffic_speed.set_breakpoint1(255);
    });

    test_utils::customize_historical_traffic(&map.config, |e| {
        e.set_constrained_flow_speed(25);
        e.set_free_flow_speed(75);
        Some([7.0; K_BUCKETS_PER_WEEK as usize])
    });

    // tests below use saturday at 9am and thursday 4am (27 if for leap seconds)
    let second_of_week_constrained = 5 * 24 * 60 * 60 + 9 * 60 * 60 + 27;
    let second_of_week_freeflow = 3 * 24 * 60 * 60 + 4 * 60 * 60 + 27;
    let (mut current, mut historical, mut constrained, mut freeflow) = (0, 0, 0, 0);
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for e in tile.directed_edges() {
            current = tile.get_speed(e, K_CURRENT_FLOW_MASK, 0, false, None, 0);
            assert_eq!(current, 50);
            historical = tile.get_speed(
                e,
                K_PREDICTED_FLOW_MASK,
                second_of_week_constrained,
                false,
                None,
                0,
            );
            assert_eq!(historical, 7);
            constrained = tile.get_speed(
                e,
                K_CONSTRAINED_FLOW_MASK,
                second_of_week_constrained,
                false,
                None,
                0,
            );
            assert_eq!(constrained, 25);
            freeflow = tile.get_speed(e, K_FREE_FLOW_MASK, second_of_week_freeflow, false, None, 0);
            assert_eq!(freeflow, 75);
        }
    }
    (map, current, historical, constrained, freeflow)
}

fn speed_from_edge(api: &proto::Api, compare_with_previous_edge: bool) -> u32 {
    let mut kmh = u32::MAX;
    let nodes = &api.trip.as_ref().unwrap().routes[0].legs[0].node;
    for i in 0..nodes.len().saturating_sub(1) {
        let node = &nodes[i];
        let Some(edge) = &node.edge else {
            break;
        };
        let km = f64::from(edge.length_km);
        let seconds = |n: &proto::trip_leg::Node, f: fn(&proto::trip_leg::PathCost) -> f64| {
            n.cost.as_ref().map_or(0.0, f)
        };
        let elapsed =
            |c: &proto::trip_leg::PathCost| c.elapsed_cost.as_ref().map_or(0.0, |c| c.seconds);
        let transition =
            |c: &proto::trip_leg::PathCost| c.transition_cost.as_ref().map_or(0.0, |c| c.seconds);
        let h =
            (seconds(&nodes[i + 1], elapsed) - seconds(node, elapsed) - seconds(node, transition))
                / 3600.0;
        let new_kmh = (km / h + 0.5) as u32;
        if kmh != u32::MAX && compare_with_previous_edge {
            assert_eq!(kmh, new_kmh);
        }
        kmh = new_kmh;
    }
    kmh
}

fn algorithm(api: &proto::Api) -> &str {
    &api.trip.as_ref().unwrap().routes[0].legs[0].algorithms[0]
}

// map matching currently only allows forward time tracking and invariant so types 0, 1, 3.
// type 2 arrive_by is not yet supported
#[test]
fn traffic_based_test_forward() {
    let (map, current, historical, constrained, freeflow) = traffic_based_set_up();
    let trace = |waypoints: &[&str], options: &[(&str, &str)]| {
        do_action_waypoints(
            Action::TraceRoute,
            &map,
            waypoints,
            "auto",
            options.iter().copied(),
            None,
            None,
            "break",
            None,
        )
    };

    {
        let api = trace(&["4", "0"], &[]);
        assert_eq!(algorithm(&api), "map_snap");
        assert_eq!(speed_from_edge(&api, true), constrained);
    }

    {
        let api = trace(
            &["A", "2"],
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-10-30T09:00"),
                ("/costing_options/auto/speed_types/0", "constrained"),
            ],
        );
        assert_eq!(algorithm(&api), "map_snap");
        assert_eq!(speed_from_edge(&api, true), constrained);
    }

    {
        let api = trace(
            &["A", "2"],
            &[
                ("/date_time/type", "3"),
                ("/date_time/value", "2020-10-30T09:00"),
                ("/costing_options/auto/speed_types/0", "predicted"),
            ],
        );
        assert_eq!(algorithm(&api), "map_snap");
        assert_eq!(speed_from_edge(&api, true), historical);
    }

    {
        let api = trace(
            &["A", "2"],
            &[
                ("/date_time/type", "0"),
                ("/date_time/value", "2020-10-30T09:00"),
                ("/costing_options/auto/speed_types/0", "current"),
            ],
        );
        assert_eq!(algorithm(&api), "map_snap");
        // Because of live-traffic smoothing, speed will be mixed with default edge speed in the
        // end of the route.
        assert!(speed_from_edge(&api, false) <= current);
    }

    {
        let api = trace(
            &["A", "2"],
            &[
                ("/date_time/type", "3"),
                ("/date_time/value", "2020-10-28T04:00"),
                ("/costing_options/auto/speed_types/0", "freeflow"),
            ],
        );
        assert_eq!(algorithm(&api), "map_snap");
        assert_eq!(speed_from_edge(&api, true), freeflow);
    }
}

#[test]
fn map_match_route_ignore_restrictions() {
    let ascii_map = r"
    A------B----C
     ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "motorway"},
    };
    let layout = gurka::detail::map_to_coordinates_default(ascii_map, 100.0);
    let relations: Relations = vec![Relation {
        members: vec![
            RelationMember::new(way_member, "AB", "from"),
            RelationMember::new(way_member, "BC", "to"),
            RelationMember::new(node_member, "B", "via"),
        ],
        tags: gurka::tags! {"type" => "restriction", "restriction" => "no_straight_on"},
    }];
    let tz = test_utils::resolve("test/data/tz.sqlite");
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/mapmatch_restrictions",
        [("mjolnir.timezone", tz.as_str())],
    );

    // ignore_restrictions when route with map_matching
    let result = do_action_waypoints(
        Action::TraceRoute,
        &map,
        &["A", "C"],
        "auto",
        [("/costing_options/auto/ignore_restrictions", "1")],
        None,
        None,
        "break",
        None,
    );
    gurka::assert::raw::expect_path(&result, &["AB", "BC"], "");
}
