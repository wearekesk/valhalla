//! Map matching over synthetic graphs: candidate search, meili routing and `OfflineMatch` end
//! to end (the C++ covers these through `test/mapmatch.cc` on the utrecht tiles).

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::items_after_statements,
    clippy::default_trait_access,
    clippy::needless_pass_by_value,
    clippy::redundant_closure_for_method_calls,
    clippy::assert_is_empty,
    dead_code
)]

mod common;

use std::sync::Arc;

use common::{Graph, GraphSpec, build, costing_options, meili_config};
use meili::candidate_search::{CandidateGridQuery, CandidateQuery};
use meili::geometry_helpers::project_points;
use meili::pbf::LocationType;
use meili::routing::{LabelSet, find_shortest_path};
use meili::{Config, Error, MapMatcher, MatchResultType, Measurement};
use midgard::util::Projector;
use midgard::{DistanceApproximator, PointLL};
use proto::Options;
use proto::costing::Type as CostingType;
use sif::{CostFactory, CostPtr};

/// ```text
///            E
///            |
///   A ------ B ------ C ------ D        (east-west, ~137 m per edge)
/// ```
struct Line {
    graph: Graph,
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    e: usize,
}

fn line() -> Line {
    let mut spec = GraphSpec::default();
    let a = spec.node(5.100, 52.100);
    let b = spec.node(5.102, 52.100);
    let c = spec.node(5.104, 52.100);
    let d = spec.node(5.106, 52.100);
    let e = spec.node(5.102, 52.102);
    spec.road(a, b);
    spec.road(b, c);
    spec.road(c, d);
    spec.road(b, e);
    Line {
        graph: build(&spec),
        a,
        b,
        c,
        d,
        e,
    }
}

fn grid_query(graph: &Graph) -> Arc<CandidateGridQuery> {
    Arc::new(CandidateGridQuery::new(
        Arc::clone(&graph.reader),
        0.25 / 500.0,
        0.25 / 500.0,
    ))
}

fn auto_costing() -> (sif::ModeCosting, sif::TravelMode) {
    let mut options = Options::default();
    costing_options(CostingType::Auto, &mut options);
    CostFactory::default()
        .create_mode_costing(&options)
        .expect("auto costing")
}

fn auto_cost() -> CostPtr {
    let (mode_costing, mode) = auto_costing();
    mode_costing[mode.0 as usize].clone().unwrap()
}

fn matcher(graph: &Graph, overrides: serde_json::Value) -> MapMatcher {
    let mut meili = meili_config();
    if let (Some(d), Some(o)) = (meili["default"].as_object_mut(), overrides.as_object()) {
        for (k, v) in o {
            d.insert(k.clone(), v.clone());
        }
    }
    let config = Config::from_params(&config::Config::from_value(meili).unwrap()).unwrap();
    let (mode_costing, mode) = auto_costing();
    let query: Arc<dyn CandidateQuery> = grid_query(graph);
    MapMatcher::new(config, Arc::clone(&graph.reader), query, mode_costing, mode).unwrap()
}

fn measurement(lng: f64, lat: f64) -> Measurement {
    Measurement::with_defaults(PointLL::new(lng, lat), 5.0, 50.0).unwrap()
}

#[test]
fn project_snaps_to_ends_within_snap_distance() {
    let shape = [PointLL::new(5.100, 52.100), PointLL::new(5.102, 52.100)];
    // a point above the middle
    let p = Projector::new(&PointLL::new(5.101, 52.1001));
    let (point, sq_distance, segment, percent) = project_points(&p, &shape, 0.0);
    assert!((point.lng() - 5.101).abs() < 1e-6);
    assert!((point.lat() - 52.100).abs() < 1e-6);
    assert_eq!(segment, 0);
    assert!((percent - 0.5).abs() < 1e-3);
    assert!((sq_distance.sqrt() - 11.1).abs() < 0.2);

    // within the snap distance of the start
    let p = Projector::new(&PointLL::new(5.100_005, 52.1001));
    let (point, _, _, percent) = project_points(&p, &shape, 1.0);
    assert_eq!(percent, 0.0);
    assert!(point.distance(&shape[0]) < 0.01, "the decoded first point");

    // and of the end
    let p = Projector::new(&PointLL::new(5.101_995, 52.1001));
    let (point, _, segment, percent) = project_points(&p, &shape, 1.0);
    assert_eq!(percent, 1.0);
    assert!(point.distance(&shape[1]) < 0.01, "the decoded last point");
    assert_eq!(segment, 0);
}

