//! Port of `test/gurka/test_vector_tiles.cc`.

// casts mirror the C++ conversions of the original test
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use config::Config;
use gurka::detail::{build_valhalla_request, map_to_coordinates};
use gurka::{Map, Relations, buildtiles, buildtiles_with};
use loki::mvt::pb;
use loki::tile::detail as ld;
use midgard::pointll::PointLL;
use proto::FilterAction;
use valhalla::worker::Error;

/// The tests share work dirs and the mvt cache dir.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn num_mvt_edge_attrs() -> usize {
    ld::forward_edge_attributes().len()
        + ld::reverse_edge_attributes().len()
        + ld::forward_live_speed_attributes().len()
        + ld::reverse_live_speed_attributes().len()
        + ld::shared_edge_attributes().len()
}

/// `do_action(Options::tile, map, center, zoom, costing, options, nullptr, &tile_data)`, keeping
/// the binary tile and returning the error instead of throwing it.
fn try_tile(
    map: &Map,
    center: &str,
    zoom: u32,
    options: &[(&str, &str)],
) -> Result<(proto::Api, Vec<u8>), Error> {
    let c = gurka::detail::to_ll(&map.nodes, center);
    let n = 2f64.powi(zoom as i32);
    let x = ((c.lng() + 180.0) / 360.0 * n) as u32;
    let y = ((1.0
        - (c.lat() * midgard::constants::K_PI_DOUBLE / 180.0)
            .tan()
            .asinh()
            / midgard::constants::K_PI_DOUBLE)
        / 2.0
        * n) as u32;
    let mut opts: HashMap<String, String> = options
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    opts.insert("/tile/x".into(), x.to_string());
    opts.insert("/tile/y".into(), y.to_string());
    opts.insert("/tile/z".into(), zoom.to_string());
    let request = build_valhalla_request(&[], &[], "auto", &opts, "break");
    let reader =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").expect("mjolnir"));
    let mut actor =
        valhalla::Actor::new(&map.config, Some(reader)).unwrap_or_else(|e| panic!("{e}"));
    let mut api = proto::Api::default();
    let body = actor.tile(&request, None, Some(&mut api))?;
    Ok((api, body))
}

fn tile(map: &Map, center: &str, zoom: u32, options: &[(&str, &str)]) -> (proto::Api, Vec<u8>) {
    try_tile(map, center, zoom, options).unwrap_or_else(|e| panic!("{e}"))
}

fn tile_x(xyz: &proto::Tile) -> u32 {
    xyz.has_x.map_or(0, |proto::tile::HasX::X(v)| v)
}

fn tile_y(xyz: &proto::Tile) -> u32 {
    xyz.has_y.map_or(0, |proto::tile::HasY::Y(v)| v)
}

fn decode(data: &[u8]) -> pb::Tile {
    loki::mvt::decode(data).expect("vector tile")
}

fn layer<'a>(tile: &'a pb::Tile, name: &str) -> Option<&'a pb::tile::Layer> {
    tile.layers.iter().find(|l| l.name == name)
}

/// The vertices `vtzero::decode_linestring_geometry` hands to its handler.
fn linestring_vertex_count(geometry: &[u32]) -> u32 {
    let mut count = 0;
    let mut i = 0;
    while i < geometry.len() {
        let cmd = geometry[i] & 0x7;
        let n = geometry[i] >> 3;
        i += 1;
        if cmd == 1 || cmd == 2 {
            count += n;
            i += 2 * n as usize;
        }
    }
    count
}

fn property_keys(layer: &pb::tile::Layer, feature: &pb::tile::Feature) -> Vec<String> {
    feature
        .tags
        .chunks(2)
        .map(|kv| layer.keys[kv[0] as usize].clone())
        .collect()
}

fn property_value<'a>(
    layer: &'a pb::tile::Layer,
    feature: &pb::tile::Feature,
    key: &str,
) -> Option<&'a pb::tile::Value> {
    feature
        .tags
        .chunks(2)
        .find(|kv| layer.keys[kv[0] as usize] == key)
        .map(|kv| &layer.values[kv[1] as usize])
}

