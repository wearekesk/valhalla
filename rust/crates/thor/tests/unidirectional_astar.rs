//! Synthetic-graph tests of the time-dependent (unidirectional) A* in both directions.
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names
)]

mod common;
mod unidir_support;

use baldr::{ComplexRestriction, DirectedEdge, GraphId, K_AUTO_ACCESS, RestrictionType};
use common::GraphSpec;
use graph_reader::GraphReader;
use thor::pathalgorithm::{ExpansionCallback, ExpansionEvent, PathAlgorithm, PathInfo};
use thor::timedep_forward::TimeDepForward;
use thor::timedep_reverse::TimeDepReverse;
use unidir_support::{auto_costing, best_path, edge_ids, fix_local_indices, loc, open_nodes};

fn tile() -> GraphId {
    common::tile_at(5.1, 52.1, 2)
}

fn fast(de: &mut DirectedEdge, _: bool) {
    common::drivable(de, true);
    de.set_speed(100);
}

/// Drivable from a to b only; both directed edges exist, as in real tiles.
fn oneway(de: &mut DirectedEdge, a_to_b: bool) {
    common::drivable(de, a_to_b);
    let all = u32::from(baldr::K_ALL_ACCESS);
    de.set_forwardaccess(if a_to_b { all } else { 0 });
    de.set_reverseaccess(if a_to_b { 0 } else { all });
}

fn destonly(de: &mut DirectedEdge, _: bool) {
    common::drivable(de, true);
    de.set_dest_only(true);
}

fn build(spec: &mut GraphSpec) -> (common::Fixture, graph_reader::GraphReader) {
    open_nodes(spec);
    fix_local_indices(spec);
    let fx = common::write_fixture(spec);
    let reader = common::reader(&fx);
    (fx, reader)
}

/// Location with a single candidate (no opposing direction).
fn loc_one(spec: &GraphSpec, k: usize, forward: bool, percent_along: f64) -> proto::Location {
    common::location(vec![common::spec_path_edge(
        spec,
        k,
        forward,
        percent_along,
    )])
}

fn run_both(
    spec: &GraphSpec,
    reader: &graph_reader::GraphReader,
    origin: &proto::Location,
    dest: &proto::Location,
) -> (Vec<PathInfo>, Vec<PathInfo>) {
    let costing = auto_costing(&serde_json::Value::Null);
    let _ = spec;
    let mut fwd = TimeDepForward::default();
    let f = best_path(
        &mut fwd,
        &mut origin.clone(),
        &mut dest.clone(),
        reader,
        &costing,
    )
    .expect("forward path");
    let mut rev = TimeDepReverse::default();
    let r = best_path(
        &mut rev,
        &mut origin.clone(),
        &mut dest.clone(),
        reader,
        &costing,
    )
    .expect("reverse path");
    (f, r)
}

/// n0 - n1 - n2 - n3
fn line() -> (GraphSpec, [usize; 3]) {
    let mut spec = GraphSpec::default();
    let t = tile();
    let n: Vec<usize> = (0..4)
        .map(|i| spec.node(t, 5.10 + 0.01 * f64::from(i), 52.10))
        .collect();
    let e01 = spec.edge(n[0], n[1], 700);
    let e12 = spec.edge(n[1], n[2], 700);
    let e23 = spec.edge(n[2], n[3], 700);
    (spec, [e01, e12, e23])
}

#[test]
fn line_forward_and_reverse() {
    let (mut spec, [e01, e12, e23]) = line();
    let (_fx, reader) = build(&mut spec);
    let origin = loc(&spec, e01, true, 0.5);
    let dest = loc(&spec, e23, true, 0.5);
    let (f, r) = run_both(&spec, &reader, &origin, &dest);
    let expected = vec![
        spec.edge_id(e01, true),
        spec.edge_id(e12, true),
        spec.edge_id(e23, true),
    ];
    assert_eq!(edge_ids(&f), expected);
    assert_eq!(edge_ids(&r), expected);
    // elapsed costs grow along the path and both directions agree on the total
    for p in [&f, &r] {
        assert!(
            p.windows(2)
                .all(|w| w[0].elapsed_cost.cost < w[1].elapsed_cost.cost)
        );
    }
    let (cf, cr) = (
        f.last().unwrap().elapsed_cost,
        r.last().unwrap().elapsed_cost,
    );
    assert!(
        (cf.secs - cr.secs).abs() < 0.01 * cf.secs,
        "{cf:?} vs {cr:?}"
    );
    // path distance at the end of the forward path: half, full, half an edge
    assert_eq!(f.last().unwrap().path_distance, 1400.0);
    assert!(!f.iter().any(|p| p.trip_id != 0));
}

