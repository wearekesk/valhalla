//! Synthetic-tile tests of `loki::Search` (upstream has no `test/search.cc`; these cover the
//! behaviours of `src/loki/search.cc`).

#![allow(clippy::float_cmp)]

mod common;

use std::collections::HashSet;
use std::sync::Arc;

use baldr::{GraphId, K_MAX_LEVEL};
use graph_reader::GraphReader;
use loki::pbf::{LocationExt, SearchFilterExt, latlng};
use loki::search::Search;
use midgard::{AABB2, PointLL};
use proto::location::{PreferredSide, SideOfStreet, Type as LocationType};
use proto::{Location, PathEdge, RoadClass as PbfRoadClass, SearchFilter};

use common::{GraphSpec, TestCost};

/// A location with the defaults `loki_worker_t::parse_location` applies.
fn location(p: PointLL) -> Location {
    let mut l = Location {
        ll: Some(latlng(&p)),
        ..Default::default()
    };
    l.set_radius(0);
    l.set_search_cutoff(35_000);
    l.set_node_snap_tolerance(5);
    l.set_heading_tolerance(60);
    l.set_street_side_tolerance(5);
    l.set_street_side_max_distance(1000);
    l.set_street_side_cutoff(PbfRoadClass::KServiceOther as i32);
    l.set_minimum_inbound_reachability(0);
    l.set_minimum_outbound_reachability(0);
    let mut f = SearchFilter::default();
    f.set_min_road_class(PbfRoadClass::KServiceOther as i32);
    f.set_max_road_class(PbfRoadClass::KMotorway as i32);
    f.set_exclude_closures(true);
    f.set_level(K_MAX_LEVEL);
    l.search_filter = Some(f);
    l.street_radius = 200;
    l.street_threshold = 0.6;
    l
}

/// A small town: a horizontal main street A-B-C and a side street B-D going north.
///
///   D
///   |
/// A-B-C
fn town() -> (GraphReader, Vec<PointLL>) {
    let nodes = vec![
        PointLL::new(5.10, 52.10),
        PointLL::new(5.11, 52.10),
        PointLL::new(5.12, 52.10),
        PointLL::new(5.11, 52.11),
    ];
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    spec.road(0, 1, "Main Street");
    spec.road(1, 2, "Main Street");
    spec.road(1, 3, "Side Street");
    (common::build(&spec), nodes)
}

fn search(reader: GraphReader, locations: &mut [Location]) -> Arc<GraphReader> {
    let reader: Arc<GraphReader> = Arc::new(reader);
    let mut s = Search::new(reader.clone());
    s.search(
        locations,
        Some(&TestCost::ptr(u32::from(baldr::K_ALL_ACCESS))),
    )
    .expect("search");
    reader
}

fn edges(l: &Location) -> Vec<PathEdge> {
    l.correlation.clone().unwrap_or_default().edges
}

fn filtered(l: &Location) -> Vec<PathEdge> {
    l.correlation.clone().unwrap_or_default().filtered_edges
}

#[test]
fn search_requires_costing() {
    let (reader, _) = town();
    let mut s = Search::new(Arc::new(reader));
    let mut locs = vec![location(PointLL::new(5.105, 52.1))];
    assert_eq!(
        s.search(&mut locs, None).unwrap_err(),
        "No costing was provided for edge candidate search"
    );
}

#[test]
fn search_along_edge() {
    let (reader, _) = town();
    // a bit north of the middle of A-B
    let mut locs = vec![location(PointLL::new(5.105, 52.1001))];
    let reader = search(reader, &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 2, "{found:?}");
    for e in &found {
        assert!(!e.begin_node && !e.end_node);
        assert!((e.percent_along - 0.5).abs() < 0.01, "{}", e.percent_along);
        assert!((e.distance - 11.1).abs() < 0.5, "{}", e.distance);
        assert_eq!(e.names, vec!["Main Street".to_string()]);
        let p = e.ll.unwrap();
        assert!((loki::pbf::LatLngExt::lat(&p) - 52.1).abs() < 1e-6);
    }
    // the two directions are on opposite sides, the eastbound one has it on its left
    let sides: HashSet<i32> = found.iter().map(|e| e.side_of_street).collect();
    assert_eq!(
        sides,
        HashSet::from([SideOfStreet::KLeft as i32, SideOfStreet::KRight as i32])
    );
    for e in &found {
        let mut tile = None;
        let de = reader
            .directededge(GraphId::from_value(e.graph_id), &mut tile)
            .unwrap();
        // the eastbound edge heads 90 degrees
        if (e.heading - 90.0).abs() < 1.0 {
            assert_eq!(e.side_of_street, SideOfStreet::KLeft as i32);
        } else {
            assert!((e.heading - 270.0).abs() < 1.0, "{}", e.heading);
            assert_eq!(e.side_of_street, SideOfStreet::KRight as i32);
        }
        assert!(de.length() > 0);
    }
}

