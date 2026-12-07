//! Port of `test/gurka/test_traffic.cc`.

#![allow(clippy::too_many_lines, clippy::excessive_precision)]

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use baldr::GraphId;
use baldr::traffic_tile::{
    MAX_CONGESTION_VAL, TrafficSpeed, TrafficTileHeader, UNKNOWN_TRAFFIC_SPEED_RAW,
};
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{
    Map, NodeLayout, Nodes, Relations, buildtiles, buildtiles_with, do_action_waypoints, find_edge,
    find_edge_with,
};
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use proto::options::Action;

fn route(
    map: &Map,
    waypoints: &[&str],
    options: &[(&str, &str)],
    reader: &Arc<GraphReader>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        options.iter().copied(),
        Some(reader.clone()),
        None,
        "break",
        None,
    )
}

/// `findEdge(reader, nodes, way_name, end_node, tile_id)` matches the edge at `index` of the
/// traffic tile.
fn is_edge_in_tile(
    reader: &GraphReader,
    nodes: &NodeLayout,
    header: &TrafficTileHeader,
    index: u32,
    way_name: &str,
    end_node: &str,
) -> bool {
    let tile_id = GraphId::from_value(header.tile_id);
    let found = find_edge_with(reader, nodes, way_name, end_node, tile_id, 0, false);
    found.1.is_some() && found.0.id() == index
}

