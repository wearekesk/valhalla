//! Parse the two committed C++-built tiles (`test/data/bin_tiles/no_bin/2/000/501/{522,523}.gph`)
//! and check structural invariants that only hold if every struct layout is right.

// casts mirror the C++ integer conversions of the binary format
#![allow(clippy::cast_possible_truncation)]

use baldr::graph_tile::{GraphTile, SUFFIX_NON_COMPRESSED};
use baldr::{GraphId, TileHierarchy};
use bytes::Bytes;

fn tile_path(id: GraphId) -> std::path::PathBuf {
    let suffix = GraphTile::file_suffix(id, SUFFIX_NON_COMPRESSED, None).unwrap();
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data/bin_tiles/no_bin")
        .join(suffix)
}

fn load(tileid: u32) -> (GraphTile, usize) {
    let id = GraphId::new(tileid, 2, 0);
    let raw = std::fs::read(tile_path(id)).expect("fixture tile");
    let len = raw.len();
    (
        GraphTile::new(id, Bytes::from(raw)).expect("tile parses"),
        len,
    )
}

#[allow(clippy::too_many_lines)]
fn check_tile(tileid: u32) {
    let (tile, file_len) = load(tileid);
    let id = GraphId::new(tileid, 2, 0);
    let h = tile.header();

    assert_eq!(h.graphid(), id);
    assert_eq!(h.end_offset() as usize, file_len);
    assert!(h.version().starts_with('3'), "version {}", h.version());
    assert!(h.nodecount() > 0);
    assert!(h.directededgecount() > 0);

    let level = TileHierarchy::get_tiling(2).unwrap();
    let base = level.base(tileid.cast_signed());
    assert!((tile.base_ll().lng() - base.lng()).abs() < 1e-5);
    assert!((tile.base_ll().lat() - base.lat()).abs() < 1e-5);
    let (min_x, min_y) = (base.lng(), base.lat());
    let size = f64::from(level.tile_size());
    let (max_x, max_y) = (min_x + size, min_y + size);

    // node -> edge ranges are contiguous and cover every edge
    let nodes = tile.nodes();
    let edges = tile.directed_edges();
    assert_eq!(nodes.len(), h.nodecount() as usize);
    assert_eq!(edges.len(), h.directededgecount() as usize);
    let mut next_edge = 0u32;
    for (i, n) in nodes.iter().enumerate() {
        assert_eq!(n.edge_index(), next_edge, "node {i}");
        next_edge += n.edge_count();
        let ll = n.latlng(tile.base_ll());
        assert!(
            ll.lng() >= min_x - 1e-6 && ll.lng() <= max_x + 1e-6,
            "node {i} lng {}",
            ll.lng()
        );
        assert!(
            ll.lat() >= min_y - 1e-6 && ll.lat() <= max_y + 1e-6,
            "node {i} lat {}",
            ll.lat()
        );
        assert!(tile.node_transitions(n).is_ok());
        assert!(n.local_edge_count() >= 1 && n.local_edge_count() <= 8);
    }
    assert_eq!(next_edge, h.directededgecount());

    for (i, n) in nodes.iter().enumerate() {
        let node_id = GraphId::new(tileid, 2, i as u32);
        let node_ll = n.latlng(tile.base_ll());
        for (k, e) in tile.node_edges(i).unwrap().iter().enumerate() {
            let edge_idx = n.edge_index() as usize + k;
            let end = e.endnode();
            assert!(end.is_valid());
            assert_eq!(end.level(), 2);
            assert!(e.length() >= 1);
            assert!(e.forwardaccess() <= 4095 && e.reverseaccess() <= 4095);
            assert!(e.localedgeidx() <= 7 || e.localedgeidx() == k as u32);

            let ei = tile.edgeinfo(e).expect("edge info");
            let shape = ei.shape().expect("shape decodes");
            assert!(shape.len() >= 2, "edge {edge_idx}");
            for p in &shape {
                assert!(
                    p.lng() > min_x - 0.25 && p.lng() < max_x + 0.25,
                    "edge {edge_idx} {p:?}"
                );
                assert!(
                    p.lat() > min_y - 0.25 && p.lat() < max_y + 0.25,
                    "edge {edge_idx} {p:?}"
                );
            }
            let start = if e.forward() {
                shape[0]
            } else {
                shape[shape.len() - 1]
            };
            assert!(
                (start.lng() - node_ll.lng()).abs() < 2e-6
                    && (start.lat() - node_ll.lat()).abs() < 2e-6,
                "edge {edge_idx} starts at {start:?} but node is at {node_ll:?}"
            );
            ei.get_names().expect("names decode");
            assert!(ei.wayid() > 0);

            // The fixtures were written before GraphValidator ran: every edge still carries the
            // builder's temporary leaves_tile flag and an opp_index of 0. So the opposing edge
            // is found by search instead of through opp_index.
            assert!(e.leaves_tile());
            if end.tile_base() != id {
                continue;
            }
            let end_node = tile.node_by_id(end).expect("end node in tile");
            let end_ll = end_node.latlng(tile.base_ll());
            let last = if e.forward() {
                shape[shape.len() - 1]
            } else {
                shape[0]
            };
            assert!(
                (last.lng() - end_ll.lng()).abs() < 2e-6
                    && (last.lat() - end_ll.lat()).abs() < 2e-6
            );
            assert!(e.opp_index() < end_node.edge_count(), "edge {edge_idx}");

            let opp: Vec<_> = tile
                .node_edges(end.id() as usize)
                .unwrap()
                .iter()
                .filter(|o| o.endnode() == node_id && o.edgeinfo_offset() == e.edgeinfo_offset())
                .collect();
            assert_eq!(opp.len(), 1, "edge {edge_idx} has no unique opposing edge");
            assert_eq!(opp[0].length(), e.length());
            assert_ne!(opp[0].forward(), e.forward());
            assert_eq!(opp[0].forwardaccess(), e.reverseaccess());
            assert_eq!(opp[0].reverseaccess(), e.forwardaccess());
            assert_eq!(opp[0].classification(), e.classification());
            assert_eq!(opp[0].use_type(), e.use_type());
            assert_eq!(opp[0].speed(), e.speed());
        }
    }

    // a tile without bins has all-zero bin offsets
    for b in 0..25 {
        assert_eq!(tile.get_bin(b).unwrap(), []);
    }
    for a in tile.admins() {
        tile.get_name(a.country_offset()).unwrap();
    }
}

