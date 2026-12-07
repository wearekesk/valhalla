//! Port of `test/gurka/test_linear_feature_factors.cc`.

#![allow(
    clippy::float_cmp,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::if_same_then_else,
    clippy::doc_markdown
)]

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use baldr::{GraphId, K_ALLOW_ALL};
use graph_reader::GraphReader;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, NodeLayout, Nodes, Relations, buildtiles_with, find_edge_by_nodes};
use loki::worker::{LokiDeps, LokiWorker};
use midgard::pointll::PointLL;
use proto::options::Action;
use proto::{Api, CostFactorEdge};
use thor::dijkstras::DijkstrasReach;
use thor::route_matcher::ThorRouteMatcher;
use thor::worker::ThorWorker;

fn encode_shape(nodes: &[&str], layout: &NodeLayout) -> String {
    let shape: Vec<PointLL> = nodes.iter().map(|n| layout[*n]).collect();
    midgard::encoded::encode(&shape, 1_000_000)
}

fn get_shortcut(
    reader: &GraphReader,
    nodes: &NodeLayout,
    begin_node: &str,
    end_node: &str,
) -> GraphId {
    let e = find_edge_by_nodes(reader, nodes, begin_node, end_node);
    reader.get_shortcut(e.0)
}

fn check_cost_factor_edge(
    edges: &[CostFactorEdge],
    begin_node: &str,
    end_node: &str,
    reader: &GraphReader,
    nodes: &NodeLayout,
    expected_factor: f64,
    expected_start: f64,
    expected_end: f64,
    shortcut: bool,
) {
    let e = if shortcut {
        get_shortcut(reader, nodes, begin_node, end_node)
    } else {
        find_edge_by_nodes(reader, nodes, begin_node, end_node).0
    };

    for cfe in edges {
        if u64::from(e) == cfe.id {
            assert!(
                (expected_factor - cfe.factor).abs() <= 0.001,
                "Check failed for {begin_node}{end_node}: {} != {expected_factor}",
                cfe.factor
            );
            assert!(
                (expected_start - cfe.start).abs() <= 0.001,
                "{} != {expected_start}",
                cfe.start
            );
            assert!(
                (expected_end - cfe.end).abs() <= 0.001,
                "{} != {expected_end}",
                cfe.end
            );
            return;
        }
    }

    panic!(
        "{} not found: {begin_node}{end_node}",
        if shortcut { "Shortcut " } else { "Edge " }
    );
}

fn reader(map: &Map) -> Arc<GraphReader> {
    Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap())
}

/// `loki_worker_t(config)`, wired like the actor wires it.
fn loki_worker(config: &config::Config) -> LokiWorker {
    let reader = Arc::new(GraphReader::new(&config.get_child("mjolnir").unwrap()).unwrap());
    let deps = LokiDeps::from_config(config, &reader, Some(Arc::new(ThorRouteMatcher)));
    let mut loki = LokiWorker::new(config, reader, deps).unwrap();
    // loki::Reach is a thor::Dijkstras
    loki.search_mut()
        .reach_mut()
        .set_exact_expansion(Some(Box::new(DijkstrasReach::new(config))));
    loki
}

/// `thor_worker_t(config)`.
fn thor_worker(config: &config::Config) -> ThorWorker {
    ThorWorker::new(config, None).unwrap()
}

fn parse_api(json: &str, action: Action) -> Api {
    let mut request = Api::default();
    worker::parse_api(json, action, &mut request).unwrap();
    request
}

fn options(request: &Api) -> &proto::Options {
    request.options.as_ref().unwrap()
}

fn cost_factor_edges(request: &Api) -> Vec<CostFactorEdge> {
    let options = options(request);
    match &options.costings[&options.costing_type].has_options {
        Some(proto::costing::HasOptions::Options(o)) => o.cost_factor_edges.clone(),
        None => Vec::new(),
    }
}

fn distances(request: &Api) -> &[u32] {
    request.matrix.as_ref().map_or(&[], |m| &m.distances)
}

fn matrix_algorithm(request: &Api) -> proto::matrix::Algorithm {
    request.matrix.as_ref().unwrap().algorithm()
}