#[test]
fn traffic_basic_updates() {
    let ascii_map = r"
    A----B----C
         |    |
         D----E";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "maxspeed" => "10"},
        "BC" => {"highway" => "primary", "maxspeed" => "10"},
        "BD" => {"highway" => "primary", "maxspeed" => "10"},
        "CE" => {"highway" => "primary", "maxspeed" => "10"},
        "DE" => {"highway" => "primary", "maxspeed" => "10"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let tile_dir = "test/data/traffic_basicupdates";
    let mut map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), tile_dir);

    map.config
        .put(
            "mjolnir.traffic_extract",
            &test_utils::resolve(&format!("{tile_dir}/traffic.tar")),
        )
        .unwrap();

    test_utils::build_live_traffic_data_default(&map.config);

    let clean_reader =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    eprintln!("[          ] Do a route with initial traffic");
    {
        let mut result = route(
            &map,
            &["A", "C"],
            &[("/date_time/type", "0")],
            &clean_reader,
        );
        gurka::assert::osrm::expect_steps(&mut result, &["AB"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["AB", "BC"], "");
        gurka::assert::raw::expect_eta(&result, 360.0177, 0.0);
    }
    eprintln!(
        "[          ] Make some updates to the traffic .tar file. Mostly just updates every edge \
         in the file to 24km/h, except for one specific edge (B->D) where we simulate a closure \
         (speed=0, congestion high)"
    );
    let nodes = map.nodes.clone();
    let cb_setter_24kmh = |reader: &GraphReader,
                           header: &TrafficTileHeader,
                           index: u32,
                           current: &mut TrafficSpeed| {
        current.set_breakpoint1(255);
        if is_edge_in_tile(reader, &nodes, header, index, "BD", "D") {
            current.set_overall_encoded_speed(0);
            current.set_encoded_speed1(0);
        } else {
            current.set_overall_encoded_speed(24 >> 1);
            current.set_encoded_speed1(24 >> 1);
        }
    };
    test_utils::customize_live_traffic_data(&map.config, cb_setter_24kmh);

    eprintln!(
        "[          ] Now do another route with the same (not restarted) actor to see if it's \
         noticed the changes in the live traffic file"
    );
    {
        let mut result = route(
            &map,
            &["A", "C"],
            &[("/date_time/type", "0")],
            &clean_reader,
        );
        gurka::assert::osrm::expect_steps(&mut result, &["AB"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["AB", "BC"], "");
        // live-traffic is mixed with default traffic
        gurka::assert::raw::expect_eta(&result, 153.278_58, 0.5);
    }

    eprintln!("[          ] Next, set the speed to the highest possible to ensure nothing breaks");
    let cb_setter_max = |reader: &GraphReader,
                         header: &TrafficTileHeader,
                         index: u32,
                         current: &mut TrafficSpeed| {
        current.set_breakpoint1(255);
        if is_edge_in_tile(reader, &nodes, header, index, "BD", "D") {
            current.set_overall_encoded_speed(0);
        } else {
            current.set_overall_encoded_speed(UNKNOWN_TRAFFIC_SPEED_RAW - 1);
        }
    };
    test_utils::customize_live_traffic_data(&map.config, cb_setter_max);
    {
        let mut result = route(
            &map,
            &["A", "C"],
            &[("/date_time/type", "0")],
            &clean_reader,
        );
        gurka::assert::osrm::expect_steps(&mut result, &["AB"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["AB", "BC"], "");
        gurka::assert::raw::expect_eta(&result, 25.731_991, 0.0);
    }

    eprintln!("[          ] Back to previous speed");
    test_utils::customize_live_traffic_data(&map.config, cb_setter_24kmh);
    // And verify that without the "current" timestamp, the live traffic
    // results aren't used
    {
        let mut result = route(&map, &["A", "C"], &[], &clean_reader);
        gurka::assert::osrm::expect_steps(&mut result, &["AB"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["AB", "BC"], "");
        gurka::assert::raw::expect_eta(&result, 360.0177, 0.0);
    }

    eprintln!(
        "[          ] Now do another route with the same (not restarted) actor to see if it's \
         noticed the changes in the live traffic file"
    );
    {
        let mut result = route(
            &map,
            &["B", "D"],
            &[("/date_time/type", "0")],
            &clean_reader,
        );
        gurka::assert::osrm::expect_steps(&mut result, &["BC", "CE", "DE"], true, "routes");
        // BD is excluded
        gurka::assert::raw::expect_path(&result, &["BC", "CE", "DE"], "");
        // live-traffic is mixed with default traffic.
        gurka::assert::raw::expect_eta(&result, 184.5, 0.5);
    }
    {
        let mut result = route(
            &map,
            &["D", "B"],
            &[("/date_time/type", "0")],
            &clean_reader,
        );
        gurka::assert::osrm::expect_steps(&mut result, &["BD"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["BD"], "");
        gurka::assert::raw::expect_eta(&result, 30., 0.01);
    }

    eprintln!(
        "[          ] Repeat the B->D route, but this time with no timestamp - this should \
         disable using live traffc and the road should be open again"
    );
    {
        let mut result = route(&map, &["B", "D"], &[], &clean_reader);
        gurka::assert::osrm::expect_steps(&mut result, &["BD"], true, "routes");
        gurka::assert::raw::expect_path(&result, &["BD"], "");
        gurka::assert::raw::expect_eta(&result, 72.0, 0.0);
    }
}

const ATTRIBUTES: &str = r#""edge.length","edge.speed","edge.begin_shape_index",
      "edge.end_shape_index","shape","shape_attributes.length","shape_attributes.time","shape_attributes.speed""#;
const ATTRIBUTES_WITH_CONGESTION: &str = r#""edge.length","edge.speed","edge.begin_shape_index",
      "edge.end_shape_index","shape","shape_attributes.congestion","shape_attributes.length","shape_attributes.time","shape_attributes.speed""#;

/// `actor_t::route` from `from` to `to` with the given attribute filter.
fn actor_route(
    actor: &mut valhalla::Actor,
    nodes: &NodeLayout,
    from: &str,
    to: &str,
    attributes: &str,
) -> proto::Api {
    let request = format!(
        r#"{{"locations":[
        {{"lat":{:.6},"lon":{:.6}}},
        {{"lat":{:.6},"lon":{:.6}}}
      ],"costing":"auto","date_time":{{"type":0}},
      "filters":{{"attributes":[{attributes}],
      "action":"include"}}}}"#,
        nodes[from].lat(),
        nodes[from].lng(),
        nodes[to].lat(),
        nodes[to].lng(),
    );
    let mut api = proto::Api::default();
    actor
        .route(&request, None, Some(&mut api))
        .unwrap_or_else(|e| panic!("{e}"));
    api
}

fn new_actor(map: &Map) -> valhalla::Actor {
    let clean_reader =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    valhalla::Actor::new(&map.config, Some(clean_reader)).unwrap_or_else(|e| panic!("{e}"))
}

fn first_leg(api: &proto::Api) -> &proto::TripLeg {
    &api.trip.as_ref().expect("trip").routes[0].legs[0]
}

fn decode(leg: &proto::TripLeg) -> Vec<PointLL> {
    midgard::encoded::decode_default(&leg.shape).expect("leg shape")
}

/// `(time, length, speed, congestion)` sizes of the leg's shape attributes.
fn attribute_sizes(leg: &proto::TripLeg) -> (usize, usize, usize, usize) {
    leg.shape_attributes.as_ref().map_or((0, 0, 0, 0), |a| {
        (
            a.time.len(),
            a.length.len(),
            a.speed.len(),
            a.congestion.len(),
        )
    })
}

fn unknown_speed() -> TrafficSpeed {
    TrafficSpeed::new(
        UNKNOWN_TRAFFIC_SPEED_RAW,
        UNKNOWN_TRAFFIC_SPEED_RAW,
        UNKNOWN_TRAFFIC_SPEED_RAW,
        UNKNOWN_TRAFFIC_SPEED_RAW,
        0,
        0,
        0,
        0,
        0,
        false,
    )
}

/// Closes B->D and sets every other edge to `ts`.
fn set_all_but_bd(map: &Map, ts: TrafficSpeed, reset_bd_breakpoint: bool) {
    let nodes = map.nodes.clone();
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        current.set_breakpoint1(255);
        if is_edge_in_tile(reader, &nodes, header, index, "BD", "D") {
            current.set_overall_encoded_speed(0);
            current.set_encoded_speed1(0);
            if reset_bd_breakpoint {
                current.set_breakpoint1(255);
            }
        } else {
            *current = ts;
        }
    });
}

