//! Port of `test/elevation_builder.cc`. The C++ target is disabled upstream (issue #3740: it
//! needs `prime_server`, a tile server and pre-built `test/data/elevationbuild` tiles), so these
//! tests are kept `#[ignore]` with that reason. The download/hash comparison tests depend on
//! a running tile server and geofabrik downloads and are not ported.

use std::collections::HashSet;
use std::path::Path;

use baldr::GraphId;
use baldr::graphconstants::Use;
use midgard::PointLL;
use mjolnir::graphtilebuilder::GraphTileBuilder;

const POSTING_INTERVAL: f64 = 60.0;
const TEST_TILE_DIR: &str = "test/data/elevationbuild";

fn full_to_relative_path(root_dir: &str, paths: Vec<String>) -> Vec<String> {
    if root_dir.is_empty() || paths.is_empty() {
        return paths;
    }
    paths
        .into_iter()
        .map(|p| match p.rfind(root_dir) {
            Some(pos) => p[pos + root_dir.len()..].to_string(),
            None => p,
        })
        .collect()
}

fn clear(dir: &str) -> bool {
    let p = Path::new(dir);
    if !p.exists() {
        return false;
    }
    if !p.is_dir() {
        return std::fs::remove_file(p).is_ok();
    }
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    true
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_full_to_relative_path_valid_input() {
    let tests = [
        ("/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp", "/valhalla-internal/build/test/data/utrecht_tiles", "/0/003/196.gp"),
        ("/valhalla-internal/build/test/data/utrecht_tiles/1/051/305.gph", "/valhalla-internal/build/test/data/utrecht_tiles", "/1/051/305.gph"),
        ("/utrecht_tiles/build/test/data/utrecht_tiles/1/051/305.gph", "utrecht_tiles", "/1/051/305.gph"),
        ("/utrecht_tiles/utrecht_tiles/utrecht_tiles/utrecht_tiles/utrecht_tiles/1/051/305.gph", "utrecht_tiles", "/1/051/305.gph"),
        ("/utrecht_tiles/build/test/data/utrecht_tiles/1/051/305.gph", "data", "/utrecht_tiles/1/051/305.gph"),
        ("/data/build/test/data/utrecht_tiles/1/051/305.gph", "data", "/utrecht_tiles/1/051/305.gph"),
        ("/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph", "/valhalla-internal/build/test/data/utrecht_tiles", "/2/000/818/660.gph"),
        ("/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp", "", "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp"),
        ("", "/valhalla-internal/build/test/data/utrecht_tiles", ""),
        ("/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph", "/tmp", "/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph"),
    ];
    for (path, pattern, res) in tests {
        assert_eq!(full_to_relative_path(pattern, vec![path.to_string()])[0], res);
    }
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_full_to_relative_path_invalid_input() {
    let tests = [
        ("/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph", "1", "96.gph"),
        ("/valhalla-internal/build/test/data/utrecht_tiles/1/051/3o5.gph", "/valhalla-internal/build/test/data/utrecht_tiles", "/1/051/3o5.gph"),
        ("$", "/valhalla-internal/build/test/data/utrecht_tiles", "$"),
        ("/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph", "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph", ""),
    ];
    for (path, pattern, res) in tests {
        assert_eq!(full_to_relative_path(pattern, vec![path.to_string()])[0], res);
    }
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_clear_valid_input() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("save_file_input");
    for t in ["utrecht_tiles/0/003/196.gph", "utrecht_tiles/1/051/305.gph", "utrecht_tiles/2/000/818/660.gph"] {
        let p = root.join(t);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"").unwrap();
    }
    assert!(clear(&root.join("utrecht_tiles/2/000/818/660.gph").to_string_lossy()));
    assert!(clear(&root.to_string_lossy()));
    assert!(!root.join("utrecht_tiles").exists());
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_clear_invalid_input() {
    assert!(!clear(".foobar"));
}

fn get_coord(tile_dir: &str, tile: &str) -> HashSet<(u64, u64)> {
    if tile_dir.is_empty() || tile.is_empty() {
        return HashSet::new();
    }
    let id = GraphId::from_tile_path(&format!("{tile_dir}{tile}")).unwrap();
    let mut tb = GraphTileBuilder::new(tile_dir, id, true, true).unwrap();
    tb.header_builder_mut().set_has_elevation(true);
    let t = tb.tile().unwrap().clone();
    let mut cache = HashSet::new();
    let mut result = HashSet::new();
    for e in t.directed_edges() {
        if !cache.insert(e.edgeinfo_offset()) {
            continue;
        }
        let shape = t.edgeinfo(e).unwrap().shape().unwrap();
        if !e.tunnel() && e.use_type() != Use::Ferry {
            let resampled: Vec<PointLL> = if f64::from(e.length()) < POSTING_INTERVAL * 3.0 || e.bridge() {
                vec![shape[0], shape[shape.len() - 1]]
            } else {
                midgard::util::resample_spherical_polyline(&shape, POSTING_INTERVAL, false)
            };
            for p in resampled {
                result.insert((p.lng().to_bits(), p.lat().to_bits()));
            }
        }
    }
    result
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn elevation_builder_get_coord() {
    assert!(get_coord(&format!("{TEST_TILE_DIR}/tile_dir"), "").is_empty());
    assert!(get_coord("", "/0/003/196.gph").is_empty());
    assert!(!get_coord(&format!("{TEST_TILE_DIR}/tile_dir"), "/0/003/196.gph").is_empty());
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn elevation_builder_get_tile_ids() {
    let make = |tile_dir: Option<&str>| {
        let mut v = serde_json::json!({"mjolnir": {"concurrency": 1}, "additional_data": {"elevation": "test/data/elevation_dst/"}});
        if let Some(d) = tile_dir {
            v["mjolnir"]["tile_dir"] = serde_json::json!(d);
        }
        config::Config::from_value(v).unwrap()
    };
    let cfg = make(Some("test/data"));
    assert_eq!(mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &[]).unwrap(), vec![]);
    let cfg = make(None);
    assert_eq!(mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()]).unwrap(), vec![]);
    let cfg = make(Some("test/data/parser_tiles"));
    assert_eq!(mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()]).unwrap(), vec![]);
    let cfg = make(Some(&format!("{TEST_TILE_DIR}/tile_dir")));
    assert_ne!(mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()]).unwrap(), vec![]);
}