/// `gurka::do_action(action, map, request_json)`, returning the error the C++ version throws.
fn try_do_action(action: Action, map: &Map, request_json: &str) -> Result<Api, worker::Error> {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = Api::default();
    actor
        .action(action, request_json, None, Some(&mut api))
        .map(|_| api)
}

fn format_coordinates(map: &Map, waypoints: &[&str]) -> String {
    let mut writer = json::writer::WriterWrapper::new(4096);
    writer.set_precision(6);
    writer.start_array();
    for c in waypoints {
        writer.start_array();
        writer.value(&map.nodes[*c].lng());
        writer.value(&map.nodes[*c].lat());
        writer.end_array();
    }
    writer.end_array();
    writer.get_buffer().to_owned()
}

fn route_request(map: &Map, from: &str, to: &str, linear_cost_factors: &str) -> String {
    format!(
        r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    "linear_cost_factors": [
      {linear_cost_factors}
    ],
    "costing": "auto"
  }}
  "#,
        map.nodes[from].lng(),
        map.nodes[from].lat(),
        map.nodes[to].lng(),
        map.nodes[to].lat(),
    )
}

fn linear_feature_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
          I----J   M--N------7--O
          |    |   |             \
     G-8--H    K---L    Q--------9P
    /          |        |
    |          |        |
    A=====3====B========C=======D====2E=====F
    |          |                      |      \
    |          0                      Z-------b
    |          |                      |
    |          R--------S             5
    |                  /              |
    |                 /               |
    a----4----U------T-------1--------Y
              |                       |
              |                       |
              V---W---6---------------X
  ";

        let ways = gurka::ways! {
            // A-F is a motorway and should form a single shortcut
            "AB" => {"highway" => "motorway", "name" => "A2"},
            "BC" => {"highway" => "motorway", "name" => "A2"},
            "CD" => {"highway" => "motorway", "name" => "A2"},
            "DE" => {"highway" => "motorway", "name" => "A2"},
            "EF" => {"highway" => "motorway", "name" => "A2"},

            // should also form a shortcut
            "AG" => {"highway" => "secondary", "name" => "Pretty Important Rd"},
            "GH" => {"highway" => "secondary", "name" => "Pretty Important Rd"},

            "HI" => {"highway" => "living_street"},
            "IJ" => {"highway" => "living_street"},
            "JK" => {"highway" => "living_street"},

            "KB" => {"highway" => "secondary"},
            "KL" => {"highway" => "tertiary"},
            "LM" => {"highway" => "tertiary"},
            "MN" => {"highway" => "tertiary"},
            "NO" => {"highway" => "tertiary"},
            "OP" => {"highway" => "tertiary"},

            "PQ" => {"highway" => "secondary"},
            "QC" => {"highway" => "secondary"},

            "Aa" => {"highway" => "secondary", "name" => "Relevant Ave"},
            "aU" => {"highway" => "secondary", "name" => "Relevant Ave"},

            "UV" => {"highway" => "secondary"},
            "UT" => {"highway" => "secondary"},
            "TY" => {"highway" => "secondary"},
            "TS" => {"highway" => "secondary"},
            "SR" => {"highway" => "tertiary"},
            "RB" => {"highway" => "tertiary"},

            // these should not form any shortcuts
            "VW" => {"highway" => "secondary", "maxweight" => "16", "bicycle" => "no"},
            "WX" => {"highway" => "secondary"},
            "XY" => {"highway" => "secondary", "bicycle" => "no"},
            "YZ" => {"highway" => "secondary", "maxweight" => "18", "pedestrian" => "no"},
            "EZ" => {"highway" => "secondary"},
            "Zb" => {"highway" => "secondary", "bicycle" => "no"},
            "Fb" => {"highway" => "secondary"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/linear_feature_factors",
            [("service_limits.min_linear_cost_factor", "0.00001")],
        )
    })
}

/**
 * Simple case: one shape that starts and ends at a node
 * */
