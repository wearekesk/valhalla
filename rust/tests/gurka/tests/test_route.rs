//! Port of `test/gurka/test_route.cc`.

#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::OnceLock;

use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use baldr::{
    GraphId, K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK, K_PREDICTED_FLOW_MASK,
};
use gurka::detail::{get_paths, map_to_coordinates, map_to_coordinates_default};
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles, buildtiles_with, do_action,
    do_action_waypoints, find_edge_by_nodes, way_member,
};
use midgard::pointll::PointLL;
use proto::options::{Action, Format};
use sif::{CostingExt, OptionsExt};

const NO_OPTS: [(&str, &str); 0] = [];

fn route<K: AsRef<str>, V: AsRef<str>>(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
) -> proto::Api {
    do_action_waypoints(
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

fn route_through<K: AsRef<str>, V: AsRef<str>>(
    map: &Map,
    waypoints: &[&str],
    options: impl IntoIterator<Item = (K, V)>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        options,
        None,
        None,
        "break_through",
        None,
    )
}

/// The `what()` of the exception `f` throws, `None` when it succeeds.
fn thrown<T>(f: impl FnOnce() -> T) -> Option<String> {
    match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => None,
        Err(payload) => Some(
            payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default(),
        ),
    }
}

fn expect_no_path(f: impl FnOnce()) {
    if let Some(what) = thrown(f) {
        assert_eq!(what, "No path could be found for input");
    }
}

fn restriction(members: &[(&str, &str)], restriction: &str) -> Relations {
    vec![Relation {
        members: members
            .iter()
            .map(|(r, role)| RelationMember::new(way_member, r, role))
            .collect(),
        tags: gurka::tags! {"type" => "restriction", "restriction" => restriction},
    }]
}

fn first_leg(api: &proto::Api) -> &proto::TripLeg {
    &api.trip.as_ref().unwrap().routes[0].legs[0]
}

/*************************************************************/
#[test]
fn standalone_truck_regression() {
    let ascii_map = "A---1---------------B--------2";
    let ways = gurka::ways! {"AB" => {"highway" => "service"}};
    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/truck_regression",
    );
    let result = route(
        &map,
        &["1", "2", "1"],
        "truck",
        [("/locations/1/type", "break_through")],
    );
    // Annoyingly because its a node snap at a break through, it starts on AB ends a leg at the end of
    // AB and then starts the next leg at the end of AB and then uturns and goes back on BA
    gurka::assert::raw::expect_path(&result, &["AB", "AB", "AB"], "");
}

/*************************************************************/
fn ignore_access_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
          B----------C
         /            \
        A<-------------D
         \            /
          F----------E
    ";
        let ways = gurka::ways! {
            // oneway road without access for pedestrians
            "DA" => {"highway" => "service", "oneway" => "yes", "foot" => "no"},
            // allowed only for pedestrians
            "AB" => {"highway" => "footway", "bicycle" => "no"},
            // allowed only for bicycles
            "AF" => {"highway" => "cycleway", "foot" => "no"},
            "BC" => {"highway" => "service"},
            "CD" => {"highway" => "service", "bicycle" => "no"},
            "FE" => {"highway" => "service"},
            "ED" => {"highway" => "service"},
        };
        let nodes = gurka::nodes! {
            // gate is opened only for pedestrians
            "E" => {"barrier" => "gate", "access" => "no", "foot" => "yes"},
            // gate is opened only for bicycles
            "C" => {"barrier" => "gate", "access" => "no", "bicycle" => "yes"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/ignore_access",
        )
    })
}

fn ignore_one_ways_param(cost_name: &str) -> String {
    format!("/costing_options/{cost_name}/ignore_oneways")
}

fn ignore_access_param(cost_name: &str) -> String {
    format!("/costing_options/{cost_name}/ignore_access")
}

// check 'ignore oneways' parameter
fn check_ignore_one_way(cost: &str) {
    let map = ignore_access_map();
    assert!(thrown(|| route(map, &["A", "D"], cost, NO_OPTS)).is_some());
    assert!(
        thrown(|| route(map, &["A", "D"], cost, [(ignore_one_ways_param(cost), "1")])).is_none()
    );
}

// check 'ignore access' parameter: ignore edges and nodes access restriction
fn check_ignore_access(cost: &str, waypoints: &[&str]) {
    let map = ignore_access_map();
    assert!(thrown(|| route(map, waypoints, cost, NO_OPTS)).is_some());
    assert!(thrown(|| route(map, waypoints, cost, [(ignore_access_param(cost), "1")])).is_none());
}

#[test]
fn ignore_access_test_bicycle_ignore_one_way() {
    check_ignore_one_way("bicycle");
}

#[test]
fn ignore_access_test_auto_ignore_one_way() {
    check_ignore_one_way("auto");
}

#[test]
fn ignore_access_test_bus_ignore_one_way() {
    check_ignore_one_way("bus");
}

#[test]
fn ignore_access_test_taxi_ignore_one_way() {
    check_ignore_one_way("taxi");
}