#[test]
fn candidate_search_finds_both_directions() {
    let l = line();
    let query = grid_query(&l.graph);
    let candidates = query
        .query(
            &PointLL::new(5.103, 52.10005),
            LocationType::KVia,
            50.0 * 50.0,
            Some(&auto_cost()),
        )
        .unwrap();
    assert_eq!(candidates.len(), 1, "only B-C is within 50 m");
    let edges = &candidates[0].correlation.as_ref().unwrap().edges;
    assert_eq!(edges.len(), 2);
    let ids: Vec<u64> = edges.iter().map(|e| e.graph_id).collect();
    assert!(ids.contains(&l.graph.edge(l.b, l.c).value));
    assert!(ids.contains(&l.graph.edge(l.c, l.b).value));
    for e in edges {
        assert!((e.percent_along - 0.5).abs() < 1e-3);
        assert!(
            (e.distance.sqrt() - 5.56).abs() < 0.1,
            "squared distance stored"
        );
        assert!(!e.begin_node && !e.end_node);
    }
    assert!(query.size() > 0, "the bin grid is cached");

    // near a node: one candidate per snapped node
    let candidates = query
        .query(
            &PointLL::new(5.102, 52.100_004),
            LocationType::KVia,
            50.0 * 50.0,
            None,
        )
        .unwrap();
    assert_eq!(
        candidates.len(),
        1,
        "every edge at B snaps to B; only the first is kept"
    );

    // nothing nearby
    let candidates = query
        .query(&PointLL::new(5.2, 52.2), LocationType::KVia, 100.0, None)
        .unwrap();
    assert!(candidates.is_empty());

    query.clear();
    assert_eq!(query.size(), 0);
    assert!(
        query
            .query(
                &PointLL::new(midgard::INVALID_LL, midgard::INVALID_LL),
                LocationType::KVia,
                100.0,
                None
            )
            .is_err(),
        "invalid location"
    );
}

#[test]
fn find_shortest_path_along_the_line() {
    let l = line();
    let query = grid_query(&l.graph);
    let cost = auto_cost();
    let origin = query
        .query(
            &PointLL::new(5.101, 52.1),
            LocationType::KVia,
            100.0,
            Some(&cost),
        )
        .unwrap()
        .remove(0);
    let dest = query
        .query(
            &PointLL::new(5.105, 52.1),
            LocationType::KVia,
            100.0,
            Some(&cost),
        )
        .unwrap()
        .remove(0);
    let locations = [&origin, &dest];
    let mut labelset = LabelSet::new(1000.0, 1.0).unwrap();
    let approximator = DistanceApproximator::new(&PointLL::new(5.105, 52.1));
    let results = find_shortest_path(
        &l.graph.reader,
        &locations,
        0,
        &mut labelset,
        &approximator,
        50.0,
        &cost,
        None,
        &[0.0; 181],
        1000.0,
        -1.0,
    )
    .unwrap();
    assert!(results.contains_key(&0), "the origin reaches itself");
    let label = labelset.label(results[&1]);
    assert_eq!(label.edgeid(), l.graph.edge(l.c, l.d));
    // half of A-B plus... from the middle of A-B to the middle of C-D: 2 edges of ~137 m
    let edge_len = PointLL::new(5.1, 52.1).distance(&PointLL::new(5.102, 52.1)) as f32;
    assert!(
        (label.cost().cost - 2.0 * edge_len).abs() < 2.0,
        "{}",
        label.cost().cost
    );
    // walk back through the predecessors
    let walked: Vec<_> = meili::RoutePathIterator::new(Some(&labelset), results[&1])
        .map(|l| l.edgeid())
        .collect();
    assert_eq!(
        walked,
        vec![
            l.graph.edge(l.c, l.d),
            l.graph.edge(l.b, l.c),
            l.graph.edge(l.a, l.b),
            // the origin label (InitAsOrigin of a default label) has no edge
            baldr::GraphId::INVALID
        ]
    );

    // out of distance
    let mut labelset = LabelSet::new(100.0, 1.0).unwrap();
    let results = find_shortest_path(
        &l.graph.reader,
        &locations,
        0,
        &mut labelset,
        &approximator,
        50.0,
        &cost,
        None,
        &[0.0; 181],
        100.0,
        -1.0,
    )
    .unwrap();
    assert!(!results.contains_key(&1));
}

