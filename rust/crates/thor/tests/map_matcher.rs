//! `thor::MapMatcher::FormPath` over synthetic graphs and hand-made meili match results.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

mod common;

use std::sync::Arc;

use baldr::{ConditionalEvaluator, ConditionalTime, GraphId};
use common::{GraphSpec, latlng, tile_at};
use proto::costing::Type;
use proto::{Location, Options};
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::map_matcher::{EdgeSegment, MapMatcher, MatchResult};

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
    CostFactory::new(Arc::new(NeverActive))
        .create_mode_costing(&options)
        .unwrap()
        .0
}

/// ```text
///   a --- b --- c --- d        x --- y   (not connected)
/// ```
struct Graph {
    spec: GraphSpec,
    ab: GraphId,
    bc: GraphId,
    cd: GraphId,
    xy: GraphId,
}

fn graph() -> Graph {
    let t = tile_at(5.1, 52.1, 2);
    let mut spec = GraphSpec::default();
    let a = spec.node(t, 5.100, 52.100);
    let b = spec.node(t, 5.102, 52.100);
    let c = spec.node(t, 5.104, 52.100);
    let d = spec.node(t, 5.106, 52.100);
    let x = spec.node(t, 5.100, 52.110);
    let y = spec.node(t, 5.102, 52.110);
    let ab = spec.edge(a, b, 137);
    let bc = spec.edge(b, c, 137);
    let cd = spec.edge(c, d, 137);
    let xy = spec.edge(x, y, 137);
    let (ab, bc, cd, xy) = (
        spec.edge_id(ab, true),
        spec.edge_id(bc, true),
        spec.edge_id(cd, true),
        spec.edge_id(xy, true),
    );
    Graph {
        spec,
        ab,
        bc,
        cd,
        xy,
    }
}

fn shape(n: usize) -> Vec<Location> {
    (0..n)
        .map(|i| Location {
            ll: Some(latlng(5.1 + 0.001 * i as f64, 52.1)),
            ..Default::default()
        })
        .collect()
}

fn segment(edgeid: GraphId, source: f64, target: f64, first: i32, last: i32) -> EdgeSegment {
    EdgeSegment {
        source,
        target,
        first_match_idx: first,
        last_match_idx: last,
        ..EdgeSegment::new(edgeid)
    }
}

fn result(edgeid: GraphId, distance_along: f64, epoch_time: f64) -> MatchResult {
    MatchResult {
        edgeid,
        distance_along,
        epoch_time,
        ..Default::default()
    }
}

#[test]
fn one_leg_for_connected_segments() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let results = vec![result(g.ab, 0.5, 0.0), result(g.cd, 0.5, 0.0)];
    let segments = vec![
        segment(g.ab, 0.5, 1.0, 0, 0),
        segment(g.bc, 0.0, 1.0, -1, -1),
        segment(g.cd, 0.0, 0.5, 1, 1),
    ];
    let mut options = Options {
        shape: shape(2),
        ..Default::default()
    };
    let paths = MapMatcher::form_path(
        &reader,
        &results,
        &segments,
        &auto_costing(),
        TravelMode::Drive,
        &mut options,
    )
    .unwrap();
    assert_eq!(paths.len(), 1);
    let (path, segs) = &paths[0];
    assert_eq!(
        path.iter().map(|p| p.edgeid).collect::<Vec<_>>(),
        vec![g.ab, g.bc, g.cd]
    );
    assert_eq!(segs, &vec![0, 1, 2]);
    // no transition cost onto the first edge, turn costs after
    assert_eq!(path[0].transition_cost.secs, 0.0);
    // partial first and last edges take half the time of the full middle one
    let first = path[0].elapsed_cost.secs;
    let middle = path[1].elapsed_cost.secs - first - path[1].transition_cost.secs;
    let last = path[2].elapsed_cost.secs - path[1].elapsed_cost.secs - path[2].transition_cost.secs;
    assert!((first * 2.0 - middle).abs() < 0.01, "{first} {middle}");
    assert!((last * 2.0 - middle).abs() < 0.01, "{last} {middle}");
}

#[test]
fn discontinuities_and_break_points_start_new_legs() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let mut results = vec![
        result(g.ab, 0.5, 0.0),
        result(g.bc, 0.5, 0.0),
        result(g.xy, 0.5, 0.0),
    ];
    results[1].is_break_point = true;
    let mut segments = vec![
        segment(g.ab, 0.5, 1.0, 0, 0),
        segment(g.bc, 0.0, 1.0, 1, 1),
        segment(g.cd, 0.0, 1.0, -1, -1),
        segment(g.xy, 0.0, 1.0, 2, 2),
    ];
    segments[2].discontinuity = true;
    segments[3].restriction_idx = 3;
    let mut options = Options {
        shape: shape(3),
        ..Default::default()
    };
    let paths = MapMatcher::form_path(
        &reader,
        &results,
        &segments,
        &auto_costing(),
        TravelMode::Drive,
        &mut options,
    )
    .unwrap();
    let legs: Vec<Vec<GraphId>> = paths
        .iter()
        .map(|(p, _)| p.iter().map(|e| e.edgeid).collect())
        .collect();
    assert_eq!(legs, vec![vec![g.ab], vec![g.bc, g.cd], vec![g.xy]]);
    assert_eq!(paths[2].1, vec![3]);
    assert_eq!(paths[2].0[0].restriction_index, 3);
    // elapsed time restarts on each leg
    assert!(paths[2].0[0].elapsed_cost.secs < paths[1].0[1].elapsed_cost.secs);
}

#[test]
fn timestamps_give_elapsed_time() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let results = vec![result(g.ab, 0.5, 100.0), result(g.cd, 0.5, 160.0)];
    let segments = vec![
        segment(g.ab, 0.5, 1.0, 0, 0),
        segment(g.bc, 0.0, 1.0, -1, -1),
        segment(g.cd, 0.0, 0.5, 1, 1),
    ];
    let mut options = Options {
        shape: shape(2),
        use_timestamps: true,
        ..Default::default()
    };
    let paths = MapMatcher::form_path(
        &reader,
        &results,
        &segments,
        &auto_costing(),
        TravelMode::Drive,
        &mut options,
    )
    .unwrap();
    let secs: Vec<f32> = paths[0].0.iter().map(|p| p.elapsed_cost.secs).collect();
    // the time of an edge is that of the match result (original index) of the first
    // interpolation past it: the first match for ab and bc, the last one for cd
    assert_eq!(secs, vec![0.0, 0.0, 60.0]);
}

#[test]
fn timestamps_fall_back_to_costing_on_discontinuity() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let results = vec![result(g.ab, 0.5, 100.0), result(g.xy, 0.5, 1000.0)];
    let segments = vec![segment(g.ab, 0.5, 1.0, 0, 0), segment(g.xy, 0.0, 0.5, 1, 1)];
    let mut options = Options {
        shape: shape(2),
        use_timestamps: true,
        ..Default::default()
    };
    let paths = MapMatcher::form_path(
        &reader,
        &results,
        &segments,
        &auto_costing(),
        TravelMode::Drive,
        &mut options,
    )
    .unwrap();
    // not connected and no discontinuity flag: one leg, costed (not 900 s from timestamps)
    assert_eq!(paths.len(), 1);
    assert!(paths[0].0[1].elapsed_cost.secs < 100.0);
}
