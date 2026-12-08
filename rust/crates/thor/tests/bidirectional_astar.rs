//! Bidirectional A* on synthetic graphs: connection selection, destination-only edges,
//! complex restrictions bridging both trees, deadend u-turns and alternates.
#![allow(clippy::float_cmp, clippy::cast_possible_truncation)]

mod common;

use std::sync::Arc;

use baldr::{GraphId, K_AUTO_ACCESS, RestrictionType};
use common::{GraphSpec, spec_path_edge};
use proto::Options;
use proto::costing::Type;
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::bidirectional_astar::BidirectionalAStar;
use thor::pathalgorithm::PathAlgorithm;

fn mode_costing(
    t: Type,
    tweak: impl Fn(&mut dyn sif::DynamicCost),
) -> (ModeCosting, TravelMode, Options) {
    let mut options = Options {
        costing_type: t as i32,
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
    let factory = CostFactory::new(Arc::new(baldr::TzConditionalEvaluator));
    let (mut mc, mode) = factory.create_mode_costing(&options).unwrap();
    tweak(Arc::get_mut(mc[mode.0 as usize].as_mut().unwrap()).unwrap());
    (mc, mode, options)
}

/// ```text
///          n4 ------- n5
///          |          |
///   n0 --- n1 ------- n2 --- n3
/// ```
struct Ladder {
    spec: GraphSpec,
    n0n1: usize,
    n1n2: usize,
    n2n3: usize,
    n1n4: usize,
    n4n5: usize,
    n5n2: usize,
}

fn ladder() -> Ladder {
    let t = common::tile_at(5.2, 52.1, 2);
    let mut spec = GraphSpec::default();
    let n0 = spec.node(t, 5.200, 52.100);
    let n1 = spec.node(t, 5.205, 52.100);
    let n2 = spec.node(t, 5.215, 52.100);
    let n3 = spec.node(t, 5.220, 52.100);
    let n4 = spec.node(t, 5.205, 52.103);
    let n5 = spec.node(t, 5.215, 52.103);
    let n0n1 = spec.edge(n0, n1, 342);
    let n1n2 = spec.edge(n1, n2, 685);
    let n2n3 = spec.edge(n2, n3, 342);
    let n1n4 = spec.edge(n1, n4, 334);
    let n4n5 = spec.edge(n4, n5, 685);
    let n5n2 = spec.edge(n5, n2, 334);
    Ladder {
        spec,
        n0n1,
        n1n2,
        n2n3,
        n1n4,
        n4n5,
        n5n2,
    }
}

fn route(
    spec: &GraphSpec,
    from: (usize, bool, f64),
    to: (usize, bool, f64),
    mc: &ModeCosting,
    mode: TravelMode,
    options: &Options,
) -> Vec<Vec<GraphId>> {
    let fx = common::write_fixture(spec);
    let reader = common::reader(&fx);
    let mut origin = common::location(vec![spec_path_edge(spec, from.0, from.1, from.2)]);
    let mut dest = common::location(vec![spec_path_edge(spec, to.0, to.1, to.2)]);
    let mut alg = BidirectionalAStar::default();
    let paths = alg
        .get_best_path(&mut origin, &mut dest, &reader, mc, mode, options)
        .unwrap();
    alg.clear();
    paths
        .into_iter()
        .map(|p| p.into_iter().map(|pi| pi.edgeid).collect())
        .collect()
}

#[test]
fn shortest_connection() {
    let l = ladder();
    let (mc, mode, options) = mode_costing(Type::Auto, |_| {});
    let paths = route(
        &l.spec,
        (l.n0n1, true, 0.5),
        (l.n2n3, true, 0.5),
        &mc,
        mode,
        &options,
    );
    let s = &l.spec;
    assert_eq!(
        paths,
        vec![vec![
            s.edge_id(l.n0n1, true),
            s.edge_id(l.n1n2, true),
            s.edge_id(l.n2n3, true)
        ]]
    );
    // and back
    let paths = route(
        &l.spec,
        (l.n2n3, false, 0.5),
        (l.n0n1, false, 0.5),
        &mc,
        mode,
        &options,
    );
    assert_eq!(
        paths,
        vec![vec![
            s.edge_id(l.n2n3, false),
            s.edge_id(l.n1n2, false),
            s.edge_id(l.n0n1, false)
        ]]
    );
}

#[test]
fn path_costs_are_recosted_from_the_partial_origin() {
    let l = ladder();
    let (mc, mode, options) = mode_costing(Type::Auto, |_| {});
    let fx = common::write_fixture(&l.spec);
    let reader = common::reader(&fx);
    let mut origin = common::location(vec![spec_path_edge(&l.spec, l.n0n1, true, 0.5)]);
    let mut dest = common::location(vec![spec_path_edge(&l.spec, l.n2n3, true, 0.5)]);
    let mut alg = BidirectionalAStar::default();
    let paths = alg
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    let p = &paths[0];
    // distances accumulate: half of the first edge, the middle edge, half of the last edge
    assert_eq!(p[0].path_distance, 171.0);
    assert_eq!(p[1].path_distance, 171.0 + 685.0);
    assert_eq!(p[2].path_distance, 171.0 + 685.0 + 171.0);
    assert!(p[0].elapsed_cost.secs > 0.0);
    assert!(p[1].elapsed_cost.secs > p[0].elapsed_cost.secs);
    assert!(p[2].elapsed_cost.cost >= p[1].elapsed_cost.cost);
    assert!(!alg.has_ferry());
    assert_eq!(alg.name(), "bidirectional_a*");
}

#[test]
fn destination_only_edge_is_avoided_when_disallowed() {
    let mut l = ladder();
    l.spec.modify(l.n1n2, true, |e| e.set_dest_only(true));
    l.spec.modify(l.n1n2, false, |e| e.set_dest_only(true));
    let s = &l.spec;
    let (mc, mode, options) = mode_costing(Type::Auto, |c| c.set_allow_destination_only(false));
    let paths = route(
        s,
        (l.n0n1, true, 0.5),
        (l.n2n3, true, 0.5),
        &mc,
        mode,
        &options,
    );
    assert_eq!(
        paths,
        vec![vec![
            s.edge_id(l.n0n1, true),
            s.edge_id(l.n1n4, true),
            s.edge_id(l.n4n5, true),
            s.edge_id(l.n5n2, true),
            s.edge_id(l.n2n3, true)
        ]]
    );
}

#[test]
fn complex_restriction_bridging_the_trees_is_respected() {
    let mut l = ladder();
    // no straight on from n0n1 via n1n2 onto n2n3
    l.spec.modify(l.n0n1, true, |e| {
        e.set_start_restriction(u32::from(K_AUTO_ACCESS));
    });
    l.spec
        .modify(l.n1n2, true, |e| e.set_complex_restriction(true));
    l.spec.modify(l.n2n3, true, |e| {
        e.set_end_restriction(u32::from(K_AUTO_ACCESS));
    });
    // the opposing edges carry the restriction too (as built by mjolnir for the reverse search)
    for k in [l.n0n1, l.n1n2, l.n2n3] {
        l.spec.modify(k, false, |e| e.set_complex_restriction(true));
    }
    l.spec.complex.push(common::ComplexSpec {
        from: (l.n0n1, true),
        to: (l.n2n3, true),
        vias: vec![(l.n1n2, true)],
        attrs: |cr| {
            cr.set_type(RestrictionType::NoStraightOn);
            cr.set_modes(K_AUTO_ACCESS);
        },
    });
    let s = &l.spec;
    let (mc, mode, options) = mode_costing(Type::Auto, |_| {});
    let paths = route(
        s,
        (l.n0n1, true, 0.5),
        (l.n2n3, true, 0.5),
        &mc,
        mode,
        &options,
    );
    assert_eq!(paths.len(), 1);
    assert!(
        !paths[0].contains(&s.edge_id(l.n1n2, true)),
        "restricted via used: {:?}",
        paths[0]
    );
    assert_eq!(paths[0][0], s.edge_id(l.n0n1, true));
    assert_eq!(paths[0][paths[0].len() - 1], s.edge_id(l.n2n3, true));
}

#[test]
fn no_route_between_disconnected_components() {
    let mut l = ladder();
    let t = common::tile_at(5.2, 52.1, 2);
    let a = l.spec.node(t, 5.30, 52.15);
    let b = l.spec.node(t, 5.31, 52.15);
    let island = l.spec.edge(a, b, 700);
    let (mc, mode, options) = mode_costing(Type::Auto, |_| {});
    let paths = route(
        &l.spec,
        (l.n0n1, true, 0.5),
        (island, true, 0.5),
        &mc,
        mode,
        &options,
    );
    assert_eq!(paths.len(), 0);
}

#[test]
fn alternates_are_found_and_distinct() {
    let l = ladder();
    let (mc, mode, mut options) = mode_costing(Type::Auto, |_| {});
    options.has_alternates = Some(proto::options::HasAlternates::Alternates(1));
    let paths = route(
        &l.spec,
        (l.n0n1, true, 0.5),
        (l.n2n3, true, 0.5),
        &mc,
        mode,
        &options,
    );
    assert_ne!(paths.len(), 0);
    for (i, a) in paths.iter().enumerate() {
        for b in &paths[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn interrupt_aborts_long_searches() {
    // a long chain so the search needs more than the interrupt interval of iterations
    let t = common::tile_at(5.2, 52.1, 2);
    let mut spec = GraphSpec::default();
    let mut prev = spec.node(t, 5.0, 52.0);
    let first = spec.edges.len();
    for i in 1..6000 {
        let n = spec.node(t, 5.0 + f64::from(i) * 0.00004, 52.0);
        spec.edge(prev, n, 3);
        prev = n;
    }
    let last = spec.edges.len() - 1;
    let (mc, mode, options) = mode_costing(Type::Auto, |_| {});
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let mut origin = common::location(vec![spec_path_edge(&spec, first, true, 0.5)]);
    let mut dest = common::location(vec![spec_path_edge(&spec, last, true, 0.5)]);
    let mut alg = BidirectionalAStar::default();
    alg.set_interrupt(Some(Arc::new(|| {
        Err(errors::ValhallaError::from_code(499))
    })));
    let r = alg.get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options);
    assert!(r.is_err());
    alg.clear();
    alg.set_interrupt(None);
    let paths = alg
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths[0].len(), last - first + 1);
}