#[test]
fn vector_tiles_basic_config_fail() {
    let config = test_utils::make_config_default(&std::env::temp_dir().to_string_lossy());
    let mut root = config.as_value().clone();
    let zooms = root
        .pointer_mut("/loki/service_defaults/mvt_min_zoom_road_class")
        .and_then(serde_json::Value::as_array_mut)
        .expect("mvt_min_zoom_road_class");

    // zoom config with descending levels fails
    zooms[0] = serde_json::json!(30);
    let config = Config::from_value(root.clone()).unwrap();
    assert!(valhalla::Actor::new(&config, None).is_err());

    // the wrong number of zoom levels fails too
    root.pointer_mut("/loki/service_defaults/mvt_min_zoom_road_class")
        .and_then(serde_json::Value::as_array_mut)
        .unwrap()
        .remove(0);
    let config = Config::from_value(root).unwrap();
    let err = valhalla::Actor::new(&config, None).unwrap_err();
    assert!(
        err.starts_with("mvt_min_zoom_road_class out of bounds, expected"),
        "{err}"
    );
}

#[test]
fn vector_tiles_basic_tile_generalization() {
    let _guard = lock();
    let ascii_map = r"
      x
      A 1 3 5

       0 2 4
  ";
    let ways = gurka::ways! {
        "A01234" => {"highway" => "motorway"},
    };
    // at z8 it's 38m default generalization
    let layout = gurka::detail::map_to_coordinates_default(ascii_map, 25.0);
    let map = buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_vt_basic",
    );

    let test_vertex_count = |options: &[(&str, &str)], expected_count: u32| {
        let (_, tile_data) = tile(&map, "x", 8, options);
        let tile = decode(&tile_data);
        let layer = layer(&tile, "edges").expect("edges layer");
        assert_eq!(layer.features.len(), 1);
        for feat in &layer.features {
            assert_eq!(linestring_vertex_count(&feat.geometry), expected_count);
        }
    };

    // by default we expect full generalization
    test_vertex_count(&[], 2);
    // with very low generalize, i.e. full resolution aka no generalize
    test_vertex_count(&[("/generalize", "0.01")], 6);
}

fn assert_has_props(found: &[String], expected: &[&str], what: &str) {
    for prop in expected {
        assert!(
            found.iter().any(|f| f == prop),
            "{what} should have property: {prop}"
        );
    }
}