#[test]
fn linear_feature_test_simple_high_factor() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let json_str = route_request(
        map,
        "3",
        "2",
        &format!(
            r#"{{"shape": "{}", "factor": {}}}"#,
            encode_shape(&["A", "B", "C"], &map.nodes),
            "200"
        ),
    );

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert_eq!(options(&request).cost_factor_lines[0].cost_factor, 200.);
    assert_eq!(options(&request).cost_factor_lines[0].shape.len(), 3);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    // AB, BC and the shortcut they make up, twice (once for each range)
    assert_eq!(edges.len(), 4);

    let reader = reader(map);

    let ab = find_edge_by_nodes(&reader, &map.nodes, "A", "B").0;
    let bc = find_edge_by_nodes(&reader, &map.nodes, "B", "C").0;
    let shortcut = get_shortcut(&reader, &map.nodes, "A", "B");
    assert_ne!(shortcut, GraphId::INVALID);
    let near = |a: f64, b: f64| assert!((a - b).abs() <= 0.01, "{a} != {b}");
    for e in &edges {
        assert_eq!(e.factor, 200.);
        if e.id == u64::from(ab) {
            near(e.start, 0.);
            near(e.end, 1.);
        } else if e.id == u64::from(bc) {
            near(e.start, 0.);
            near(e.end, 1.);
        } else if e.id == u64::from(shortcut) {
            if e.start < 0.01 {
                near(e.end, 0.275);
            } else {
                near(e.start, 0.275);
                near(e.end, 0.5);
            }
        } else {
            panic!("Unexpected edge: {}", e.id);
        }
    }

    // finally check the route
    assert_eq!(
        request.trip.as_ref().unwrap().routes[0].legs[0].shape,
        encode_shape(&["3", "A", "a", "U", "T", "Y", "Z", "E", "2"], &map.nodes)
    );
}

/**
 * Similar as above but use a low factor
 * */
#[test]
fn linear_feature_test_simple_low_factor() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let json_str = route_request(
        map,
        "4",
        "1",
        &format!(
            r#"{{"shape": "{}", "factor": {}}}"#,
            encode_shape(&["U", "V", "W", "X", "Y"], &map.nodes),
            "0.01"
        ),
    );

    eprintln!("Valhalla request is: \n{json_str}");

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert_eq!(
        options(&request).cost_factor_lines[0].cost_factor,
        f64::from(0.01f32)
    );
    assert_eq!(options(&request).cost_factor_lines[0].shape.len(), 5);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    assert_eq!(edges.len(), 4);

    let reader = reader(map);

    let f = f64::from(0.01f32);
    check_cost_factor_edge(&edges, "U", "V", &reader, &map.nodes, f, 0., 1., false);
    check_cost_factor_edge(&edges, "V", "W", &reader, &map.nodes, f, 0., 1., false);
    check_cost_factor_edge(&edges, "W", "X", &reader, &map.nodes, f, 0., 1., false);
    check_cost_factor_edge(&edges, "X", "Y", &reader, &map.nodes, f, 0., 1., false);

    // make sure there is no shortcut here
    let shortcut = get_shortcut(&reader, &map.nodes, "U", "V");
    assert!(!shortcut.is_valid());
    // finally check the route
    gurka::assert::raw::expect_path(
        &request,
        &["Relevant Ave", "UV", "VW", "WX", "XY", "TY"],
        "",
    );
}

#[test]
fn linear_feature_test_partial_edges_shape() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let json_str = route_request(
        map,
        "T",
        "Z",
        &format!(
            r#"{{"shape": "{}", "factor": {}}}"#,
            encode_shape(&["1", "Y", "5"], &map.nodes),
            "100"
        ),
    );

    eprintln!("Valhalla request is: \n{json_str}");

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert!((options(&request).cost_factor_lines[0].cost_factor - 100.).abs() <= 0.01);
    assert_eq!(options(&request).cost_factor_lines[0].shape.len(), 3);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    assert_eq!(edges.len(), 2);

    let reader = reader(map);

    check_cost_factor_edge(
        &edges, "T", "Y", &reader, &map.nodes, 100., 0.4706, 1., false,
    );
    check_cost_factor_edge(&edges, "Y", "Z", &reader, &map.nodes, 100., 0., 0.6, false);

    // finally check the route
    gurka::assert::raw::expect_path(&request, &["TS", "SR", "RB", "A2", "A2", "A2", "EZ"], "");
}

