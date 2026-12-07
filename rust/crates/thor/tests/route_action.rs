//! `thor_worker_t::route` (route_action.cc) over synthetic graphs: algorithm selection,
//! leg stitching at break/through/via locations, the relaxed second pass and warnings.
#![allow(
    clippy::doc_markdown,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::map_unwrap_or,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]
#![allow(clippy::float_cmp, clippy::cast_possible_truncation)]

mod common;
mod route_support;

use std::sync::Arc;

use common::{GraphSpec, spec_path_edge};
use proto::costing::Type;
use proto::location::Type as LocType;
use proto::options::DateTimeType;
use proto::{Api, HierarchyLimits, Location};
use route_support::{Built, build, leg_edges, location, options, warnings};
use thor::worker::ThorWorker;

/// ```text
///   n0 --- n1 --- n2 --- n3 --- n4
/// ```
struct Line {
    spec: GraphSpec,
    e: [usize; 4],
}

fn line() -> Line {
    let t = common::tile_at(5.2, 52.1, 2);
    let mut spec = GraphSpec::default();
    let n: Vec<usize> = (0..5)
        .map(|i| spec.node(t, 5.20 + f64::from(i) * 0.01, 52.10))
        .collect();
    let e = [
        spec.edge(n[0], n[1], 685),
        spec.edge(n[1], n[2], 685),
        spec.edge(n[2], n[3], 685),
        spec.edge(n[3], n[4], 685),
    ];
    Line { spec, e }
}

fn worker(b: &Built) -> ThorWorker {
    let config = config::Config::from_value(serde_json::json!({})).unwrap();
    ThorWorker::new(&config, Some(Arc::clone(&b.reader))).unwrap()
}

fn api(costing: Type, locations: Vec<Location>) -> Api {
    let mut o = options(costing, &serde_json::Value::Null);
    o.locations = locations;
    Api {
        options: Some(o),
        ..Default::default()
    }
}

fn at(l: &Line, k: usize, fwd: bool, pct: f64, ty: LocType, idx: u32) -> Location {
    location(vec![spec_path_edge(&l.spec, l.e[k], fwd, pct)], ty, idx)
}

fn algorithms(api: &Api) -> Vec<Vec<String>> {
    api.trip.as_ref().unwrap().routes[0]
        .legs
        .iter()
        .map(|l| l.algorithms.clone())
        .collect()
}

#[test]
fn depart_at_two_locations_bidirectional() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 3, true, 0.5, LocType::KBreak, 1),
        ],
    );
    w.route(&mut request).unwrap();
    let s = &l.spec;
    assert_eq!(
        leg_edges(&request),
        vec![vec![
            (0..4).map(|k| s.edge_id(l.e[k], true)).collect::<Vec<_>>()
        ]]
    );
    assert_eq!(
        algorithms(&request),
        vec![vec!["bidirectional_a*".to_string()]]
    );
    // the latency statistic is recorded
    assert!(
        request.info.as_ref().unwrap().statistics[0]
            .key
            .ends_with(".info.thor.latency_ms")
    );
}

#[test]
fn connected_edges_use_timedep_forward() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 1, true, 0.5, LocType::KBreak, 1),
        ],
    );
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["time_dependent_forward_a*".to_string()]]
    );
    let s = &l.spec;
    assert_eq!(
        leg_edges(&request),
        vec![vec![vec![s.edge_id(l.e[0], true), s.edge_id(l.e[1], true)]]]
    );
}

#[test]
fn same_edge_uses_timedep_forward() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 2, true, 0.2, LocType::KBreak, 0),
            at(&l, 2, true, 0.8, LocType::KBreak, 1),
        ],
    );
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["time_dependent_forward_a*".to_string()]]
    );
    assert_eq!(
        leg_edges(&request),
        vec![vec![vec![l.spec.edge_id(l.e[2], true)]]]
    );
}

#[test]
fn date_time_selects_timedep_direction() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);

    // depart_at: the origin carries the time
    let mut origin = at(&l, 0, true, 0.5, LocType::KBreak, 0);
    origin.date_time = "2026-01-05T08:00".to_string();
    let mut request = api(
        Type::Auto,
        vec![origin, at(&l, 3, true, 0.5, LocType::KBreak, 1)],
    );
    request.options.as_mut().unwrap().date_time_type = DateTimeType::DepartAt as i32;
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["time_dependent_forward_a*".to_string()]]
    );
    w.cleanup();

    // arrive_by: the destination carries the time
    let mut dest = at(&l, 3, true, 0.5, LocType::KBreak, 1);
    dest.date_time = "2026-01-05T08:00".to_string();
    let mut request = api(
        Type::Auto,
        vec![at(&l, 0, true, 0.5, LocType::KBreak, 0), dest],
    );
    request.options.as_mut().unwrap().date_time_type = DateTimeType::ArriveBy as i32;
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["time_dependent_reverse_a*".to_string()]]
    );
    let s = &l.spec;
    assert_eq!(
        leg_edges(&request),
        vec![vec![
            (0..4).map(|k| s.edge_id(l.e[k], true)).collect::<Vec<_>>()
        ]]
    );
}

