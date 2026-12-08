//! Port of test/edgestatus.cc.
#![allow(clippy::float_cmp)]

mod common;

use baldr::GraphId;
use baldr::graph_tile::GraphTile;
use baldr::graph_tile_header::GraphTileHeader;
use thor::edgestatus::{EdgeSet, EdgeStatus};

fn try_get(es: &EdgeStatus, edgeid: GraphId, expected: EdgeSet) {
    assert_eq!(
        es.get(edgeid, 0).set(),
        expected,
        "EdgeStatus get test failed"
    );
}

#[test]
fn edge_status_not_present() {
    let es = EdgeStatus::new();
    try_get(&es, GraphId::new(555, 2, 1), EdgeSet::UnreachedOrReset);
    try_get(&es, GraphId::new(555, 1, 1), EdgeSet::UnreachedOrReset);
    try_get(&es, GraphId::new(555, 0, 1), EdgeSet::UnreachedOrReset);
}

#[test]
fn edge_status_set() {
    // the C++ test sizes the status arrays from a utrecht tile; any tile with enough
    // directed edges serves
    let mut spec = common::GraphSpec::default();
    let t = common::tile_at(5.1, 52.1, 2);
    let a = spec.node(t, 5.1, 52.1);
    let b = spec.node(t, 5.11, 52.1);
    for _ in 0..20 {
        spec.edge(a, b, 100);
    }
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let tile = reader.get_graph_tile(t).unwrap();
    let tileid = t.tileid();
    let id = |i: u32| GraphId::new(tileid, 2, i);

    let mut es = EdgeStatus::new();
    for (i, s) in [
        (1, EdgeSet::Temporary),
        (2, EdgeSet::Permanent),
        (3, EdgeSet::Temporary),
        (4, EdgeSet::Permanent),
        (5, EdgeSet::Temporary),
        (6, EdgeSet::Permanent),
        (7, EdgeSet::Permanent),
        (8, EdgeSet::Temporary),
        (9, EdgeSet::Permanent),
        (1, EdgeSet::Permanent),
        (8, EdgeSet::Permanent),
    ] {
        es.set(id(i), s, i, &tile, 0);
    }

    try_get(&es, id(1), EdgeSet::Permanent);
    try_get(&es, id(2), EdgeSet::Permanent);
    try_get(&es, id(3), EdgeSet::Temporary);
    try_get(&es, id(4), EdgeSet::Permanent);
    try_get(&es, id(5), EdgeSet::Temporary);
    try_get(&es, id(6), EdgeSet::Permanent);
    try_get(&es, id(7), EdgeSet::Permanent);
    try_get(&es, id(8), EdgeSet::Permanent);
    try_get(&es, id(9), EdgeSet::Permanent);

    // update and pointer walk (not in the C++ test)
    es.update(id(3), EdgeSet::Skipped, 0).unwrap();
    try_get(&es, id(3), EdgeSet::Skipped);
    let mut p = es.get_ptr(id(4), &tile, 0);
    assert_eq!(es.at(p).index(), 4);
    p.increment();
    assert_eq!(es.at(p).index(), 5);
    assert_eq!(es.at(p).set(), EdgeSet::Temporary);
    assert!(
        es.update(GraphId::new(tileid + 1, 2, 3), EdgeSet::Skipped, 0)
            .is_err()
    );
    assert_eq!(es.get(id(1), 3).set(), EdgeSet::UnreachedOrReset);
}

#[test]
fn edge_status_test_status() {
    let mut es = EdgeStatus::new();

    // dummy tile: just a header claiming 200000 directed edges
    let count = 200_000u32;
    let len = 272 + count as usize * std::mem::size_of::<baldr::DirectedEdge>();
    let mut header = GraphTileHeader::default();
    header.set_directededgecount(count);
    header.set_end_offset(u32::try_from(len).unwrap());
    let mut memory = vec![0u8; len];
    memory[..272].copy_from_slice(bytemuck::bytes_of(&header));
    let tile = GraphTile::new(GraphId::new(555, 1, 0), bytes::Bytes::from(memory)).unwrap();

    es.set(
        GraphId::new(555, 1, 100_100),
        EdgeSet::Permanent,
        1,
        &tile,
        0,
    );
    es.set(
        GraphId::new(555, 2, 100_100),
        EdgeSet::Permanent,
        2,
        &tile,
        0,
    );
    es.set(
        GraphId::new(555, 3, 100_100),
        EdgeSet::Permanent,
        3,
        &tile,
        0,
    );
    es.set(GraphId::new(555, 1, 55555), EdgeSet::Temporary, 4, &tile, 0);
    es.set(GraphId::new(555, 2, 55555), EdgeSet::Temporary, 5, &tile, 0);
    es.set(GraphId::new(555, 3, 55555), EdgeSet::Temporary, 6, &tile, 0);
    es.set(GraphId::new(555, 1, 1), EdgeSet::Permanent, 7, &tile, 0);
    es.set(GraphId::new(555, 2, 1), EdgeSet::Permanent, 8, &tile, 0);
    es.set(GraphId::new(555, 3, 1), EdgeSet::Permanent, 9, &tile, 0);

    try_get(&es, GraphId::new(555, 1, 100_100), EdgeSet::Permanent);
    try_get(&es, GraphId::new(555, 2, 100_100), EdgeSet::Permanent);
    try_get(&es, GraphId::new(555, 3, 100_100), EdgeSet::Permanent);
    try_get(&es, GraphId::new(555, 1, 55555), EdgeSet::Temporary);
    try_get(&es, GraphId::new(555, 2, 55555), EdgeSet::Temporary);
    try_get(&es, GraphId::new(555, 3, 55555), EdgeSet::Temporary);
    try_get(&es, GraphId::new(555, 1, 1), EdgeSet::Permanent);
    try_get(&es, GraphId::new(555, 2, 1), EdgeSet::Permanent);
    try_get(&es, GraphId::new(555, 3, 1), EdgeSet::Permanent);

    es.clear();
    for id in [100_100, 55555, 1] {
        for level in 1..=3 {
            try_get(&es, GraphId::new(555, level, id), EdgeSet::UnreachedOrReset);
        }
    }
}
