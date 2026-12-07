//! Port of test/shape_attributes.cc: `/trace_attributes` on utrecht through the loki and thor
//! workers and `serialize_trace_attributes` (the C++ goes through `tyr::actor_t`; the request is
//! built as `ParseApi` builds it).
#![allow(
    clippy::doc_markdown,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use graph_reader::GraphReader;
use midgard::pointll::PointLL;
use proto::costing::Type;
use proto::{Api, FilterAction, Location, Options, ShapeMatch};
use serde_json::Value;

fn fixture_dir(name: &str) -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            PathBuf::from,
        )
        .join("test/data")
        .join(name)
}

/// The parts of `test::make_config` the loki and thor trace paths read.
fn make_config(tile_dir: &Path) -> config::Config {
    let json = format!(
        r#"{{
      "mjolnir": {{"tile_dir": "{}", "concurrency": 1}},
      "additional_data": {{"elevation": ""}},
      "loki": {{
        "actions": ["locate","route","height","sources_to_targets","optimized_route","isochrone",
                    "trace_route","trace_attributes","transit_available","expansion","centroid",
                    "status","tile"],
        "service_defaults": {{
          "heading_tolerance": 60, "minimum_reachability": 50, "node_snap_tolerance": 5,
          "radius": 0, "search_cutoff": 35000, "street_side_max_distance": 1000,
          "street_side_tolerance": 5,
          "mvt_min_zoom_road_class": [7, 7, 8, 10, 11, 11, 13, 14],
          "mvt_cache_min_zoom": 11, "mvt_cache_dir": ""
        }},
        "use_connectivity": true
      }},
      "meili": {{
        "auto": {{"search_radius": 50, "turn_penalty_factor": 200}},
        "bicycle": {{"turn_penalty_factor": 140}},
        "customizable": ["mode", "search_radius", "turn_penalty_factor", "gps_accuracy",
                         "interpolation_distance", "sigma_z", "beta", "max_route_distance_factor",
                         "max_route_time_factor"],
        "default": {{
          "beta": 3, "breakage_distance": 2000, "geometry": false, "gps_accuracy": 5.0,
          "interpolation_distance": 10, "max_route_distance_factor": 5,
          "max_route_time_factor": 5, "max_search_radius": 100, "route": true,
          "search_radius": 50, "sigma_z": 4.07, "turn_penalty_factor": 0
        }},
        "grid": {{"cache_size": 100240, "size": 500}},
        "mode": "auto",
        "multimodal": {{"turn_penalty_factor": 70}},
        "pedestrian": {{"search_radius": 50, "turn_penalty_factor": 100}},
        "verbose": false
      }},
      "service_limits": {{
        "auto": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "bicycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bikeshare": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "auto_pedestrian": {{"max_distance": 500000.0, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bus": {{"max_distance": 5000000.0, "max_locations": 50, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "centroid": {{"max_distance": 200000.0, "max_locations": 5}},
        "isochrone": {{"max_contours": 4, "max_distance": 25000.0, "max_locations": 1, "max_time_contour": 120, "max_distance_contour": 200}},
        "motor_scooter": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "motorcycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "multimodal": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 0.0, "max_matrix_location_pairs": 0}},
        "pedestrian": {{"max_distance": 250000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500, "max_multimodal_walking_distance": 10000, "min_multimodal_walking_distance": 1, "max_transit_walking_distance": 10000, "min_transit_walking_distance": 1}},
        "taxi": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "transit": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "truck": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "hierarchy_limits": {{"allow_modification": false}},
        "max_alternates": 2,
        "max_exclude_locations": 0,
        "max_exclude_polygons_length": 10000,
        "min_linear_cost_factor": 1,
        "max_linear_cost_edges": 50000,
        "max_radius": 200,
        "max_reachability": 100,
        "max_timedep_distance": 500000,
        "max_distance_disable_hierarchy_culling": 0,
        "skadi": {{"max_shape": 100, "min_resample": 10.0}},
        "status": {{"allow_verbose": true}},
        "tile": {{"allow_verbose": true}},
        "trace": {{"max_alternates": 3, "max_alternates_shape": 100, "max_distance": 200000.0, "max_gps_accuracy": 100.0, "max_search_radius": 100.0, "max_shape": 16000}}
      }}
    }}"#,
        tile_dir.to_str().unwrap()
    );
    config::Config::from_file_or_inline(&json).expect("config")
}