#[test]
fn tile_501522_invariants() {
    check_tile(501_522);
}

#[test]
fn tile_501523_invariants() {
    check_tile(501_523);
}

#[test]
fn misaligned_buffer_is_copied() {
    let id = GraphId::new(501_522, 2, 0);
    let raw = std::fs::read(tile_path(id)).unwrap();
    let mut shifted = vec![0u8; raw.len() + 1];
    shifted[1..].copy_from_slice(&raw);
    let b = Bytes::from(shifted).slice(1..);
    let tile = GraphTile::new(id, b).unwrap();
    assert_eq!(tile.bytes().as_ptr() as usize % 8, 0);
    assert_eq!(tile.header().end_offset() as usize, raw.len());
}

#[test]
fn gzip_round_trip() {
    use std::io::Write;
    let id = GraphId::new(501_523, 2, 0);
    let raw = std::fs::read(tile_path(id)).unwrap();
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(&raw).unwrap();
    let gz = enc.finish().unwrap();
    let tile = GraphTile::from_compressed(id, &gz).unwrap();
    assert_eq!(tile.bytes().as_ref(), raw.as_slice());
}

#[test]
fn truncated_tiles_are_rejected() {
    let id = GraphId::new(501_522, 2, 0);
    let raw = std::fs::read(tile_path(id)).unwrap();
    assert!(GraphTile::new(id, Bytes::new()).is_err());
    assert!(GraphTile::new(id, Bytes::copy_from_slice(&raw[..100])).is_err());
    assert!(GraphTile::new(id, Bytes::copy_from_slice(&raw[..raw.len() - 8])).is_err());
}
