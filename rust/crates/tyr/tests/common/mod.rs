//! Fixture helpers shared by the tyr integration tests.

use std::path::PathBuf;
use std::sync::Arc;

use config::Config;
use graph_reader::GraphReader;

/// `test/data/utrecht_tiles` under `VALHALLA_FIXTURES_DIR` (built by `xtask fixtures`).
pub fn utrecht_reader() -> Arc<GraphReader> {
    let dir = utrecht_dir();
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    Arc::new(
        GraphReader::from_json(&serde_json::json!({"tile_dir": dir.display().to_string()}))
            .expect("reader"),
    )
}

pub fn utrecht_dir() -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            PathBuf::from,
        )
        .join("test/data/utrecht_tiles")
}

/// `test::make_config` with `service_limits.isochrone.max_locations` 2.
pub fn make_config() -> Config {
    let json = r#"{
      "mjolnir": {"tile_dir": "", "concurrency": 1},
      "additional_data": {"elevation": ""},
      "loki": {
        "actions": ["isochrone"],
        "service_defaults": {
          "heading_tolerance": 60, "minimum_reachability": 50, "node_snap_tolerance": 5,
          "radius": 0, "search_cutoff": 35000, "street_side_max_distance": 1000,
          "street_side_tolerance": 5,
          "mvt_min_zoom_road_class": [7, 7, 8, 10, 11, 11, 13, 14],
          "mvt_cache_min_zoom": 11,
          "mvt_cache_dir": ""
        },
        "use_connectivity": true
      },
      "meili": {"default": {"breakage_distance": 2000}},
      "service_limits": {
        "auto": {"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500},
        "bicycle": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "bikeshare": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "auto_pedestrian": {"max_distance": 500000.0, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "bus": {"max_distance": 5000000.0, "max_locations": 50, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500},
        "centroid": {"max_distance": 200000.0, "max_locations": 5},
        "hierarchy_limits": {"allow_modification": false},
        "isochrone": {"max_contours": 4, "max_distance": 25000.0, "max_locations": 2, "max_time_contour": 120, "max_distance_contour": 200},
        "max_alternates": 2,
        "max_exclude_locations": 0,
        "max_exclude_polygons_length": 10000,
        "min_linear_cost_factor": 1,
        "max_linear_cost_edges": 50000,
        "max_radius": 200,
        "max_reachability": 100,
        "max_timedep_distance": 500000,
        "max_distance_disable_hierarchy_culling": 0,
        "motor_scooter": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "motorcycle": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "multimodal": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 0.0, "max_matrix_location_pairs": 0},
        "pedestrian": {"max_distance": 250000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500, "max_multimodal_walking_distance": 10000, "min_multimodal_walking_distance": 1},
        "skadi": {"max_shape": 100, "min_resample": 10.0},
        "status": {"allow_verbose": true},
        "tile": {"allow_verbose": true},
        "taxi": {"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500},
        "trace": {"max_alternates": 3, "max_alternates_shape": 100, "max_distance": 200000.0, "max_gps_accuracy": 100.0, "max_search_radius": 100.0, "max_shape": 16000},
        "transit": {"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500},
        "truck": {"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}
      }
    }"#;
    Config::from_file_or_inline(json).expect("config")
}
