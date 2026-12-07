//! Tar extract tests: port of `test/tar_index.cc` on synthetic tiles plus the PLAN §4.4 tar
//! edge cases.

mod common;

use std::collections::BTreeMap;

use common::{BUILD_ID, fixture, make_tile, missing_id};
use tile_store_backends::header;
use tile_store_backends::provisional::{DirSource, GraphId, StoreError, TileKey, TileSource};
use tile_store_backends::tar::reader::{BLOCK, INDEX_FILE};
use tile_store_backends::tar::{
    Member, TarArchive, TarSource, TrafficTarSource, build_traffic_extract, write_indexed_tar,
};

fn raw_tar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    for (name, data) in entries {
        let mut h = tar::Header::new_ustar();
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        h.set_entry_type(tar::EntryType::Regular);
        b.append_data(&mut h, name, *data).unwrap();
    }
    b.into_inner().unwrap()
}

fn index_bytes(entries: &[(u64, GraphId, u32)]) -> Vec<u8> {
    let mut v = Vec::new();
    for (off, id, size) in entries {
        v.extend_from_slice(&off.to_le_bytes());
        v.extend_from_slice(&u32::try_from(id.value).unwrap().to_le_bytes());
        v.extend_from_slice(&size.to_le_bytes());
    }
    v
}

// TarIndexer.TestTrafficTar: every tile from the dir equals the one from the tar, header included
#[test]
fn tar_tiles_match_dir_tiles() {
    let f = fixture();
    let dir = DirSource::new(&f.tile_dir);
    let tar = TarSource::open(&f.tar, None, false).unwrap().unwrap();
    assert!(tar.used_index());
    assert_eq!(tar.corrupt_blocks(), 0);
    let ids = dir.list(None).unwrap();
    assert_eq!(ids, tar.list(None).unwrap());
    assert_eq!(ids.len(), f.tiles.len());
    for id in ids {
        let a = dir.get(TileKey::Graph(id)).unwrap().unwrap();
        let b = tar.get(TileKey::Graph(id)).unwrap().unwrap();
        assert_eq!(
            &a[..header::GRAPH_TILE_HEADER_SIZE],
            &b[..header::GRAPH_TILE_HEADER_SIZE]
        );
        assert_eq!(a, b);
        assert_eq!(b.as_ptr().align_offset(8), 0);
    }
    assert_eq!(tar.tileset_id(), Some(BUILD_ID));
    assert_eq!(tar.list(Some(2)).unwrap().len(), 3);
}

// TarIndexer.GetGraphTileHeader: absent tiles, a too-small file, invalid ids
#[test]
fn absent_and_truncated_tiles() {
    let f = fixture();
    let dir = DirSource::new(&f.tile_dir);
    let tar = TarSource::open(&f.tar, None, false).unwrap().unwrap();
    assert!(
        dir.get(TileKey::Graph(GraphId::default()))
            .unwrap()
            .is_none()
    );
    let absent = GraphId::new(999_999, 2, 0);
    assert!(dir.get(TileKey::Graph(absent)).unwrap().is_none());
    assert!(tar.get(TileKey::Graph(absent)).unwrap().is_none());
    assert_eq!(tar.contains(TileKey::Graph(absent)), Some(false));
    assert_eq!(dir.contains(TileKey::Graph(absent)), Some(false));

    let truncated = GraphId::new(999_998, 2, 0);
    let p = f.tile_dir.join("2/000/999/998.gph");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "not a tile").unwrap();
    // DirSource returns the raw bytes; validation rejects them
    let raw = dir.get(TileKey::Graph(truncated)).unwrap().unwrap();
    assert!(tile_store_backends::integrity::validate_graph_tile(&raw).is_err());
    // an id inside a tile resolves to its tile
    let first = *f.tiles.keys().next().unwrap();
    let edge = GraphId::new(first.tileid(), first.level(), 17);
    assert_eq!(
        tar.get(TileKey::Graph(edge)).unwrap().unwrap()[..],
        f.tiles[&first][..]
    );
}

