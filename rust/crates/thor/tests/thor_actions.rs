//! The `thor_worker_t` actions beyond route (matrix, optimized route, isochrone, expansion,
//! centroid, trace attributes) through `ThorWorker` over a synthetic graph.
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::doc_markdown
)]

mod common;
mod route_support;

use std::sync::Arc;

use common::{GraphSpec, spec_path_edge};
use midgard::PointLL;
use proto::costing::Type;
use proto::location::Type as LocType;
use proto::options::Action;
use proto::{Api, Location, ShapeMatch};
use route_support::{Built, build, location, options};
use thor::worker::ThorWorker;

/// ```text
///   n0 --- n1 --- n2 --- n3
/// ```
struct Line {
    spec: GraphSpec,
    n: Vec<usize>,
    e: [usize; 3],
}

fn line() -> Line {
    let t = common::tile_at(5.2, 52.1, 2);
    let mut spec = GraphSpec::default();
    let n: Vec<usize> = (0..4)
        .map(|i| spec.node(t, 5.20 + f64::from(i) * 0.01, 52.10))
        .collect();
    // edge lengths as long as their shapes so the shape can be edge walked
    let len = |spec: &GraphSpec, a: usize, b: usize| {
        spec.nodes[a].ll.distance(&spec.nodes[b].ll).round() as u32
    };
    let mut e = [0; 3];
    for (k, edge) in e.iter_mut().enumerate() {
        let l = len(&spec, n[k], n[k + 1]);
        *edge = spec.edge(n[k], n[k + 1], l);
    }
    Line { spec, n, e }
}

fn worker(b: &Built) -> ThorWorker {
    let config = config::Config::from_value(serde_json::json!({
        "service_limits": {"auto": {"max_matrix_distance": 400_000.0}}
    }))
    .unwrap();
    ThorWorker::new(&config, Some(Arc::clone(&b.reader))).unwrap()
}

fn at(l: &Line, k: usize, pct: f64, idx: u32) -> Location {
    location(
        vec![spec_path_edge(&l.spec, l.e[k], true, pct)],
        LocType::KBreak,
        idx,
    )
}

fn request(action: Action, f: impl FnOnce(&mut proto::Options)) -> Api {
    let mut o = options(Type::Auto, &serde_json::Value::Null);
    o.action = action as i32;
    f(&mut o);
    Api {
        options: Some(o),
        ..Default::default()
    }
}

#[test]
fn matrix_through_the_worker() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut api = request(Action::SourcesToTargets, |o| {
        o.sources = vec![at(&l, 0, 0.5, 0)];
        o.targets = vec![at(&l, 2, 0.5, 0), at(&l, 1, 0.5, 1)];
    });
    w.matrix(&mut api).unwrap();
    let m = api.matrix.as_ref().unwrap();
    assert_eq!(m.algorithm, proto::matrix::Algorithm::CostMatrix as i32);
    // one full edge plus two halves, and two halves
    let edge = f64::from(m.distances[1]);
    assert!(
        (f64::from(m.distances[0]) - 2.0 * edge).abs() <= 1.0,
        "{:?}",
        m.distances
    );
    assert!(m.times[0] > m.times[1]);
}

#[test]
fn optimized_route_through_the_worker() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut api = request(Action::OptimizedRoute, |o| {
        let locs = vec![
            at(&l, 0, 0.5, 0),
            at(&l, 2, 0.5, 1),
            at(&l, 1, 0.5, 2),
            at(&l, 2, 0.9, 3),
        ];
        o.sources.clone_from(&locs);
        o.targets.clone_from(&locs);
        o.locations = locs;
    });
    w.optimized_route(&mut api).unwrap();
    let order: Vec<u64> = api
        .options
        .as_ref()
        .unwrap()
        .locations
        .iter()
        .map(|l| l.correlation.as_ref().unwrap().edges[0].graph_id)
        .collect();
    let s = &l.spec;
    assert_eq!(
        order,
        vec![
            s.edge_id(l.e[0], true).value,
            s.edge_id(l.e[1], true).value,
            s.edge_id(l.e[2], true).value,
            s.edge_id(l.e[2], true).value,
        ]
    );
    assert_eq!(api.trip.as_ref().unwrap().routes[0].legs.len(), 3);
}

#[test]
fn expansion_of_a_route_tracks_and_then_detaches() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut api = request(Action::Expansion, |o| {
        o.has_expansion_action = Some(proto::options::HasExpansionAction::ExpansionAction(
            Action::Route as i32,
        ));
        o.locations = vec![at(&l, 0, 0.5, 0), at(&l, 2, 0.5, 1)];
    });
    let algo = w.expansion(&mut api);
    assert_eq!(algo, "bidirectional_astar");
    let expansion = api.expansion.as_ref().unwrap();
    assert_ne!(expansion.geometries, [] as [proto::expansion::Geometry; 0]);
    // the route itself was built too
    assert_eq!(api.trip.as_ref().unwrap().routes.len(), 1);

    // a following route request records nothing
    let mut next = request(Action::Route, |o| {
        o.locations = vec![at(&l, 0, 0.5, 0), at(&l, 2, 0.5, 1)];
    });
    w.cleanup();
    w.route(&mut next).unwrap();
    assert!(next.expansion.is_none());
}