#[test]
fn vector_tiles_basic_tile_rendering() {
    let _guard = lock();
    // make the vertical road cross the level 14 tile.
    let gridsize = 1000.0;
    let ascii_map = r"

A-B-C
  |
  |
  |
  D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "name" => "Main Street", "maxweight" => "7"},
        "BC" => {"highway" => "primary", "name" => "Main Street"},
        "BD" => {"highway" => "secondary", "name" => "Side Street"},
    };
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(2.315_260, 48.869_168));
    let map = buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_vt_basic",
    );

    let (_, tile_data) = tile(&map, "B", 14, &[]);
    assert!(tile_data.len() < 3950, "{}", tile_data.len());
    assert!(tile_data.len() > 3750, "{}", tile_data.len());

    // expect a non-verbose request to have a lot less size
    let (_, tile_data_slim) = tile(&map, "B", 14, &[("/verbose", "0")]);
    assert!(tile_data_slim.len() < tile_data.len() / 2);

    let tile = decode(&tile_data);
    assert_eq!(tile.layers.len(), 4);
    for layer in &tile.layers {
        assert_ne!(layer.features, []);
        let layer_name = layer.name.as_str();
        assert_eq!(layer.version, 2);
        assert_eq!(layer.extent(), 4096);
        let feature = &layer.features[0];
        assert!(feature.id.is_some());
        assert!(feature.id() > 0);
        let found = property_keys(layer, feature);
        match layer_name {
            "edges" | "shortcuts" => {
                assert_eq!(
                    layer.features.len(),
                    if layer_name == "shortcuts" { 1 } else { 3 }
                );
                assert_eq!(feature.r#type(), pb::tile::GeomType::Linestring);
                assert_has_props(
                    &found,
                    &[
                        "tile_level",
                        "road_class",
                        "use",
                        "length",
                        "edge_id:fwd",
                        "speed:fwd",
                        "access:fwd",
                        "edge_id:bwd",
                        "speed:bwd",
                        "access:bwd",
                    ],
                    "Edge",
                );
            }
            "nodes" => {
                assert_eq!(layer.features.len(), 3);
                assert_eq!(feature.r#type(), pb::tile::GeomType::Point);
                assert_has_props(
                    &found,
                    &["tile_level", "node_id", "type", "tagged_access", "access"],
                    "Node",
                );
            }
            "access_restrictions" => {
                assert_eq!(layer.features.len(), 2);
                assert_eq!(feature.r#type(), pb::tile::GeomType::Linestring);
                assert_has_props(
                    &found,
                    &["value", "modes", "type", "except_destination", "edge_id"],
                    "Access Restriction",
                );
            }
            other => panic!("Unexpected layer: {other}"),
        }
    }
}

/// `SetUpTestSuite` once; the guard serializes the tests and runs `SetUp`.
fn vector_tiles_fixture() -> (MutexGuard<'static, ()>, &'static Map) {
    static MAP: OnceLock<Map> = OnceLock::new();
    let guard = lock();
    let map = MAP.get_or_init(|| {
        let gridsize = 10.0;
        let ascii_map = r"
    x
     A---B---C---D
     |   |   |   |
     E---F---G---H
     |   |   |   |
     I---J---K---L
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "Main Street"},
            "BC" => {"highway" => "primary", "name" => "Main Street"},
            "CD" => {"highway" => "primary", "name" => "Main Street"},
            "AE" => {"highway" => "residential", "name" => "First Avenue"},
            "BF" => {"highway" => "residential", "name" => "Second Avenue"},
            "CG" => {"highway" => "residential", "name" => "Third Avenue"},
            "DH" => {"highway" => "residential", "name" => "Fourth Avenue"},
            "EF" => {"highway" => "tertiary", "name" => "Oak Street"},
            "FG" => {"highway" => "tertiary", "name" => "Oak Street"},
            "GH" => {"highway" => "tertiary", "name" => "Oak Street"},
            "EI" => {"highway" => "residential", "name" => "Pine Avenue"},
            "FJ" => {"highway" => "residential", "name" => "Elm Avenue"},
            "GK" => {"highway" => "residential", "name" => "Maple Avenue"},
            "HL" => {"highway" => "residential", "name" => "Cedar Avenue"},
            "IJ" => {"highway" => "service", "name" => "South Street"},
            "JK" => {"highway" => "service", "name" => "South Street"},
            "KL" => {"highway" => "service", "name" => "South Street"},
        };
        let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(2.315_260, 48.869_168));
        // just an anchor from which to determine xy of the /tile request
        let nodes = gurka::nodes! {
            "x" => {"bla" => "bla"},
        };
        let cache_dir = test_utils::resolve("test/data/mvt_cache_dir");
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/gurka_vt_zoom_compare",
            [
                ("loki.service_defaults.mvt_cache_dir", cache_dir.as_str()),
                ("loki.service_defaults.mvt_cache_min_zoom", "11"),
            ],
        )
    });
    let cache_dir: String = map
        .config
        .get("loki.service_defaults.mvt_cache_dir")
        .unwrap();
    if Path::new(&cache_dir).exists() {
        std::fs::remove_dir_all(&cache_dir).unwrap();
    }
    (guard, map)
}

#[test]
fn vector_tiles_layer_exclude() {
    let (_guard, map) = vector_tiles_fixture();
    let test_tile = |exclude_layer_name: &str, expect_layer_present: bool| {
        let (api, tile_data) = tile(
            map,
            "x",
            14,
            &[("/tile_options/exclude_layers/-", exclude_layer_name)],
        );
        let tile = decode(&tile_data);
        for layer in &tile.layers {
            println!("Layer name: {}", layer.name);
        }
        assert!(
            layer(&tile, exclude_layer_name).is_none(),
            "{exclude_layer_name} failed"
        );
        if expect_layer_present {
            assert_eq!(tile.layers.len(), 2, "{exclude_layer_name} failed");
        } else {
            assert_eq!(tile.layers.len(), 3, "{exclude_layer_name} failed");
            let warnings = &api.info.as_ref().unwrap().warnings;
            assert_eq!(warnings.len(), 1, "{exclude_layer_name} failed");
            assert_eq!(warnings[0].code, 212);
            assert_eq!(
                warnings[0].description,
                format!("Invalid layer name in exclude_layers array: {exclude_layer_name}")
            );
        }
    };

    test_tile("edges", true);
    test_tile("nodes", true);
    test_tile("shortcuts", true);
    test_tile("non_existing_layer", false); // should be ignored, but not cause an error
    test_tile("0", false); // should be ignored, but not cause an error
}