#[test]
fn offline_match_along_the_line() {
    let l = line();
    let mut matcher = matcher(&l.graph, serde_json::json!({}));
    let measurements = vec![
        measurement(5.1005, 52.10003),
        measurement(5.1025, 52.09997),
        measurement(5.1045, 52.10002),
        measurement(5.1055, 52.10001),
    ];
    let paths = matcher.offline_match(&measurements, 1).unwrap();
    assert_eq!(paths.len(), 1);
    let path = &paths[0];
    assert_eq!(path.results.len(), measurements.len());
    for r in &path.results {
        assert_eq!(r.get_type(), MatchResultType::Matched, "{r}");
        assert!(r.distance_from < 5.0);
    }
    assert_eq!(path.results[0].edgeid, l.graph.edge(l.a, l.b));
    assert_eq!(path.results[3].edgeid, l.graph.edge(l.c, l.d));

    let edges: Vec<_> = path.segments.iter().map(|s| s.edgeid).collect();
    assert_eq!(
        edges,
        vec![
            l.graph.edge(l.a, l.b),
            l.graph.edge(l.b, l.c),
            l.graph.edge(l.c, l.d)
        ]
    );
    assert!((path.segments[0].source - 0.25).abs() < 0.01);
    assert_eq!(path.segments[0].target, 1.0);
    assert_eq!(path.segments[1].source, 0.0);
    assert!((path.segments[2].target - 0.75).abs() < 0.01);
    assert_eq!(path.segments[0].first_match_idx, 0);
    assert_eq!(path.segments[2].last_match_idx, 3);
    assert!(path.segments.iter().all(|s| !s.discontinuity));
    assert!(path.score > 0.0 && path.score < 1000.0);

    // the matcher's states stay readable for path formation
    let container = matcher.state_container();
    assert_eq!(container.size(), 4);
    let state = container.state(path.results[1].stateid);
    assert!(state.routed());
}

#[test]
fn offline_match_interpolates_close_points() {
    let l = line();
    let mut matcher = matcher(&l.graph, serde_json::json!({}));
    let measurements = vec![
        measurement(5.1005, 52.1),
        measurement(5.10055, 52.1), // ~3.4 m from the previous: interpolated
        measurement(5.1035, 52.1),
    ];
    let paths = matcher.offline_match(&measurements, 1).unwrap();
    let results = &paths[0].results;
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].get_type(), MatchResultType::Matched);
    assert_eq!(results[1].get_type(), MatchResultType::Interpolated);
    assert_eq!(results[1].edgeid, l.graph.edge(l.a, l.b));
    assert!(results[1].distance_along > results[0].distance_along);
    assert_eq!(results[2].get_type(), MatchResultType::Matched);
}

#[test]
fn offline_match_errors() {
    let l = line();
    let mut matcher = matcher(&l.graph, serde_json::json!({}));
    assert!(matches!(
        matcher.offline_match(&[measurement(5.1005, 52.1)], 0),
        Err(Error::InvalidArgument(_))
    ));

    // no measurements: one empty result
    let paths = matcher.offline_match(&[], 1).unwrap();
    assert_eq!(paths.len(), 1);
    assert!(paths[0].results.is_empty());

    // no candidates anywhere: 443
    let far = vec![measurement(5.3, 52.3), measurement(5.31, 52.3)];
    match matcher.offline_match(&far, 1) {
        Err(Error::Valhalla(e)) => assert_eq!(e.code, 443),
        other => panic!("expected 443, got {other:?}"),
    }
}

#[test]
fn offline_match_breaks_beyond_breakage_distance() {
    let l = line();
    // the two points are ~340 m apart but breakage is 100 m: no route, a discontinuity
    let mut matcher = matcher(&l.graph, serde_json::json!({"breakage_distance": 100}));
    let measurements = vec![measurement(5.1005, 52.1), measurement(5.1055, 52.1)];
    let paths = matcher.offline_match(&measurements, 1).unwrap();
    let results = &paths[0].results;
    assert_eq!(results.len(), 2);
    // both states are kept but, without a route on either side, carry no edge (C++ only
    // flags begins/ends_discontinuity when the neighbouring state itself is missing)
    assert!(
        results
            .iter()
            .all(|r| r.has_state() && !r.edgeid.is_valid())
    );
    assert!(
        results
            .iter()
            .all(|r| r.get_type() == MatchResultType::Unmatched)
    );
    assert!(paths[0].segments.is_empty());
    assert!(paths[0].score >= 99_999_999.0);
}

#[test]
fn offline_match_top_k_on_a_fork() {
    // A - B - C with a parallel detour B - E - C slightly to the north
    let mut spec = GraphSpec::default();
    let a = spec.node(5.100, 52.100);
    let b = spec.node(5.102, 52.100);
    let c = spec.node(5.106, 52.100);
    let e = spec.node(5.104, 52.1003);
    spec.road(a, b);
    spec.road(b, c);
    spec.road(b, e);
    spec.road(e, c);
    let graph = build(&spec);
    let mut matcher = matcher(&graph, serde_json::json!({"search_radius": 50}));
    let measurements = vec![
        measurement(5.101, 52.1),
        measurement(5.104, 52.10012),
        measurement(5.1058, 52.1),
    ];
    let paths = matcher.offline_match(&measurements, 3).unwrap();
    assert!(!paths.is_empty() && paths.len() <= 3);
    // every path starts on A-B and is distinct
    for p in &paths {
        assert_eq!(p.results[0].edgeid, graph.edge(a, b));
    }
    for i in 0..paths.len() {
        for j in 0..i {
            assert!(paths[i] != paths[j], "top-k paths are distinct");
        }
    }
    // scores are not decreasing
    for w in paths.windows(2) {
        assert!(w[0].score <= w[1].score);
    }
    let _ = e;
}
