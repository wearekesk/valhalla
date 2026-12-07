//! Port of test/timedep_paths.cc.
#![allow(clippy::unreadable_literal, clippy::doc_markdown, clippy::float_cmp)]

mod common;
mod unidir_support;

use thor::pathalgorithm::PathAlgorithm;
use thor::timedep_forward::TimeDepForward;
use thor::timedep_reverse::TimeDepReverse;
use unidir_support::{best_path, fixture_request};

/// `try_path`: route on utrecht with the time-dependent algorithm of the request type.
fn try_path(depart_at: bool, locations: &[(f64, f64)], date_time: (i32, &str), expected: usize) {
    let (reader, mut api, costing) =
        fixture_request("utrecht_tiles", locations, Some(date_time));
    thor::worker::ThorWorker::adjust_locations(&mut api);
    let mut locs = api.options.unwrap().locations;
    let mut dest = locs.pop().unwrap();
    let mut origin = locs.remove(0);
    let mut alg: Box<dyn PathAlgorithm> = if depart_at {
        Box::new(TimeDepForward::default())
    } else {
        Box::new(TimeDepReverse::default())
    };
    let pathedges = best_path(alg.as_mut(), &mut origin, &mut dest, &reader, &costing).unwrap();
    assert_eq!(
        pathedges.len(),
        expected,
        "{} path failed",
        if depart_at { "Depart at" } else { "Arrive by" }
    );
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn time_dep_paths_test_depart_at_paths() {
    // simple path along a oneway edge in the drivable direction: a single edge
    try_path(
        true,
        &[(52.079079, 5.115197), (52.078937, 5.115321)],
        (1, "2018-06-28T07:00"),
        1,
    );
    // against the drivable direction: not a single edge (10 edges)
    try_path(
        true,
        &[(52.078937, 5.115321), (52.079079, 5.115197)],
        (1, "2018-06-28T07:00"),
        10,
    );
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn time_dep_paths_test_arrive_by_paths() {
    try_path(
        false,
        &[(52.079079, 5.115197), (52.078937, 5.115321)],
        (2, "2018-06-28T07:00"),
        1,
    );
}

fn config(v: serde_json::Value) -> config::Config {
    config::Config::from_value(v).unwrap()
}

#[test]
fn time_dep_paths_test_forward_clear_reserved_memory() {
    let mut time_dep = TimeDepForward::new(&config(serde_json::json!({
        "clear_reserved_memory": true
    })));
    time_dep.clear();
    assert!(time_dep.clear_reserved_memory());
    assert_eq!(time_dep.edgelabels_capacity(), 0);
}

#[test]
fn time_dep_paths_test_forward_max_reserved_labels_count() {
    let mut time_dep = TimeDepForward::new(&config(serde_json::json!({
        "max_reserved_labels_count_astar": 10
    })));
    time_dep.clear();
    assert!(!time_dep.clear_reserved_memory());
    assert!(time_dep.edgelabels_capacity() <= time_dep.max_reserved_labels_count() as usize);
}

#[test]
fn time_dep_paths_test_reverse_clear_reserved_memory() {
    let mut time_dep = TimeDepReverse::new(&config(serde_json::json!({
        "clear_reserved_memory": true
    })));
    time_dep.clear();
    assert_eq!(time_dep.edgelabels_capacity(), 0);
}

#[test]
fn time_dep_paths_test_reverse_max_reserved_labels_count() {
    // upstream sets the dijkstras key here, so the astar default reservation applies
    let mut time_dep = TimeDepReverse::new(&config(serde_json::json!({
        "max_reserved_labels_count_dijkstras": 10
    })));
    time_dep.clear();
    assert!(time_dep.edgelabels_capacity() <= time_dep.max_reserved_labels_count() as usize);
}
