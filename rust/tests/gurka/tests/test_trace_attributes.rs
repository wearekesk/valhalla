//! Port of `test/gurka/test_trace_attributes.cc`.
#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use std::sync::{Mutex, MutexGuard};

use baldr::graphconstants::SpeedType;
use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use baldr::traffic_tile::UNKNOWN_TRAFFIC_SPEED_RAW;
use graph_reader::GraphReader;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{
    Map, NodeLayout, Nodes, Relations, buildtiles, do_action_waypoints, find_edge_by_nodes,
};
use midgard::pointll::PointLL;
use prost::Message;
use proto::options::Action;
use serde_json::Value;

/// Several tests share a work dir.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(
    ascii_map: &str,
    gridsize: f64,
    ways: &gurka::Ways,
    nodes: &Nodes,
    dir: &str,
) -> (NodeLayout, Map) {
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(&layout, ways, nodes, &Relations::new(), dir);
    (layout, map)
}

fn trace(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(&str, &str)],
    stop_type: &str,
) -> String {
    let mut trace_json = String::new();
    do_action_waypoints(
        Action::TraceAttributes,
        map,
        waypoints,
        costing,
        options.iter().copied(),
        None,
        Some(&mut trace_json),
        stop_type,
        None,
    );
    trace_json
}

fn trace_doc(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(&str, &str)],
    stop_type: &str,
) -> Value {
    serde_json::from_str(&trace(map, waypoints, costing, options, stop_type)).expect("json")
}

fn edges(result: &Value) -> &Vec<Value> {
    result["edges"].as_array().expect("edges")
}

fn has(v: &Value, key: &str) -> bool {
    v.get(key).is_some()
}

/*************************************************************/
#[test]
fn standalone_sac_scale_attributes() {
    let _g = lock();
    let ascii_map = r"
      1
    A---2B-3-4C
              |
              |5
              D
         ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "track", "sac_scale" => "hiking"},
        "BC" => {"highway" => "track", "sac_scale" => "alpine_hiking"},
        "CD" => {"highway" => "track"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/sac_scale_attributes",
    );

    let result = trace_doc(
        &map,
        &["1", "2", "3", "4", "5"],
        "pedestrian",
        &[("/costing_options/pedestrian/max_hiking_difficulty", "5")],
        "via",
    );
    let edges = edges(&result);
    assert_eq!(edges.len(), 3);

    assert!(has(&edges[0], "sac_scale"));
    assert_eq!(edges[0]["sac_scale"].as_i64(), Some(1));
    assert!(has(&edges[1], "sac_scale"));
    assert_eq!(edges[1]["sac_scale"].as_i64(), Some(4));
    assert!(has(&edges[2], "sac_scale"));
    assert_eq!(edges[2]["sac_scale"].as_i64(), Some(0));
}

#[test]
fn standalone_shoulder_attributes() {
    let _g = lock();
    let ascii_map = r"
      1
    A---2B-3-4C";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "shoulder" => "both"},
        "BC" => {"highway" => "primary"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/shoulder_attributes",
    );

    let result = trace_doc(&map, &["1", "2", "3", "4"], "bicycle", &[], "via");
    let edges = edges(&result);
    assert_eq!(edges.len(), 2);
    assert!(has(&edges[0], "shoulder"));
    assert_eq!(edges[0]["shoulder"].as_bool(), Some(true));
    assert!(has(&edges[1], "shoulder"));
    assert_eq!(edges[1]["shoulder"].as_bool(), Some(false));
}

