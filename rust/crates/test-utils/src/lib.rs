//! Port of `test/test.h` / `test/test.cc`: configuration, graph reader and traffic helpers shared
//! by unit tests and the gurka framework.
//!
//! Relative paths given to [`make_config`] are resolved against [`build_dir`], the directory that
//! plays the role of the CMake binary dir the C++ tests run from.

#![allow(
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    clippy::cast_possible_truncation,
    clippy::must_use_candidate,
    clippy::implicit_hasher,
    clippy::doc_markdown
)]

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::predicted_speeds::{K_BUCKETS_PER_WEEK, compress_speed_buckets};
use baldr::traffic_tile::{TRAFFIC_TILE_VERSION, TrafficSpeed, TrafficTileHeader};
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo};
use config::Config;
use graph_reader::GraphReader;
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use midgard::polyline2::Polyline2;
use mjolnir::graphtilebuilder::GraphTileBuilder;
use serde_json::Value;

/// The directory relative test paths live under: `VALHALLA_FIXTURES_DIR`, else
/// `rust/target/fixtures` (where `cargo xtask fixtures` builds the fixture tilesets).
pub fn build_dir() -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
        PathBuf::from,
    )
}

/// `path` itself when absolute, otherwise `path` under [`build_dir`].
pub fn resolve(path: &str) -> String {
    let p = Path::new(path);
    if p.is_absolute() {
        path.to_owned()
    } else {
        build_dir().join(p).display().to_string()
    }
}

/// The repository root (`VALHALLA_SOURCE_DIR`), with a trailing separator.
pub fn source_dir() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let p = p.canonicalize().unwrap_or(p);
    format!("{}/", p.display())
}

/// `load_binary_file`.
pub fn load_binary_file(filename: &str) -> Vec<u8> {
    std::fs::read(filename).unwrap_or_else(|_| panic!("Failed to read {filename}"))
}

/// The `IsBetween(a, b)` matcher: `a <= arg && arg <= b`.
pub fn is_between<T: PartialOrd>(arg: &T, a: &T, b: &T) -> bool {
    a <= arg && arg <= b
}

/// `pbf_equals`: equal serializations.
pub fn pbf_equals<M: prost::Message>(a: &M, b: &M) -> bool {
    a.encode_to_vec() == b.encode_to_vec()
}

/// `json_to_pt`.
pub fn json_to_pt(json: &str) -> Config {
    json.parse().expect("could not parse json")
}

fn remove_child(pt: &mut Value, path: &str) -> bool {
    let Value::Object(m) = pt else { return false };
    match path.split_once('.') {
        None => m.shift_remove(path).is_some(),
        Some((part, rest)) => m
            .get_mut(part)
            .is_some_and(|child| remove_child(child, rest)),
    }
}