#[test]
fn linear_feature_test_allow_access_restriction() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let json_str = format!(
        r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    "linear_cost_factors": [
      {{"shape": "{}", "allow_types": [{}]}}
    ],
    "costing": "auto",
    "costing_options": {{
      "auto": {{
        "weight": 20
      }}
    }}
  }}
  "#,
        map.nodes["4"].lng(),
        map.nodes["4"].lat(),
        map.nodes["6"].lng(),
        map.nodes["6"].lat(),
        encode_shape(&["V", "W"], &map.nodes),
        "\"all\""
    );

    eprintln!("Valhalla request is: \n{json_str}");

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert!((options(&request).cost_factor_lines[0].cost_factor - 1.).abs() <= 0.01);
    assert_eq!(
        options(&request).cost_factor_lines[0].allow_types,
        K_ALLOW_ALL
    );
    assert_eq!(options(&request).cost_factor_lines[0].shape.len(), 2);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    assert_eq!(edges.len(), 1);

    let reader = reader(map);

    let mut found = false;
    for cfe in &edges {
        let e = find_edge_by_nodes(&reader, &map.nodes, "V", "W");
        if u64::from(e.0) == cfe.id {
            assert_eq!(cfe.allow_types, K_ALLOW_ALL);
            assert!((cfe.factor - 1.).abs() <= 0.01);
            found = true;
            break;
        }
    }
    assert!(found);

    // finally check the route
    gurka::assert::raw::expect_path(&request, &["Relevant Ave", "UV", "VW", "WX"], "");
}

/**
 * Test multiple shapes, sent as GeoJSON
 */
#[test]
fn linear_feature_test_multi_shape_geojson() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let json_str = route_request(
        map,
        "E",
        "Z",
        &format!(
            r#"{{"type": "Feature", "geometry": {{"type": "LineString", "coordinates": {}}}, "properties": {{"factor": {}}}}},
      {{"type": "Feature", "geometry": {{"type": "LineString", "coordinates": {}}}, "properties": {{"factor": {}}}}}"#,
            format_coordinates(map, &["2", "E", "Z", "5"]),
            "100",
            format_coordinates(map, &["F", "b"]),
            "0.1"
        ),
    );

    eprintln!("Valhalla request is: \n{json_str}");

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    let lines = &options(&request).cost_factor_lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].cost_factor, 100.);
    assert_eq!(lines[0].shape.len(), 4);
    assert_eq!(lines[1].cost_factor, f64::from(0.1f32));
    assert_eq!(lines[1].shape.len(), 2);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    assert_eq!(edges.len(), 5);

    let reader = reader(map);

    check_cost_factor_edge(
        &edges,
        "F",
        "b",
        &reader,
        &map.nodes,
        f64::from(0.1f32),
        0.,
        1.,
        false,
    );
    check_cost_factor_edge(
        &edges, "D", "E", &reader, &map.nodes, 100., 0.82498, 0.85, true,
    );

    // finally check the route
    gurka::assert::raw::expect_path(&request, &["A2", "Fb", "Zb"], "");
}

fn matrix_request(map: &Map, factors: &str) -> String {
    format!(
        r#"
  {{
    "sources": [{{"lon": {:.6}, "lat": {:.6}}}],
    "targets": [{{"lon": {:.6}, "lat": {:.6}}}],
    {factors}
    "costing": "auto"
  }}
  "#,
        map.nodes["3"].lng(),
        map.nodes["3"].lat(),
        map.nodes["2"].lng(),
        map.nodes["2"].lat(),
    )
}

/**
 * The same shape as simple_high_factor, but for CostMatrix.
 * */
#[test]
fn linear_feature_test_matrix_high_factor() {
    let map = linear_feature_map();
    let factors = format!(
        r#""linear_cost_factors": [{{"shape": "{}", "factor": 200}}],"#,
        encode_shape(&["A", "B", "C"], &map.nodes)
    );

    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    // baseline: straight down the motorway
    let mut baseline = parse_api(&matrix_request(map, ""), Action::SourcesToTargets);
    loki_worker.matrix(&mut baseline).unwrap();
    loki_worker.cleanup();
    thor_worker.matrix(&mut baseline).unwrap();
    thor_worker.cleanup();
    assert_eq!(distances(&baseline).len(), 1);

    let mut request = parse_api(&matrix_request(map, &factors), Action::SourcesToTargets);
    loki_worker.matrix(&mut request).unwrap();
    loki_worker.cleanup();

    // the endpoints got correlated onto the lines without disturbing sources/targets
    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert_eq!(options(&request).cost_factor_lines[0].locations.len(), 2);
    assert_eq!(options(&request).sources.len(), 1);
    assert_eq!(options(&request).targets.len(), 1);

    thor_worker.matrix(&mut request).unwrap();
    let edges = cost_factor_edges(&request);

    let reader = reader(map);
    // AB, BC and the shortcut they make up, twice (once for each range)
    assert_eq!(edges.len(), 4);
    check_cost_factor_edge(&edges, "A", "B", &reader, &map.nodes, 200., 0., 1., false);
    check_cost_factor_edge(&edges, "B", "C", &reader, &map.nodes, 200., 0., 1., false);

    // avoiding the motorway makes for a longer path
    assert_eq!(distances(&request).len(), 1);
    assert!(distances(&request)[0] > distances(&baseline)[0]);
}