#[test]
fn standalone_interpolated_points() {
    let _g = lock();
    let ascii_map = r"
         3
    A--12B4--56C";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "secondary"},
    };
    let (_, map) = build(
        ascii_map,
        2.0,
        &ways,
        &Nodes::new(),
        "test/data/shoulder_attributes",
    );

    let result_doc = trace_doc(&map, &["1", "2", "3", "4", "5", "6"], "bicycle", &[], "via");

    // confirm one of the interpolated points has the right edge index
    let matched = result_doc["matched_points"]
        .as_array()
        .expect("matched_points");
    assert_eq!(matched.len(), 6);
    assert_eq!(edges(&result_doc).len(), 2);

    // we have all the right points set as interpolated & matched
    for (kind, wps) in [("matched", [0, 4, 5]), ("interpolated", [1, 2, 3])] {
        for wp in wps {
            assert_eq!(matched[wp]["type"].as_str(), Some(kind));
        }
    }

    // make sure the relation of points to edge is correct
    assert_eq!(matched[0]["edge_index"].as_i64(), Some(0));
    assert_eq!(matched[1]["edge_index"].as_i64(), Some(0));

    // since WP 3 projects on the last edge, it should have distance_along_edge = 0
    assert_eq!(matched[2]["edge_index"].as_i64(), Some(1));
    assert_eq!(
        matched[2]["distance_along_edge"].as_f64().map(|f| f as f32),
        Some(0.0)
    );

    assert_eq!(matched[3]["edge_index"].as_i64(), Some(1));
    assert_eq!(matched[4]["edge_index"].as_i64(), Some(1));
    assert_eq!(matched[5]["edge_index"].as_i64(), Some(1));
}

#[test]
fn standalone_retrieve_node_traffic_signal() {
    let _g = lock();
    let ascii_map = r"
    A---B---C
        |
        D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "primary"},
    };
    let nodes = gurka::nodes! { "B" => {"highway" => "traffic_signals"} };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &nodes,
        "test/data/traffic_signal_node_attributes",
    );

    let result = trace_doc(&map, &["A", "B", "C"], "auto", &[], "via");
    let edges = edges(&result);
    assert_eq!(edges.len(), 2);

    assert!(has(&edges[0]["end_node"], "traffic_signal"));
    assert_eq!(edges[0]["end_node"]["traffic_signal"].as_bool(), Some(true));

    assert!(has(&edges[1]["end_node"], "traffic_signal"));
    assert_eq!(
        edges[1]["end_node"]["traffic_signal"].as_bool(),
        Some(false)
    );
}

#[test]
fn standalone_node_stop_impact() {
    let _g = lock();
    let ascii_map = r"
    A---B---C
        |
    E---D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
    };
    let (layout, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/stop_impact_node_attributes",
    );

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let (_, ab) = find_edge_by_nodes(&reader, &layout, "A", "B");
    let (_, bd) = find_edge_by_nodes(&reader, &layout, "B", "D");
    let (_, de) = find_edge_by_nodes(&reader, &layout, "D", "E");

    // off by default
    let result = trace_doc(&map, &["A", "B", "D", "E"], "auto", &[], "break");
    let edges_v = edges(&result);
    assert_eq!(edges_v.len(), 3);
    for edge in edges_v {
        assert!(!has(&edge["end_node"], "stop_impact"));
    }

    let result = trace_doc(
        &map,
        &["A", "B", "D", "E"],
        "auto",
        &[
            ("/filters/action", "include"),
            ("/filters/attributes/0", "node.stop_impact"),
        ],
        "break",
    );
    let edges = edges(&result);
    assert_eq!(edges.len(), 3);

    assert!(has(&edges[0]["end_node"], "stop_impact"));
    assert_eq!(
        edges[0]["end_node"]["stop_impact"].as_u64(),
        Some(u64::from(bd.stopimpact(ab.opp_local_idx())))
    );
    assert!(has(&edges[1]["end_node"], "stop_impact"));
    assert_eq!(
        edges[1]["end_node"]["stop_impact"].as_u64(),
        Some(u64::from(de.stopimpact(bd.opp_local_idx())))
    );
    assert_ne!(
        edges[0]["end_node"]["stop_impact"].as_u64(),
        edges[1]["end_node"]["stop_impact"].as_u64()
    );

    // no outgoing edge at the last node
    assert!(!has(&edges[2]["end_node"], "stop_impact"));
}

#[test]
fn standalone_speed_types() {
    let _g = lock();
    let ascii_map = r"
    A---B---C
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary", "maxspeed" => "60"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/speed_types",
    );

    let result = trace_doc(&map, &["A", "B", "C"], "auto", &[], "via");
    let edges = edges(&result);
    assert_eq!(edges.len(), 2);

    assert_eq!(
        edges[0]["speed_type"].as_str(),
        Some(SpeedType::Classified.as_str())
    );
    assert_eq!(
        edges[1]["speed_type"].as_str(),
        Some(SpeedType::Tagged.as_str())
    );
}