#[test]
fn max_timedep_distance_falls_back_to_bidirectional() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    w.max_timedep_distance = 1.0;

    let mut origin = at(&l, 0, true, 0.5, LocType::KBreak, 0);
    origin.date_time = "2026-01-05T08:00".to_string();
    let mut request = api(
        Type::Auto,
        vec![origin, at(&l, 3, true, 0.5, LocType::KBreak, 1)],
    );
    request.options.as_mut().unwrap().date_time_type = DateTimeType::DepartAt as i32;
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["bidirectional_a*".to_string()]]
    );
    assert!(warnings(&request).contains(&402));
    w.cleanup();

    let mut dest = at(&l, 3, true, 0.5, LocType::KBreak, 1);
    dest.date_time = "2026-01-05T08:00".to_string();
    let mut request = api(
        Type::Auto,
        vec![at(&l, 0, true, 0.5, LocType::KBreak, 0), dest],
    );
    request.options.as_mut().unwrap().date_time_type = DateTimeType::ArriveBy as i32;
    w.route(&mut request).unwrap();
    assert_eq!(
        algorithms(&request),
        vec![vec!["bidirectional_a*".to_string()]]
    );
    assert!(warnings(&request).contains(&214));
}

#[test]
fn break_locations_make_legs() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 2, true, 0.5, LocType::KBreak, 1),
            at(&l, 3, true, 0.5, LocType::KBreak, 2),
        ],
    );
    w.route(&mut request).unwrap();
    let s = &l.spec;
    let id = |k: usize| s.edge_id(l.e[k], true);
    assert_eq!(
        leg_edges(&request),
        vec![vec![vec![id(0), id(1), id(2)], vec![id(2), id(3)]]]
    );
}

#[test]
fn arrive_by_break_legs_are_in_location_order() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 2, true, 0.5, LocType::KBreak, 1),
            at(&l, 3, true, 0.5, LocType::KBreak, 2),
        ],
    );
    request.options.as_mut().unwrap().date_time_type = DateTimeType::ArriveBy as i32;
    w.route(&mut request).unwrap();
    let s = &l.spec;
    let id = |k: usize| s.edge_id(l.e[k], true);
    assert_eq!(
        leg_edges(&request),
        vec![vec![vec![id(0), id(1), id(2)], vec![id(2), id(3)]]]
    );
}

#[test]
fn through_and_via_locations_stitch_one_leg() {
    for ty in [LocType::KThrough, LocType::KVia] {
        let l = line();
        let b = build(&l.spec);
        let mut w = worker(&b);
        // the intermediate location may be on either direction of the middle edge
        let mid = location(
            vec![
                spec_path_edge(&l.spec, l.e[2], true, 0.5),
                spec_path_edge(&l.spec, l.e[2], false, 0.5),
            ],
            ty,
            1,
        );
        let mut request = api(
            Type::Auto,
            vec![
                at(&l, 0, true, 0.5, LocType::KBreak, 0),
                mid,
                at(&l, 3, true, 0.5, LocType::KBreak, 2),
            ],
        );
        w.route(&mut request).unwrap();
        let s = &l.spec;
        let id = |k: usize| s.edge_id(l.e[k], true);
        // the edge of the intermediate location is cut there, so it appears on both sides
        assert_eq!(
            leg_edges(&request),
            vec![vec![vec![id(0), id(1), id(2), id(2), id(3)]]],
            "{ty:?}"
        );
        let leg = &request.trip.as_ref().unwrap().routes[0].legs[0];
        assert_eq!(leg.location.len(), 3);
        if ty == LocType::KThrough {
            // a through location keeps only the edge used to arrive (no u-turn)
            let locs = &request.options.as_ref().unwrap().locations;
            let edges = &locs[1].correlation.as_ref().unwrap().edges;
            assert_eq!(edges.len(), 1);
            assert_eq!(edges[0].graph_id, id(2).value);
        }
    }
}

#[test]
fn through_location_at_a_node_does_not_duplicate_the_edge() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    // at the node n2: the end of e1 and the beginning of e2
    let mid = location(
        vec![
            spec_path_edge(&l.spec, l.e[1], true, 1.0),
            spec_path_edge(&l.spec, l.e[2], true, 0.0),
        ],
        LocType::KThrough,
        1,
    );
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            mid,
            at(&l, 3, true, 0.5, LocType::KBreak, 2),
        ],
    );
    w.route(&mut request).unwrap();
    let s = &l.spec;
    let id = |k: usize| s.edge_id(l.e[k], true);
    assert_eq!(
        leg_edges(&request),
        vec![vec![vec![id(0), id(1), id(2), id(3)]]]
    );
}

