//! Edge walk (`thor::RouteMatcher`) over synthetic graphs.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

mod common;

use std::sync::Arc;

use baldr::{ConditionalEvaluator, ConditionalTime, GraphId, GraphTile};
use common::{GraphSpec, latlng, spec_path_edge, tile_at};
use loki::graph::GraphAccess;
use loki::linear_cost_factors::RouteMatcher as _;
use midgard::PointLL;
use proto::costing::Type;
use proto::{LinearFeatureCost, Location, Options};
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::pathalgorithm::PathInfo;
use thor::route_matcher::{RouteMatcher, ThorRouteMatcher};

struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

fn auto_costing() -> ModeCosting {
    let mut options = Options {
        costing_type: Type::Auto as i32,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    parse_costing_options(
        &serde_json::Value::Null,
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .unwrap();
    let factory = CostFactory::new(Arc::new(NeverActive));
    factory.create_mode_costing(&options).unwrap().0
}

/// The geodesic length of an edge between two spec nodes, as tiles store it.
fn len(spec: &GraphSpec, a: usize, b: usize) -> u32 {
    spec.nodes[a].ll.distance(&spec.nodes[b].ll).round() as u32
}

fn edge(spec: &mut GraphSpec, a: usize, b: usize) -> usize {
    let l = len(spec, a, b);
    spec.edge(a, b, l)
}

fn shape_point(ll: PointLL) -> Location {
    Location {
        ll: Some(latlng(ll.lng(), ll.lat())),
        ..Default::default()
    }
}

fn midpoint(spec: &GraphSpec, a: usize, b: usize) -> PointLL {
    let (p, q) = (spec.nodes[a].ll, spec.nodes[b].ll);
    PointLL::new(
        p.lng() + (q.lng() - p.lng()) * 0.5,
        p.lat() + (q.lat() - p.lat()) * 0.5,
    )
}

/// ```text
///   a --- b --- c --- d
///         |
///         e
/// ```
struct Line {
    spec: GraphSpec,
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    ab: usize,
    bc: usize,
    cd: usize,
}

fn line() -> Line {
    let t = tile_at(5.1, 52.1, 2);
    let mut spec = GraphSpec::default();
    let a = spec.node(t, 5.100, 52.100);
    let b = spec.node(t, 5.102, 52.100);
    let c = spec.node(t, 5.104, 52.100);
    let d = spec.node(t, 5.106, 52.100);
    let e = spec.node(t, 5.102, 52.102);
    let ab = edge(&mut spec, a, b);
    let _be = edge(&mut spec, b, e);
    let bc = edge(&mut spec, b, c);
    let cd = edge(&mut spec, c, d);
    Line {
        spec,
        a,
        b,
        c,
        d,
        ab,
        bc,
        cd,
    }
}

fn edges(path: &[PathInfo]) -> Vec<GraphId> {
    path.iter().map(|p| p.edgeid).collect()
}

#[test]
fn walks_node_to_node() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let mut options = Options {
        shape: [l.a, l.b, l.c, l.d]
            .iter()
            .map(|&n| shape_point(s.nodes[n].ll))
            .collect(),
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.cd, true, 1.0)]),
        ],
        ..Default::default()
    };
    let mut legs = Vec::new();
    let ok = RouteMatcher::form_path(
        &auto_costing(),
        TravelMode::Drive,
        &reader,
        &mut options,
        false,
        false,
        &mut legs,
    )
    .unwrap();
    assert!(ok);
    assert_eq!(legs.len(), 1);
    assert_eq!(
        edges(&legs[0]),
        vec![
            s.edge_id(l.ab, true),
            s.edge_id(l.bc, true),
            s.edge_id(l.cd, true)
        ]
    );
    // elapsed time grows along the path and turns are costed after the first edge
    assert!(legs[0][0].elapsed_cost.secs > 0.0);
    assert!(legs[0][1].elapsed_cost.secs > legs[0][0].elapsed_cost.secs);
    assert!(legs[0][2].elapsed_cost.secs > legs[0][1].elapsed_cost.secs);
    assert_eq!(legs[0][0].restriction_index, baldr::K_INVALID_RESTRICTION);
    // the candidates used are stored on the first and last shape points
    let first = options.shape[0].correlation.as_ref().unwrap();
    assert_eq!(first.edges[0].graph_id, s.edge_id(l.ab, true).value);
    let last = options.shape[3].correlation.as_ref().unwrap();
    assert_eq!(last.edges[0].graph_id, s.edge_id(l.cd, true).value);
}