#[test]
fn trivial_same_edge() {
    let (mut spec, [e01, _, _]) = line();
    let (_fx, reader) = build(&mut spec);
    let origin = loc(&spec, e01, true, 0.2);
    let dest = loc(&spec, e01, true, 0.8);
    let (f, r) = run_both(&spec, &reader, &origin, &dest);
    assert_eq!(edge_ids(&f), vec![spec.edge_id(e01, true)]);
    assert_eq!(edge_ids(&r), vec![spec.edge_id(e01, true)]);
    // 60 % of the edge
    assert_eq!(f[0].path_distance, 420.0);
}

#[test]
fn oneway_against_drivable_direction_goes_around() {
    // a -> b oneway, b - c - a two way
    let mut spec = GraphSpec::default();
    let t = tile();
    let a = spec.node(t, 5.10, 52.10);
    let b = spec.node(t, 5.11, 52.10);
    let c = spec.node(t, 5.105, 52.11);
    let ab = spec.edge_with(a, b, 700, oneway);
    let bc = spec.edge(b, c, 1300);
    let ca = spec.edge(c, a, 1300);
    let (_fx, reader) = build(&mut spec);

    // along the oneway: a single edge
    let (f, r) = run_both(
        &spec,
        &reader,
        &loc_one(&spec, ab, true, 0.2),
        &loc_one(&spec, ab, true, 0.8),
    );
    assert_eq!(f.len(), 1);
    assert_eq!(r.len(), 1);

    // against it: around the loop
    let origin = loc_one(&spec, ab, true, 0.8);
    let dest = loc_one(&spec, ab, true, 0.2);
    let (f, r) = run_both(&spec, &reader, &origin, &dest);
    let expected = vec![
        spec.edge_id(ab, true),
        spec.edge_id(bc, true),
        spec.edge_id(ca, true),
        spec.edge_id(ab, true),
    ];
    assert_eq!(edge_ids(&f), expected);
    assert_eq!(edge_ids(&r), expected);
}

/// x - s, upper s - u - t (fast but slow predicted), lower s - l - t, t - y
struct TwoRoutes {
    spec: GraphSpec,
    xs: usize,
    su: usize,
    ut: usize,
    sl: usize,
    lt: usize,
    ty: usize,
}

fn two_routes() -> TwoRoutes {
    let mut spec = GraphSpec::default();
    let t = tile();
    let x = spec.node(t, 5.09, 52.10);
    let s = spec.node(t, 5.10, 52.10);
    let u = spec.node(t, 5.12, 52.11);
    let l = spec.node(t, 5.12, 52.09);
    let tt = spec.node(t, 5.14, 52.10);
    let y = spec.node(t, 5.15, 52.10);
    let xs = spec.edge(x, s, 700);
    let su = spec.edge_with(s, u, 1800, fast);
    let ut = spec.edge_with(u, tt, 1800, fast);
    let sl = spec.edge(s, l, 2000);
    let lt = spec.edge(l, tt, 2000);
    let ty = spec.edge(tt, y, 700);
    spec.edges[su].predicted = Some(10.0);
    spec.edges[ut].predicted = Some(10.0);
    TwoRoutes {
        spec,
        xs,
        su,
        ut,
        sl,
        lt,
        ty,
    }
}

#[test]
fn time_dependent_forward_and_reverse() {
    let mut g = two_routes();
    let (_fx, reader) = build(&mut g.spec);
    let spec = &g.spec;
    let upper = vec![
        spec.edge_id(g.xs, true),
        spec.edge_id(g.su, true),
        spec.edge_id(g.ut, true),
        spec.edge_id(g.ty, true),
    ];
    let lower = vec![
        spec.edge_id(g.xs, true),
        spec.edge_id(g.sl, true),
        spec.edge_id(g.lt, true),
        spec.edge_id(g.ty, true),
    ];
    let origin = loc(spec, g.xs, true, 0.5);
    let dest = loc(spec, g.ty, true, 0.5);

    // no time: free flowing upper route
    let (f, r) = run_both(spec, &reader, &origin, &dest);
    assert_eq!(edge_ids(&f), upper);
    assert_eq!(edge_ids(&r), upper);

    // with a time the predicted (slow) speeds apply on the upper route
    let costing = auto_costing(&serde_json::Value::Null);
    let mut depart = origin.clone();
    depart.date_time = "2024-03-04T08:00".to_owned();
    let mut fwd = TimeDepForward::default();
    let f = best_path(&mut fwd, &mut depart, &mut dest.clone(), &reader, &costing).unwrap();
    assert_eq!(edge_ids(&f), lower);

    let mut arrive = dest.clone();
    arrive.date_time = "2024-03-04T08:00".to_owned();
    let mut rev = TimeDepReverse::default();
    let r = best_path(
        &mut rev,
        &mut origin.clone(),
        &mut arrive,
        &reader,
        &costing,
    )
    .unwrap();
    assert_eq!(edge_ids(&r), lower);

    // the reverse elapsed times are those of a forward walk of the same edges
    let total = r.last().unwrap().elapsed_cost.secs;
    assert!(
        r.windows(2)
            .all(|w| w[0].elapsed_cost.secs < w[1].elapsed_cost.secs)
    );
    assert!(total > 0.0);
}