fn along(nodes: &NodeLayout, a: &str, b: &str, breakpoint: f64) -> PointLL {
    nodes[a].point_along_segment(&nodes[b], breakpoint / 255.0)
}

#[test]
fn traffic_cut_geoms() {
    let ascii_map = r"
    A----B----C-F
         |    1 2
         |    | G
         |    | 3
         |    | H
         D----E-I ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "primary"},
        "CE" => {"highway" => "primary"},
        "CF" => {"highway" => "primary"},
        "FGHI" => {"highway" => "primary"},
        "EI" => {"highway" => "primary"},
        "DE" => {"highway" => "primary"},
    };

    // build the tiles
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let tile_dir = "test/data/traffic_cutgeoms";
    let traffic_extract = test_utils::resolve(&format!("{tile_dir}/traffic.tar"));
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        tile_dir,
        [("mjolnir.traffic_extract", traffic_extract.as_str())],
    );
    let nodes = &map.nodes;

    // empty traffic for now
    test_utils::build_live_traffic_data_default(&map.config);

    // first we get the edge without traffic on it
    {
        let mut actor = new_actor(&map);
        let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES_WITH_CONGESTION);

        let leg = first_leg(&api);
        let shapes = decode(leg);
        assert_eq!(leg.node.len(), 2); // 1 edge
        assert_eq!(shapes.len(), 2); // 2 shape points
        // An attribute for each pair formed by the shape-points
        let (time, length, speed, congestion) = attribute_sizes(leg);
        assert_eq!(time, shapes.len() - 1);
        assert_eq!(length, shapes.len() - 1);
        assert_eq!(speed, shapes.len() - 1);
        assert_eq!(congestion, shapes.len() - 1);
    }

    // then we add one portion of the edge having traffic
    {
        let mut ts = unknown_speed();
        ts.set_overall_encoded_speed(42 >> 1);
        ts.set_encoded_speed1(42 >> 1);
        ts.set_congestion1(u32::from(MAX_CONGESTION_VAL) - 1);
        ts.set_breakpoint1(127);

        set_all_but_bd(&map, ts, true);

        let mut actor = new_actor(&map);
        let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES);

        let leg = first_leg(&api);
        let shapes = decode(leg);
        assert_eq!(leg.node.len(), 2); // 1 edge
        assert_eq!(shapes.len(), 3); // 3 shape points
        // An attribute for each pair formed by the shape-points
        let (time, length, speed, congestion) = attribute_sizes(leg);
        assert_eq!(time, shapes.len() - 1);
        assert_eq!(length, shapes.len() - 1);
        assert_eq!(speed, shapes.len() - 1);
        assert_eq!(congestion, 0);

        assert!(nodes["C"].approximately_equal(&shapes[0]));
        let b1 = along(nodes, "C", "E", 127.0);
        assert!(b1.approximately_equal(&shapes[1]));
    }

    // Another permutation of subsegments
    {
        {
            let mut ts = unknown_speed();
            ts.set_overall_encoded_speed(30 >> 1);

            ts.set_encoded_speed1(20 >> 1);
            ts.set_congestion1(u32::from(MAX_CONGESTION_VAL) - 1);
            ts.set_breakpoint1(100);

            ts.set_encoded_speed2(40 >> 1);
            ts.set_congestion2(1); // low but not unknown - 0 = unknown
            ts.set_breakpoint2(200);

            set_all_but_bd(&map, ts, false);
        }

        let mut actor = new_actor(&map);
        let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES_WITH_CONGESTION);

        let leg = first_leg(&api);
        let shapes = decode(leg);
        assert_eq!(leg.node.len(), 2); // 1 edge
        assert_eq!(shapes.len(), 4);
        // An attribute for each pair formed by the shape-points
        let (time, length, speed, congestion) = attribute_sizes(leg);
        assert_eq!(time, shapes.len() - 1);
        assert_eq!(length, shapes.len() - 1);
        assert_eq!(speed, shapes.len() - 1);
        assert_eq!(congestion, shapes.len() - 1);

        assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
        assert!(along(nodes, "C", "E", 200.0).approximately_equal(&shapes[2]));
    }

    // Another permutation of subsegments
    {
        {
            let mut ts = unknown_speed();
            ts.set_overall_encoded_speed(36 >> 1);

            ts.set_encoded_speed1(20 >> 1);
            ts.set_congestion1(u32::from(MAX_CONGESTION_VAL) - 1);
            ts.set_breakpoint1(100);

            ts.set_encoded_speed2(40 >> 1);
            ts.set_congestion2(1);
            ts.set_breakpoint2(200);

            ts.set_encoded_speed3(60 >> 1);
            ts.set_congestion3(1);

            set_all_but_bd(&map, ts, false);
        }

        let mut actor = new_actor(&map);
        {
            // Test the full edge CE
            let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES);

            let leg = first_leg(&api);
            let shapes = decode(leg);
            assert_eq!(leg.node.len(), 2); // 1 edge
            assert_eq!(shapes.len(), 4);
            // An attribute for each pair formed by the shape-points
            let (time, length, speed, _) = attribute_sizes(leg);
            assert_eq!(time, shapes.len() - 1);
            assert_eq!(length, shapes.len() - 1);
            assert_eq!(speed, shapes.len() - 1);

            assert!(nodes["C"].approximately_equal(&shapes[0]));
            assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
            assert!(along(nodes, "C", "E", 200.0).approximately_equal(&shapes[2]));
        }
        {
            // Test partial CE
            let api = actor_route(&mut actor, nodes, "1", "E", ATTRIBUTES);

            let leg = first_leg(&api);
            let shapes = decode(leg);
            assert_eq!(leg.node.len(), 2); // 1 edge
            assert_eq!(shapes.len(), 4);
            // An attribute for each pair formed by the shape-points
            let (time, length, speed, _) = attribute_sizes(leg);
            assert_eq!(time, shapes.len() - 1);
            assert_eq!(length, shapes.len() - 1);
            assert_eq!(speed, shapes.len() - 1);
            assert!(nodes["1"].approximately_equal(&shapes[0]));
            assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
            assert!(along(nodes, "C", "E", 200.0).approximately_equal(&shapes[2]));
        }
        {
            {
                let mut ts = unknown_speed();
                ts.set_overall_encoded_speed(36 >> 1);

                ts.set_encoded_speed1(20 >> 1);
                ts.set_congestion1(u32::from(MAX_CONGESTION_VAL) - 1);
                ts.set_breakpoint1(100);

                ts.set_encoded_speed2(40 >> 1);
                ts.set_congestion2(1);
                ts.set_breakpoint2(200);

                ts.set_encoded_speed3(60 >> 1);
                ts.set_congestion3(50);

                set_all_but_bd(&map, ts, false);
            }

            let mut actor = new_actor(&map);
            {
                // Test the full edge CE
                let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES);

                let leg = first_leg(&api);
                let shapes = decode(leg);

                assert_eq!(leg.node.len(), 2); // 1 edge
                assert_eq!(shapes.len(), 4);
                // An attribute for each pair formed by the shape-points
                let (time, length, speed, _) = attribute_sizes(leg);
                assert_eq!(time, shapes.len() - 1);
                assert_eq!(length, shapes.len() - 1);
                assert_eq!(speed, shapes.len() - 1);

                assert!(nodes["C"].approximately_equal(&shapes[0]));
                assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
                assert!(along(nodes, "C", "E", 200.0).approximately_equal(&shapes[2]));
                assert!(nodes["E"].approximately_equal(&shapes[3]));
            }
            {
                // Test partial CE
                let api = actor_route(&mut actor, nodes, "1", "E", ATTRIBUTES);

                let leg = first_leg(&api);
                let shapes = decode(leg);

                assert_eq!(leg.node.len(), 2); // 1 edge
                assert_eq!(shapes.len(), 4);
                // An attribute for each pair formed by the shape-points
                let (time, length, speed, _) = attribute_sizes(leg);
                assert_eq!(time, shapes.len() - 1);
                assert_eq!(length, shapes.len() - 1);
                assert_eq!(speed, shapes.len() - 1);

                assert!(nodes["1"].approximately_equal(&shapes[0]));
                assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
                assert!(along(nodes, "C", "E", 200.0).approximately_equal(&shapes[2]));
            }
            {
                // Test multishape FE
                let api = actor_route(&mut actor, nodes, "F", "I", ATTRIBUTES);

                let leg = first_leg(&api);
                let shapes = decode(leg);
                assert_eq!(leg.node.len(), 2); // 1 edge
                assert_eq!(shapes.len(), 6);
                // An attribute for each pair formed by the shape-points
                let (time, length, speed, _) = attribute_sizes(leg);
                assert_eq!(time, shapes.len() - 1);
                assert_eq!(length, shapes.len() - 1);
                assert_eq!(speed, shapes.len() - 1);

                assert!(nodes["F"].approximately_equal(&shapes[0]));
                assert!(along(nodes, "F", "I", 100.0).approximately_equal(&shapes[1]));
                assert!(nodes["G"].approximately_equal(&shapes[2]));
                assert!(along(nodes, "F", "I", 200.0).approximately_equal(&shapes[3]));
                assert!(nodes["H"].approximately_equal(&shapes[4]));
                assert!(nodes["I"].approximately_equal(&shapes[5]));
            }
            {
                // Test partial multishape 2->E
                let api = actor_route(&mut actor, nodes, "2", "E", ATTRIBUTES);

                let leg = first_leg(&api);
                let shapes = decode(leg);
                assert_eq!(leg.node.len(), 3); // FI + IE
                assert_eq!(shapes.len(), 9);
                // An attribute for each pair formed by the shape-points
                let (time, length, speed, _) = attribute_sizes(leg);
                assert_eq!(time, shapes.len() - 1);
                assert_eq!(length, shapes.len() - 1);
                assert_eq!(speed, shapes.len() - 1);

                assert!(nodes["2"].approximately_equal(&shapes[0]));
                assert!(along(nodes, "F", "I", 100.0).approximately_equal(&shapes[1]));
                assert!(nodes["G"].approximately_equal(&shapes[2]));
                assert!(along(nodes, "F", "I", 200.0).approximately_equal(&shapes[3]));
                assert!(nodes["H"].approximately_equal(&shapes[4]));
                assert!(nodes["I"].approximately_equal(&shapes[5]));
                assert!(along(nodes, "I", "E", 100.0).approximately_equal(&shapes[6]));
                assert!(along(nodes, "I", "E", 200.0).approximately_equal(&shapes[7]));
                assert!(nodes["E"].approximately_equal(&shapes[8]));
            }
        }
        // Test regression when cutting
        {
            {
                let mut ts = unknown_speed();
                ts.set_overall_encoded_speed(36 >> 1);

                ts.set_encoded_speed1(20 >> 1);
                ts.set_congestion1(u32::from(MAX_CONGESTION_VAL) - 1);
                ts.set_breakpoint1(100);

                ts.set_encoded_speed2(40 >> 1);
                ts.set_congestion2(1);

                // Regression is when breakpoint2 is set to 255,
                // but speed3 is not set to UNKNOWN - we would incorrectly
                // emit an additional 0-length slice in the API response
                ts.set_breakpoint2(255);

                // This needs to be set
                ts.set_encoded_speed3(60 >> 1);
                ts.set_congestion3(50);

                set_all_but_bd(&map, ts, false);
            }

            let mut actor = new_actor(&map);
            {
                // Test the full edge CE
                let api = actor_route(&mut actor, nodes, "C", "E", ATTRIBUTES);

                let leg = first_leg(&api);
                let shapes = decode(leg);

                assert_eq!(leg.node.len(), 2); // 1 edge
                assert_eq!(shapes.len(), 3); // The third record should not create a slice
                // An attribute for each pair formed by the shape-points
                let (time, length, speed, _) = attribute_sizes(leg);
                assert_eq!(time, shapes.len() - 1);
                assert_eq!(length, shapes.len() - 1);
                assert_eq!(speed, shapes.len() - 1);

                assert!(nodes["C"].approximately_equal(&shapes[0]));
                assert!(along(nodes, "C", "E", 100.0).approximately_equal(&shapes[1]));
                assert!(nodes["E"].approximately_equal(&shapes[2]));
            }
        }
    }
}