const DEFAULTS: &str = r#"
    {
      "logging": {
        "color": false,
        "type": "std_out"
      },
      "additional_data": {
        "elevation": "%%/elevation/"
      },
      "httpd": {
        "service": {
          "interrupt": "inproc://%%/interrupt",
          "listen": "tcp://127.0.0.1:8002",
          "loopback": "inproc://%%/loopback"
        }
      },
      "loki": {
        "actions": [
          "locate",
          "route",
          "height",
          "sources_to_targets",
          "optimized_route",
          "isochrone",
          "trace_route",
          "trace_attributes",
          "transit_available",
          "expansion",
          "centroid",
          "status"
        ],
        "service": {
          "proxy": "inproc://%%/loki"
        },
        "service_defaults": {
          "heading_tolerance": 60,
          "minimum_reachability": 50,
          "node_snap_tolerance": 5,
          "radius": 0,
          "search_cutoff": 35000,
          "street_side_max_distance": 1000,
          "street_side_tolerance": 5,
          "mvt_min_zoom_road_class": [7, 7, 8, 10, 11, 11, 13, 14],
          "mvt_cache_min_zoom": 11
        },
        "use_connectivity": true
      },
      "meili": {
        "auto": {
          "search_radius": 50,
          "turn_penalty_factor": 200
        },
        "bicycle": {
          "turn_penalty_factor": 140
        },
        "customizable": [
          "mode",
          "search_radius",
          "turn_penalty_factor",
          "gps_accuracy",
          "interpolation_distance",
          "sigma_z",
          "beta",
          "max_route_distance_factor",
          "max_route_time_factor"
        ],
        "default": {
          "beta": 3,
          "breakage_distance": 2000,
          "geometry": false,
          "gps_accuracy": 5.0,
          "interpolation_distance": 10,
          "max_route_distance_factor": 5,
          "max_route_time_factor": 5,
          "max_search_radius": 100,
          "route": true,
          "search_radius": 50,
          "sigma_z": 4.07,
          "turn_penalty_factor": 0
        },
        "grid": {
          "cache_size": 100240,
          "size": 500
        },
        "logging": {
          "color": false,
          "type": "std_out"
        },
        "mode": "auto",
        "multimodal": {
          "turn_penalty_factor": 70
        },
        "pedestrian": {
          "search_radius": 50,
          "turn_penalty_factor": 100
        },
        "service": {
          "proxy": "inproc://%%/meili"
        },
        "verbose": false
      },
      "mjolnir": {
        "concurrency": 1,
        "admin": "%%/admin.sqlite",
        "landmarks": "%%/landmarks.sqlite",
        "data_processing": {
          "allow_alt_name": false,
          "apply_country_overrides": true,
          "infer_internal_intersections": true,
          "infer_turn_channels": true,
          "use_admin_db": true,
          "use_direction_on_ways": false,
          "use_rest_area": false,
          "use_urban_tag": false
        },
        "global_synchronized_cache": false,
        "hierarchy": true,
        "id_table_size": 1300000000,
        "import_bike_share_stations": false,
        "include_bicycle": true,
        "include_driveways": true,
        "include_construction": true,
        "include_driving": true,
        "include_pedestrian": true,
        "lru_mem_cache_hard_control": false,
        "max_cache_size": 1000000000,
        "max_concurrent_reader_users": 1,
        "reclassify_links": true,
        "shortcuts": true,
        "tile_dir": "%%",
        "tile_extract": "",
        "timezone": "%%/tz_world.sqlite",
        "traffic_extract": "%%/traffic.tar",
        "transit_dir": "%%/transit",
        "transit_feeds_dir": "%%/transit_feeds",
        "use_lru_mem_cache": false
      },
      "odin": {
        "service": {
          "proxy": "inproc://%%/odin"
        }
      },
      "service_limits": {
        "auto": {
          "max_distance": 5000000.0,
          "max_locations": 20,
          "max_matrix_distance": 400000.0,
          "max_matrix_location_pairs": 2500
        },
        "bicycle": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "bikeshare": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "auto_pedestrian": {
          "max_distance": 500000.0,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "bus": {
          "max_distance": 5000000.0,
          "max_locations": 50,
          "max_matrix_distance": 400000.0,
          "max_matrix_location_pairs": 2500
        },
        "centroid": {
          "max_distance": 200000.0,
          "max_locations": 5
        },
        "hierarchy_limits": {
            "allow_modification": false,
            "costmatrix": {
                "max_allowed_up_transitions": {
                    "1": 400,
                    "2": 100
                },
                "max_expand_within_distance": {"0": 1e8, "1": 100000, "2": 5000}
            },
            "unidirectional_astar": {
                "max_allowed_up_transitions": {
                    "1": 400,
                    "2": 100
                },
                "max_expand_within_distance": {"0": 1e8, "1": 100000, "2": 5000}
            },
            "bidirectional_astar": {
                "max_allowed_up_transitions": {
                    "1": 400,
                    "2": 100
                },
                "max_expand_within_distance": {"0": 1e8, "1": 20000, "2": 5000}
            }
        },
        "isochrone": {
          "max_contours": 4,
          "max_distance": 25000.0,
          "max_locations": 1,
          "max_time_contour": 120,
          "max_distance_contour": 200
        },
        "max_alternates": 2,
        "max_exclude_locations": 50,
        "max_exclude_polygons_length": 10000,
        "min_linear_cost_factor": 1,
        "max_linear_cost_edges": 50000,
        "max_radius": 200,
        "max_reachability": 100,
        "max_timedep_distance": 500000,
        "max_distance_disable_hierarchy_culling": 0,
        "motor_scooter": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "motorcycle": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "multimodal": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 0.0,
          "max_matrix_location_pairs": 0
        },
        "pedestrian": {
          "max_distance": 250000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500,
          "max_multimodal_walking_distance": 10000,
          "min_multimodal_walking_distance": 1
        },
        "skadi": {
          "max_shape": 750000,
          "min_resample": 10.0
        },
        "status": {
          "allow_verbose": true
        },
        "tile": {
          "allow_verbose": true
        },
        "taxi": {
          "max_distance": 5000000.0,
          "max_locations": 20,
          "max_matrix_distance": 400000.0,
          "max_matrix_location_pairs": 2500
        },
        "trace": {
          "max_alternates": 3,
          "max_alternates_shape": 100,
          "max_distance": 200000.0,
          "max_gps_accuracy": 100.0,
          "max_search_radius": 100.0,
          "max_shape": 16000
        },
        "transit": {
          "max_distance": 500000.0,
          "max_locations": 50,
          "max_matrix_distance": 200000.0,
          "max_matrix_location_pairs": 2500
        },
        "truck": {
          "max_distance": 5000000.0,
          "max_locations": 20,
          "max_matrix_distance": 400000.0,
          "max_matrix_location_pairs": 2500
        }
      },
      "thor": {
        "service": {
          "proxy": "inproc://%%/thor"
        },
        "source_to_target_algorithm": "select_optimal",
        "costmatrix": {
            "check_reverse_connection": true,
            "allow_second_pass": false,
            "max_reserved_locations": 25,
            "hierarchy_limits": {
                "max_up_transitions": {
                    "1": 400,
                    "2": 100
                }
            }
        },
        "bidirectional_astar": {
            "hierarchy_limits": {
                "max_up_transitions": {
                    "1": 400,
                    "2": 100
                },
                "expand_within_distance": {"0": 1e8, "1": 20000, "2": 5000}
            }
        },
        "unidirectional_astar": {
            "hierarchy_limits": {
                "max_up_transitions": {
                    "1": 400,
                    "2": 100
                },
                "expand_within_distance": {"0": 1e8, "1": 100000, "2": 5000}
            }
        }
      }
    }
  "#;