// TarIndexer.CheckScanTar
#[test]
fn scan_tar_checksum() {
    let f = fixture();
    let tar = TarSource::open(&f.tar, None, true).unwrap().unwrap();
    let expected = f.tiles.values().fold(0u64, |s, t| {
        s.wrapping_add_signed(i64::from(t[0].cast_signed()))
    });
    assert_eq!(tar.checksum(), Some(expected));
    assert_ne!(tar.checksum(), Some(0));
    assert_eq!(
        TarSource::open(&f.tar, None, false)
            .unwrap()
            .unwrap()
            .checksum(),
        None
    );
}

#[test]
fn index_layout_matches_build_extract() {
    let f = fixture();
    let a = TarArchive::open(&f.tar).unwrap();
    let mut names = Vec::new();
    a.for_each(|n, off, size| {
        names.push((n.to_string(), off, size));
        true
    });
    assert_eq!(names[0].0, INDEX_FILE);
    assert_eq!(names[0].1, BLOCK);
    assert_eq!(names[0].2, 16 * f.tiles.len());
    // tiles sorted by path after the index
    let tile_names: Vec<&String> = names[1..].iter().map(|n| &n.0).collect();
    let mut sorted = tile_names.clone();
    sorted.sort();
    assert_eq!(tile_names, sorted);
    // index entries point at the tile data with level | tileid << 3 ids
    let idx = tile_store_backends::tar::parse_index(&a.bytes()[BLOCK..BLOCK + names[0].2]);
    for ((id, off, size), (name, doff, dsize)) in idx.iter().zip(&names[1..]) {
        assert_eq!(*id, GraphId::from_tile_path(name).unwrap());
        assert_eq!(usize::try_from(*off).unwrap(), *doff);
        assert_eq!(*size as usize, *dsize);
    }
    // an independent reader (the tar crate) agrees on names, offsets and sizes
    let mut ar = tar::Archive::new(std::fs::File::open(&f.tar).unwrap());
    let other: Vec<(String, usize, usize)> = ar
        .entries()
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.path().unwrap().to_string_lossy().into_owned(),
                usize::try_from(e.raw_file_position()).unwrap(),
                usize::try_from(e.size()).unwrap(),
            )
        })
        .collect();
    assert_eq!(other, names);
    // padded to tarfile's 10240-byte record
    assert_eq!(a.bytes().len() % 10240, 0);
}

fn tile(id: GraphId, body: usize) -> Vec<u8> {
    make_tile(id, BUILD_ID, body)
}

#[test]
fn first_last_boundary_and_empty_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let ids = [
        GraphId::new(1, 2, 0),
        GraphId::new(2, 2, 0),
        GraphId::new(3, 2, 0),
    ];
    // exactly one block, one byte past a block, and a large one
    let tiles = [
        tile(ids[0], 512 - 272),
        tile(ids[1], 513 - 272),
        tile(ids[2], 5000),
    ];
    let members = vec![
        Member {
            name: "2/000/000/001.gph".into(),
            data: tiles[0].as_slice().into(),
        },
        Member {
            name: "empty.txt".into(),
            data: (&[][..]).into(),
        },
        Member {
            name: "2/000/000/002.gph".into(),
            data: tiles[1].as_slice().into(),
        },
        Member {
            name: "2/000/000/003.gph".into(),
            data: tiles[2].as_slice().into(),
        },
    ];
    let out = tmp.path().join("t.tar");
    let summary = write_indexed_tar(&members, &out, 0).unwrap();
    assert_eq!(summary.index.len(), 3);
    let src = TarSource::open(&out, None, false).unwrap().unwrap();
    for (id, t) in ids.iter().zip(&tiles) {
        assert_eq!(&src.get(TileKey::Graph(*id)).unwrap().unwrap()[..], &t[..]);
    }
    // the same archive without the index: scan fallback finds first and last entries too
    let plain = raw_tar(&[
        ("2/000/000/001.gph", &tiles[0]),
        ("empty.txt", &[]),
        ("2/000/000/002.gph", &tiles[1]),
        ("2/000/000/003.gph", &tiles[2]),
    ]);
    let p = tmp.path().join("plain.tar");
    std::fs::write(&p, &plain).unwrap();
    let src = TarSource::open(&p, None, false).unwrap().unwrap();
    assert!(!src.used_index());
    assert_eq!(src.tile_count(), 3);
    for (id, t) in ids.iter().zip(&tiles) {
        assert_eq!(&src.get(TileKey::Graph(*id)).unwrap().unwrap()[..], &t[..]);
    }
}