#[test]
fn ignore_access_test_motorcycle_ignore_one_way() {
    check_ignore_one_way("motorcycle");
}

#[test]
fn ignore_access_test_motor_scooter_ignore_one_way() {
    check_ignore_one_way("motor_scooter");
}

#[test]
fn ignore_access_test_truck_ignore_one_way() {
    check_ignore_one_way("truck");
}

#[test]
fn ignore_access_test_bicycle_ignore_access() {
    check_ignore_access("bicycle", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_auto_ignore_access() {
    check_ignore_access("auto", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_bus_ignore_access() {
    check_ignore_access("bus", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_taxi_ignore_access() {
    check_ignore_access("taxi", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_motorcycle_ignore_access() {
    check_ignore_access("motorcycle", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_motor_scooter_ignore_access() {
    check_ignore_access("motor_scooter", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_truck_ignore_access() {
    check_ignore_access("truck", &["A", "B", "D"]);
}

#[test]
fn ignore_access_test_pedestrian_ignore_access() {
    check_ignore_access("pedestrian", &["A", "F", "D", "B"]);
}

#[test]
fn auto_data_fix_deprecation() {
    // if both auto & auto_shorter costing options were provided, auto costing should be overridden
    let mut request = proto::Api::default();
    let request_str = concat!(
        r#"{"locations":[{"lat":52.114622,"lon":5.131816},{"lat":52.048267,"lon":5.074825}],"costing":"auto_data_fix","#,
        r#""costing_options":{"auto":{"use_ferry":0.8}, "auto_data_fix":{"use_ferry":0.1, "use_tolls": 0.77}}}"#
    );
    worker::parse::parse_api(request_str, Action::Route, &mut request).unwrap();

    let options = request.options.as_ref().unwrap();
    assert_eq!(options.costing_type, proto::costing::Type::Auto as i32);
    let co = options.costings[&(proto::costing::Type::Auto as i32)].options();
    assert!(co.ignore_access);
    assert!(co.ignore_closures());
    assert!(co.ignore_oneways);
    assert!(co.ignore_restrictions);
    assert_eq!(co.use_ferry(), 0.1f32);
    assert_eq!(co.use_tolls(), 0.77f32);
}

/*************************************************************/
struct AlgorithmSuite {
    map: Map,
    current: u32,
    historical: u32,
    constrained: u32,
    freeflow: u32,
}

fn algorithm_suite() -> &'static AlgorithmSuite {
    static SUITE: OnceLock<AlgorithmSuite> = OnceLock::new();
    SUITE.get_or_init(|| {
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
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let tz = test_utils::resolve("test/data/tz.sqlite");
        let mut map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/algorithm_selection",
            [
                ("mjolnir.shortcuts", "false"),
                ("mjolnir.timezone", tz.as_str()),
            ],
        );
        let traffic = test_utils::resolve("test/data/algorithm_selection/traffic.tar");
        map.config.put("mjolnir.traffic_extract", &traffic).unwrap();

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

            // speeds for every 5 min bucket of the week
            Some([7.0f32; K_BUCKETS_PER_WEEK as usize])
        });

        // tests below use saturday at 9am and thursday 4am (27 if for leap seconds)
        let second_of_week_constrained: u64 = 5 * 24 * 60 * 60 + 9 * 60 * 60 + 27;
        let second_of_week_freeflow: u64 = 3 * 24 * 60 * 60 + 4 * 60 * 60 + 27;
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
                freeflow =
                    tile.get_speed(e, K_FREE_FLOW_MASK, second_of_week_freeflow, false, None, 0);
                assert_eq!(freeflow, 75);
            }
        }
        AlgorithmSuite {
            map,
            current,
            historical,
            constrained,
            freeflow,
        }
    })
}

fn speed_from_edge(api: &proto::Api, compare_with_previous_edge: bool) -> u32 {
    let mut kmh = u32::MAX;
    let nodes = &first_leg(api).node;
    for i in 0..nodes.len() - 1 {
        let node = &nodes[i];
        let Some(edge) = &node.edge else { break };
        let km = f64::from(edge.length_km);
        let cost = node.cost.as_ref().unwrap();
        let next = nodes[i + 1].cost.as_ref().unwrap();
        let h = (next.elapsed_cost.as_ref().unwrap().seconds
            - cost.elapsed_cost.as_ref().unwrap().seconds
            - cost.transition_cost.as_ref().unwrap().seconds)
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
    &first_leg(api).algorithms[0]
}

// this happens with depart_at routes trivial or not and trivial invariant routes
#[test]
fn algorithm_test_td_forward() {
    let s = algorithm_suite();
    let api = route(
        &s.map,
        &["0", "3"],
        "auto",
        [
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    );
    assert_eq!(algorithm(&api), "time_dependent_forward_a*");

    let api = route(
        &s.map,
        &["8", "A"],
        "auto",
        [
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    );
    assert_eq!(algorithm(&api), "time_dependent_forward_a*");

    let api = route(
        &s.map,
        &["2", "5"],
        "auto",
        [
            ("/date_time/type", "3"),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    );
    assert_eq!(algorithm(&api), "time_dependent_forward_a*");
}

// this happens with arrive_by routes trivial or not
#[test]
fn algorithm_test_td_reverse() {
    let s = algorithm_suite();
    let api = route(
        &s.map,
        &["6", "B"],
        "auto",
        [
            ("/date_time/type", "2"),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    );
    assert_eq!(algorithm(&api), "time_dependent_reverse_a*");

    let api = route(
        &s.map,
        &["9", "7"],
        "auto",
        [
            ("/date_time/type", "2"),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    );
    assert_eq!(algorithm(&api), "time_dependent_reverse_a*");
}

// this happens only with non-trivial routes with no date_time or invariant date_time
#[test]
fn algorithm_test_bidir() {
    let s = algorithm_suite();
    let api = route(&s.map, &["4", "0"], "auto", NO_OPTS);
    assert_eq!(algorithm(&api), "bidirectional_a*");
    assert_eq!(speed_from_edge(&api, true), s.constrained);

    let api = route(
        &s.map,
        &["A", "2"],
        "auto",
        [
            ("/date_time/type", "3"),
            ("/date_time/value", "2020-10-30T09:00"),
            ("/costing_options/auto/speed_types/0", "constrained"),
        ],
    );
    assert_eq!(algorithm(&api), "bidirectional_a*");
    assert_eq!(speed_from_edge(&api, true), s.constrained);

    let api = route(
        &s.map,
        &["A", "2"],
        "auto",
        [
            ("/date_time/type", "3"),
            ("/date_time/value", "2020-10-30T09:00"),
            ("/costing_options/auto/speed_types/0", "predicted"),
        ],
    );
    assert_eq!(algorithm(&api), "bidirectional_a*");
    assert_eq!(speed_from_edge(&api, true), s.historical);

    let api = route(
        &s.map,
        &["A", "2"],
        "auto",
        [
            ("/date_time/type", "3"),
            ("/date_time/value", "2020-10-30T09:00"),
            ("/costing_options/auto/speed_types/0", "current"),
        ],
    );
    assert_eq!(algorithm(&api), "bidirectional_a*");
    // Because of live-traffic smoothing, speed will be mixed with default edge speed in the end of
    // the route.
    assert!(speed_from_edge(&api, false) <= s.current);

    let api = route(
        &s.map,
        &["A", "2"],
        "auto",
        [
            ("/date_time/type", "3"),
            ("/date_time/value", "2020-10-28T04:00"),
            ("/costing_options/auto/speed_types/0", "freeflow"),
        ],
    );
    assert_eq!(algorithm(&api), "bidirectional_a*");
    assert_eq!(speed_from_edge(&api, true), s.freeflow);
}

/*************************************************************/
#[test]
fn standalone_leg_weight_regression() {
    let ascii_map = r"A-1---B----------C-3-----D
                                          \        /
                                           E----2-F";
    let ways = gurka::ways! {
        "ABCD" => {"highway" => "motorway"},
        "BE" => {"highway" => "motorway_link"},
        "FC" => {"highway" => "motorway_link"},
        "EF" => {"highway" => "service"},
    };
    let layout = map_to_coordinates_default(ascii_map, 30.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/leg_weights",
    );
    let mut result = route(
        &map,
        &["1", "E", "3"],
        "auto",
        [("/locations/1/type", "via")],
    );

    let doc = gurka::convert_to_json(&mut result, Format::Osrm).unwrap();

    // "weight" was negative due to failing to properly update elapsed_cost.cost
    assert!(
        doc["routes"][0]["legs"][0]["steps"][2]["weight"]
            .as_f64()
            .unwrap()
            > 0.0
    );
}

#[test]
fn standalone_dont_ignore_restriction() {
    let ascii_map = r"
                D
               /
      A----B--C
           |
           E
";
    let ways = gurka::ways! {
        "DC" => {"highway" => "secondary", "oneway" => "yes"},
        "CB" => {"highway" => "secondary", "oneway" => "yes"},
        "BE" => {"highway" => "primary", "oneway" => "yes"},
        "BA" => {"highway" => "primary", "oneway" => "yes"},
    };
    let relations = restriction(&[("DC", "from"), ("CB", "via"), ("BE", "to")], "no_entry");
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/dont_ignore_restriction",
        [("mjolnir.concurrency", "1")],
    );

    expect_no_path(|| {
        let result = route(&map, &["D", "E"], "auto", NO_OPTS);
        gurka::assert::raw::expect_path(&result, &["Unexpected path found"], "");
    });
}

#[test]
fn standalone_bridging_edge_is_restricted() {
    let ascii_map = r"
   A----B----C--------D----E----F-----G
";
    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary", "oneway" => "yes"},
        "BC" => {"highway" => "secondary", "oneway" => "yes"},
        "CD" => {"highway" => "secondary", "oneway" => "yes"},
        "DE" => {"highway" => "secondary", "oneway" => "yes"},
        "EF" => {"highway" => "secondary", "oneway" => "yes"},
        "FG" => {"highway" => "primary", "oneway" => "yes"},
    };
    let relations = restriction(
        &[("BC", "from"), ("CD", "via"), ("DE", "via"), ("EF", "to")],
        "no_entry",
    );
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/bridging_edge_is_restricted",
        [("mjolnir.concurrency", "1")],
    );

    expect_no_path(|| {
        let result = route(&map, &["A", "G"], "auto", NO_OPTS);
        gurka::assert::raw::expect_path(&result, &["Unexpected path found"], "");
    });
}

#[test]
fn standalone_avoid_extra_detours() {
    // Check that we don't take extra detours to get the target point. Here is
    // a special usecase that breaks previous logic about connection edges in bidirectional astar.
    let ascii_map = r"
                             F
                             2
                             |
                             E
                             |
      A-1--B--------C--------D---------H---------------------------------------I
                                       |                                       |
                                       K---------------------------------------J
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "DE" => {"highway" => "service", "service" => "driveway"},
        "EF" => {"highway" => "service", "service" => "driveway"},
        "DH" => {"highway" => "primary"},
        "HI" => {"highway" => "primary"},
        "IJ" => {"highway" => "primary"},
        "JK" => {"highway" => "primary", "maxspeed" => "10"},
        "KH" => {"highway" => "primary"},
    };
    let nodes = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &nodes,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/avoid_extra_detours",
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    let not_thru_edgeids: Vec<GraphId> =
        [("D", "C"), ("C", "B"), ("B", "A"), ("D", "E"), ("E", "F")]
            .iter()
            .map(|(a, b)| find_edge_by_nodes(&reader, &nodes, a, b).0)
            .collect();
    drop(reader);

    test_utils::customize_edges(&map.config, |edgeid, edge| {
        if not_thru_edgeids.contains(&edgeid) {
            edge.set_not_thru(true);
        }
    });

    let result = route(&map, &["1", "2"], "auto", NO_OPTS);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE", "EF"], "");
}

#[test]
fn standalone_do_not_allow_double_uturns() {
    // This test checks that bidirectional astar doesn't allow double uturns.
    // It might happens if we handle connection edges incorrectly.
    let ascii_map = r"
  J---------------2---------I-------------------------------F
                            |
                            |
  A---1-------B-------------C------D------------------------E
              |                    |
              K--------------------L
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "oneway" => "yes"},
        "BC" => {"highway" => "primary", "oneway" => "yes"},
        "CI" => {"highway" => "secondary"},
        "CD" => {"highway" => "primary", "oneway" => "yes"},
        "DE" => {"highway" => "primary", "oneway" => "yes"},
        "FI" => {"highway" => "primary", "oneway" => "yes"},
        "IJ" => {"highway" => "primary", "oneway" => "yes"},
        "BK" => {"highway" => "secondary"},
        "KL" => {"highway" => "secondary"},
        "LD" => {"highway" => "secondary"},
    };
    let relations = restriction(&[("BC", "from"), ("CI", "via"), ("IJ", "to")], "no_u_turn");
    let nodes = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &nodes,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/do_not_allow_double_uturns",
    );

    let what = thrown(|| {
        let result = route(&map, &["1", "2"], "auto", NO_OPTS);
        let names = get_paths(&result).swap_remove(0);
        assert_ne!(
            names.iter().filter(|n| *n == "CI").count(),
            3,
            "Double uturn detected!"
        );
        panic!("Unexpected path found!");
    });
    assert_eq!(what.as_deref(), Some("No path could be found for input"));
}

#[test]
fn standalone_one_way_id_to_many_edge_ids() {
    let ascii_map = r"
        A<--B<--C<---D
                ^
                |
                E
                ^
                |
                F
";
    let ways = gurka::ways! {
        "FE" => {"highway" => "secondary", "oneway" => "yes", "osm_id" => "1"},
        "EC" => {"highway" => "secondary", "oneway" => "yes", "osm_id" => "2"},
        "CB" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "3"},
        "BA" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "3"},
        "DC" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "3"},
    };
    let relations = restriction(
        &[("FE", "from"), ("EC", "via"), ("CB", "to")],
        "no_left_turn",
    );
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/one_way_id_to_many_edge_ids",
        [("mjolnir.concurrency", "1")],
    );

    expect_no_path(|| {
        let result = route(&map, &["F", "B"], "auto", NO_OPTS);
        gurka::assert::raw::expect_path(&result, &["Unexpected path found"], "");
    });
}

#[test]
fn standalone_honor_access_property_when_constructing_restriction() {
    let ascii_map = r"
        A<-----B<----D
               ^
               |
        E----->F---->G
";
    let ways = gurka::ways! {
        "EF" => {"highway" => "secondary", "oneway" => "yes", "osm_id" => "1"},
        "FG" => {"highway" => "secondary", "oneway" => "yes", "osm_id" => "1"},
        "FB" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "2"},
        "DB" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "3"},
        "BA" => {"highway" => "primary", "oneway" => "yes", "osm_id" => "3"},
    };
    let relations = restriction(&[("EF", "from"), ("FB", "via"), ("BA", "to")], "no_u_turn");
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/honor_restriction_access_mode",
        [("mjolnir.concurrency", "1")],
    );

    expect_no_path(|| {
        let result = route(&map, &["E", "A"], "auto", NO_OPTS);
        gurka::assert::raw::expect_path(&result, &["Unexpected path found"], "");
    });
}