/// `make_config(path_prefix, overrides, removes)`. A relative `path_prefix` is resolved with
/// [`resolve`].
pub fn make_config<K, V>(
    path_prefix: &str,
    overrides: impl IntoIterator<Item = (K, V)>,
    removes: &HashSet<String>,
) -> Config
where
    K: AsRef<str>,
    V: AsRef<str>,
{
    let prefix = resolve(path_prefix);
    let defaults = DEFAULTS.replace("%%", &prefix);
    let mut pt = json_to_pt(&defaults);
    for (k, v) in overrides {
        pt.put(k.as_ref(), v.as_ref()).expect("config override");
    }
    if !removes.is_empty() {
        let mut root = pt.into_value();
        for remove in removes {
            remove_child(&mut root, remove);
        }
        pt = Config::from_value(root).expect("config root stays an object");
    }
    pt
}

/// `make_config(path_prefix)` with no overrides or removals.
pub fn make_config_default(path_prefix: &str) -> Config {
    make_config::<&str, &str>(path_prefix, [], &HashSet::new())
}

/// `make_clean_graphreader`: a fresh reader (the Rust reader has no process-wide extract to reset).
pub fn make_clean_graphreader(mjolnir_conf: &Config) -> Arc<GraphReader> {
    Arc::new(GraphReader::new(mjolnir_conf).expect("graph reader"))
}

fn json_deep_equality(j1: &Value, j2: &Value) -> bool {
    match (j1, j2) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => {
            if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
                return x == y;
            }
            if let (Some(x), Some(y)) = (a.as_u64(), b.as_u64()) {
                return x == y;
            }
            #[allow(clippy::float_cmp)]
            let eq = a.as_f64() == b.as_f64();
            eq
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| json_deep_equality(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|w| json_deep_equality(v, w)))
        }
        _ => false,
    }
}

/// `json_equality(actual, expected)`: panics with both documents when they differ.
pub fn json_equality(j1: &Value, j2: &Value) {
    assert!(
        json_deep_equality(j1, j2),
        "JSON not equal:\nactual{j1}\nexpected: {j2}"
    );
}

/// `shape_equality`: the Hausdorff distance between the shapes is within `tolerance`.
pub fn shape_equality<C: Coord>(
    expected: &[C],
    actual: &[C],
    tolerance: C::Value,
) -> Result<(), String>
where
    C::Value: std::fmt::Display + std::ops::Sub<Output = C::Value>,
{
    let hd = Polyline2::<C>::hausdorff_distance(expected, actual);
    if hd > tolerance {
        return Err(format!("shape exceeds tolerance by {}", hd - tolerance));
    }
    Ok(())
}

/// `encoded_shape_equality`: [`shape_equality`] over two polyline6 strings.
pub fn encoded_shape_equality(expected: &str, actual: &str, tolerance: f64) -> Result<(), String> {
    let expected_shp: Vec<PointLL> =
        midgard::encoded::decode_default(expected).map_err(|e| e.to_string())?;
    let actual_shp: Vec<PointLL> =
        midgard::encoded::decode_default(actual).map_err(|e| e.to_string())?;
    shape_equality(&expected_shp, &actual_shp, tolerance)
}

