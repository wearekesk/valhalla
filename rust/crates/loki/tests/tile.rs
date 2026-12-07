//! `/tile` (`src/loki/tile_action.cc`, `valhalla/loki/tiles.h`) on synthetic tiles. The
//! upstream coverage is `test/gurka/test_vector_tiles.cc` (gurka agents); these check the
//! layer contents, the attribute controller, layer exclusion and the cache.

#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::case_sensitive_file_extension_comparisons
)]

mod common;

use std::collections::HashSet;
use std::sync::Arc;

use loki::geo::ll;
use loki::graph::{GraphAccess, TileMapReader};
use loki::mvt::{self, FeatureBuilder, GeomType, Point, TileBuilder, Value};
use loki::pbf::OptionsExt;
use loki::tile::{make_temp_name, mvt_local_path, tile_to_bbox};
use loki::worker::{LokiDeps, LokiWorker};
use proto::options::Action;
use proto::{Api, Options, Tile, TileOptions, tile};

use common::{ALL_ACTIONS, GraphSpec, TestFactory, make_config_with};

#[test]
fn tile_mvt_local_path() {
    assert_eq!(
        mvt_local_path(0, 0, 0, "/c").to_string_lossy(),
        "/c/0/000.mvt"
    );
    assert_eq!(
        mvt_local_path(1, 1, 1, "/c").to_string_lossy(),
        "/c/1/003.mvt"
    );
    // 2^14 * 2^14 - 1 has 9 digits: 2 directories and the file
    assert_eq!(
        mvt_local_path(14, 8425, 5405, "/c").to_string_lossy(),
        "/c/14/088/563/945.mvt"
    );
    // 10 digits are padded to 12
    assert_eq!(
        mvt_local_path(17, 1, 2, "/c").to_string_lossy(),
        "/c/17/000/000/262/145.mvt"
    );
}

#[test]
fn tile_make_temp_name() {
    let a = make_temp_name("_XXXXXX.tmp");
    assert_eq!(a.len(), 11);
    assert!(a.starts_with('_') && a.ends_with(".tmp"));
    assert!(a[1..7].chars().all(|c| c.is_ascii_alphanumeric()));
    assert_eq!(make_temp_name("no_template"), "no_template");
}

#[test]
fn tile_to_bbox_web_mercator() {
    let b = tile_to_bbox(0, 0, 0);
    assert_eq!((b.minx, b.maxx), (-180.0, 180.0));
    assert!((b.maxy - 85.051_128_779_806_59).abs() < 1e-9);
    assert!((b.miny + 85.051_128_779_806_59).abs() < 1e-9);
    let b = tile_to_bbox(1, 0, 1);
    assert_eq!((b.minx, b.maxx), (0.0, 180.0));
    assert!(b.miny.abs() < 1e-9);
}

#[test]
fn tile_writer_layout() {
    // vtzero layout: version, name, extent, features, keys, values; type before id
    let mut t = TileBuilder::new();
    let li = t.add_layer("l");
    let empty = t.add_layer("empty");
    let lb = &mut t.layers[li];
    let k = lb.add_key_without_dup_check("k");
    let mut f = FeatureBuilder::typed(GeomType::Point);
    f.set_id(7);
    f.add_point(Point::new(1, -1));
    f.add_property(lb, k, &Value::Uint(3));
    f.commit(lb);
    let mut f = FeatureBuilder::typed(GeomType::Linestring);
    f.add_linestring(&[
        Point::new(0, 0),
        Point::new(2, 0),
        Point::new(2, 0),
        Point::new(2, 2),
    ]);
    f.add_property(lb, k, &Value::Uint(3));
    f.commit(lb);
    assert_eq!(t.layers[empty].num_features(), 0);
    let bytes = t.serialize();
    // one layer, the empty one is dropped
    let decoded = mvt::decode(&bytes).unwrap();
    assert_eq!(decoded.layers.len(), 1);
    let l = &decoded.layers[0];
    assert_eq!((l.version, l.name.as_str(), l.extent), (2, "l", Some(4096)));
    assert_eq!(l.keys, vec!["k".to_string()]);
    // the value is deduplicated
    assert_eq!(l.values.len(), 1);
    assert_eq!(l.values[0].uint_value, Some(3));
    assert_eq!(l.features[0].id, Some(7));
    assert_eq!(l.features[0].geometry, vec![9, 2, 1]);
    assert_eq!(l.features[0].tags, vec![0, 0]);
    // the zero length segment is dropped
    assert_eq!(l.features[1].geometry, vec![9, 0, 0, 18, 4, 0, 0, 4]);
    // field order of the layer message
    let layer_bytes = &bytes[2..];
    assert_eq!(&layer_bytes[..2], &[15 << 3, 2]);
    assert_eq!(layer_bytes[2], 1 << 3 | 2);
    // field order of the first feature: type, id, geometry, tags
    let feature = &layer_bytes[layer_bytes.iter().position(|&b| b == (2 << 3 | 2)).unwrap() + 2..];
    assert_eq!(&feature[..4], &[3 << 3, 1, 1 << 3, 7]);
}

fn town_worker(cache_dir: &str) -> LokiWorker {
    // two parallel streets and a cross street around (5.1, 52.1)
    let nodes = vec![
        ll(5.100, 52.100),
        ll(5.101, 52.100),
        ll(5.102, 52.100),
        ll(5.101, 52.101),
    ];
    let mut spec = GraphSpec {
        nodes,
        edges: Vec::new(),
    };
    spec.road(0, 1, "Main Street");
    spec.road(1, 2, "Main Street");
    spec.road(1, 3, "Side Street");
    let reader: Arc<dyn GraphAccess> = Arc::new(common::build(&spec));
    let deps = LokiDeps {
        factory: Arc::new(TestFactory),
        connectivity: None,
        sample: None,
        route_matcher: None,
    };
    LokiWorker::new(&make_config_with(&ALL_ACTIONS, cache_dir), reader, deps).expect("worker")
}

