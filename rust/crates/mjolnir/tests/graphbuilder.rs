//! Port of `test/graphbuilder.cc`.

#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::cast_possible_truncation,
    clippy::manual_midpoint,
    clippy::field_reassign_with_default,
    unused_variables,
    unused_assignments
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use baldr::graphconstants::{RoadClass, Use};
use baldr::{GraphId, NodeInfo, TileHierarchy};
use config::Config;
use midgard::PointLL;
use mjolnir::admin::{
    Aabb, get_admin_info, get_multi_poly_id_with_admins, get_time_zones, open_admin_source,
};
use mjolnir::directededgebuilder::{DirectedEdgeArgs, build_directed_edge};
use mjolnir::graphbuilder;
use mjolnir::graphtilebuilder::{GraphTileBuilder, read_tile};
use mjolnir::osmdata::OSMData;
use mjolnir::osmway::OSMWay;
use mjolnir::pbfgraphparser::PBFGraphParser;

fn source(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(name)
}

/// `HarrisburgTestSuiteEnv::SetUp`: the parser outputs shared (read only) by every test.
struct Parsed {
    dir: tempfile::TempDir,
}

impl Parsed {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

fn parsed() -> &'static Parsed {
    static P: OnceLock<Parsed> = OnceLock::new();
    P.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
        let pt = Config::from_value(serde_json::json!({
            "tile_dir": dir.path().join("unused").to_string_lossy(),
            "id_table_size": 1000
        }))
        .unwrap();
        let input = vec![
            source("test/data/harrisburg.osm.pbf")
                .to_string_lossy()
                .into_owned(),
        ];
        let mut osmdata = PBFGraphParser::parse_ways(
            &pt,
            &input,
            &f("test_ways_harrisburg.bin"),
            &f("test_way_nodes_harrisburg.bin"),
            &f("test_access_harrisburg.bin"),
        )
        .unwrap();
        PBFGraphParser::parse_relations(
            &pt,
            &input,
            &f("test_from_complex_restrictions_harrisburg.bin"),
            &f("test_to_complex_restrictions_harrisburg.bin"),
            &mut osmdata,
        )
        .unwrap();
        PBFGraphParser::parse_nodes(
            &pt,
            &input,
            &f("test_way_nodes_harrisburg.bin"),
            &f("test_bss_nodes_harrisburg.bin"),
            &f("test_linguistic_node_harrisburg.bin"),
            &mut osmdata,
        )
        .unwrap();
        Parsed { dir }
    })
}

/// The per-test working files; the parser outputs stay shared.
struct Work {
    dir: tempfile::TempDir,
}

impl Work {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn tile_dir(&self) -> PathBuf {
        self.dir.path().join("graphbuilder_tiles")
    }
    fn f(&self, n: &str) -> PathBuf {
        self.dir.path().join(n)
    }
    fn config(&self) -> Config {
        Config::from_value(serde_json::json!({
            "mjolnir": { "tile_dir": self.tile_dir().to_string_lossy(), "concurrency": 1 }
        }))
        .unwrap()
    }
    fn build_edges(&self, config: &Config) -> BTreeMap<GraphId, usize> {
        let p = parsed();
        graphbuilder::build_edges(
            config,
            &p.file("test_ways_harrisburg.bin"),
            &p.file("test_way_nodes_harrisburg.bin"),
            &self.f("test_nodes_harrisburg.bin"),
            &self.f("test_edges_harrisburg.bin"),
        )
        .unwrap()
    }
    fn build(&self, config: &Config, osm_data: &OSMData, tiles: &BTreeMap<GraphId, usize>) {
        let p = parsed();
        graphbuilder::build(
            config,
            osm_data,
            &p.file("test_ways_harrisburg.bin"),
            &p.file("test_way_nodes_harrisburg.bin"),
            &self.f("test_nodes_harrisburg.bin"),
            &self.f("test_edges_harrisburg.bin"),
            &self.f("test_edge_shapes_harrisburg.bin"),
            &self.f("test_edge_node_ids_harrisburg.bin"),
            &p.file("test_from_complex_restrictions_harrisburg.bin"),
            &p.file("test_to_complex_restrictions_harrisburg.bin"),
            &p.file("test_linguistic_node_harrisburg.bin"),
            tiles,
        )
        .unwrap();
    }
}