/// `build_live_traffic_data(config, traffic_tile_version)`: an empty traffic tar with one blank
/// traffic tile per routing tile.
pub fn build_live_traffic_data(config: &Config, traffic_tile_version: u32) {
    let traffic_extract: String = config
        .get("mjolnir.traffic_extract")
        .expect("mjolnir.traffic_extract");
    let parent_dir = Path::new(&traffic_extract)
        .parent()
        .unwrap_or(Path::new(""));
    assert!(
        parent_dir.exists(),
        "Traffic extract directory {} does not exist",
        parent_dir.display()
    );

    let file = std::fs::File::create(&traffic_extract).expect("Could not create traffic tar file");
    let mut tar = tar::Builder::new(file);
    let reader =
        GraphReader::new(&config.get_child("mjolnir").expect("mjolnir")).expect("graph reader");
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).expect("tile in tile set");
        let header = TrafficTileHeader {
            tile_id: tile_id.value,
            traffic_tile_version,
            directed_edge_count: tile.header().directededgecount(),
            ..TrafficTileHeader::default()
        };
        let mut buffer = bytemuck::bytes_of(&header).to_vec();
        for _ in 0..header.directed_edge_count {
            buffer.extend_from_slice(bytemuck::bytes_of(&TrafficSpeed::default()));
        }
        buffer.extend_from_slice(&[0u8; 8]);

        let filename =
            GraphTile::file_suffix(tile_id, SUFFIX_NON_COMPRESSED, None).expect("tile file suffix");
        let mut th = tar::Header::new_old();
        th.set_path(&filename).expect("tar path");
        th.set_size(buffer.len() as u64);
        th.set_mode(0o664);
        th.set_entry_type(tar::EntryType::Regular);
        th.set_cksum();
        tar.append(&th, buffer.as_slice())
            .expect("Could not write tar-file data");
    }
    tar.finish().expect("Could not finalize traffic tar");
}

/// [`build_live_traffic_data`] with the current `TRAFFIC_TILE_VERSION`.
pub fn build_live_traffic_data_default(config: &Config) {
    build_live_traffic_data(config, TRAFFIC_TILE_VERSION);
}

fn tar_octal(field: &[u8]) -> u64 {
    field
        .iter()
        .skip_while(|c| **c == b' ')
        .take_while(|c| (b'0'..=b'7').contains(*c))
        .fold(0, |acc, c| acc * 8 + u64::from(c - b'0'))
}

/// `customize_live_traffic_data(config, setter_cb)`: calls `setter_cb(reader, header, index,
/// speed)` for every edge of every traffic tile, writing the speeds back into the tar in place.
pub fn customize_live_traffic_data<F>(config: &Config, mut setter_cb: F)
where
    F: FnMut(&GraphReader, &TrafficTileHeader, u32, &mut TrafficSpeed),
{
    let traffic_path: String = config
        .get("mjolnir.traffic_extract")
        .expect("mjolnir.traffic_extract");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&traffic_path)
        .expect("open traffic extract");
    // SAFETY: the test owns the traffic file; readers in this process only perform word-sized
    // atomic loads on their own mappings.
    let mut mmap = unsafe { memmap2::MmapMut::map_mut(&file) }.expect("mmap traffic extract");
    let reader =
        GraphReader::new(&config.get_child("mjolnir").expect("mjolnir")).expect("graph reader");

    let header_size = std::mem::size_of::<TrafficTileHeader>();
    let mut pos = 0usize;
    while pos + 512 <= mmap.len() && mmap[pos..pos + 512].iter().any(|b| *b != 0) {
        let size = tar_octal(&mmap[pos + 124..pos + 136]) as usize;
        let data = pos + 512;
        let header: TrafficTileHeader =
            bytemuck::pod_read_unaligned(&mmap[data..data + header_size]);
        let speeds_start = data + header_size;
        let speeds_end = speeds_start + header.directed_edge_count as usize * 8;
        let speeds: &mut [TrafficSpeed] =
            bytemuck::cast_slice_mut(&mut mmap[speeds_start..speeds_end]);
        for (index, speed) in speeds.iter_mut().enumerate() {
            setter_cb(&reader, &header, index as u32, speed);
        }
        pos = data + size.div_ceil(512) * 512;
    }
    mmap.flush().expect("flush traffic extract");
}