#[test]
fn vector_tiles_tile_rendering_different_zoom_levels() {
    let (_guard, map) = vector_tiles_fixture();
    let cache_min_zoom: u32 = map
        .config
        .get("loki.service_defaults.mvt_cache_min_zoom")
        .unwrap();
    let test_tile = |z: u32,
                     exp_total_size: u32,
                     exp_edges: usize,
                     exp_nodes: usize,
                     exp_shortcuts: usize,
                     cache_count: &mut u32|
     -> Result<(), Error> {
        let (api, tile_data) = try_tile(map, "x", z, &[])?;
        let xyz = api.options.as_ref().unwrap().tile_xyz.unwrap_or_default();

        // check that cache worked
        if z >= cache_min_zoom {
            let cache_dir: String = map
                .config
                .get("loki.service_defaults.mvt_cache_dir")
                .unwrap();
            let tile_path = loki::tile::mvt_local_path(z, tile_x(&xyz), tile_y(&xyz), &cache_dir);
            assert!(
                tile_path.exists(),
                "Zoom {z} failed: path doesn't exist: {}",
                tile_path.display()
            );
            *cache_count += 1;
        }

        // with some buffer due to arch-dependent float interpretation
        let buffer = (f64::from(exp_total_size) * 0.02) as u32;
        assert!(
            (tile_data.len() as u32) < exp_total_size + buffer,
            "Zoom {z} failed: {}",
            tile_data.len()
        );
        assert!(
            (tile_data.len() as u32) > exp_total_size - buffer,
            "Zoom {z} failed: {}",
            tile_data.len()
        );

        let tile = decode(&tile_data);
        let (mut edges, mut shortcuts, mut nodes) = (0, 0, 0);
        for layer in &tile.layers {
            match layer.name.as_str() {
                "shortcuts" => {
                    shortcuts = layer.features.len();
                    // make sure the feature has "shortcut = true" property
                    for feat in &layer.features {
                        let value = property_value(layer, feat, "shortcut");
                        assert!(value.is_some(), "Zoom {z} failed: missed shortcut");
                        assert!(value.unwrap().bool_value());
                    }
                }
                "edges" => edges = layer.features.len(),
                "nodes" => nodes = layer.features.len(),
                other => panic!("Zoom {z} failed: Unexpected layer: {other}"),
            }
        }
        assert_eq!(edges, exp_edges, "Zoom {z} failed");
        assert_eq!(shortcuts, exp_shortcuts, "Zoom {z} failed");
        assert_eq!(nodes, exp_nodes, "Zoom {z} failed");
        Ok(())
    };

    let mut cache_count = 0;
    test_tile(8, 3754, 3, 4, 1, &mut cache_count).unwrap(); // only primary & shortcut
    test_tile(10, 3754, 3, 4, 1, &mut cache_count).unwrap(); // same as 8, adds nothing
    test_tile(11, 4764, 6, 8, 2, &mut cache_count).unwrap(); // adds tertiary & shortcut
    test_tile(12, 4684, 6, 8, 2, &mut cache_count).unwrap(); // same as 11, adds nothing
    test_tile(13, 6788, 14, 20, 2, &mut cache_count).unwrap(); // adds residential
    test_tile(14, 7360, 17, 20, 2, &mut cache_count).unwrap(); // adds service/other
    // per default we only cache from z11 on
    assert_eq!(cache_count, 4);

    // execute the cache path
    test_tile(14, 7360, 17, 20, 2, &mut cache_count).unwrap();

    // make sure we fail the request when z exceeds what the server supports
    match test_tile(16, 7903, 17, 20, 2, &mut cache_count) {
        Err(Error::Valhalla(e)) => {
            assert_eq!(e.code, 175);
            assert_eq!(e.what(), "Exceeded max zoom level of: 14");
        }
        Err(Error::Std(e)) => panic!("expected a valhalla_exception_t, got {e}"),
        Ok(()) => panic!("expected a valhalla_exception_t"),
    }
}