#[test]
fn multipoint_route_with_isolated_points() {
    // Locations 2 and 3 lie on isolated island, but location 1 belongs to a big connectivity
    // component. This test checks that we snap points on isolated island to the main road.
    let ascii_map = r"
                                   C------------------D
                                   |   X---2---3--Y   |
  A-1------------------------------B                  |
                                   |                  |
                                   |                  |
                                   F------------------E
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "DE" => {"highway" => "primary"},
        "EF" => {"highway" => "primary"},
        "FB" => {"highway" => "primary"},
        "XY" => {"highway" => "secondary"},
    };
    let layout = map_to_coordinates_default(ascii_map, 25.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/multipoint_with_isolated_points",
        [
            ("mjolnir.concurrency", "1"),
            ("loki.service_defaults.minimum_reachability", "5"),
        ],
    );

    // Locations 2 and 3 should be snapped to the main road CD.
    // no datetime, check bidirectional astar
    let result = route_through(&map, &["3", "2", "1"], NO_OPTS);
    gurka::assert::raw::expect_path(&result, &["CD", "CD", "BC", "AB"], "");

    // with depart_at, check timedep forward astar
    let result = route_through(
        &map,
        &["3", "2", "1"],
        [
            ("/date_time/type", "1"),
            ("/date_time/value", "2021-03-12T19:00"),
        ],
    );
    gurka::assert::raw::expect_path(&result, &["CD", "CD", "BC", "AB"], "");

    // with arrive_by, check timedep reverse astar
    let result = route_through(
        &map,
        &["1", "2", "3"],
        [
            ("/date_time/type", "2"),
            ("/date_time/value", "2021-03-12T19:00"),
        ],
    );
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "CD"], "");
}