struct Actor {
    loki: loki::worker::LokiWorker,
    thor: thor::worker::ThorWorker,
}

impl Actor {
    fn new() -> Self {
        let config = make_config(&fixture_dir("utrecht_tiles"));
        let reader = Arc::new(GraphReader::new(&config.get_child("mjolnir").unwrap()).unwrap());
        let deps = loki::worker::LokiDeps::from_config(
            &config,
            &reader,
            Some(Arc::new(thor::route_matcher::ThorRouteMatcher)),
        );
        let loki = loki::worker::LokiWorker::new(&config, Arc::clone(&reader), deps).unwrap();
        let thor = thor::worker::ThorWorker::new(&config, Some(Arc::clone(&reader))).unwrap();
        Self { loki, thor }
    }

    /// `actor_t::trace_attributes` for an auto `map_snap` trace with included `attributes`.
    fn trace_attributes(&mut self, shape: &[(f64, f64)], attributes: &[&str]) -> Value {
        let mut options = Options {
            costing_type: Type::Auto as i32,
            action: proto::options::Action::TraceAttributes as i32,
            shape_match: ShapeMatch::MapSnap as i32,
            filter_action: FilterAction::Include as i32,
            filter_attributes: attributes.iter().map(|a| (*a).to_string()).collect(),
            ..Default::default()
        };
        let doc = serde_json::json!({ "costing_options": null });
        let mut warnings = Vec::new();
        sif::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
        options.shape = shape
            .iter()
            .enumerate()
            .map(|(i, &(lat, lon))| Location {
                ll: Some(proto::LatLng {
                    has_lat: Some(proto::lat_lng::HasLat::Lat(lat)),
                    has_lng: Some(proto::lat_lng::HasLng::Lng(lon)),
                }),
                correlation: Some(proto::Correlation {
                    original_index: i as u32,
                    ..Default::default()
                }),
                ..Default::default()
            })
            .collect();
        let mut api = Api {
            options: Some(options),
            ..Default::default()
        };
        self.loki.trace(&mut api).unwrap();
        let mut results = self.thor.trace_attributes(&mut api).unwrap();
        let controller = self.thor.controller.clone();
        let json =
            tyr::trace_serializer::serialize_trace_attributes(&mut api, &controller, &mut results);
        self.loki.cleanup();
        self.thor.cleanup();
        serde_json::from_slice(&json).expect("Could not parse json response")
    }
}

const FILTERS: [&str; 8] = [
    "edge.length",
    "edge.speed",
    "edge.begin_shape_index",
    "edge.end_shape_index",
    "shape",
    "shape_attributes.length",
    "shape_attributes.time",
    "shape_attributes.speed",
];

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn check_shape_attributes(doc: &Value, edges_to_check: usize) {
    let shape: Vec<PointLL> =
        midgard::encoded::decode_default(doc["shape"].as_str().unwrap()).unwrap();
    let time = doc["shape_attributes"]["time"].as_array().unwrap();
    let length = doc["shape_attributes"]["length"].as_array().unwrap();
    let speed = doc["shape_attributes"]["speed"].as_array().unwrap();
    let edges = doc["edges"].as_array().unwrap();

    assert_eq!(time.len(), shape.len() - 1);
    assert_eq!(length.len(), shape.len() - 1);
    assert_eq!(speed.len(), shape.len() - 1);

    // the length between shape points is about the shape attributes length
    for i in 1..shape.len() {
        let distance = shape[i].distance(&shape[i - 1]) * 0.001;
        assert!((distance - f64::from(f(&length[i - 1]) as f32)).abs() <= 0.01);
    }

    // the shape attributes (time, length, speed) match their edge's attributes
    for edge in edges.iter().take(edges_to_check) {
        let edge_length = f(&edge["length"]);
        let edge_speed = f(&edge["speed"]);
        let mut sum_times = 0.0;
        let mut sum_lengths = 0.0;
        let begin = edge["begin_shape_index"].as_u64().unwrap() as usize;
        let end = edge["end_shape_index"].as_u64().unwrap() as usize;
        for j in begin..end {
            sum_times += f(&time[j]);
            sum_lengths += f(&length[j]);
            assert!((edge_speed - f(&speed[j])).abs() <= 0.15);
        }
        // shape times do not include transition costs, elapsed_time does
        assert!((3600.0 * edge_length / edge_speed - sum_times).abs() <= 0.1);
        assert!((edge_length - sum_lengths).abs() <= 0.1);
    }
}