/// `customize_historical_traffic(config, cb)`: `cb` returns the edge's speeds for every 5 minute
/// bucket of the week, or `None` for no predicted speeds.
pub fn customize_historical_traffic<F>(config: &Config, mut cb: F)
where
    F: FnMut(&mut DirectedEdge) -> Option<[f32; K_BUCKETS_PER_WEEK as usize]>,
{
    let reader =
        GraphReader::new(&config.get_child("mjolnir").expect("mjolnir")).expect("graph reader");
    let tile_dir: String = config.get("mjolnir.tile_dir").expect("mjolnir.tile_dir");
    for tile_id in reader.get_tile_set() {
        let mut tile =
            GraphTileBuilder::new(&tile_dir, tile_id, false, true).expect("tile builder");
        let stored: Vec<DirectedEdge> = tile
            .tile()
            .expect("existing tile")
            .directed_edges()
            .to_vec();
        let count = stored.len();
        let mut edges = Vec::with_capacity(count);
        for edge in stored {
            edges.push(edge);
            let last = edges.last_mut().expect("just pushed");
            let historical = cb(last);
            if let Some(h) = &historical {
                let coefs = compress_speed_buckets(h);
                tile.add_predicted_speed((edges.len() - 1) as u32, &coefs, count)
                    .expect("add predicted speed");
            }
            edges
                .last_mut()
                .expect("just pushed")
                .set_has_predicted_speed(historical.is_some());
        }
        tile.update_predicted_speeds(&edges)
            .expect("update predicted speeds");
    }
}

/// `customize_edges(config, setter_cb)`: rewrites every tile with `setter_cb` applied to each
/// directed edge.
pub fn customize_edges<F>(config: &Config, mut setter_cb: F)
where
    F: FnMut(GraphId, &mut DirectedEdge),
{
    let reader =
        GraphReader::new(&config.get_child("mjolnir").expect("mjolnir")).expect("graph reader");
    let tile_dir: String = config.get("mjolnir.tile_dir").expect("mjolnir.tile_dir");
    for tile_id in reader.get_tile_set() {
        let mut tile =
            GraphTileBuilder::new(&tile_dir, tile_id, false, true).expect("tile builder");
        let stored = tile.tile().expect("existing tile");
        let nodes: Vec<NodeInfo> = stored.nodes().to_vec();
        let mut edges: Vec<DirectedEdge> = stored.directed_edges().to_vec();
        let mut edgeid = tile_id;
        for edge in &mut edges {
            setter_cb(edgeid, edge);
            edgeid.increment();
        }
        tile.update(&nodes, &edges).expect("update tile");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_config_substitutes_prefix_and_applies_overrides() {
        let removes: HashSet<String> = ["mjolnir.admin".to_owned(), "thor.nope".to_owned()].into();
        let c = make_config(
            "/tmp/x",
            [("mjolnir.concurrency", "4"), ("a.b", "c")],
            &removes,
        );
        assert_eq!(c.get::<String>("mjolnir.tile_dir").unwrap(), "/tmp/x");
        assert_eq!(
            c.get::<String>("mjolnir.traffic_extract").unwrap(),
            "/tmp/x/traffic.tar"
        );
        assert_eq!(c.get::<u32>("mjolnir.concurrency").unwrap(), 4);
        assert_eq!(c.get::<String>("a.b").unwrap(), "c");
        assert!(!c.contains("mjolnir.admin"));
        assert!(c.contains("mjolnir.timezone"));
    }

    #[test]
    fn relative_prefix_resolves_under_build_dir() {
        let c = make_config_default("test/data/foo");
        let dir: String = c.get("mjolnir.tile_dir").unwrap();
        assert!(Path::new(&dir).is_absolute());
        assert!(dir.ends_with("test/data/foo"));
    }

    #[test]
    fn json_equality_number_rules() {
        let a: Value = serde_json::from_str(r#"{"a":[1,2.0,"x",true,null],"b":{"c":1}}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"b":{"c":1.0},"a":[1,2,"x",true,null]}"#).unwrap();
        json_equality(&a, &b);
        assert!(!json_deep_equality(
            &serde_json::json!(true),
            &serde_json::json!(false)
        ));
        assert!(!json_deep_equality(
            &serde_json::json!({"a":1}),
            &serde_json::json!({"a":1,"b":2})
        ));
    }

    #[test]
    fn encoded_shapes() {
        let a =
            midgard::encoded::encode_default(&[PointLL::new(5.0, 52.0), PointLL::new(5.001, 52.0)]);
        let b = midgard::encoded::encode_default(&[
            PointLL::new(5.0, 52.0),
            PointLL::new(5.001, 52.00001),
        ]);
        assert!(encoded_shape_equality(&a, &b, 2.0).is_ok());
        assert!(encoded_shape_equality(&a, &b, 0.5).is_err());
        assert!(is_between(&2, &1, &3));
        assert!(!is_between(&4, &1, &3));
    }
}
