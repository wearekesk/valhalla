use std::io::Write;

use baldr::GraphTile;
use tile_store::{DirSource, GraphId, SourceKind, StoreError, TileKey, TileSource};

fn fixture_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../test/data/bin_tiles/no_bin")
}

#[test]
fn reads_fixture_tiles() {
    let src = DirSource::new(fixture_dir());
    for tileid in [501_522, 501_523] {
        let id = GraphId::new(tileid, 2, 0);
        let bytes = src.get(TileKey::Graph(id)).unwrap().expect("tile present");
        let tile = GraphTile::new(id, bytes).unwrap();
        assert_eq!(tile.header().graphid(), id);
        assert_eq!(src.contains(TileKey::Graph(id)), Some(true));
    }
    // any id within the tile resolves to the tile
    assert!(
        src.get(TileKey::Graph(GraphId::new(501_522, 2, 5)))
            .unwrap()
            .is_some()
    );
}

#[test]
fn missing_and_invalid() {
    let src = DirSource::new(fixture_dir());
    assert!(
        src.get(TileKey::Graph(GraphId::new(1, 2, 0)))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        src.contains(TileKey::Graph(GraphId::new(1, 2, 0))),
        Some(false)
    );
    assert!(src.get(TileKey::Graph(GraphId::INVALID)).unwrap().is_none());
    assert!(matches!(
        src.get(TileKey::Traffic(GraphId::new(1, 2, 0))),
        Err(StoreError::Unsupported(_))
    ));
}

#[test]
fn lists_tiles() {
    let src = DirSource::new(fixture_dir());
    let ids = src.list(None).unwrap();
    assert_eq!(
        ids,
        vec![GraphId::new(501_522, 2, 0), GraphId::new(501_523, 2, 0)]
    );
    assert!(src.list(Some(0)).unwrap().is_empty());
    let info = src.describe();
    assert_eq!(info.kind, SourceKind::Dir);
    assert_eq!(src.tileset_id(), None);
}

#[test]
fn gzip_fallback() {
    let dir = std::env::temp_dir().join(format!("tile-store-gz-{}", std::process::id()));
    let id = GraphId::new(501_523, 2, 0);
    let raw = std::fs::read(fixture_dir().join("2/000/501/523.gph")).unwrap();
    let rel = GraphTile::file_suffix(id, ".gph.gz", None).unwrap();
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&raw).unwrap();
    std::fs::write(&path, enc.finish().unwrap()).unwrap();

    let src = DirSource::new(&dir);
    let bytes = src.get(TileKey::Graph(id)).unwrap().unwrap();
    assert_eq!(bytes.as_ref(), raw.as_slice());
    assert_eq!(src.list(Some(2)).unwrap(), vec![id]);

    std::fs::write(&path, b"not gzip").unwrap();
    assert!(matches!(
        src.get(TileKey::Graph(id)),
        Err(StoreError::Integrity(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}