#[test]
fn standalone_additional_speed_attributes() {
    let _g = lock();
    // set all speeds in kph
    let current: u32 = 20;
    let constrained: u32 = 40;
    let free: u32 = 100;
    let predicted: u32 = 10;
    let base: u32 = 60;

    let ascii_map = r"
    A---B---C
  ";

    let base_str = base.to_string();
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary", "maxspeed" => base_str},
    };

    // gridsize 2500 = 10km length per edge
    let (_, mut map) = build(
        ascii_map,
        2500.0,
        &ways,
        &Nodes::new(),
        "test/data/speed_attributes",
    );
    map.config
        .put(
            "mjolnir.traffic_extract",
            test_utils::resolve("test/data/speed_attributes/traffic.tar").as_str(),
        )
        .unwrap();

    // add live traffic
    test_utils::build_live_traffic_data_default(&map.config);
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
        traffic_speed.set_overall_encoded_speed(current >> 1);
        traffic_speed.set_encoded_speed1(current >> 1);
        traffic_speed.set_breakpoint1(255);
    });
    // set all historical speed buckets to 10 to simulate uniform historical traffic speeds for testing.
    test_utils::customize_historical_traffic(&map.config, |e| {
        e.set_constrained_flow_speed(constrained);
        e.set_free_flow_speed(free);

        // speeds for every 5 min bucket of the week
        Some([predicted as f32; K_BUCKETS_PER_WEEK as usize])
    });

    let result = trace_doc(
        &map,
        &["A", "B", "C"],
        "auto",
        &[
            ("/shape_match", "edge_walk"),
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
            ("/costing_options/auto/speed_types/0", "current"),
            ("/costing_options/auto/speed_types/1", "predicted"),
            ("/trace_options/breakage_distance", "10000"),
        ],
        "via",
    );
    let edges_v = edges(&result);
    assert_eq!(edges_v.len(), 2);
    let int = |v: &Value| v.as_i64().expect("int");
    let (current, constrained, free, predicted, base) = (
        i64::from(current),
        i64::from(constrained),
        i64::from(free),
        i64::from(predicted),
        i64::from(base),
    );

    let nf = &edges_v[0]["speeds_non_faded"];
    assert_eq!(int(&nf["current_flow"]), current);
    assert_eq!(int(&nf["constrained_flow"]), constrained);
    assert_eq!(int(&nf["free_flow"]), free);
    assert_eq!(int(&nf["predicted_flow"]), predicted);
    // speed is 75 because its inferred by the primary road class
    assert_eq!(int(&nf["no_flow"]), 75);

    let f = &edges_v[0]["speeds_faded"];
    assert_eq!(int(&f["current_flow"]), current);
    assert_eq!(int(&f["constrained_flow"]), current);
    assert_eq!(int(&f["free_flow"]), current);
    assert_eq!(int(&f["predicted_flow"]), current);
    assert_eq!(int(&f["no_flow"]), current);

    let nf = &edges_v[1]["speeds_non_faded"];
    assert_eq!(int(&nf["current_flow"]), current);
    assert_eq!(int(&nf["constrained_flow"]), constrained);
    assert_eq!(int(&nf["free_flow"]), free);
    assert_eq!(int(&nf["predicted_flow"]), predicted);
    assert_eq!(int(&nf["no_flow"]), base);

    // current_flow fades to predicted flow because its next up from the speed types in the request
    let multiplier = 480.0f32 / 3600.0;
    let multiplier_inverse = 1.0f32 - multiplier;
    let near = |actual: &Value, other: i64| {
        let expected = current as f32 * multiplier_inverse + other as f32 * multiplier;
        let actual = int(actual) as f32;
        assert!((actual - expected).abs() <= 1.0, "{actual} vs {expected}");
    };
    let f = &edges_v[1]["speeds_faded"];
    near(&f["current_flow"], predicted);
    near(&f["constrained_flow"], constrained);
    near(&f["free_flow"], free);
    near(&f["predicted_flow"], predicted);
    near(&f["no_flow"], base);

    let result = trace_doc(
        &map,
        &["A", "B", "C"],
        "auto",
        &[
            ("/shape_match", "edge_walk"),
            ("/date_time/type", "1"),
            ("/date_time/value", "2025-06-27T08:00"),
            ("/trace_options/breakage_distance", "10000"),
        ],
        "via",
    );
    for edge in edges(&result) {
        assert!(!has(edge, "speeds_faded"));
        let nf = &edge["speeds_non_faded"];
        assert!(has(nf, "current_flow"));
        assert!(has(nf, "predicted_flow"));
        assert!(has(nf, "constrained_flow"));
        assert!(has(nf, "free_flow"));
        assert!(has(nf, "no_flow"));
    }

    let result = trace_doc(
        &map,
        &["A", "B", "C"],
        "auto",
        &[
            ("/shape_match", "edge_walk"),
            ("/trace_options/breakage_distance", "10000"),
        ],
        "via",
    );
    for edge in edges(&result) {
        assert!(!has(edge, "speeds_faded"));
        let nf = &edge["speeds_non_faded"];
        assert!(!has(nf, "predicted_flow"));
        assert!(has(nf, "current_flow"));
        assert!(has(nf, "constrained_flow"));
        assert!(has(nf, "free_flow"));
        assert!(has(nf, "no_flow"));
    }

    // reset historical traffic
    test_utils::customize_historical_traffic(&map.config, |e| {
        e.set_constrained_flow_speed(0);
        e.set_free_flow_speed(0);
        None
    });
    // invalidate traffic speed
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
        traffic_speed.set_overall_encoded_speed(UNKNOWN_TRAFFIC_SPEED_RAW);
        traffic_speed.set_encoded_speed1(UNKNOWN_TRAFFIC_SPEED_RAW);
        traffic_speed.set_breakpoint1(0);
    });

    // this request should not have current, predicted, constrained nor free flows
    let result = trace_doc(
        &map,
        &["A", "B", "C"],
        "auto",
        &[
            ("/shape_match", "edge_walk"),
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
            ("/trace_options/breakage_distance", "10000"),
        ],
        "via",
    );
    for edge in edges(&result) {
        // no faded speeds because edges don't have traffic speed anymore
        assert!(!has(edge, "speeds_faded"));
        let nf = &edge["speeds_non_faded"];
        assert!(!has(nf, "current_flow"));
        assert!(!has(nf, "predicted_flow"));
        assert!(!has(nf, "constrained_flow"));
        assert!(!has(nf, "free_flow"));
    }
}