#[test]
fn walks_partial_begin_and_end_edges() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let mut options = Options {
        shape: vec![
            shape_point(midpoint(s, l.a, l.b)),
            shape_point(s.nodes[l.b].ll),
            shape_point(s.nodes[l.c].ll),
            shape_point(midpoint(s, l.c, l.d)),
        ],
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.5)]),
            common::location(vec![spec_path_edge(s, l.cd, true, 0.5)]),
        ],
        ..Default::default()
    };
    let costing = auto_costing();
    let mut legs = Vec::new();
    assert!(
        RouteMatcher::form_path(
            &costing,
            TravelMode::Drive,
            &reader,
            &mut options,
            false,
            false,
            &mut legs
        )
        .unwrap()
    );
    assert_eq!(
        edges(&legs[0]),
        vec![
            s.edge_id(l.ab, true),
            s.edge_id(l.bc, true),
            s.edge_id(l.cd, true)
        ]
    );
    // the partial end edge costs about half of the middle one (same length, same speed)
    let bc = legs[0][1].elapsed_cost.secs - legs[0][0].elapsed_cost.secs
        - legs[0][1].transition_cost.secs;
    let cd = legs[0][2].elapsed_cost.secs - legs[0][1].elapsed_cost.secs
        - legs[0][2].transition_cost.secs;
    assert!((cd * 2.0 - bc).abs() < 1.0, "bc {bc} cd {cd}");
}

#[test]
fn trivial_path_on_one_edge() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let a = s.nodes[l.b].ll;
    let b = s.nodes[l.c].ll;
    let p = |f: f64| PointLL::new(a.lng() + (b.lng() - a.lng()) * f, a.lat());
    let mut options = Options {
        shape: vec![shape_point(p(0.25)), shape_point(p(0.75))],
        locations: vec![
            common::location(vec![spec_path_edge(s, l.bc, true, 0.25)]),
            common::location(vec![spec_path_edge(s, l.bc, true, 0.75)]),
        ],
        ..Default::default()
    };
    let mut legs = Vec::new();
    assert!(
        RouteMatcher::form_path(
            &auto_costing(),
            TravelMode::Drive,
            &reader,
            &mut options,
            false,
            false,
            &mut legs
        )
        .unwrap()
    );
    assert_eq!(edges(&legs[0]), vec![s.edge_id(l.bc, true)]);
}

#[test]
fn off_graph_shape_does_not_match() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let mut options = Options {
        shape: vec![
            shape_point(s.nodes[l.a].ll),
            shape_point(PointLL::new(5.1015, 52.1007)),
            shape_point(s.nodes[l.d].ll),
        ],
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.cd, true, 1.0)]),
        ],
        ..Default::default()
    };
    let mut legs = Vec::new();
    let ok = RouteMatcher::form_path(
        &auto_costing(),
        TravelMode::Drive,
        &reader,
        &mut options,
        false,
        false,
        &mut legs,
    )
    .unwrap();
    assert!(!ok);
}

#[test]
fn errors_like_cpp() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let costing = auto_costing();
    let mut legs = Vec::new();

    let mut short = Options {
        shape: vec![shape_point(s.nodes[l.a].ll)],
        ..Default::default()
    };
    let err = RouteMatcher::form_path(
        &costing,
        TravelMode::Drive,
        &reader,
        &mut short,
        false,
        false,
        &mut legs,
    )
    .unwrap_err();
    assert_eq!(err.code, 499);
    assert!(err.message.contains("Invalid shape - less than 2 points"));

    // a destination only correlated at the begin node of its edges has no end edges
    let mut no_end = Options {
        shape: vec![shape_point(s.nodes[l.a].ll), shape_point(s.nodes[l.b].ll)],
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.bc, true, 0.0)]),
        ],
        ..Default::default()
    };
    let err = RouteMatcher::form_path(
        &costing,
        TravelMode::Drive,
        &reader,
        &mut no_end,
        false,
        false,
        &mut legs,
    )
    .unwrap_err();
    assert!(err.message.contains("No valid end edges are found"));
}

/// ```text
///   level 2:  a --- b           c --- d
///                   |           |
///   level 1:        b' ======== c'
/// ```
struct Levels {
    spec: GraphSpec,
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    ab: usize,
    b1c1: usize,
    cd: usize,
}

fn levels(shortcut: bool) -> Levels {
    let t2 = tile_at(5.1, 52.1, 2);
    let t1 = tile_at(5.1, 52.1, 1);
    let mut spec = GraphSpec::default();
    let a = spec.node(t2, 5.100, 52.100);
    let b = spec.node(t2, 5.102, 52.100);
    let c = spec.node(t2, 5.104, 52.100);
    let d = spec.node(t2, 5.106, 52.100);
    let b1 = spec.node(t1, 5.102, 52.100);
    let c1 = spec.node(t1, 5.104, 52.100);
    spec.nodes[b].transitions.push(b1);
    spec.nodes[b1].transitions.push(b);
    spec.nodes[c].transitions.push(c1);
    spec.nodes[c1].transitions.push(c);
    let ab = edge(&mut spec, a, b);
    let b1c1 = edge(&mut spec, b1, c1);
    let cd = edge(&mut spec, c, d);
    if shortcut {
        spec.modify(b1c1, true, |de| de.set_shortcut(1));
        spec.modify(b1c1, false, |de| de.set_shortcut(1));
    }
    Levels {
        spec,
        a,
        b,
        c,
        d,
        ab,
        b1c1,
        cd,
    }
}