#[test]
fn index_not_first_replaces_scanned_entries() {
    let a = GraphId::new(1, 2, 0);
    let b = GraphId::new(2, 2, 0);
    let ta = tile(a, 100);
    let tb = tile(b, 100);
    // data of entry 1 starts at 512, entry 2 at 512 + 512 + 512
    let fake_idx = index_bytes(&[(512, b, u32::try_from(ta.len()).unwrap())]);
    let bytes = raw_tar(&[
        ("2/000/000/001.gph", &ta),
        ("2/000/000/002.gph", &tb),
        (INDEX_FILE, &fake_idx),
    ]);
    let arch = TarArchive::from_bytes(bytes.into()).unwrap();
    let loaded = arch.load_tiles();
    // C++ clears what was scanned and trusts the index: b now points at a's bytes
    assert!(loaded.used_index);
    assert_eq!(loaded.tiles.len(), 1);
    assert_eq!(loaded.tiles[&b], (512, ta.len() as u64));
}

#[test]
fn corrupt_index_and_entries_past_eof() {
    let tmp = tempfile::tempdir().unwrap();
    let a = GraphId::new(1, 2, 0);
    let ta = tile(a, 100);
    // index lists a valid entry, one past EOF, and a trailing partial record
    let mut idx = index_bytes(&[
        (1536, a, u32::try_from(ta.len()).unwrap()),
        (1 << 40, GraphId::new(9, 2, 0), 10),
    ]);
    idx.extend_from_slice(&[1, 2, 3]);
    let bytes = raw_tar(&[(INDEX_FILE, &idx), ("2/000/000/001.gph", &ta)]);
    let p = tmp.path().join("c.tar");
    std::fs::write(&p, &bytes).unwrap();
    let arch = TarArchive::open(&p).unwrap();
    let loaded = arch.load_tiles();
    assert_eq!(loaded.bad_index_entries, 1);
    assert_eq!(loaded.tiles.len(), 1);
    let src = TarSource::open(&p, None, false).unwrap().unwrap();
    assert_eq!(&src.get(TileKey::Graph(a)).unwrap().unwrap()[..], &ta[..]);

    // corrupt the index header checksum: the index is skipped block by block (counted as
    // corrupt) and the scan still finds the tile
    let mut broken = bytes.clone();
    broken[0] = b'X';
    let p2 = tmp.path().join("c2.tar");
    std::fs::write(&p2, &broken).unwrap();
    let src = TarSource::open(&p2, None, false).unwrap().unwrap();
    assert!(!src.used_index());
    assert!(src.corrupt_blocks() >= 1);
    assert_eq!(&src.get(TileKey::Graph(a)).unwrap().unwrap()[..], &ta[..]);
}

#[test]
fn unaligned_index_offset_is_copied() {
    let a = GraphId::new(1, 2, 0);
    let ta = tile(a, 100);
    // put the tile 3 bytes into a padded data area and point the index there
    let mut blob = vec![0u8; 3];
    blob.extend_from_slice(&ta);
    let idx_len = 16;
    // data of "blob" starts after index header + index block + blob header
    let blob_data = (BLOCK + BLOCK + BLOCK) as u64;
    let idx = index_bytes(&[(blob_data + 3, a, u32::try_from(ta.len()).unwrap())]);
    assert_eq!(idx.len(), idx_len);
    let bytes = raw_tar(&[(INDEX_FILE, &idx), ("blob.bin", &blob)]);
    let src = TarSource::open(
        &{
            let tmp = tempfile::tempdir().unwrap().keep();
            let p = tmp.join("u.tar");
            std::fs::write(&p, &bytes).unwrap();
            p
        },
        None,
        false,
    )
    .unwrap()
    .unwrap();
    let got = src.get(TileKey::Graph(a)).unwrap().unwrap();
    assert_eq!(&got[..], &ta[..]);
    assert_eq!(got.as_ptr().align_offset(8), 0);
}