/*************************************************************/
const DEFAULT_SPEED: u32 = 36;
const CLOSURES_TILE_DIR: &str = "test/data/traffic_waypoints_on_closures";

struct WaypointsOnClosures {
    closure_map: Map,
    clean_reader: Arc<GraphReader>,
}

/// `WaypointsOnClosuresTest::SetUpTestSuite` once; the guard serializes the tests sharing the
/// traffic tar. Each test starts from the blank traffic `SetUpTestSuite` writes, so the outcome
/// does not depend on which test ran before.
fn closures_fixture() -> MutexGuard<'static, WaypointsOnClosures> {
    static SUITE: OnceLock<Mutex<WaypointsOnClosures>> = OnceLock::new();
    let guard = SUITE
        .get_or_init(|| {
            let ascii_map = r"
      A-2-------D
      |         |
      |         |
      |         |
      |         |
      B-1-------C
  ";

            let speed_str = DEFAULT_SPEED.to_string();
            let ways = gurka::ways! {
                "AB" => {"highway" => "primary", "maxspeed" => speed_str},
                "BC" => {"highway" => "primary", "maxspeed" => speed_str},
                "CD" => {"highway" => "primary", "maxspeed" => speed_str},
                "DA" => {"highway" => "primary", "maxspeed" => speed_str},
            };

            let layout = map_to_coordinates(
                ascii_map,
                10.0,
                PointLL::new(f64::from(0.05f32), f64::from(0.2f32)),
            );
            let mut closure_map = buildtiles(
                &layout,
                &ways,
                &Nodes::new(),
                &Relations::new(),
                CLOSURES_TILE_DIR,
            );

            closure_map
                .config
                .put(
                    "mjolnir.traffic_extract",
                    &test_utils::resolve(&format!("{CLOSURES_TILE_DIR}/traffic.tar")),
                )
                .unwrap();
            test_utils::build_live_traffic_data_default(&closure_map.config);

            let clean_reader = test_utils::make_clean_graphreader(
                &closure_map.config.get_child("mjolnir").unwrap(),
            );
            Mutex::new(WaypointsOnClosures {
                closure_map,
                clean_reader,
            })
        })
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    test_utils::customize_live_traffic_data(&guard.closure_map.config, |_, _, _, current| {
        *current = TrafficSpeed::default();
    });
    guard
}