#[test]
// `ends_with(".id")` matches attribute paths, not file extensions
#[allow(
    clippy::too_many_lines,
    clippy::case_sensitive_file_extension_comparisons
)]
fn vector_tiles_filter_include_exclude() {
    let (_guard, map) = vector_tiles_fixture();
    // edge_id:forward/backward are not defined in EdgeAttributeTile arrays
    assert_eq!(
        ld::edge_prop_to_attribute_flag().len(),
        num_mvt_edge_attrs() + 2
    );
    // same for iso_3166_1/2 not existing in NodeAttributeTile array
    assert_eq!(
        ld::node_prop_to_attribute_flag().len(),
        ld::node_attributes().len() + 2
    );
    let edge_prop_to_flag = ld::edge_prop_to_attribute_flag();
    let node_prop_to_flag = ld::node_prop_to_attribute_flag();

    // verbose is set true in do_action
    let _full = tile(map, "x", 10, &[]);

    // get a map with settings to not allow cache
    let mut map_no_cache = map.clone();
    let current_config: String = map_no_cache
        .config
        .get("loki.service_defaults.mvt_cache_dir")
        .unwrap();
    assert_ne!(current_config, "");
    map_no_cache
        .config
        .put("loki.service_defaults.mvt_cache_dir", "")
        .unwrap();
    let cache_min_zoom: u32 = map
        .config
        .get("loki.service_defaults.mvt_cache_min_zoom")
        .unwrap();

    let test_tile_filter = |z: u32,
                            filter_attribute: &str,
                            filter_action: FilterAction,
                            current_map: &Map,
                            cache_count: &mut u32|
     -> usize {
        let trace = format!("Zoom {z} failed, action: {}", filter_action.as_str_name());
        let (api_filter, tile_data_filter) = tile(
            current_map,
            "x",
            z,
            &[
                ("/verbose", "0"),
                ("/filters/attributes/0", filter_attribute),
                ("/filters/action", filter_action.as_str_name()),
            ],
        );

        // check that cache worked
        let cache_dir: String = current_map
            .config
            .get("loki.service_defaults.mvt_cache_dir")
            .unwrap();
        if !cache_dir.is_empty() && z >= cache_min_zoom {
            let xyz = api_filter
                .options
                .as_ref()
                .unwrap()
                .tile_xyz
                .unwrap_or_default();
            let tile_path = loki::tile::mvt_local_path(z, tile_x(&xyz), tile_y(&xyz), &cache_dir);
            assert!(
                tile_path.exists(),
                "{trace}: path doesn't exist: {}",
                tile_path.display()
            );
            *cache_count += 1;
        }

        let mut expected_edge_props: BTreeSet<String> =
            ["tile_level", "road_class"].map(str::to_owned).into();
        let mut expected_node_props: BTreeSet<String> =
            ["tile_level", "node_id", "type", "traffic_signal"]
                .map(str::to_owned)
                .into();
        let mut edge_props_size = expected_edge_props.len();
        let mut node_props_size = expected_node_props.len();
        // we need a separate size because of edge_id, which is 2 attributes in the tiles
        // and only one in the controller
        if filter_action == FilterAction::Include {
            if filter_attribute.starts_with("edge") {
                if filter_attribute.starts_with("edge.live_speed_") {
                    edge_props_size += 8;
                } else if filter_attribute.ends_with(".id") {
                    // it's 2 attributes in the tiles
                    edge_props_size += 1;
                }
                expected_edge_props.insert(filter_attribute.to_owned());
                edge_props_size += 1;
            } else if filter_attribute.starts_with("node") || filter_attribute.starts_with("admin")
            {
                expected_node_props.insert(filter_attribute.to_owned());
                node_props_size += 1;
            }
        } else {
            // need to go the other way around: from the full set we want to remove one
            let add_to_expected = |arr: Vec<ld::Attr>, expected: &mut BTreeSet<String>| {
                let mut found = 0;
                for (_, attr) in arr {
                    if attr != filter_attribute {
                        expected.insert(attr.to_owned());
                        found += 1;
                    }
                }
                found
            };
            edge_props_size +=
                add_to_expected(ld::shared_edge_attributes(), &mut expected_edge_props);
            edge_props_size +=
                add_to_expected(ld::forward_edge_attributes(), &mut expected_edge_props);
            edge_props_size +=
                add_to_expected(ld::reverse_edge_attributes(), &mut expected_edge_props);
            edge_props_size += add_to_expected(
                ld::forward_live_speed_attributes(),
                &mut expected_edge_props,
            );
            edge_props_size += add_to_expected(
                ld::reverse_live_speed_attributes(),
                &mut expected_edge_props,
            );
            node_props_size += add_to_expected(ld::node_attributes(), &mut expected_node_props);

            // need to add a few manually, bcs they're not part of the above maps
            if filter_attribute != "edge.id" {
                expected_edge_props.insert("edge.id".to_owned());
                // in the tiles it's 2 attributes
                edge_props_size += 2;
            }
            if filter_attribute != "admin.country_code" {
                expected_node_props.insert("admin.country_code".to_owned());
                node_props_size += 1;
            }
            if filter_attribute != "admin.state_code" {
                expected_node_props.insert("admin.state_code".to_owned());
                node_props_size += 1;
            }
        }
        let tile_filter = decode(&tile_data_filter);

        assert!(
            layer(&tile_filter, "edges").is_some_and(|l| !l.features.is_empty()),
            "{trace}"
        );
        assert!(
            layer(&tile_filter, "nodes").is_some_and(|l| !l.features.is_empty()),
            "{trace}"
        );

        let check = |layer: &pb::tile::Layer,
                     size: usize,
                     expected: &BTreeSet<String>,
                     to_flag: &HashMap<&str, &str>,
                     what: &str| {
            let feature = &layer.features[0];
            assert_eq!(feature.tags.len() / 2, size, "{trace}: {what} properties");
            for key in property_keys(layer, feature) {
                let lookup = to_flag.get(key.as_str()).map_or(key.as_str(), |f| *f);
                assert!(
                    expected.contains(lookup),
                    "{trace}: {what} should have property: {key}"
                );
            }
        };
        for layer in &tile_filter.layers {
            assert!(!layer.features.is_empty(), "{trace}");
            match layer.name.as_str() {
                "edges" => check(
                    layer,
                    edge_props_size,
                    &expected_edge_props,
                    &edge_prop_to_flag,
                    "Edge",
                ),
                "nodes" => check(
                    layer,
                    node_props_size,
                    &expected_node_props,
                    &node_prop_to_flag,
                    "Node",
                ),
                _ => {}
            }
        }

        tile_data_filter.len()
    };

    let mut cache_count = 0;
    // no cache allowed, filter include
    let _no_cache_size = test_tile_filter(
        8,
        "edge.speed_forward",
        FilterAction::Include,
        &map_no_cache,
        &mut cache_count,
    );
    test_tile_filter(
        8,
        "node.time_zone",
        FilterAction::Include,
        &map_no_cache,
        &mut cache_count,
    );
    // no cache allowed, filter exclude
    test_tile_filter(
        8,
        "edge.speed_forward",
        FilterAction::Exclude,
        &map_no_cache,
        &mut cache_count,
    );
    test_tile_filter(
        8,
        "node.time_zone",
        FilterAction::Exclude,
        &map_no_cache,
        &mut cache_count,
    );
    assert_eq!(cache_count, 0);

    // cold cache
    // cache allowed, filter include
    let cold_size = test_tile_filter(14, "edge.id", FilterAction::Include, map, &mut cache_count);
    test_tile_filter(
        14,
        "edge.live_speed_forward",
        FilterAction::Include,
        map,
        &mut cache_count,
    );
    // cache allowed, filter exclude
    test_tile_filter(14, "edge.id", FilterAction::Exclude, map, &mut cache_count);
    test_tile_filter(
        14,
        "node.private_access",
        FilterAction::Exclude,
        map,
        &mut cache_count,
    );
    assert_eq!(cache_count, 4);

    // warm cache
    cache_count = 0;
    // cache allowed, filter include
    let warm_size = test_tile_filter(14, "edge.id", FilterAction::Include, map, &mut cache_count);
    test_tile_filter(
        14,
        "node.access",
        FilterAction::Include,
        map,
        &mut cache_count,
    );
    // cache allowed, filter exclude
    test_tile_filter(14, "edge.id", FilterAction::Exclude, map, &mut cache_count);
    test_tile_filter(
        14,
        "admin.country_code",
        FilterAction::Exclude,
        map,
        &mut cache_count,
    );
    assert_eq!(cache_count, 4);

    assert_eq!(cold_size, warm_size);
    // TODO: for some reason the tiles with no cache a magnitude smaller than the ones with cache
    // assert_eq!(cold_size, no_cache_size);
}