/**
 * Same, but through TimeDistanceMatrix
 * */
#[test]
fn linear_feature_test_matrix_timedistancematrix() {
    let map = linear_feature_map();
    let factors = format!(
        r#""linear_cost_factors": [{{"shape": "{}", "factor": 200}}],"#,
        encode_shape(&["A", "B", "C"], &map.nodes)
    );

    let mut config = map.config.clone();
    config
        .put("thor.source_to_target_algorithm", "timedistancematrix")
        .unwrap();
    let mut loki_worker = loki_worker(&config);
    let mut thor_worker = thor_worker(&config);

    let mut baseline = parse_api(&matrix_request(map, ""), Action::SourcesToTargets);
    loki_worker.matrix(&mut baseline).unwrap();
    loki_worker.cleanup();
    thor_worker.matrix(&mut baseline).unwrap();
    thor_worker.cleanup();
    assert_eq!(
        matrix_algorithm(&baseline),
        proto::matrix::Algorithm::TimeDistanceMatrix
    );

    let mut request = parse_api(&matrix_request(map, &factors), Action::SourcesToTargets);
    loki_worker.matrix(&mut request).unwrap();
    loki_worker.cleanup();
    thor_worker.matrix(&mut request).unwrap();

    assert_eq!(
        matrix_algorithm(&request),
        proto::matrix::Algorithm::TimeDistanceMatrix
    );
    assert_eq!(cost_factor_edges(&request).len(), 4);

    assert_eq!(distances(&request).len(), 1);
    assert!(distances(&request)[0] > distances(&baseline)[0]);
}

/**
 * /optimized_route runs a matrix too, so it resolves the lines through the same path.
 * */
#[test]
fn linear_feature_test_optimized_route() {
    let map = linear_feature_map();
    let json_str = format!(
        r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    "linear_cost_factors": [{{"shape": "{}", "factor": 200}}],
    "costing": "auto"
  }}
  "#,
        map.nodes["3"].lng(),
        map.nodes["3"].lat(),
        map.nodes["2"].lng(),
        map.nodes["2"].lat(),
        map.nodes["1"].lng(),
        map.nodes["1"].lat(),
        encode_shape(&["A", "B", "C"], &map.nodes)
    );

    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let mut request = parse_api(&json_str, Action::OptimizedRoute);
    loki_worker.matrix(&mut request).unwrap();
    loki_worker.cleanup();

    assert_eq!(options(&request).cost_factor_lines.len(), 1);
    assert_eq!(options(&request).cost_factor_lines[0].locations.len(), 2);
    assert_eq!(options(&request).sources.len(), 3);
    assert_eq!(options(&request).targets.len(), 3);

    thor_worker.optimized_route(&mut request).unwrap();
    assert_eq!(cost_factor_edges(&request).len(), 4);
}

// shape starts and ends within the default node snap tolerance of a node
#[test]
fn linear_feature_test_partial_edges_near_nodes() {
    let map = linear_feature_map();
    let mut loki_worker = loki_worker(&map.config);
    let mut thor_worker = thor_worker(&map.config);

    let b = map.nodes["B"];
    let c = map.nodes["C"];
    let d = map.nodes["D"];
    let start = 3. / b.distance(&c);
    let end = 1. - 3. / c.distance(&d);
    let shape = vec![
        b.point_along_segment(&c, start),
        c,
        c.point_along_segment(&d, end),
    ];

    let json_str = route_request(
        map,
        "3",
        "2",
        &format!(
            r#"{{"shape": "{}", "factor": {}}}"#,
            midgard::encoded::encode(&shape, 1_000_000),
            "10"
        ),
    );

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();
    loki_worker.cleanup();
    assert_eq!(options(&request).cost_factor_lines.len(), 1);

    thor_worker.route(&mut request).unwrap();
    let edges = cost_factor_edges(&request);
    // BC, CD and the shortcut entry for each
    assert_eq!(edges.len(), 4);

    let reader = reader(map);
    check_cost_factor_edge(&edges, "B", "C", &reader, &map.nodes, 10., start, 1., false);
    check_cost_factor_edge(&edges, "C", "D", &reader, &map.nodes, 10., 0., end, false);
}

