//! Shared pieces of the worker level tests: tiles with an admin record (the trip leg builder
//! needs one for every node) and requests built as `ParseApi` would.
#![allow(dead_code, clippy::cast_possible_truncation)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use baldr::{Admin, GraphId, GraphTileHeader};
use graph_reader::GraphReader;
use proto::costing::Type;
use proto::{Api, Location, Options, PathEdge};

use crate::common::{self, GraphSpec};

/// Inserts admin records (country text, state text, country iso, state iso) into a serialized
/// tile where the admin section belongs, appending their names to the text list.
pub fn add_admins(buf: &mut Vec<u8>, admins: &[(&str, &str, &str, &str)]) {
    let mut h: GraphTileHeader = *bytemuck::from_bytes(&buf[..272]);
    let insert_at = h.complex_restriction_forward_offset() as usize;
    let text_end = h.lane_connectivity_offset() as usize;
    let text_len = text_end - h.textlist_offset() as usize;

    let mut text: Vec<u8> = Vec::new();
    let mut records: Vec<Admin> = Vec::new();
    for (ct, st, ci, si) in admins {
        let c = (text_len + text.len()) as u32;
        text.extend_from_slice(ct.as_bytes());
        text.push(0);
        let s = (text_len + text.len()) as u32;
        text.extend_from_slice(st.as_bytes());
        text.push(0);
        records.push(Admin::new(c, s, ci, si));
    }
    while !text.len().is_multiple_of(8) {
        text.push(0);
    }
    let a = records.len() * std::mem::size_of::<Admin>();
    let t = text.len();
    let mut out = Vec::with_capacity(buf.len() + a + t);
    out.extend_from_slice(&buf[..insert_at]);
    out.extend_from_slice(bytemuck::cast_slice(&records));
    out.extend_from_slice(&buf[insert_at..text_end]);
    out.extend_from_slice(&text);
    out.extend_from_slice(&buf[text_end..]);

    h.set_admincount(records.len() as u32);
    let shift = |o: u32, extra: usize| o + (a + extra) as u32;
    h.set_complex_restriction_forward_offset(shift(h.complex_restriction_forward_offset(), 0));
    h.set_complex_restriction_reverse_offset(shift(h.complex_restriction_reverse_offset(), 0));
    h.set_edgeinfo_offset(shift(h.edgeinfo_offset(), 0));
    h.set_textlist_offset(shift(h.textlist_offset(), 0));
    h.set_lane_connectivity_offset(shift(h.lane_connectivity_offset(), t));
    if h.predictedspeeds_count() > 0 {
        h.set_predictedspeeds_offset(shift(h.predictedspeeds_offset(), t));
    }
    h.set_end_offset(shift(h.end_offset(), t));
    out[..272].copy_from_slice(bytemuck::bytes_of(&h));
    *buf = out;
}

/// Tiles of a spec with one admin per tile, behind a reader.
pub struct Built {
    pub tmp: tempfile::TempDir,
    pub reader: Arc<GraphReader>,
}