#[test]
fn multipoint_route_with_points_on_deadends() {
    let ascii_map = r"
    A-1--2-B-3--4-C
          / \
         D   E
  ";
    // BD and BE are oneways that lead away, and toward the main road A-B-C
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "secondary", "oneway" => "yes"},
        "BE" => {"highway" => "secondary", "oneway" => "yes"},
    };
    let layout = map_to_coordinates_default(ascii_map, 25.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/multipoint_with_points_on_deadends",
        [
            ("mjolnir.concurrency", "1"),
            ("loki.service_defaults.minimum_reachability", "3"),
        ],
    );

    // Verify simple waypoint routing works
    let result1 = route_through(&map, &["1", "2", "4"], NO_OPTS);
    gurka::assert::raw::expect_path(&result1, &["AB", "AB", "BC"], "");

    let result2 = route_through(&map, &["1", "3", "4"], NO_OPTS);
    gurka::assert::raw::expect_path(&result2, &["AB", "BC", "BC"], "");

    // BD is a oneway leading away from ABC with no escape
    // input coordinate at D should get snapped to the ABC way
    // Should give the same result as 1->2->4
    let result = route_through(&map, &["1", "D", "4"], NO_OPTS);
    gurka::assert::raw::expect_path(&result, &["AB", "AB", "BC"], "");

    // BE is a oneway leading towards ABC with no way in
    // input coordinate at E should get snapped to the ABC way
    // Should give the same result as 1->3->4
    let result = route_through(&map, &["1", "E", "4"], NO_OPTS);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "BC"], "");
}