#[test]
fn linear_feature_test_empty_shape() {
    let map = linear_feature_map();

    let json_str = route_request(
        map,
        "E",
        "Z",
        &format!(
            r#"{{"type": "Feature", "geometry": {{"type": "LineString", "coordinates": {}}}, "properties": {{"factor": {}}}}},
      {{"type": "Feature", "geometry": {{"type": "LineString", "coordinates": {}}}, "properties": {{"factor": {}}}}}"#,
            "",
            "100",
            format_coordinates(map, &["F", "b"]),
            "0.1"
        ),
    );

    eprintln!("Valhalla request is: \n{json_str}");

    assert!(try_do_action(Action::Route, map, &json_str).is_err());
}

// lines are correlated with a none costing, so they resolve onto edges the requested costing
// can't travel on
#[test]
fn linear_feature_none_costing() {
    let ascii_map = r"
    A----B----C
         |
         D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "BD" => {"highway" => "footway"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.);
    let map = gurka::buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/linear_feature_none_costing",
    );

    let json_str = format!(
        r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    "linear_cost_factors": [
      {{"shape": "{}", "factor": 200}}
    ],
    "costing": "auto"
  }}
  "#,
        map.nodes["A"].lng(),
        map.nodes["A"].lat(),
        map.nodes["C"].lng(),
        map.nodes["C"].lat(),
        encode_shape(&["B", "D"], &map.nodes)
    );

    let mut loki_worker = loki_worker(&map.config);

    let mut request = parse_api(&json_str, Action::Route);
    loki_worker.route(&mut request).unwrap();

    // loki resolved the line without disturbing the locations it has to correlate for the route
    assert_eq!(options(&request).locations.len(), 2);
    let edges = cost_factor_edges(&request);
    assert_eq!(edges.len(), 1);

    let reader = reader(&map);
    check_cost_factor_edge(&edges, "B", "D", &reader, &map.nodes, 200., 0., 1., false);
}

#[test]
fn linear_feature_allow_inaccessible_edge() {
    let ascii_map = r"
    A----B----C----D----E----F----G----H--I
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential", "motor_vehicle" => "no"},
        "HI" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.);
    let map = gurka::buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/linear_feature_allow",
    );

    let route = |linear_cost_factors: &str, request: &mut Api| -> Result<(), String> {
        let json_str = format!(
            r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    {linear_cost_factors}
    "costing": "auto"
  }}
  "#,
            map.nodes["A"].lng(),
            map.nodes["A"].lat(),
            map.nodes["I"].lng(),
            map.nodes["I"].lat(),
        );

        let mut loki_worker = loki_worker(&map.config);
        let mut thor_worker = thor_worker(&map.config);
        worker::parse_api(&json_str, Action::Route, request).map_err(|e| e.to_string())?;
        loki_worker.route(request).map_err(|e| e.to_string())?;
        loki_worker.cleanup();
        thor_worker.route(request).map_err(|e| e.to_string())
    };

    let mut without = Api::default();
    assert!(route("", &mut without).is_err());

    let mut with = Api::default();
    route(
        &format!(
            r#""linear_cost_factors": [{{"shape": "{}", "allow_types": ["all"]}}],"#,
            encode_shape(&["G", "H"], &map.nodes)
        ),
        &mut with,
    )
    .unwrap();

    let edges = cost_factor_edges(&with);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].allow_types, K_ALLOW_ALL);

    gurka::assert::raw::expect_path(&with, &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"], "");

    let mut with_types = Api::default();
    route(
        &format!(
            r#""linear_cost_factors": [{{"shape": "{}", "allow_types": ["all"]}}],"#,
            encode_shape(&["G", "H"], &map.nodes)
        ),
        &mut with_types,
    )
    .unwrap();

    let types_edges = cost_factor_edges(&with_types);
    assert_eq!(types_edges.len(), 1);
    assert_eq!(types_edges[0].allow_types, K_ALLOW_ALL);

    gurka::assert::raw::expect_path(
        &with_types,
        &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"],
        "",
    );
}

