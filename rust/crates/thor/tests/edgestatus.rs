//! Port of test/edgestatus.cc.
#![allow(clippy::float_cmp)]

mod common;

use baldr::GraphId;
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