// prove that non-bidir A* algorithms allow destination-only routing in their first pass
#[test]
fn algorithm_test_dest_test_algo_swap_and_dest_only() {
    let ascii_map = r"
      B---------------C
      |               |
      |               8
      |               ↑
      |               |
      Y---------------Z
      |               |
      7               9
      |               |
      A---------------D
           ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "primary"},
        "CZ" => {"highway" => "primary", "oneway" => "-1", "access" => "destination"},
        "ZD" => {"highway" => "primary", "access" => "destination"},
        "DA" => {"highway" => "primary"},
        "AY" => {"highway" => "primary"},
        "YZ" => {"highway" => "primary"},
    };
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/algo_swap_dest_only",
    );

    // Notes on this test:
    // * We want the first leg to choose bidir A*:
    // == The path from 7 to 8 cannot be directly/trivially connected, hence YZ exists. This ensures
    //    the first leg of the route chooses bidir A*.
    // * We want the second leg to choose unidir A*:
    // == The path between 8 & 9 needs to be directly/trivially connected so unidir A* is chosen for
    //    second leg.
    // == However, to ensure the 8->9 route cannot be solved without destination_only=true, we have
    //    "oneway" attribution on ZC. This forces a trip "around the block" for the second leg.
    // == ZD & CZ need access=destination or second leg will use bidir A*.
    // == Also, CZ needs access access=destination so we prove that unidir A* solves the route
    //    from 8->9 in its first pass (we are trying to prove that non-bidir A* algorithms allow
    //    destination-only routing in their first pass).
    //
    // * Below, see that a heading is specified. This ensures filtered-edges are added to the final
    //   destination node (9). Another important part of the test, see more comments below.
    let (from, mid, to) = (&map.nodes["7"], &map.nodes["8"], &map.nodes["9"]);
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6},"heading":180,"heading_tolerance":45}}],"costing":"auto"}}"#,
        from.lat(),
        from.lng(),
        mid.lat(),
        mid.lng(),
        to.lat(),
        to.lng()
    );

    let api = do_action(Action::Route, &map, &request, None, None);

    let legs = &api.trip.as_ref().unwrap().routes[0].legs;
    assert_eq!(legs.len(), 2);

    assert_eq!(legs[0].algorithms[0], "bidirectional_a*");
    assert_eq!(legs[1].algorithms[0], "time_dependent_forward_a*");

    assert!(!legs[0].node[0].edge.as_ref().unwrap().destination_only);
    assert!(legs[1].node[0].edge.as_ref().unwrap().destination_only);

    // These "expected_path_edge_sizes" are from the perspective of each node (7, 8, 9).
    // Without the fix, the path-edge sizes are {2, 1, 2}. The third int is 2 because unidir A*
    // would previously enter fallback logic to solve the second leg (8->9) and consequently
    // add a "filtered edge". We prove we aren't entering fallback logic by asserting that the
    // third int is 1.
    //
    // Honestly, this is a slightly convoluted way to test that "non-bidir A* algorithms allow
    // destination only routing on their first-pass". This relies on some internal counts that
    // imply some knowledge about the inner workings of Valhalla. Valhalla could evolve for
    // the better, these numbers could change and this test could fail. But that doesn't mean
    // your code is bad. Just consider this test's intent and whether what its testing still makes
    // sense relative to your changes.
    let expected_path_edge_sizes = vec![2, 1, 1];
    let actual_path_edge_sizes: Vec<usize> = api
        .options
        .as_ref()
        .unwrap()
        .locations
        .iter()
        .map(|l| l.correlation.as_ref().map_or(0, |c| c.edges.len()))
        .collect();
    assert_eq!(expected_path_edge_sizes, actual_path_edge_sizes);
}