#[test]
fn search_snaps_to_node() {
    let (reader, nodes) = town();
    // within node snap tolerance of B: every edge at B, leaving at 0 and entering at 1
    let mut locs = vec![location(PointLL::new(
        nodes[1].lng() + 0.00002,
        nodes[1].lat(),
    ))];
    search(reader, &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 6, "{found:?}");
    assert_eq!(
        found
            .iter()
            .filter(|e| e.begin_node && e.percent_along == 0.0)
            .count(),
        3
    );
    assert_eq!(
        found
            .iter()
            .filter(|e| e.end_node && e.percent_along == 1.0)
            .count(),
        3
    );
}

#[test]
fn search_cutoff_is_a_hard_filter() {
    let (reader, _) = town();
    let mut l = location(PointLL::new(5.105, 52.12));
    l.set_search_cutoff(100);
    let mut locs = vec![l];
    search(reader, &mut locs);
    assert_eq!(edges(&locs[0]), [] as [proto::PathEdge; 0]);
    assert_eq!(filtered(&locs[0]), [] as [proto::PathEdge; 0]);
}

#[test]
fn search_heading_filter() {
    let (reader, _) = town();
    let mut l = location(PointLL::new(5.105, 52.1001));
    l.set_heading(90);
    l.set_heading_tolerance(45);
    let mut locs = vec![l];
    search(reader, &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 1);
    assert!((found[0].heading - 90.0).abs() < 1.0);
    let rejected = filtered(&locs[0]);
    assert_eq!(rejected.len(), 1);
    assert!((rejected[0].heading - 270.0).abs() < 1.0);
}

#[test]
fn search_preferred_side() {
    let (reader, _) = town();
    // north of an east-west street, driving on the right: the westbound edge has it on the
    // same side
    let mut l = location(PointLL::new(5.105, 52.1001));
    l.preferred_side = PreferredSide::Same as i32;
    let mut locs = vec![l];
    search(reader, &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].side_of_street, SideOfStreet::KRight as i32);
    assert_eq!(filtered(&locs[0]).len(), 1);
}

#[test]
fn search_through_with_heading_drops_inbound_node_edges() {
    let (reader, nodes) = town();
    let mut l = location(nodes[1]);
    l.r#type = LocationType::KThrough as i32;
    l.set_heading(0);
    l.set_heading_tolerance(180);
    let mut locs = vec![l];
    search(reader, &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|e| !e.end_node));
    assert_eq!(filtered(&locs[0]).len(), 3);
}

#[test]
fn search_radius_keeps_all_in_radius() {
    let (reader, _) = town();
    // near B but outside snap tolerance, north-east of it: closest is the side street, the
    // main street is also within the radius
    let mut l = location(PointLL::new(5.1101, 52.1001));
    l.set_node_snap_tolerance(0);
    l.set_radius(30);
    let mut locs = vec![l.clone()];
    search(town().0, &mut locs);
    let with_radius: HashSet<u64> = edges(&locs[0]).iter().map(|e| e.graph_id).collect();
    let mut l0 = l;
    l0.set_radius(0);
    let mut locs = vec![l0];
    search(reader, &mut locs);
    let without_radius: HashSet<u64> = edges(&locs[0]).iter().map(|e| e.graph_id).collect();
    assert_eq!(without_radius.len(), 2);
    assert!(with_radius.len() > without_radius.len());
    assert!(without_radius.is_subset(&with_radius));
}

#[test]
fn search_street_hint_prefers_named_street() {
    let (reader, _) = town();
    // closest to Main Street, but the hint names the side street which is within the hint radius
    let mut l = location(PointLL::new(5.1095, 52.1002));
    l.street = "Side Str".to_string();
    let mut locs = vec![l];
    search(reader, &mut locs);
    let c = locs[0].correlation.clone().unwrap();
    assert!(c.street_matched);
    assert!(c.street_score > 0.6);
    assert_ne!(c.edges, [] as [proto::PathEdge; 0]);
    for e in &c.edges {
        assert_eq!(e.names, vec!["Side Street".to_string()]);
    }
    // what would have matched without the hint is the fallback
    assert!(
        c.filtered_edges
            .iter()
            .any(|e| e.names == vec!["Main Street".to_string()])
    );
}