#[test]
fn standalone_retrieve_edge_traffic_signal() {
    let _g = lock();
    let ascii_map = r"
    A--B--C--D
  ";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };
    let nodes = gurka::nodes! {
        "B" => {"highway" => "traffic_signals", "traffic_signals:direction" => "forward"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &nodes,
        "test/data/traffic_signal_edge_attributes",
    );

    let result = trace_doc(&map, &["A", "B", "C", "D"], "auto", &[], "via");
    let edges = edges(&result);
    assert_eq!(edges.len(), 2);

    assert!(has(&edges[0], "traffic_signal"));
    assert_eq!(edges[0]["traffic_signal"].as_bool(), Some(true));

    assert!(has(&edges[1], "traffic_signal"));
    assert_eq!(edges[1]["traffic_signal"].as_bool(), Some(false));
}

#[test]
fn standalone_via_ferrata_no_sac_scale() {
    let _g = lock();
    let ascii_map = r"
    A--B--C
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "via_ferrata"},
        "BC" => {"highway" => "via_ferrata"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/sac_scale_attributes",
    );

    let result = trace_doc(
        &map,
        &["A", "B", "C"],
        "pedestrian",
        &[("/costing_options/pedestrian/max_hiking_difficulty", "6")],
        "via",
    );
    let edges = edges(&result);
    assert_eq!(edges.len(), 2);

    assert!(has(&edges[0], "sac_scale"));
    assert_eq!(edges[0]["sac_scale"].as_i64(), Some(6));
    assert!(has(&edges[1], "sac_scale"));
    assert_eq!(edges[1]["sac_scale"].as_i64(), Some(6));
}