/// The web mercator tile containing (5.101, 52.1005) at zoom `z`.
fn tile_api(z: u32) -> Api {
    let n = f64::from(1u32 << z);
    let lat = 52.1005f64.to_radians();
    let x = ((5.101 + 180.0) / 360.0 * n) as u32;
    let y = ((1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0 * n) as u32;
    let options = Options {
        action: Action::Tile as i32,
        tile_xyz: Some(Tile {
            has_x: Some(tile::HasX::X(x)),
            has_y: Some(tile::HasY::Y(y)),
            has_z: Some(tile::HasZ::Z(z)),
        }),
        ..Default::default()
    };
    Api {
        options: Some(options),
        ..Default::default()
    }
}

fn layer<'a>(t: &'a mvt::pb::Tile, name: &str) -> Option<&'a mvt::pb::tile::Layer> {
    t.layers.iter().find(|l| l.name == name)
}

#[test]
fn tile_render_layers() {
    let mut w = town_worker("");
    let bytes = w.render_tile(&mut tile_api(14)).expect("tile");
    let t = mvt::decode(&bytes).unwrap();
    let edges = layer(&t, "edges").expect("edges layer");
    // one feature per edge pair
    assert_eq!(edges.features.len(), 3);
    // only the base properties without verbose
    assert_eq!(
        edges.keys,
        vec!["tile_level".to_string(), "road_class".to_string()]
    );
    let nodes = layer(&t, "nodes").expect("nodes layer");
    assert_eq!(nodes.features.len(), 4);
    assert_eq!(
        nodes.keys,
        ["tile_level", "node_id", "type", "traffic_signal"]
            .map(String::from)
            .to_vec()
    );
    // no shortcuts, restrictions nor incidents: empty layers are not written
    assert!(layer(&t, "shortcuts").is_none());
    assert!(layer(&t, "access_restrictions").is_none());
    assert!(layer(&t, "incidents").is_none());

    // verbose returns all attributes
    let mut api = tile_api(14);
    api.options.as_mut().unwrap().set_verbose(true);
    let t = mvt::decode(&w.render_tile(&mut api).unwrap()).unwrap();
    let edges = layer(&t, "edges").unwrap();
    for k in [
        "speed:fwd",
        "access:bwd",
        "osm_id",
        "edge_id:fwd",
        "edge_id:bwd",
        "live_speed:fwd:congestion3",
    ] {
        assert!(edges.keys.iter().any(|x| x == k), "{k}");
    }
    let nodes = layer(&t, "nodes").unwrap();
    assert!(nodes.keys.iter().any(|x| x == "iso_3166_1"));
}

#[test]
fn tile_render_zoom_limits() {
    let mut w = town_worker("");
    // below the lowest zoom of any road class nothing is rendered
    assert_eq!(w.render_tile(&mut tile_api(6)).unwrap(), [] as [u8; 0]);
    // residential roads show from zoom 13
    let t = mvt::decode(&w.render_tile(&mut tile_api(12)).unwrap()).unwrap();
    assert!(layer(&t, "edges").is_none());
    // beyond the last zoom clients overzoom
    let e = w.render_tile(&mut tile_api(15)).unwrap_err();
    assert_eq!(e.code, 175);
    assert!(e.message.ends_with(": 14"), "{}", e.message);
}

#[test]
fn tile_render_exclude_layers_and_filters() {
    let mut w = town_worker("");
    let mut api = tile_api(14);
    let o = api.options.as_mut().unwrap();
    o.tile_options = Some(TileOptions {
        exclude_layers: vec!["nodes".to_string()],
    });
    o.filter_action = proto::FilterAction::Include as i32;
    o.filter_attributes = vec!["edge.speed_forward".to_string()];
    let t = mvt::decode(&w.render_tile(&mut api).unwrap()).unwrap();
    assert!(layer(&t, "nodes").is_none());
    let edges = layer(&t, "edges").unwrap();
    assert_eq!(
        edges.keys,
        ["tile_level", "road_class", "speed:fwd"]
            .map(String::from)
            .to_vec()
    );
}

#[test]
fn tile_render_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("mvt");
    let mut w = town_worker(&cache.to_string_lossy());
    let api = tile_api(14);
    let o = api.options.clone().unwrap();
    let xyz = o.tile_xyz.unwrap();
    let (Some(tile::HasX::X(x)), Some(tile::HasY::Y(y))) = (xyz.has_x, xyz.has_y) else {
        unreachable!()
    };
    let path = mvt_local_path(14, x, y, &cache.to_string_lossy());

    // the cached tile has every attribute, the response only the requested ones
    let fresh = w.render_tile(&mut api.clone()).unwrap();
    assert!(path.exists());
    let cached_full = mvt::decode(&std::fs::read(&path).unwrap()).unwrap();
    assert!(layer(&cached_full, "edges").unwrap().keys.len() > 2);
    let t = mvt::decode(&fresh).unwrap();
    assert_eq!(layer(&t, "edges").unwrap().keys.len(), 2);

    // served from the cache the same way
    let again = w.render_tile(&mut api.clone()).unwrap();
    assert_eq!(again, fresh);
    let mut verbose = api;
    verbose.options.as_mut().unwrap().set_verbose(true);
    assert_eq!(
        w.render_tile(&mut verbose).unwrap(),
        std::fs::read(&path).unwrap()
    );

    let names: HashSet<String> = cached_full.layers.iter().map(|l| l.name.clone()).collect();
    assert!(names.contains("edges") && names.contains("nodes"));
    let _ = TileMapReader::default();
}