#[test]
fn search_street_hint_below_threshold_is_ignored() {
    let (reader, _) = town();
    let mut l = location(PointLL::new(5.1095, 52.1002));
    l.street = "Zebra Lane".to_string();
    let mut locs = vec![l];
    search(reader, &mut locs);
    let c = locs[0].correlation.clone().unwrap();
    assert!(!c.street_matched);
    assert!(c.street_score < 0.6);
    assert!(
        c.edges
            .iter()
            .all(|e| e.names == vec!["Main Street".to_string()])
    );
}

#[test]
fn search_filter_road_class() {
    let (reader, _) = town();
    let mut l = location(PointLL::new(5.105, 52.1001));
    // only primary and above, nothing in town is
    let mut f = l.search_filter.unwrap();
    f.set_min_road_class(PbfRoadClass::KPrimary as i32);
    l.search_filter = Some(f);
    l.set_search_cutoff(5000);
    let mut locs = vec![l];
    search(reader, &mut locs);
    assert_eq!(edges(&locs[0]), [] as [proto::PathEdge; 0]);
}

#[test]
fn search_minimum_reachability() {
    // an island edge near the location and the town's network further away: without
    // reachability only the island correlates, with it the reachable main street is added and
    // the closer unreachable island is kept in front of it (unreachable candidates closer than
    // the closest reachable one are not islands to drop)
    let nodes = vec![
        PointLL::new(5.10, 52.10),
        PointLL::new(5.11, 52.10),
        PointLL::new(5.12, 52.10),
        PointLL::new(5.10, 52.1003),
        PointLL::new(5.101, 52.1003),
    ];
    let mut spec = GraphSpec {
        nodes,
        edges: Vec::new(),
    };
    spec.road(0, 1, "Main Street");
    spec.road(1, 2, "Main Street");
    spec.road(3, 4, "Island");
    let p = PointLL::new(5.1005, 52.10025);

    let mut locs = vec![location(p)];
    search(common::build(&spec), &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|e| e.names == vec!["Island".to_string()]));
    assert!(
        found
            .iter()
            .all(|e| e.outbound_reach == 0 && e.inbound_reach == 0)
    );

    let mut l = location(p);
    l.set_minimum_inbound_reachability(3);
    l.set_minimum_outbound_reachability(3);
    let mut locs = vec![l];
    search(common::build(&spec), &mut locs);
    let found = edges(&locs[0]);
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(
        found[..2]
            .iter()
            .all(|e| e.names == vec!["Island".to_string()]
                && e.outbound_reach == 2
                && e.inbound_reach == 2)
    );
    assert!(
        found[2..]
            .iter()
            .all(|e| e.names == vec!["Main Street".to_string()]
                && e.outbound_reach >= 3
                && e.inbound_reach >= 3)
    );
}

#[test]
fn search_many_locations() {
    let (reader, nodes) = town();
    let mut locs: Vec<Location> = vec![
        location(PointLL::new(5.105, 52.1001)),
        location(PointLL::new(5.115, 52.0999)),
        location(PointLL::new(5.1101, 52.105)),
        location(nodes[0]),
    ];
    search(reader, &mut locs);
    assert_eq!(edges(&locs[0]).len(), 2);
    assert_eq!(edges(&locs[1]).len(), 2);
    assert!(
        edges(&locs[2])
            .iter()
            .all(|e| e.names == vec!["Side Street".to_string()])
    );
    // A is a dead end with only one road
    assert_eq!(edges(&locs[3]).len(), 2);
}

#[test]
fn search_edges_in_bounds() {
    let (reader, _) = town();
    let reader: Arc<GraphReader> = Arc::new(reader);
    let s = Search::new(reader);
    let mut found = HashSet::new();
    s.edges_in_bounds(&AABB2::new(5.104, 52.099, 5.106, 52.101), &mut found);
    // the shapes of both directions of A-B, binned once
    assert_eq!(found.len(), 1);
    found.clear();
    s.edges_in_bounds(&AABB2::new(5.0, 52.0, 5.2, 52.2), &mut found);
    assert_eq!(found.len(), 3);
    found.clear();
    s.edges_in_bounds(&AABB2::new(6.0, 52.0, 6.2, 52.2), &mut found);
    assert!(found.is_empty());
}