#[test]
fn standalone_begin_shape_index_at_discontinuity() {
    let _g = lock();
    // Two not connected edges. 1245 should match both with a discontinuity between 2 and 3.
    let ascii_map = r"
                   D
                  /
    A--1--B--2---C
           F---3--G--4--H
          /
         E
  ";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "primary"},
        "EFGH" => {"highway" => "primary"},
    };
    let (layout, map) = build(
        ascii_map,
        100.0,
        &ways,
        &Nodes::new(),
        "test/data/trace_discontinuity",
    );

    let result: Result<Value, _> = serde_json::from_str(&trace(
        &map,
        &["1", "2", "3", "4"],
        "auto",
        &[("/shape_match", "map_snap")],
        "via",
    ));
    assert!(result.is_ok(), "Failed to parse trace_attributes response");
    let result = result.unwrap_or_default();
    assert!(has(&result, "edges"));
    assert!(has(&result, "shape"));
    assert!(has(&result, "matched_points"));

    let edges = edges(&result);
    assert_eq!(edges.len(), 2, "Expected 2 edges: ABCD, EFGH");
    assert_eq!(edges[0]["names"][0].as_str(), Some("ABCD"));
    assert_eq!(edges[1]["names"][0].as_str(), Some("EFGH"));

    assert_eq!(result["matched_points"].as_array().map(Vec::len), Some(4));

    let abcd_end_idx = edges[0]["end_shape_index"]
        .as_u64()
        .expect("end_shape_index");
    let efgh_begin_idx = edges[1]["begin_shape_index"]
        .as_u64()
        .expect("begin_shape_index");
    assert_eq!(
        abcd_end_idx + 1,
        efgh_begin_idx,
        "Discontinuity between BC and DE along the shape"
    );

    // Both edges are trimmed to the matched segments:
    let expected_shape: Vec<PointLL> = to_lls(&layout, &["1", "B", "2", "3", "G", "4"]);
    assert_eq!(
        result["shape"].as_str(),
        Some(midgard::encoded::encode_default(&expected_shape).as_str())
    );
}

#[test]
fn standalone_trivial_single_edge_route_match() {
    let _g = lock();
    let ascii_map = r"
    A---1----2---B---C
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "name" => "Main St"},
        "BC" => {"highway" => "primary", "name" => "Main St"},
    };
    let (_, map) = build(
        ascii_map,
        100.0,
        &ways,
        &Nodes::new(),
        "test/data/trivial_single_edge_route_match",
    );

    let result = trace_doc(
        &map,
        &["1", "2"],
        "auto",
        &[("/shape_match", "edge_walk")],
        "via",
    );
    assert!(has(&result, "edges"));
    assert_eq!(edges(&result).len(), 1);
    assert_eq!(result["edges"][0]["names"][0].as_str(), Some("Main St"));
}