#[test]
fn centroid_routes_meet() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let mut api = request(Action::Centroid, |o| {
        o.locations = vec![at(&l, 0, 0.5, 0), at(&l, 2, 0.5, 1)];
    });
    w.centroid(&mut api).unwrap();
    let trip = api.trip.as_ref().unwrap();
    assert_eq!(trip.routes.len(), 2);
    // both legs end at the same point, the middle of an edge (the second location only leaves
    // forward, so the expansions meet on its edge)
    let ends: Vec<PointLL> = trip
        .routes
        .iter()
        .map(|r| {
            let leg = &r.legs[0];
            let shape = midgard::encoded::decode::<PointLL>(leg.shape.as_bytes(), 1e-6).unwrap();
            *shape.last().unwrap()
        })
        .collect();
    let mid = PointLL::new(5.225, 52.10);
    for p in ends {
        assert!(
            (p.lng() - mid.lng()).abs() < 1e-5 && (p.lat() - mid.lat()).abs() < 1e-5,
            "{p:?}"
        );
    }
}

#[test]
fn trace_attributes_edge_walk() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let s = &l.spec;
    let mut api = request(Action::TraceAttributes, |o| {
        o.shape_match = ShapeMatch::EdgeWalk as i32;
        // breaks at the ends, vias in between (as loki parses a trace)
        o.shape =
            l.n.iter()
                .enumerate()
                .map(|(i, &n)| Location {
                    ll: Some(common::latlng(s.nodes[n].ll.lng(), s.nodes[n].ll.lat())),
                    r#type: if i == 0 || i == l.n.len() - 1 {
                        LocType::KBreak as i32
                    } else {
                        LocType::KVia as i32
                    },
                    ..Default::default()
                })
                .collect();
        o.locations = vec![
            common::location(vec![spec_path_edge(s, l.e[0], true, 0.0)]),
            common::location(vec![spec_path_edge(s, l.e[2], true, 1.0)]),
        ];
    });
    let results = w.trace_attributes(&mut api).unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!((results[0].0, results[0].1), (1.0, 0.0));
    let leg = &api.trip.as_ref().unwrap().routes[0].legs[0];
    let edges: Vec<u64> = leg
        .node
        .iter()
        .filter_map(|n| n.edge.as_ref())
        .map(|e| e.id)
        .collect();
    assert_eq!(
        edges,
        (0..3)
            .map(|k| s.edge_id(l.e[k], true).value)
            .collect::<Vec<_>>()
    );
    // the measurements of the trace were parsed
    assert_eq!(w.trace.len(), 4);
    w.cleanup();
    assert_eq!(w.trace, [] as [meili::measurement::Measurement; 0]);

    // an invalid shape_match
    let mut bad = request(Action::TraceAttributes, |o| o.shape_match = 99);
    assert_eq!(w.trace_attributes(&mut bad).unwrap_err().code, 400);
}

#[test]
fn trace_route_map_snap_through_meili() {
    let l = line();
    let b = build(&l.spec);
    let mut w = worker(&b);
    let s = &l.spec;
    let mut api = request(Action::TraceRoute, |o| {
        o.shape_match = ShapeMatch::MapSnap as i32;
        // points a few meters off the road, a little past the first node and before the last;
        // without times (-1, as ParseApi sets them)
        let lngs = [5.2005, 5.205, 5.215, 5.225, 5.2295];
        o.shape = lngs
            .iter()
            .enumerate()
            .map(|(i, &lng)| Location {
                ll: Some(common::latlng(lng, 52.10002)),
                has_time: Some(proto::location::HasTime::Time(-1.0)),
                r#type: if i == 0 || i == lngs.len() - 1 {
                    LocType::KBreak as i32
                } else {
                    LocType::KVia as i32
                },
                ..Default::default()
            })
            .collect();
    });
    w.trace_route(&mut api).unwrap();
    let leg = &api.trip.as_ref().unwrap().routes[0].legs[0];
    let edges: Vec<u64> = leg
        .node
        .iter()
        .filter_map(|n| n.edge.as_ref())
        .map(|e| e.id)
        .collect();
    assert_eq!(
        edges,
        (0..3)
            .map(|k| s.edge_id(l.e[k], true).value)
            .collect::<Vec<_>>()
    );
    assert_eq!(leg.algorithms, vec!["map_snap".to_string()]);
}