/// `GraphReader::GetTileSet(level)`.
fn tile_set(tile_dir: &Path, level: u32) -> Vec<GraphId> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "gph") {
                    out.push(p);
                }
            }
        }
    }
    let mut files = Vec::new();
    walk(&tile_dir.join(level.to_string()), &mut files);
    let mut ids: Vec<GraphId> = files
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(tile_dir)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            GraphId::from_tile_path(&rel).unwrap()
        })
        .collect();
    ids.sort();
    ids
}

#[test]
fn graph_builder_test_construct_edges() {
    let w = Work::new();
    let config = w.config();
    let osm_data = OSMData::default();
    let tiles = w.build_edges(&config);
    assert_eq!(tiles.len(), 4);
    assert_eq!(tiles[&GraphId::from_value(5993698)], 0);
    assert_eq!(tiles[&GraphId::from_value(5993706)], 3125);
    assert_eq!(tiles[&GraphId::from_value(6005218)], 3154);
    assert_eq!(tiles[&GraphId::from_value(6005226)], 8997);
    let _ = std::fs::remove_dir_all(w.tile_dir());
    w.build(&config, &osm_data, &tiles);
    assert_eq!(tile_set(&w.tile_dir(), 2).len(), 4);
    std::fs::remove_dir_all(w.tile_dir()).unwrap();
    assert!(!w.tile_dir().exists());
}

#[test]
fn graphbuilder_test_construct_edges_subset() {
    let w = Work::new();
    let config = w.config();
    let osm_data = OSMData::default();
    let _ = w.build_edges(&config);
    let tiles: BTreeMap<GraphId, usize> = [(GraphId::from_value(5993698), 0)].into_iter().collect();
    let _ = std::fs::remove_dir_all(w.tile_dir());
    w.build(&config, &osm_data, &tiles);
    let set = tile_set(&w.tile_dir(), 2);
    assert_eq!(set.len(), 1);
    assert!(
        read_tile(&w.tile_dir(), GraphId::from_value(5993698))
            .unwrap()
            .is_some()
    );
}

fn de_builder(length: f64) -> mjolnir::Result<baldr::DirectedEdge> {
    build_directed_edge(
        &OSMWay::default(),
        &DirectedEdgeArgs {
            endnode: GraphId::new(123, 2, 8),
            forward: true,
            length,
            speed: 1,
            truck_speed: 1,
            use_: Use::Road,
            rc: RoadClass::Motorway,
            localidx: 0,
            signal: false,
            stop_sign: false,
            yield_sign: false,
            minor: false,
            restrictions: 0,
            bike_network: 0,
            reclass_ferry: false,
            rc_hierarchy: RoadClass::Invalid,
        },
    )
}

#[test]
fn graphbuilder_test_de_builder_length() {
    let f = |x: f32| f64::from(x);
    let a = PointLL::new(f(-160.096619), f(21.997619));
    let b = PointLL::new(f(-90.037697), 41.004531);
    let shape1 = [a, b, a];
    assert!(de_builder(midgard::util::length(&shape1)).is_ok());
    let shape2 = [a, b, a, b];
    assert!(de_builder(midgard::util::length(&shape2)).is_err());
}

#[test]
#[ignore = "needs the tz fixture: run `cargo xtask fixtures build_timezones` first"]
fn graphbuilder_new_timezones() {
    let root = std::env::var_os("VALHALLA_FIXTURES_DIR").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
        std::path::PathBuf::from,
    );
    let db = open_admin_source(&root.join("test/data/tz.sqlite")).expect("tz db");
    let tzdb = baldr::datetime::get_tz_db();
    let idx = |n: &str| tzdb.to_index(n).unwrap() as u32;
    let mut node = NodeInfo::default();

    let polys = get_time_zones(
        db.as_ref(),
        &Aabb::new(-106.450948, 31.669746, -106.386046, 31.724371),
        &idx,
    )
    .unwrap();
    let first = polys.iter().next().unwrap().0;
    assert_eq!(first, idx("America/Ciudad_Juarez"));
    node.set_timezone(first).unwrap();
    assert_eq!(node.timezone() & 511, idx("America/Ojinaga"));
    assert_eq!(node.timezone() >> 9, 1);

    let polys = get_time_zones(
        db.as_ref(),
        &Aabb::new(62.41766759, 51.37601571, 64.83104595, 52.71089583),
        &idx,
    )
    .unwrap();
    let first = polys.iter().next().unwrap().0;
    assert_eq!(first, idx("Asia/Qostanay"));
    node.set_timezone(first).unwrap();
    assert_eq!(node.timezone() & 511, idx("Asia/Qyzylorda"));
    assert_eq!(node.timezone() >> 9, 1);
}