fn set_live_speed(live_speed: &mut TrafficSpeed, speed: u32) {
    live_speed.set_breakpoint1(255);
    live_speed.set_overall_encoded_speed(speed >> 1);
    live_speed.set_encoded_speed1(speed >> 1);
}

/// Closes the edges of `way_name` ending at each of `end_nodes`, matched within the traffic tile,
/// and sets every other edge to the default speed.
fn close_edges(t: &WaypointsOnClosures, way_name: &str, end_nodes: &[&str]) {
    let nodes = t.closure_map.nodes.clone();
    test_utils::customize_live_traffic_data(
        &t.closure_map.config,
        |reader, header, index, current| {
            let closed = end_nodes
                .iter()
                .any(|end| is_edge_in_tile(reader, &nodes, header, index, way_name, end));
            set_live_speed(current, if closed { 0 } else { DEFAULT_SPEED });
        },
    );
}

fn closures_route(
    t: &WaypointsOnClosures,
    waypoints: &[&str],
    options: &[(&str, &str)],
) -> proto::Api {
    route(&t.closure_map, waypoints, options, &t.clean_reader)
}

#[test]
fn waypoints_on_closures_test_depart_point_at_closure() {
    let t = closures_fixture();
    let eta_margin = 0.01f32;

    // start from an edge that is closed in a one direction
    {
        close_edges(&t, "BC", &["C"]);

        let result = closures_route(&t, &["1", "A"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["BC", "AB"], "");
        gurka::assert::raw::expect_eta(&result, 7.0, eta_margin);
    }

    // start from an edge that is closed in a one direction
    {
        close_edges(&t, "BC", &["B"]);

        let result = closures_route(&t, &["1", "A"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["BC", "CD", "DA"], "");
        gurka::assert::raw::expect_eta(&result, 23.0, eta_margin);
    }

    // depart point at closed edge (ignore):
    // - closed edge should be ignored;
    // - depart point should be matched to the nearest node;
    {
        close_edges(&t, "BC", &["C", "B"]);

        let result = closures_route(&t, &["1", "A"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["AB"], "");
        gurka::assert::raw::expect_eta(&result, 5.0, eta_margin);
    }
}

#[test]
fn waypoints_on_closures_test_arrive_point_at_closure() {
    let t = closures_fixture();
    let eta_margin = 0.01f32;

    // end at edge that is closed in a one direction
    {
        close_edges(&t, "DA", &["A"]);

        let result = closures_route(&t, &["B", "2"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["AB", "DA"], "");
        gurka::assert::raw::expect_eta(&result, 7.0, eta_margin);
    }

    // end at edge that is closed in a one direction
    {
        close_edges(&t, "DA", &["D"]);

        let result = closures_route(&t, &["B", "2"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["BC", "CD", "DA"], "");
        gurka::assert::raw::expect_eta(&result, 23.0, eta_margin);
    }

    // arrive point at closed edge (ignore):
    // - closed edge should be ignored;
    // - arrive point should be matched to the nearest node;
    {
        close_edges(&t, "DA", &["A", "D"]);

        let result = closures_route(&t, &["B", "2"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["AB"], "");
        gurka::assert::raw::expect_eta(&result, 5.0, eta_margin);
    }
}

/// Closes BC in both directions, matching the edges over the whole tile set.
fn close_bc_both_directions(t: &WaypointsOnClosures) {
    let nodes = t.closure_map.nodes.clone();
    test_utils::customize_live_traffic_data(
        &t.closure_map.config,
        |reader, header, index, current| {
            let tile_id = GraphId::from_value(header.tile_id);
            let bc = find_edge(reader, &nodes, "BC", "C").0;
            let cb = find_edge(reader, &nodes, "BC", "B").0;
            let should_close = (bc.tile_base() == tile_id && bc.id() == index)
                || (cb.tile_base() == tile_id && cb.id() == index);
            set_live_speed(current, if should_close { 0 } else { DEFAULT_SPEED });
        },
    );
}

#[test]
fn waypoints_on_closures_test_ignore_depart_point_at_closure() {
    let t = closures_fixture();
    // the edge is not closed
    {
        let result = closures_route(&t, &["1", "A"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["BC", "AB"], "");
    }

    // the edge is closed in both directions
    {
        close_bc_both_directions(&t);

        let result = closures_route(&t, &["1", "A"], &[("/date_time/type", "0")]);
        gurka::assert::raw::expect_path(&result, &["AB"], "");
    }

    // the edge is closed in both directions but you say you dont care
    {
        close_bc_both_directions(&t);

        let result = closures_route(
            &t,
            &["1", "A"],
            &[
                ("/date_time/type", "0"),
                ("/costing_options/auto/ignore_closures", "1"),
            ],
        );
        gurka::assert::raw::expect_path(&result, &["BC", "AB"], "");
    }
}