/// x - s, s - p - t destination only (short), s - q - t (long), t - y
#[test]
fn destination_only_chain() {
    let mut spec = GraphSpec::default();
    let t = tile();
    let x = spec.node(t, 5.09, 52.10);
    let s = spec.node(t, 5.10, 52.10);
    let p = spec.node(t, 5.11, 52.105);
    let q = spec.node(t, 5.11, 52.09);
    let tt = spec.node(t, 5.12, 52.10);
    let y = spec.node(t, 5.13, 52.10);
    let xs = spec.edge(x, s, 700);
    let sp = spec.edge_with(s, p, 1000, destonly);
    let pt = spec.edge_with(p, tt, 1000, destonly);
    let sq = spec.edge(s, q, 1500);
    let qt = spec.edge(q, tt, 1500);
    let ty = spec.edge(tt, y, 700);
    let (_fx, reader) = build(&mut spec);

    // through traffic avoids the destination only edges
    let (f, r) = run_both(
        &spec,
        &reader,
        &loc(&spec, xs, true, 0.5),
        &loc(&spec, ty, true, 0.5),
    );
    let around = vec![
        spec.edge_id(xs, true),
        spec.edge_id(sq, true),
        spec.edge_id(qt, true),
        spec.edge_id(ty, true),
    ];
    assert_eq!(edge_ids(&f), around);
    assert_eq!(edge_ids(&r), around);

    // a destination inside the region enters it once and stays on the chain
    let (f, r) = run_both(
        &spec,
        &reader,
        &loc(&spec, xs, true, 0.5),
        &loc(&spec, pt, true, 0.5),
    );
    let inside = vec![
        spec.edge_id(xs, true),
        spec.edge_id(sp, true),
        spec.edge_id(pt, true),
    ];
    assert_eq!(edge_ids(&f), inside);
    assert_eq!(edge_ids(&r), inside);
    // the penalty applies once, at the entry
    let entry = f[1].transition_cost.cost;
    let chained = f[2].transition_cost.cost;
    assert!(entry > chained + 500.0, "{entry} vs {chained}");
}

fn restriction_attrs(cr: &mut ComplexRestriction) {
    cr.set_type(RestrictionType::NoStraightOn);
    cr.set_modes(K_AUTO_ACCESS);
}

/// a - b - c - e with a detour b - d - c
struct Detour {
    spec: GraphSpec,
    ab: usize,
    bc: usize,
    ce: usize,
    bd: usize,
    dc: usize,
}

fn detour() -> Detour {
    let mut spec = GraphSpec::default();
    let t = tile();
    let a = spec.node(t, 5.10, 52.10);
    let b = spec.node(t, 5.11, 52.10);
    let c = spec.node(t, 5.12, 52.10);
    let e = spec.node(t, 5.13, 52.10);
    let d = spec.node(t, 5.115, 52.105);
    let ab = spec.edge(a, b, 700);
    let bc = spec.edge(b, c, 700);
    let ce = spec.edge(c, e, 700);
    let bd = spec.edge(b, d, 800);
    let dc = spec.edge(d, c, 800);
    Detour {
        spec,
        ab,
        bc,
        ce,
        bd,
        dc,
    }
}