#[test]
fn graphbuilder_admin_bbox() {
    let db = open_admin_source(&source("test/data/language_admin.sqlite")).expect("admin db");
    let tiling = &TileHierarchy::levels().last().unwrap().tiles;
    let id = GraphId::from_value(811462);
    let dir = tempfile::tempdir().unwrap();
    let mut graphtile = GraphTileBuilder::new(dir.path(), id, false, true).unwrap();
    // like the C++, the raw id value is used as the tile index
    let bbox = tiling.tile_bounds_id(811462);
    let info = get_admin_info(
        db.as_ref(),
        &Aabb::new(bbox.minx(), bbox.miny(), bbox.maxx(), bbox.maxy()),
        &mut graphtile,
    )
    .unwrap();
    let admin_name = |g: &GraphTileBuilder, i: u32| {
        let a = g.admins_builder(i as usize).unwrap();
        format!("{}/{}", a.country_iso(), a.state_iso())
    };
    assert_eq!(info.polys.len(), 3);
    assert_eq!(admin_name(&graphtile, 0), "/");
    assert_eq!(admin_name(&graphtile, 1), "BE/VLG");
    assert_eq!(admin_name(&graphtile, 2), "BE/WAL");
    assert_eq!(admin_name(&graphtile, 3), "BE/");
    assert_eq!(info.language_polys.len(), 4);
    let at = |lng: f64, lat: f64| get_multi_poly_id_with_admins(&info.polys, lng, lat, &graphtile);
    assert_eq!(
        admin_name(&graphtile, at(bbox.minx(), bbox.miny())),
        "BE/VLG"
    );
    assert_eq!(
        admin_name(&graphtile, at(bbox.maxx(), bbox.miny())),
        "BE/VLG"
    );
    assert_eq!(
        admin_name(&graphtile, at(bbox.minx(), bbox.maxy())),
        "BE/VLG"
    );
    assert_eq!(
        admin_name(&graphtile, at(bbox.maxx(), bbox.maxy())),
        "BE/VLG"
    );
    assert_eq!(
        admin_name(
            &graphtile,
            at((bbox.minx() + bbox.maxx()) / 2.0, bbox.miny())
        ),
        "BE/WAL"
    );
}

#[test]
fn graph_builder_config_dataset_id() {
    let w = Work::new();
    let mut config = w.config();
    let mut osm_data = OSMData::default();
    osm_data.max_changeset_id_ = 555;
    let tiles = w.build_edges(&config);
    let build_and_check = |config: &Config, expected: u64| {
        let _ = std::fs::remove_dir_all(w.tile_dir());
        w.build(config, &osm_data, &tiles);
        for id in tile_set(&w.tile_dir(), 2) {
            let t = read_tile(&w.tile_dir(), id).unwrap().unwrap();
            assert_eq!(t.header().dataset_id(), expected);
        }
    };
    config.put("mjolnir.dataset_id", &424242u64).unwrap();
    build_and_check(&config, 424242);
    let config = w.config();
    build_and_check(&config, 555);
}

/// Building with 1 and with several threads gives byte-identical tiles.
#[test]
fn graph_builder_thread_count_determinism() {
    let read_all = |dir: &Path| -> Vec<(GraphId, Vec<u8>)> {
        tile_set(dir, 2)
            .into_iter()
            .map(|id| {
                let p = dir.join(baldr::GraphTile::file_suffix(id, ".gph", None).unwrap());
                (id, std::fs::read(p).unwrap())
            })
            .collect()
    };
    let osm_data = OSMData::default();
    let mut outputs = Vec::new();
    for threads in [1u32, 4] {
        let w = Work::new();
        let mut config = w.config();
        config.put("mjolnir.concurrency", &threads).unwrap();
        let tiles = w.build_edges(&config);
        w.build(&config, &osm_data, &tiles);
        outputs.push(read_all(&w.tile_dir()));
    }
    assert_eq!(outputs[0].len(), 4);
    assert_eq!(outputs[0], outputs[1]);
}