#[test]
fn invalid_archives() {
    let tmp = tempfile::tempdir().unwrap();
    let empty = tmp.path().join("empty.tar");
    std::fs::write(&empty, b"").unwrap();
    assert!(matches!(
        TarArchive::open(&empty),
        Err(StoreError::Integrity(_))
    ));
    let odd = tmp.path().join("odd.tar");
    std::fs::write(&odd, vec![0u8; 700]).unwrap();
    assert!(TarArchive::open(&odd).is_err());
    assert!(TarArchive::open(tmp.path().join("missing.tar")).is_err());
    // all-zero archive: no tiles → None (C++ falls back to tile_dir)
    let zeros = tmp.path().join("zeros.tar");
    std::fs::write(&zeros, vec![0u8; 2048]).unwrap();
    assert!(TarSource::open(&zeros, None, false).unwrap().is_none());
    // a tile whose header disagrees with its size is an integrity error, not a miss
    let a = GraphId::new(1, 2, 0);
    let mut bad = tile(a, 100);
    bad.truncate(300);
    let p = tmp.path().join("bad.tar");
    std::fs::write(&p, raw_tar(&[("2/000/000/001.gph", &bad)])).unwrap();
    let src = TarSource::open(&p, None, false).unwrap().unwrap();
    assert!(matches!(
        src.get(TileKey::Graph(a)),
        Err(StoreError::Integrity(_))
    ));
}

#[test]
fn traffic_extract_skeleton() {
    let f = fixture();
    let traffic = f.path("traffic.tar");
    let s = build_traffic_extract(&f.tar, &traffic).unwrap();
    assert_eq!(s.index.len(), f.tiles.len());
    let src = TarSource::open(&f.tar, Some(&traffic), false)
        .unwrap()
        .unwrap();
    let only = TrafficTarSource::open(&traffic).unwrap().unwrap();
    for (id, t) in &f.tiles {
        let edges = header::directededgecount(t).unwrap() as usize;
        let tt = src.get(TileKey::Traffic(*id)).unwrap().unwrap();
        assert_eq!(tt.len(), 32 + 8 * edges);
        assert_eq!(u64::from_le_bytes(tt[0..8].try_into().unwrap()), id.value);
        assert_eq!(
            u32::from_le_bytes(tt[16..20].try_into().unwrap()) as usize,
            edges
        );
        assert_eq!(u32::from_le_bytes(tt[20..24].try_into().unwrap()), 3);
        assert!(tt[24..].iter().all(|&b| b == 0));
        assert_eq!(only.get(TileKey::Traffic(*id)).unwrap().unwrap(), tt);
    }
    assert!(src.get(TileKey::Traffic(missing_id())).unwrap().is_none());
    assert!(matches!(
        only.get(TileKey::Graph(missing_id())),
        Err(StoreError::Unsupported(_))
    ));
}

#[test]
fn gz_tile_dir_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let a = GraphId::new(5, 1, 0);
    let t = tile(a, 300);
    let mut m = BTreeMap::new();
    m.insert(a, t.clone());
    common::write_tiles(tmp.path(), &m);
    let p = tmp.path().join("1/000/005.gph");
    let gz = tmp.path().join("1/000/005.gph.gz");
    std::fs::write(&gz, common::gzip(&t)).unwrap();
    std::fs::remove_file(&p).unwrap();
    let dir = DirSource::new(tmp.path());
    assert_eq!(&dir.get(TileKey::Graph(a)).unwrap().unwrap()[..], &t[..]);
    assert_eq!(dir.contains(TileKey::Graph(a)), Some(true));
}
