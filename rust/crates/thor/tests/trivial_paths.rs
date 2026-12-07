//! Port of test/trivial_paths.cc.
#![allow(clippy::unreadable_literal, clippy::doc_markdown, clippy::float_cmp)]

mod common;
mod unidir_support;

use thor::timedep_forward::TimeDepForward;
use unidir_support::{best_path, fixture_request};

/// `try_path`: a depart-at route on utrecht (auto costing) without a time.
fn try_path(locations: &[(f64, f64)], expected_edgecount: usize) {
    let (reader, api, costing) = fixture_request("utrecht_tiles", locations, None);
    let mut locs = api.options.unwrap().locations;
    for l in &mut locs {
        unidir_support::adjust_scores(l);
    }
    let mut dest = locs.pop().unwrap();
    let mut origin = locs.remove(0);
    let mut astar = TimeDepForward::default();
    let pathedges = best_path(&mut astar, &mut origin, &mut dest, &reader, &costing).unwrap();
    assert_eq!(pathedges.len(), expected_edgecount);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn trivial_paths_test_trivial_paths() {
    // simple path along a oneway edge in the drivable direction: a single edge
    try_path(&[(52.079079, 5.115197), (52.078937, 5.115321)], 1);
    // against the drivable direction: not a single edge (10 edges)
    try_path(&[(52.078937, 5.115321), (52.079079, 5.115197)], 10);
    // along a two-way edge: a single edge
    try_path(&[(52.0785070, 5.110835), (52.078882, 5.1104848)], 1);
    // along the two-way edge in the opposite direction: a single edge
    try_path(&[(52.078882, 5.1104848), (52.0785070, 5.110835)], 1);
    // the path avoids the shortcut through a parking aisle
    try_path(&[(52.072534, 5.125980), (52.072862, 5.124025)], 5);
}