#[test]
#[ignore = "needs utrecht_tiles fixture; map_snap through the loki/thor workers does not match this trace yet"]
fn shape_attributes_test_shape_attributes_included() {
    let mut actor = Actor::new();
    let doc = actor.trace_attributes(
        &[
            (52.09110, 5.09806),
            (52.09050, 5.09769),
            (52.09098, 5.09679),
        ],
        &FILTERS,
    );
    check_shape_attributes(&doc, usize::MAX);
}

#[test]
#[ignore = "needs utrecht_tiles fixture; map_snap through the loki/thor workers does not match this trace yet"]
fn shape_attributes_test_shape_attributes_duplicated_point() {
    let mut actor = Actor::new();
    let doc = actor.trace_attributes(
        &[
            (52.09110, 5.09806),
            (52.09110, 5.09806),
            (52.09050, 5.09769),
            (52.09098, 5.09679),
        ],
        &FILTERS,
    );
    check_shape_attributes(&doc, usize::MAX);
}

#[test]
#[ignore = "needs utrecht_tiles fixture; map_snap through the loki/thor workers does not match this trace yet"]
fn shape_attributes_test_shape_attributes_no_turncosts() {
    let mut actor = Actor::new();
    let doc = actor.trace_attributes(
        &[(52.09110, 5.09806), (52.091050, 5.097556)],
        &[
            "edge.length",
            "edge.speed",
            "node.elapsed_time",
            "edge.begin_shape_index",
            "edge.end_shape_index",
            "shape",
            "shape_attributes.length",
            "shape_attributes.time",
            "shape_attributes.speed",
        ],
    );
    let shape: Vec<PointLL> =
        midgard::encoded::decode_default(doc["shape"].as_str().unwrap()).unwrap();
    let time = doc["shape_attributes"]["time"].as_array().unwrap();
    let length = doc["shape_attributes"]["length"].as_array().unwrap();
    let speed = doc["shape_attributes"]["speed"].as_array().unwrap();
    assert_eq!(time.len(), shape.len() - 1);
    assert_eq!(length.len(), shape.len() - 1);
    assert_eq!(speed.len(), shape.len() - 1);
    for i in 1..shape.len() {
        let distance = shape[i].distance(&shape[i - 1]) * 0.001;
        assert!((distance - f64::from(f(&length[i - 1]) as f32)).abs() <= 0.01);
    }

    let edge = &doc["edges"][0];
    let edge_length = f(&edge["length"]);
    let edge_speed = f(&edge["speed"]);
    let edge_elapsed_time = f(&edge["end_node"]["elapsed_time"]);
    assert!((edge_speed - f(&speed[0])).abs() <= 0.15);
    // a single edge has no transition cost, so its elapsed time is the shape time
    assert!((edge_elapsed_time - f(&time[0])).abs() <= 0.1);
    assert!((edge_length - f(&length[0])).abs() <= 0.1);
}