/**
 * Dijkstras has a raw access mask check to quickly bail disallowed candidates
 * only if there are no allowed linear edges
 * */
#[test]
fn linear_feature_allow_in_dijkstras() {
    let ascii_map = r"
    A----B----C----D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "motor_vehicle" => "no"},
        "CD" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.);
    let map = gurka::buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/linear_feature_allow_dijkstras",
    );

    let expand = |linear_cost_factors: &str| {
        let json_str = format!(
            r#"
  {{
    "locations": [{{"lon": {:.6}, "lat": {:.6}}}],
    "contours": [{{"time": 60}}],
    "action": "isochrone",
    "skip_opposites": true,
    {linear_cost_factors}
    "costing": "auto"
  }}
  "#,
            map.nodes["A"].lng(),
            map.nodes["A"].lat(),
        );
        gurka::do_action(Action::Expansion, &map, &json_str, None, None)
    };

    let geometries = |api: &Api| api.expansion.as_ref().map_or(0, |e| e.geometries.len());

    assert_eq!(geometries(&expand("")), 1);

    let with = expand(&format!(
        r#""linear_cost_factors": [{{"shape": "{}", "allow_types": ["all"]}}],"#,
        encode_shape(&["B", "C"], &map.nodes)
    ));
    assert_eq!(geometries(&with), 3);
}

// the tag that closes BC for the given costings
const ACCESS_TAGS: [(&str, &[&str]); 3] = [
    (
        "motor_vehicle",
        &[
            "auto",
            "bus",
            "taxi",
            "truck",
            "motor_scooter",
            "motorcycle",
        ],
    ),
    ("bicycle", &["bicycle"]),
    ("foot", &["pedestrian"]),
];

/**
 * CostMatrix has a raw access mask check to quickly bail disallowed candidates
 * only if there are no allowed linear edges
 * */
#[test]
fn linear_feature_allow_in_costmatrix() {
    let ascii_map = r"
    A----B----C----D
  ";
    let layout = map_to_coordinates_default(ascii_map, 100.);

    for (access_tag, costings) in ACCESS_TAGS {
        let ways = gurka::ways! {
            "AB" => {"highway" => "unclassified"},
            "BC" => {"highway" => "unclassified", access_tag => "no"},
            "CD" => {"highway" => "unclassified"},
        };
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            &format!("test/data/linear_feature_allow_costmatrix_{access_tag}"),
            [("thor.source_to_target_algorithm", "costmatrix")],
        );

        let mut loki_worker = loki_worker(&map.config);
        let mut thor_worker = thor_worker(&map.config);
        for costing in costings {
            let mut matrix = |linear_cost_factors: &str| {
                let json_str = format!(
                    r#"
  {{
    "sources": [{{"lon": {:.6}, "lat": {:.6}}}],
    "targets": [{{"lon": {:.6}, "lat": {:.6}}}],
    {linear_cost_factors}
    "costing": "{costing}"
  }}
  "#,
                    map.nodes["A"].lng(),
                    map.nodes["A"].lat(),
                    map.nodes["D"].lng(),
                    map.nodes["D"].lat(),
                );

                let mut request = parse_api(&json_str, Action::SourcesToTargets);
                loki_worker.matrix(&mut request).unwrap();
                loki_worker.cleanup();
                thor_worker.matrix(&mut request).unwrap();
                thor_worker.cleanup();
                request
            };

            let without = matrix("");
            assert_eq!(distances(&without).len(), 1, "{costing}");
            // no path across BC, so the pair comes back unreachable
            assert!(f64::from(distances(&without)[0]) > 1e6, "{costing}");

            let with = matrix(&format!(
                r#""linear_cost_factors": [{{"shape": "{}", "allow_types": ["all"]}}],"#,
                encode_shape(&["B", "C"], &map.nodes)
            ));
            assert_eq!(distances(&with).len(), 1, "{costing}");
            assert!(
                (f64::from(distances(&with)[0]) - 1500.).abs() <= 1.,
                "{costing}: {}",
                distances(&with)[0]
            );
        }
    }
}

