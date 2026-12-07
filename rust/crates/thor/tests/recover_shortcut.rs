//! The thor side of `test/recover_shortcut.cc`. The C++ file only exercises baldr's shortcut
//! recovery (`shortcut_recovery_t`, `GetShortcut`); all four of its TESTs are ported in
//! `crates/graph-reader/tests/recover_shortcut.rs`. Here: a bidirectional A* path that takes a
//! shortcut comes back as the recovered base edges.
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

use std::sync::Arc;

use baldr::{DirectedEdge, K_AUTO_ACCESS, RoadClass};
use common::{GraphSpec, spec_path_edge};
use proto::costing::Type;
use proto::{HierarchyLimits, Options};
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::bidirectional_astar::BidirectionalAStar;
use thor::pathalgorithm::PathAlgorithm;

fn base(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(K_AUTO_ACCESS));
    de.set_reverseaccess(u32::from(K_AUTO_ACCESS));
    de.set_classification(RoadClass::Primary);
    de.set_speed(80);
}

fn first_superseded(de: &mut DirectedEdge, _: bool) {
    base(de, true);
    de.set_superseded(1);
}

fn shortcut(de: &mut DirectedEdge, _: bool) {
    base(de, true);
    de.set_shortcut(1);
}

/// Level 1: `s0 - s1 - s2 - s3` with shortcuts `s0 <-> s3` (and side roads at the junctions
/// s0 and s3). Level 2: `p - l` and `m - q`, with `l` / `m` transitioning to `s0` / `s3`.
struct Graph {
    spec: GraphSpec,
    shortcut: usize,
    base: [usize; 3],
    pl: usize,
    mq: usize,
}

fn graph() -> Graph {
    let t1 = common::tile_at(5.5, 52.5, 1);
    let t2 = common::tile_at(5.5, 52.5, 2);
    let mut spec = GraphSpec::default();
    let s0 = spec.node(t1, 5.50, 52.50);
    let s1 = spec.node(t1, 5.52, 52.50);
    let s2 = spec.node(t1, 5.54, 52.50);
    let s3 = spec.node(t1, 5.56, 52.50);
    let x0 = spec.node(t1, 5.50, 52.51);
    let x1 = spec.node(t1, 5.50, 52.49);
    let y0 = spec.node(t1, 5.56, 52.51);
    let y1 = spec.node(t1, 5.56, 52.49);
    let p = spec.node(t2, 5.49, 52.50);
    let l = spec.node(t2, 5.50, 52.50);
    let m = spec.node(t2, 5.56, 52.50);
    let q = spec.node(t2, 5.57, 52.50);
    spec.nodes[l].transitions.push(s0);
    spec.nodes[s0].transitions.push(l);
    spec.nodes[m].transitions.push(s3);
    spec.nodes[s3].transitions.push(m);

    // shortcuts are the first edges of their begin nodes
    let sc = spec.edge_with(s0, s3, 4100, shortcut);
    let b0 = spec.edge_with(s0, s1, 1366, |de, fwd| {
        if fwd {
            first_superseded(de, fwd);
        } else {
            base(de, fwd);
        }
    });
    let b1 = spec.edge_with(s1, s2, 1366, base);
    let b2 = spec.edge_with(s2, s3, 1366, |de, fwd| {
        if fwd {
            base(de, fwd);
        } else {
            first_superseded(de, fwd);
        }
    });
    for (a, b) in [(s0, x0), (s0, x1), (s3, y0), (s3, y1)] {
        spec.edge_with(a, b, 1100, base);
    }
    let pl = spec.edge(p, l, 680);
    let mq = spec.edge(m, q, 680);
    // local edge indexes are shared by a node on all levels: keep the local level edges apart
    // from the arterial ones so arriving through a transition is no u-turn
    spec.modify(pl, true, |de| de.set_opp_local_idx(5));
    spec.modify(pl, false, |de| de.set_localedgeidx(5));
    spec.modify(mq, true, |de| de.set_localedgeidx(5));
    spec.modify(mq, false, |de| de.set_opp_local_idx(5));
    Graph {
        spec,
        shortcut: sc,
        base: [b0, b1, b2],
        pl,
        mq,
    }
}

fn auto_costing(limit_level_2: bool) -> (ModeCosting, TravelMode, Options) {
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
    let (mut mc, mode) = CostFactory::new(Arc::new(baldr::TzConditionalEvaluator))
        .create_mode_costing(&options)
        .unwrap();
    if limit_level_2 {
        // stop expanding the local level after the first upward transition, so the arterial
        // shortcuts are used
        let cost = Arc::get_mut(mc[mode.0 as usize].as_mut().unwrap()).unwrap();
        cost.base_mut().hierarchy_limits_mut()[2] = HierarchyLimits {
            up_transition_count: 0,
            max_up_transitions: 0,
            expand_within_dist: 0.0,
        };
    }
    (mc, mode, options)
}

#[test]
fn bidirectional_path_recovers_shortcuts() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let s = &g.spec;
    let sc = s.edge_id(g.shortcut, true);
    assert!(reader.directededge(sc, &mut None).unwrap().is_shortcut());

    let (mc, mode, options) = auto_costing(true);
    let mut origin = common::location(vec![spec_path_edge(s, g.pl, true, 0.5)]);
    let mut dest = common::location(vec![spec_path_edge(s, g.mq, true, 0.5)]);
    let mut alg = BidirectionalAStar::default();
    let paths = alg
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    let path = &paths[0];
    let ids: Vec<_> = path.iter().map(|p| p.edgeid).collect();
    assert_eq!(
        ids,
        vec![
            s.edge_id(g.pl, true),
            s.edge_id(g.base[0], true),
            s.edge_id(g.base[1], true),
            s.edge_id(g.base[2], true),
            s.edge_id(g.mq, true),
        ]
    );
    // the inner edges of the shortcut start at recovered nodes
    let recovered: Vec<bool> = path.iter().map(|p| p.start_node_is_recovered).collect();
    assert_eq!(recovered, vec![false, false, true, true, false]);
    assert!(path.iter().all(|p| !p.is_shortcut));
    // distances accumulate over the recovered edges
    assert_eq!(path[4].path_distance, 340.0 + 3.0 * 1366.0 + 340.0);
}

#[test]
fn without_hierarchy_limits_shortcuts_are_skipped() {
    let g = graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let s = &g.spec;
    let (mc, mode, options) = auto_costing(false);
    let mut origin = common::location(vec![spec_path_edge(s, g.pl, true, 0.5)]);
    let mut dest = common::location(vec![spec_path_edge(s, g.mq, true, 0.5)]);
    let mut alg = BidirectionalAStar::default();
    let paths = alg
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    // unlimited hierarchy limits: the base edges are expanded directly, none recovered
    let path = &paths[0];
    assert!(path.iter().all(|p| !p.start_node_is_recovered));
    assert!(!path.iter().any(|p| p.edgeid == s.edge_id(g.shortcut, true)));
}