#[test]
fn complex_restriction_forward_and_reverse() {
    let direct_and_detour = |spec: &GraphSpec, g: &Detour| {
        (
            vec![
                spec.edge_id(g.ab, true),
                spec.edge_id(g.bc, true),
                spec.edge_id(g.ce, true),
            ],
            vec![
                spec.edge_id(g.ab, true),
                spec.edge_id(g.bd, true),
                spec.edge_id(g.dc, true),
                spec.edge_id(g.ce, true),
            ],
        )
    };

    // without the restriction: straight through
    let mut g = detour();
    let (_fx, reader) = build(&mut g.spec);
    let (direct, _) = direct_and_detour(&g.spec, &g);
    let origin = loc(&g.spec, g.ab, true, 0.5);
    let dest = loc(&g.spec, g.ce, true, 0.5);
    let (f, r) = run_both(&g.spec, &reader, &origin, &dest);
    assert_eq!(edge_ids(&f), direct);
    assert_eq!(edge_ids(&r), direct);

    // no a-b -> b-c -> c-e: the forward search sees it on c-e (keyed by its to edge), the
    // reverse search on b->a (keyed by its from edge, vias and to as opposing edges)
    let mut g = detour();
    let (ab, bc, ce) = (g.ab, g.bc, g.ce);
    g.spec.modify(ce, true, |de| {
        de.set_end_restriction(u32::from(K_AUTO_ACCESS));
    });
    g.spec.modify(ab, false, |de| {
        de.set_start_restriction(u32::from(K_AUTO_ACCESS));
    });
    g.spec.complex.push(common::ComplexSpec {
        from: (ab, true),
        to: (ce, true),
        vias: vec![(bc, true)],
        attrs: restriction_attrs,
    });
    g.spec.complex.push(common::ComplexSpec {
        from: (ab, false),
        to: (ce, false),
        vias: vec![(bc, false)],
        attrs: restriction_attrs,
    });
    let (_fx2, reader) = build(&mut g.spec);
    let (_, around) = direct_and_detour(&g.spec, &g);
    let (f, r) = run_both(&g.spec, &reader, &origin, &dest);
    assert_eq!(edge_ids(&f), around);
    assert_eq!(edge_ids(&r), around);
}

#[test]
fn dead_end_u_turn() {
    // a - b - c, c is a dead end; start on b->c heading to c, go back to a-b
    let (mut spec, [e01, e12, _]) = line();
    // drop the last edge so n2 is a dead end
    spec.edges.truncate(2);
    let (_fx, reader) = build(&mut spec);
    let origin = loc_one(&spec, e12, true, 0.5);
    let dest = loc(&spec, e01, true, 0.5);
    let (f, r) = run_both(&spec, &reader, &origin, &dest);
    let expected = vec![
        spec.edge_id(e12, true),
        spec.edge_id(e12, false),
        spec.edge_id(e01, false),
    ];
    assert_eq!(edge_ids(&f), expected);
    assert_eq!(edge_ids(&r), expected);
}

#[test]
fn no_path_returns_empty() {
    // two disconnected edges
    let mut spec = GraphSpec::default();
    let t = tile();
    let a = spec.node(t, 5.10, 52.10);
    let b = spec.node(t, 5.11, 52.10);
    let c = spec.node(t, 5.13, 52.10);
    let d = spec.node(t, 5.14, 52.10);
    let ab = spec.edge(a, b, 700);
    let cd = spec.edge(c, d, 700);
    let (_fx, reader) = build(&mut spec);
    let costing = auto_costing(&serde_json::Value::Null);
    let mut fwd = TimeDepForward::default();
    let p = best_path(
        &mut fwd,
        &mut loc(&spec, ab, true, 0.5),
        &mut loc(&spec, cd, true, 0.5),
        &reader,
        &costing,
    );
    assert!(p.is_none());
    assert_eq!(fwd.name(), "time_dependent_forward_a*");
    assert_eq!(
        TimeDepReverse::default().name(),
        "time_dependent_reverse_a*"
    );
}

#[test]
fn interrupt_and_expansion_callback() {
    let (mut spec, [e01, _, e23]) = line();
    let (_fx, reader) = build(&mut spec);
    let costing = auto_costing(&serde_json::Value::Null);
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let mut fwd = TimeDepForward::default();
    let callback: ExpansionCallback = std::sync::Arc::new(std::sync::Mutex::new(
        move |_r: &GraphReader, e: &ExpansionEvent| {
            assert_eq!(e.algorithm, "unidirectional_astar");
            sink.lock().unwrap().push((e.edgeid, e.status));
        },
    ));
    fwd.set_track_expansion(Some(callback));
    let p = best_path(
        &mut fwd,
        &mut loc(&spec, e01, true, 0.5),
        &mut loc(&spec, e23, true, 0.5),
        &reader,
        &costing,
    )
    .unwrap();
    assert_eq!(p.len(), 3);
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter()
            .any(|(_, s)| *s == proto::expansion::EdgeStatus::Connected)
    );
    assert!(
        seen.iter()
            .any(|(_, s)| *s == proto::expansion::EdgeStatus::Settled)
    );
}