fn levels_options(l: &Levels) -> Options {
    let s = &l.spec;
    Options {
        shape: [l.a, l.b, l.c, l.d]
            .iter()
            .map(|&n| shape_point(s.nodes[n].ll))
            .collect(),
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.cd, true, 1.0)]),
        ],
        ..Default::default()
    }
}

#[test]
fn walks_through_node_transitions() {
    let l = levels(false);
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let mut options = levels_options(&l);
    let mut legs = Vec::new();
    assert!(
        RouteMatcher::form_path(
            &auto_costing(),
            TravelMode::Drive,
            &reader,
            &mut options,
            false,
            false,
            &mut legs
        )
        .unwrap()
    );
    let s = &l.spec;
    assert_eq!(
        edges(&legs[0]),
        vec![
            s.edge_id(l.ab, true),
            s.edge_id(l.b1c1, true),
            s.edge_id(l.cd, true)
        ]
    );
    assert_eq!(legs[0][1].edgeid.level(), 1);
}

#[test]
fn shortcuts_only_when_allowed() {
    let l = levels(true);
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let costing = auto_costing();
    let mut legs = Vec::new();

    let mut options = levels_options(&l);
    assert!(
        !RouteMatcher::form_path(
            &costing,
            TravelMode::Drive,
            &reader,
            &mut options,
            false,
            false,
            &mut legs
        )
        .unwrap()
    );

    let mut options = levels_options(&l);
    assert!(
        RouteMatcher::form_path(
            &costing,
            TravelMode::Drive,
            &reader,
            &mut options,
            false,
            true,
            &mut legs
        )
        .unwrap()
    );
    assert!(legs[0][1].is_shortcut);
    assert_eq!(legs[0][1].edgeid, l.spec.edge_id(l.b1c1, true));
}

#[test]
fn timestamps_override_elapsed_time() {
    let l = line();
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let s = &l.spec;
    let mut shape: Vec<Location> = [l.a, l.b, l.c, l.d]
        .iter()
        .map(|&n| shape_point(s.nodes[n].ll))
        .collect();
    for (i, p) in shape.iter_mut().enumerate() {
        p.has_time = Some(proto::location::HasTime::Time(1000.0 + 7.0 * i as f64));
    }
    let mut options = Options {
        shape,
        locations: vec![
            common::location(vec![spec_path_edge(s, l.ab, true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.cd, true, 1.0)]),
        ],
        ..Default::default()
    };
    let mut legs = Vec::new();
    assert!(
        RouteMatcher::form_path(
            &auto_costing(),
            TravelMode::Drive,
            &reader,
            &mut options,
            true,
            false,
            &mut legs
        )
        .unwrap()
    );
    let secs: Vec<f32> = legs[0].iter().map(|p| p.elapsed_cost.secs).collect();
    assert_eq!(secs, vec![7.0, 14.0, 21.0]);
}

#[test]
fn linear_cost_factor_walk_through_loki_trait() {
    let l = levels(true);
    let fx = common::write_fixture(&l.spec);
    let tiles = fx
        .tiles
        .iter()
        .map(|(id, b)| GraphTile::new(*id, bytes::Bytes::from(b.clone())).unwrap());
    let map = loki::graph::TileMapReader::new(tiles);
    let opts = levels_options(&l);
    let line = LinearFeatureCost {
        locations: opts.locations.clone(),
        shape: opts.shape.clone(),
        cost_factor: 2.0,
        allow_types: 0,
    };
    let reader: &dyn GraphAccess = &map;
    let legs = ThorRouteMatcher
        .form_path(&auto_costing(), TravelMode::Drive, reader, &line, false, true)
        .expect("the line is walked");
    let ids: Vec<GraphId> = legs[0].iter().map(|p| p.edgeid).collect();
    let s = &l.spec;
    assert_eq!(
        ids,
        vec![
            s.edge_id(l.ab, true),
            s.edge_id(l.b1c1, true),
            s.edge_id(l.cd, true)
        ]
    );
    assert!(legs[0][1].is_shortcut);

    // without shortcuts the walk fails: None, like a failed line
    assert!(
        ThorRouteMatcher
            .form_path(&auto_costing(), TravelMode::Drive, reader, &line, false, false)
            .is_none()
    );
}