#[test]
fn algorithm_test_trivial_unidirectional_regression() {
    let ascii_map = "A1234B5678C";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
    };
    let layout = map_to_coordinates(ascii_map, 10.0, PointLL::new(0.00, 0.00));
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_trivial_regression",
    );

    // the code used to remove one of the origin edge candidates which then forced a uturn
    let result = route(&map, &["A", "3"], "auto", NO_OPTS);
    gurka::assert::raw::expect_path(&result, &["AB"], "");

    // again with reverse a* search direction
    let result = route(
        &map,
        &["3", "A"],
        "auto",
        [
            ("/date_time/type", "2"),
            ("/date_time/value", "2111-11-11T11:11"),
        ],
    );
    gurka::assert::raw::expect_path(&result, &["AB"], "");
}

// check that non-bidir A* algorithms behave well with multiple origin and destination edges
#[test]
fn algorithm_test_dest_test_algo_multi_origin_destination() {
    let gridsize = 10.0;
    let radius = gridsize * 20.0;

    let ascii_map = r"
       A-----B-----C-----D
     1   2 3   4 5   6 7   8
           ";
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/algo_multi_o_d",
    );

    let check = |from: &str, to: &str, expected_names: &[&str]| {
        for r#type in 1..=2 {
            let (f, t) = (&map.nodes[from], &map.nodes[to]);
            let request = format!(
                r#"{{"locations":[{{"lat":{:.6},"lon":{:.6},"radius":{:.6},"node_snap_tolerance":0}},{{"lat":{:.6},"lon":{:.6},"radius":{:.6},"node_snap_tolerance":0}}],"costing":"auto","date_time":{{"type":{},"value":"2111-11-11T11:11"}}}}"#,
                f.lat(),
                f.lng(),
                radius,
                t.lat(),
                t.lng(),
                radius,
                r#type
            );

            let result = do_action(Action::Route, &map, &request, None, None);

            assert_eq!(
                first_leg(&result).algorithms[0],
                if r#type == 1 {
                    "time_dependent_forward_a*"
                } else {
                    "time_dependent_reverse_a*"
                }
            );
            let locations = &result.options.as_ref().unwrap().locations;
            assert_eq!(locations[0].correlation.as_ref().unwrap().edges.len(), 6);
            assert_eq!(locations[1].correlation.as_ref().unwrap().edges.len(), 6);

            gurka::assert::raw::expect_path(&result, expected_names, "");
        }
    };

    check("1", "1", &["AB"]);
    check("1", "2", &["AB"]);
    check("1", "3", &["AB"]);
    check("1", "4", &["AB", "BC"]);
    check("1", "5", &["AB", "BC"]);
    check("1", "6", &["AB", "BC", "CD"]);
    check("1", "7", &["AB", "BC", "CD"]);
    check("1", "8", &["AB", "BC", "CD"]);

    check("2", "2", &["AB"]);
    check("2", "3", &["AB"]);
    check("2", "4", &["AB", "BC"]);
    check("2", "5", &["AB", "BC"]);
    check("2", "6", &["AB", "BC", "CD"]);
    check("2", "7", &["AB", "BC", "CD"]);
    check("2", "8", &["AB", "BC", "CD"]);

    check("3", "3", &["AB"]);
    check("3", "4", &["AB", "BC"]);
    check("3", "5", &["AB", "BC"]);
    check("3", "6", &["AB", "BC", "CD"]);
    check("3", "7", &["AB", "BC", "CD"]);
    check("3", "8", &["AB", "BC", "CD"]);

    check("4", "4", &["BC"]);
    check("4", "5", &["BC"]);
    check("4", "6", &["BC", "CD"]);
    check("4", "7", &["BC", "CD"]);
    check("4", "8", &["BC", "CD"]);

    check("5", "5", &["BC"]);
    check("5", "6", &["BC", "CD"]);
    check("5", "7", &["BC", "CD"]);
    check("5", "8", &["BC", "CD"]);

    check("6", "6", &["CD"]);
    check("6", "7", &["CD"]);
    check("6", "8", &["CD"]);

    check("7", "7", &["CD"]);
    check("7", "8", &["CD"]);

    check("8", "8", &["CD"]);
}