pub fn build(spec: &GraphSpec) -> Built {
    let mut tiles: BTreeMap<GraphId, Vec<u8>> = spec.build();
    for buf in tiles.values_mut() {
        add_admins(buf, &[("Netherlands", "Utrecht", "NL", "UT")]);
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("tiles");
    common::write_tiles(&dir, &tiles);
    let reader = Arc::new(GraphReader::new(&common::dir_config(&dir)).unwrap());
    Built { tmp, reader }
}

/// Options of a route request with the costing options parsed from `costing_options`
/// (`{"auto": {...}}` style json, or null for the defaults).
pub fn options(costing: Type, costing_options: &serde_json::Value) -> Options {
    let mut options = Options {
        costing_type: costing as i32,
        action: proto::options::Action::Route as i32,
        ..Default::default()
    };
    let doc = serde_json::json!({ "costing_options": costing_options });
    let mut warnings = Vec::new();
    sif::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    options
}

/// A location correlated to the given candidates.
pub fn location(edges: Vec<PathEdge>, ty: proto::location::Type, index: u32) -> Location {
    let mut l = common::location(edges);
    l.r#type = ty as i32;
    l.correlation.as_mut().unwrap().original_index = index;
    l
}

/// The directed edge ids of every leg of every route.
pub fn leg_edges(api: &Api) -> Vec<Vec<Vec<GraphId>>> {
    api.trip
        .as_ref()
        .map(|t| {
            t.routes
                .iter()
                .map(|r| {
                    r.legs
                        .iter()
                        .map(|l| {
                            l.node
                                .iter()
                                .filter_map(|n| n.edge.as_ref())
                                .map(|e| GraphId::from_value(e.id))
                                .collect()
                        })
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn warnings(api: &Api) -> Vec<u64> {
    api.info
        .as_ref()
        .map(|i| i.warnings.iter().map(|w| w.code).collect())
        .unwrap_or_default()
}

/// `test/data/<name>` (built by `xtask fixtures`).
pub fn fixture_dir(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data")
        .join(name)
}

/// `test::make_config(tile_dir)`: the parts of the default config the workers read.
pub fn make_config(tile_dir: &Path) -> config::Config {
    config::Config::from_value(serde_json::json!({
        "mjolnir": { "tile_dir": tile_dir.to_str().unwrap(), "concurrency": 1 },
        "loki": {
            "actions": ["locate", "route", "sources_to_targets", "optimized_route", "isochrone",
                        "trace_route", "trace_attributes", "transit_available", "expansion",
                        "centroid", "status"],
            "logging": { "long_request": 100.0 },
            "service_defaults": {
                "minimum_reachability": 50, "radius": 0, "search_cutoff": 35000,
                "node_snap_tolerance": 5, "street_side_tolerance": 5,
                "street_side_max_distance": 1000, "heading_tolerance": 60
            }
        },
        "thor": { "logging": { "long_request": 110.0 } },
        "meili": {
            "mode": "auto",
            "customizable": ["mode", "search_radius", "turn_penalty_factor", "gps_accuracy",
                             "interpolation_distance", "sigma_z", "beta", "max_route_distance_factor",
                             "max_route_time_factor"],
            "default": {
                "sigma_z": 4.07, "gps_accuracy": 5.0, "beta": 3, "max_route_distance_factor": 5,
                "max_route_time_factor": 5, "max_search_radius": 100, "breakage_distance": 2000,
                "interpolation_distance": 10, "search_radius": 50, "geometry": false, "route": true,
                "turn_penalty_factor": 0
            }
        },
        "service_limits": {
            "auto": { "max_distance": 5_000_000.0, "max_locations": 20, "max_matrix_distance": 400_000.0, "max_matrix_location_pairs": 2500 },
            "pedestrian": { "max_distance": 250_000.0, "max_locations": 50, "max_matrix_distance": 200_000.0, "max_matrix_location_pairs": 2500, "min_transit_walking_distance": 1, "max_transit_walking_distance": 10000 },
            "bicycle": { "max_distance": 500_000.0, "max_locations": 50, "max_matrix_distance": 200_000.0, "max_matrix_location_pairs": 2500 },
            "max_exclude_locations": 50,
            "max_reachability": 100,
            "max_radius": 200,
            "max_timedep_distance": 500_000,
            "max_alternates": 2,
            "max_exclude_polygons_length": 10000,
            "max_distance_disable_hierarchy_culling": 0,
            "trace": { "max_distance": 200_000.0, "max_gps_accuracy": 100.0, "max_search_radius": 100, "max_shape": 16000, "max_best_paths": 4, "max_best_paths_shape": 100, "max_alternates": 3, "max_alternates_shape": 100 },
            "skadi": { "max_shape": 750_000, "min_resample": 10.0 },
            "isochrone": { "max_contours": 4, "max_time_contour": 120, "max_distance": 25000.0, "max_locations": 1, "max_distance_contour": 200 },
            "status": { "allow_verbose": false },
            "centroid": { "max_locations": 5, "max_distance": 200_000.0 }
        }
    }))
    .unwrap()
}

/// A route request for lat/lon locations as `ParseApi` builds it for `{"costing": ...}`.
pub fn route_request(locations: &[(f64, f64)], costing: Type, alternates: Option<u32>) -> Api {
    let mut options = options(costing, &serde_json::Value::Null);
    options.locations = locations
        .iter()
        .enumerate()
        .map(|(i, &(lat, lon))| Location {
            ll: Some(common::latlng(lon, lat)),
            correlation: Some(proto::Correlation {
                original_index: i as u32,
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    if let Some(a) = alternates {
        options.has_alternates = Some(proto::options::HasAlternates::Alternates(a));
    }
    Api {
        options: Some(options),
        ..Default::default()
    }
}
