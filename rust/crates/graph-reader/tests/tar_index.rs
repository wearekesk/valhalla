//! Port of `test/tar_index.cc` and the reader part of `test/graphtile.cc`
//! (`GraphTileVersion.VersionChecksum`), on the utrecht fixture and on a synthetic tileset.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

mod common;

use std::path::{Path, PathBuf};

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::VALHALLA_VERSION;
use baldr::{GraphId, GraphTile};
use common::config;
use graph_reader::GraphReader;
use serde_json::json;

fn utrecht_dir() -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data/utrecht_tiles")
}

fn dir_reader(dir: &Path) -> GraphReader {
    GraphReader::new(&config(
        json!({"tile_dir": dir.to_str().unwrap(), "tile_extract": ""}),
    ))
    .unwrap()
}

fn tar_reader(dir: &Path, tar: &Path, scan: bool) -> GraphReader {
    GraphReader::new(&config(json!({
        "tile_dir": dir.to_str().unwrap(),
        "tile_extract": tar.to_str().unwrap(),
        "data_processing": {"scan_tar": scan},
    })))
    .unwrap()
}

fn traffic_tar(dir: &Path, tar: &Path) {
    let reader_tar = tar_reader(dir, tar, false);
    let reader_dir = dir_reader(dir);
    let tiles = reader_dir.get_tile_set();
    assert_ne!(tiles.len(), 0);
    for tile_id in tiles {
        let dir_tile = reader_dir.get_graph_tile(tile_id).unwrap();
        let tar_tile = reader_tar.get_graph_tile(tile_id).unwrap();
        assert_eq!(
            bytemuck::bytes_of(dir_tile.header()),
            bytemuck::bytes_of(tar_tile.header())
        );
    }
}

fn get_graph_tile_header(dir: &Path, tar: &Path) {
    let reader_tar = tar_reader(dir, tar, false);
    let reader_dir = dir_reader(dir);

    assert!(
        reader_dir
            .get_graph_tile_header(GraphId::default())
            .is_none()
    );
    // no file on disk for this tile
    assert!(
        reader_dir
            .get_graph_tile_header(GraphId::new(999_999, 2, 0))
            .is_none()
    );
    assert!(
        reader_tar
            .get_graph_tile_header(GraphId::new(999_999, 2, 0))
            .is_none()
    );

    // a file too small to hold a header, in a tile dir of its own: tests run in parallel and the
    // others scan `dir`
    let truncated_dir = tempfile::tempdir().unwrap();
    let truncated_id = GraphId::new(999_998, 2, 0);
    let truncated_path = truncated_dir
        .path()
        .join(GraphTile::file_suffix(truncated_id, SUFFIX_NON_COMPRESSED, None).unwrap());
    std::fs::create_dir_all(truncated_path.parent().unwrap()).unwrap();
    std::fs::write(&truncated_path, "not a tile").unwrap();
    assert!(
        dir_reader(truncated_dir.path())
            .get_graph_tile_header(truncated_id)
            .is_none()
    );

    for tile_id in reader_dir.get_tile_set() {
        // nothing cached yet: read from the file / the mmapped extract
        let dir_header = reader_dir.get_graph_tile_header(tile_id).unwrap();
        let tar_header = reader_tar.get_graph_tile_header(tile_id).unwrap();

        let tile = reader_dir.get_graph_tile(tile_id).unwrap();
        assert_eq!(
            bytemuck::bytes_of(&dir_header),
            bytemuck::bytes_of(tile.header())
        );
        assert_eq!(
            bytemuck::bytes_of(&tar_header),
            bytemuck::bytes_of(tile.header())
        );

        // the tile is cached now
        let cached_header = reader_dir.get_graph_tile_header(tile_id).unwrap();
        assert_eq!(
            bytemuck::bytes_of(&cached_header),
            bytemuck::bytes_of(tile.header())
        );
    }
}

fn check_scan_tar(dir: &Path, tar: &Path) {
    let reader_tar = tar_reader(dir, tar, true);
    assert_ne!(reader_tar.tile_extract_checksum().unwrap(), 0);
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn tar_indexer_test_traffic_tar() {
    traffic_tar(&utrecht_dir(), &utrecht_dir().join("tiles.tar"));
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn tar_indexer_get_graph_tile_header() {
    get_graph_tile_header(&utrecht_dir(), &utrecht_dir().join("tiles.tar"));
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn tar_indexer_check_scan_tar() {
    check_scan_tar(&utrecht_dir(), &utrecht_dir().join("tiles.tar"));
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn graph_tile_version_version_checksum() {
    let reader = dir_reader(&utrecht_dir());
    let tile = reader.get_graph_tile(GraphId::new(3196, 0, 0)).unwrap();
    assert!(tile.header().version().starts_with(VALHALLA_VERSION));
    assert!(tile.header().tile_checksum() > 0);
}

fn synthetic() -> (common::Fixture, PathBuf) {
    let g = common::two_tiles();
    let f = common::write_fixture(&g.spec);
    let tar = f.tmp.path().join("tiles.tar");
    tile_store::tar::build_extract(&f.tile_dir, &tar, None).unwrap();
    (f, tar)
}

#[test]
fn synthetic_tar_matches_dir() {
    let (f, tar) = synthetic();
    traffic_tar(&f.tile_dir, &tar);
}

#[test]
fn synthetic_get_graph_tile_header() {
    let (f, tar) = synthetic();
    get_graph_tile_header(&f.tile_dir, &tar);
}

#[test]
fn synthetic_check_scan_tar() {
    let (f, tar) = synthetic();
    check_scan_tar(&f.tile_dir, &tar);
    assert!(
        tar_reader(&f.tile_dir, &tar, false)
            .tile_extract_checksum()
            .is_none()
    );
}