/*************************************************************/
// check both with and without time zones present
struct DateTimeSuite {
    map: Map,
    map_tz: Map,
}

fn date_time_suite() -> &'static DateTimeSuite {
    static SUITE: OnceLock<DateTimeSuite> = OnceLock::new();
    SUITE.get_or_init(|| {
        // ~ are approximate time zone crossings
        let ascii_map = r"
      A----------B
      |          |
      C          D
      |          |
      ~          ~
      |          |
      |          |
      E          F
      |          |
      G----------H
    ";
        let ways = gurka::ways! {
            "AC" => {"highway" => "residential"},
            "CE" => {"highway" => "residential"},
            "EG" => {"highway" => "residential"},
            "GH" => {"highway" => "residential"},
            "HF" => {"highway" => "residential"},
            "FD" => {"highway" => "residential"},
            "DB" => {"highway" => "residential"},
            "BA" => {"highway" => "residential"},
        };
        let layout = map_to_coordinates(ascii_map, 1500.0, PointLL::new(-8.5755, 42.1079));
        let map = buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/time_zone_route_no_tz",
        );
        let tz = test_utils::resolve("test/data/tz.sqlite");
        let map_tz = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/time_zone_route",
            [("mjolnir.timezone", tz.as_str())],
        );
        DateTimeSuite { map, map_tz }
    })
}

fn date_times(api: &proto::Api) -> Vec<(&str, &str)> {
    api.options
        .as_ref()
        .unwrap()
        .locations
        .iter()
        .map(|l| (l.date_time.as_str(), l.time_zone_offset.as_str()))
        .collect()
}

fn timed(map: &Map, waypoints: &[&str], r#type: &str) -> proto::Api {
    route(
        map,
        waypoints,
        "auto",
        [
            ("/date_time/type", r#type),
            ("/date_time/value", "2020-10-30T09:00"),
        ],
    )
}

#[test]
fn date_time_test_depart_at() {
    let s = date_time_suite();
    // one time zone crossing
    let api = timed(&s.map_tz, &["A", "G"], "1");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T09:00", "+01:00"),
            ("2020-10-30T08:23", "+00:00")
        ]
    );
    // no time zone crossing
    let api = timed(&s.map_tz, &["A", "B"], "1");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T09:00", "+01:00"),
            ("2020-10-30T09:20", "+01:00")
        ]
    );
    // two time zone crossings
    let api = timed(&s.map_tz, &["A", "G", "H", "B"], "1");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T09:00", "+01:00"),
            ("2020-10-30T08:23", "+00:00"),
            ("2020-10-30T08:44", "+00:00"),
            ("2020-10-30T10:07", "+01:00")
        ]
    );
}

#[test]
fn date_time_test_depart_at_no_tz() {
    let s = date_time_suite();
    // one time zone crossing
    let api = timed(&s.map, &["A", "G"], "1");
    assert_eq!(date_times(&api), [("2020-10-30T09:00", ""), ("", "")]);
}