#[test]
fn linear_feature_allow_in_candidate_search() {
    let ascii_map = r"
    A----B--x--C----D
  ";
    let layout = map_to_coordinates_default(ascii_map, 100.);

    for (access_tag, costings) in ACCESS_TAGS {
        let ways = gurka::ways! {
            "AB" => {"highway" => "unclassified"},
            "BC" => {"highway" => "unclassified", access_tag => "no"},
            "CD" => {"highway" => "unclassified"},
        };
        let map = gurka::buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            &format!("test/data/linear_feature_allow_search_{access_tag}"),
        );

        let reader = reader(&map);
        let bc = u64::from(find_edge_by_nodes(&reader, &map.nodes, "B", "C").0);
        let cb = u64::from(find_edge_by_nodes(&reader, &map.nodes, "C", "B").0);

        let mut loki_worker = loki_worker(&map.config);
        let mut thor_worker = thor_worker(&map.config);
        for costing in costings {
            let mut route = |linear_cost_factors: &str| {
                let json_str = format!(
                    r#"
  {{
    "locations": [
      {{"lon": {:.6}, "lat": {:.6}}},
      {{"lon": {:.6}, "lat": {:.6}}}
    ],
    {linear_cost_factors}
    "costing": "{costing}"
  }}
  "#,
                    map.nodes["A"].lng(),
                    map.nodes["A"].lat(),
                    map.nodes["x"].lng(),
                    map.nodes["x"].lat(),
                );

                let mut request = parse_api(&json_str, Action::Route);
                loki_worker.route(&mut request).unwrap();
                loki_worker.cleanup();
                thor_worker.route(&mut request).unwrap();
                thor_worker.cleanup();
                request
            };

            let correlates_to_bc = |request: &Api| {
                options(request).locations[1]
                    .correlation
                    .as_ref()
                    .is_some_and(|c| {
                        c.edges
                            .iter()
                            .any(|edge| edge.graph_id == bc || edge.graph_id == cb)
                    })
            };

            let without = route("");
            assert!(!correlates_to_bc(&without), "{costing}");
            gurka::assert::raw::expect_path(&without, &["AB"], costing);

            let with = route(&format!(
                r#""linear_cost_factors": [{{"shape": "{}", "allow_types": ["all"]}}],"#,
                encode_shape(&["B", "C"], &map.nodes)
            ));
            assert!(correlates_to_bc(&with), "{costing}");
            gurka::assert::raw::expect_path(&with, &["AB", "BC"], costing);
        }
    }
}

/**
 * The time dependent A* has the same raw access check in reverse direction (arrive_by)
 * */
#[test]
fn linear_feature_allow_in_unidirectional_astar() {
    let ascii_map = r"
    A----B----C----D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "motor_vehicle" => "no"},
        "CD" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.);
    let map = gurka::buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/linear_feature_allow_unidirectional",
    );
    let shape = encode_shape(&["B", "C"], &map.nodes);

    // 1 = depart_at (forward A*), 2 = arrive_by (reverse A*)
    for date_time_type in ["1", "2"] {
        let options: HashMap<String, String> = HashMap::from([
            ("/date_time/type".to_owned(), date_time_type.to_owned()),
            ("/date_time/value".to_owned(), "2026-11-10T08:00".to_owned()),
        ]);
        let request = build_valhalla_request(
            &["locations"],
            &[to_lls(&map.nodes, &["A", "D"])],
            "auto",
            &options,
            "break",
        );
        assert!(
            try_do_action(Action::Route, &map, &request).is_err(),
            "{date_time_type}"
        );

        let mut with_allow = options.clone();
        with_allow.insert("/linear_cost_factors/0/shape".to_owned(), shape.clone());
        with_allow.insert(
            "/linear_cost_factors/0/allow_types/-".to_owned(),
            "all".to_owned(),
        );
        let result = gurka::do_action_waypoints(
            Action::Route,
            &map,
            &["A", "D"],
            "auto",
            &with_allow,
            None,
            None,
            "break",
            None,
        );
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], date_time_type);
    }
}