#[test]
fn destination_only_needs_the_second_pass() {
    let mut l = line();
    // the only way to the destination crosses a destination-only edge
    l.spec.modify(l.e[1], true, |e| e.set_dest_only(true));
    l.spec.modify(l.e[1], false, |e| e.set_dest_only(true));
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 3, true, 0.5, LocType::KBreak, 1),
        ],
    );
    w.route(&mut request).unwrap();
    assert!(warnings(&request).contains(&401));
    let s = &l.spec;
    assert_eq!(
        leg_edges(&request),
        vec![vec![
            (0..4).map(|k| s.edge_id(l.e[k], true)).collect::<Vec<_>>()
        ]]
    );
    assert_eq!(
        algorithms(&request),
        vec![vec!["bidirectional_a*".to_string()]]
    );
}

#[test]
fn no_route_is_error_442() {
    let mut l = line();
    let t = common::tile_at(5.2, 52.1, 2);
    let a = l.spec.node(t, 5.30, 52.15);
    let c = l.spec.node(t, 5.31, 52.15);
    let island = l.spec.edge(a, c, 685);
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut request = api(
        Type::Auto,
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            location(
                vec![spec_path_edge(&l.spec, island, true, 0.5)],
                LocType::KBreak,
                1,
            ),
        ],
    );
    let err = w.route(&mut request).unwrap_err();
    assert_eq!(err.code, 442);
}

fn with_hierarchy_limit(
    request: &mut Api,
    level: u32,
    max_up_transitions: u32,
    expand_within_dist: f32,
) {
    let o = request.options.as_mut().unwrap();
    let ty = o.costing_type;
    let costing = o.costings.get_mut(&ty).unwrap();
    let Some(proto::costing::HasOptions::Options(co)) = costing.has_options.as_mut() else {
        panic!("costing options are parsed");
    };
    co.hierarchy_limits.insert(
        level,
        HierarchyLimits {
            up_transition_count: 0,
            max_up_transitions,
            expand_within_dist,
        },
    );
}

#[test]
fn user_hierarchy_limits_warn() {
    let l = line();
    let b = build(&l.spec);
    let locations = || {
        vec![
            at(&l, 0, true, 0.5, LocType::KBreak, 0),
            at(&l, 3, true, 0.5, LocType::KBreak, 1),
        ]
    };

    // modifications not allowed: the user limits are replaced by the defaults
    let mut w = worker(&b);
    let mut request = api(Type::Auto, locations());
    with_hierarchy_limit(&mut request, 1, 5, 1000.0);
    w.route(&mut request).unwrap();
    assert!(warnings(&request).contains(&209));

    // modifications allowed but above the service maximum: clamped
    let mut w = worker(&b);
    w.allow_hierarchy_limits_modifications = true;
    let mut request = api(Type::Auto, locations());
    with_hierarchy_limit(&mut request, 1, 100_000, 1000.0);
    w.route(&mut request).unwrap();
    assert!(warnings(&request).contains(&210));

    // an unlimited distance is above the maximum too
    let mut w = worker(&b);
    w.allow_hierarchy_limits_modifications = true;
    let mut request = api(Type::Auto, locations());
    with_hierarchy_limit(&mut request, 1, 50, sif::hierarchy_limits::K_MAX_DISTANCE);
    w.route(&mut request).unwrap();
    assert!(warnings(&request).contains(&210));

    // allowed and within the maximum: no warning
    let mut w = worker(&b);
    w.allow_hierarchy_limits_modifications = true;
    let mut request = api(Type::Auto, locations());
    with_hierarchy_limit(&mut request, 1, 50, 1000.0);
    w.route(&mut request).unwrap();
    let ws = warnings(&request);
    assert!(!ws.contains(&209) && !ws.contains(&210));
}

#[test]
fn filtered_candidates_are_used_when_nothing_else_is_left() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut origin = at(&l, 0, true, 0.5, LocType::KBreak, 0);
    let c = origin.correlation.as_mut().unwrap();
    c.filtered_edges = std::mem::take(&mut c.edges);
    let mut request = api(
        Type::Auto,
        vec![origin, at(&l, 3, true, 0.5, LocType::KBreak, 1)],
    );
    w.route(&mut request).unwrap();
    assert!(warnings(&request).contains(&215));
    assert_eq!(leg_edges(&request)[0][0].len(), 4);
    assert_eq!(leg_edges(&request)[0][0][0], l.spec.edge_id(l.e[0], true));
}