#[test]
fn date_time_test_arrive_by() {
    let s = date_time_suite();
    // one time zone crossing
    let api = timed(&s.map_tz, &["A", "G"], "2");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T09:36", "+01:00"),
            ("2020-10-30T09:00", "+00:00")
        ]
    );
    // no time zone crossing
    let api = timed(&s.map_tz, &["A", "B"], "2");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T08:39", "+01:00"),
            ("2020-10-30T09:00", "+01:00")
        ]
    );
    // two time zone crossings
    let api = timed(&s.map_tz, &["A", "G", "H", "B"], "2");
    assert_eq!(
        date_times(&api),
        [
            ("2020-10-30T07:50", "+01:00"),
            ("2020-10-30T07:14", "+00:00"),
            ("2020-10-30T07:36", "+00:00"),
            ("2020-10-30T09:00", "+01:00")
        ]
    );
}

#[test]
fn date_time_test_arrive_by_no_tz() {
    let s = date_time_suite();
    let api = timed(&s.map, &["A", "G"], "2");
    assert_eq!(date_times(&api), [("", ""), ("2020-10-30T09:00", "")]);
    // multiple locations to check we do not propagate date time
    let api = timed(&s.map, &["A", "G", "F", "D"], "2");
    assert_eq!(
        date_times(&api),
        [("", ""), ("", ""), ("", ""), ("2020-10-30T09:00", "")]
    );
}

#[test]
fn date_time_test_invariant() {
    let s = date_time_suite();
    let api = timed(&s.map, &["A", "G", "D", "B"], "3");
    for i in 0..4 {
        assert_eq!(date_times(&api)[i], ("2020-10-30T09:00", ""));
    }
}

#[test]
fn stand_alone_hgv_no_access_penalty() {
    // if hgv_no_penalty is on we should still respect the maxweight restriction on CD
    // so we should take the next-best hgv=no edge with JK
    let ascii_map = r"
    A-1--B----C----D----E--2-F----G----H--3-I
              |    |
              J----K
              |    |
              |    |
              L----M
           ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "hgv" => "no"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential", "hgv" => "no", "maxweight" => "3.5"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential", "hgv" => "no"},
        "FG" => {"highway" => "residential", "hgv" => "no"},
        "GH" => {"highway" => "residential", "hgv" => "no"},
        "HI" => {"highway" => "residential", "hgv" => "no"},
        "CJ" => {"highway" => "residential"},
        "JK" => {"highway" => "residential", "hgv" => "no"},
        "JLMK" => {"highway" => "residential"},
        "KD" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/hgv_no_access_penalty",
    );

    let opts = |kvs: &[(&str, &str)]| -> HashMap<String, String> {
        kvs.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let no_time = opts(&[("/costing_options/truck/hgv_no_access_penalty", "2000")]);
    let with_depart_at = opts(&[
        ("/costing_options/truck/hgv_no_access_penalty", "2000"),
        ("/locations/0/date_time", "2024-03-20T09:00"),
    ]);
    let with_arrive_by = opts(&[
        ("/costing_options/truck/hgv_no_access_penalty", "2000"),
        ("/locations/1/date_time", "2024-03-20T09:00"),
    ]);

    let get_leg_cost = |response: &proto::Api| {
        first_leg(response)
            .node
            .last()
            .unwrap()
            .cost
            .as_ref()
            .unwrap()
            .elapsed_cost
            .as_ref()
            .unwrap()
            .cost
    };

    // do both bidirectional & both unidirectional a*
    for mut truck_options in [no_time, with_depart_at, with_arrive_by] {
        // by default, take the detour via LM
        // NOTE, we're not snapping to the hgv=no edges either
        let r = route(&map, &["1", "2"], "truck", NO_OPTS);
        gurka::assert::raw::expect_path(&r, &["BC", "CJ", "JLMK", "KD", "DE"], "");

        // with a high hgv_no_penalty also take the detour via LM, but do snap to the hgv=no edges
        let r = route(&map, &["1", "2"], "truck", truck_options.clone());
        gurka::assert::raw::expect_path(&r, &["AB", "BC", "CJ", "JLMK", "KD", "DE", "EF"], "");

        // with a low hgv_no_penalty take the JK edge
        truck_options.insert(
            "/costing_options/truck/hgv_no_access_penalty".into(),
            "10".into(),
        );
        let r = route(&map, &["1", "2"], "truck", truck_options.clone());
        gurka::assert::raw::expect_path(&r, &["AB", "BC", "CJ", "JK", "KD", "DE", "EF"], "");

        // if all hgv=no and a high hgv_no_penalty, truck should not trigger the penalty at all
        // so cost should be similar to car
        truck_options.insert(
            "/costing_options/truck/hgv_no_access_penalty".into(),
            "2000".into(),
        );
        let route_car = route(&map, &["2", "3"], "auto", NO_OPTS);
        let route_truck = route(&map, &["2", "3"], "truck", truck_options.clone());
        assert!((get_leg_cost(&route_car) - get_leg_cost(&route_truck)).abs() <= 300.0);
    }
}