#[test]
fn standalone_pbf_out() {
    let _g = lock();
    let ascii_map = r"
      1     2
    A----B------C------D
                  3   4
  ";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };
    let nodes = gurka::nodes! {
        "B" => {"highway" => "traffic_signals", "traffic_signals:direction" => "forward"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &nodes,
        "test/data/trace_attributes_pbf",
    );

    // the pbf response is not utf-8, so the actor is called directly for its bytes
    let opts = [
        ("/format", "pbf"),
        ("/filters/action", "include"),
        ("/filters/attributes/0", "matched.distance_from_trace_point"),
    ];
    let request = build_valhalla_request(
        &["shape"],
        &[to_lls(&map.nodes, &["1", "2", "3", "4"])],
        "auto",
        opts,
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let bytes = actor
        .trace_attributes(&request, None, None)
        .unwrap_or_else(|e| panic!("{e:?}"));

    let response = proto::Api::decode(&bytes[..]);
    assert!(response.is_ok());
    let response = response.unwrap_or_default();

    assert!(response.trip.is_some());
    let trip = response.trip.unwrap_or_default();
    assert_eq!(trip.routes.len(), 1);
    assert_eq!(trip.routes[0].matched_points.len(), 4);
    for it in &trip.routes[0].matched_points {
        use proto::trip_route::matched_point::HasDistanceFromTracePoint;
        assert!(it.has_distance_from_trace_point.is_some());
        let d = match it.has_distance_from_trace_point {
            Some(HasDistanceFromTracePoint::DistanceFromTracePoint(d)) => d,
            None => 0.0,
        };
        assert!((d - 10.0).abs() <= 0.5, "{d}");
    }
}

#[test]
fn standalone_backward_trace_on_oneway_edge() {
    let _g = lock();
    let ascii_map = r"
    D
    |
    0
    |
    A--1--2-----------3--4--B
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "oneway" => "yes"},
        "DA" => {"highway" => "residential"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/backward_trace_oneway",
    );

    let opts = [("/elevation_interval", "30")];

    // Single edge backwards trace
    for (trace_pts, expected_edges, description) in [
        (
            vec!["3", "4", "1", "2"],
            2,
            "forward then backward: 3->4->1->2",
        ),
        (
            vec!["1", "3", "2", "4"],
            2,
            "backward middle step: 1->3->2->4",
        ),
        // Last pair does not form a trace
        (
            vec!["2", "4", "3", "1"],
            1,
            "forward then backward (shifted): 2->4->3->1",
        ),
    ] {
        let result = trace_doc(&map, &trace_pts, "auto", &opts, "break");
        assert!(has(&result, "edges"), "{description}");
        let edges = edges(&result);
        assert_eq!(edges.len(), expected_edges, "{description}");
        for edge in edges {
            assert_eq!(edge["names"][0].as_str(), Some("AB"), "{description}");
            assert!(
                edge["source_percent_along"].as_f64().unwrap() as f32
                    <= edge["target_percent_along"].as_f64().unwrap() as f32,
                "{description}"
            );
        }
    }

    // Multi edge backwards trace
    for (trace_pts, expected_edges, description) in [
        (
            vec!["0", "3", "4", "1", "2"],
            3,
            "forward then backward: 3->4->1->2",
        ),
        (
            vec!["0", "1", "3", "2", "4"],
            3,
            "backward middle step: 1->3->2->4",
        ),
        // Last pair does not form a trace
        (
            vec!["0", "2", "4", "3", "1"],
            2,
            "forward then backward (shifted): 2->4->3->1",
        ),
    ] {
        let result = trace_doc(&map, &trace_pts, "auto", &opts, "break");
        assert!(has(&result, "edges"), "{description}");
        let edges = edges(&result);
        assert_eq!(edges.len(), expected_edges, "{description}");
        assert_eq!(edges[0]["names"][0].as_str(), Some("DA"), "{description}");

        let get_src = |edge: &Value| {
            edge.get("source_percent_along")
                .map_or(0.0, |v| v.as_f64().unwrap() as f32)
        };
        let get_tgt = |edge: &Value| {
            edge.get("target_percent_along")
                .map_or(1.0, |v| v.as_f64().unwrap() as f32)
        };
        for edge in &edges[1..] {
            assert_eq!(edge["names"][0].as_str(), Some("AB"), "{description}");
            assert!(get_src(edge) <= get_tgt(edge), "{description}");
        }
    }

    // Fully reversed on a one-way edge - Meili can't route any consecutive pair
    let request = build_valhalla_request(
        &["shape"],
        &[to_lls(&map.nodes, &["4", "3", "2", "1"])],
        "auto",
        opts,
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    assert!(actor.trace_attributes(&request, None, None).is_err());
}

#[test]
fn standalone_duplicate_trace_points_edge_index() {
    let _g = lock();
    let ascii_map = r"
    A--1--B--2--C
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
    };
    let (_, map) = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/duplicate_trace_points",
    );

    let result = trace_doc(&map, &["1", "1", "1", "2"], "auto", &[], "");

    assert_eq!(edges(&result).len(), 2);

    // the duplicates are interpolated onto AB, only the last point is matched onto BC
    let mut edge_indexes = Vec::new();
    for point in result["matched_points"].as_array().expect("matched_points") {
        assert!(has(point, "edge_index"));
        edge_indexes.push(point["edge_index"].as_u64().unwrap());
    }
    assert_eq!(edge_indexes, vec![0, 0, 0, 1]);
}
