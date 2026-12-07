//! Dijkstras on synthetic graphs: loki's exact reach, the centroid, the `/expansion` recorder
//! (the gurka-independent parts of `test/gurka/test_expansion.cc`) and the optimized route
//! action.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::unreadable_literal,
    clippy::doc_markdown,
    clippy::needless_pass_by_value
)]

mod common;

use std::sync::{Arc, Mutex};

use baldr::{DirectedEdge, GraphId, K_AUTO_ACCESS};
use graph_reader::GraphReader;
use loki::pbf::latlng;
use loki::reach::{DirectedReach, K_INBOUND, K_OUTBOUND, Reach};
use loki::worker::{LokiDeps, LokiWorker};
use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::options::{Action, ExpansionProperties};
use proto::{Api, Costing, Location, Options};
use sif::{ModeCosting, TravelMode};
use thor::centroid::{Centroid, PathIntersection};
use thor::costmatrix::CostMatrix;
use thor::dijkstras::DijkstrasReach;
use thor::expansion_action::expansion;
use thor::isochrone::{Isochrone, isochrones};
use thor::optimized_route_action::optimized_route;
use thor::search_support::{ExpansionType, adjust_locations};

use common::{ALL_ACTIONS, EdgeSpec, GraphSpec, SimpleCost, TestCost, TestFactory, make_config};

fn edge_between(reader: &GraphReader, a: PointLL, b: PointLL) -> (GraphId, DirectedEdge) {
    let from = common::node_id(reader, &a);
    let to = common::node_id(reader, &b);
    let tile = reader.get_graph_tile(from).unwrap();
    let node = *tile.node(from.id() as usize).unwrap();
    for i in 0..node.edge_count() {
        let e = *tile.directededge((node.edge_index() + i) as usize).unwrap();
        if e.endnode() == to {
            return (
                GraphId::new(from.tileid(), from.level(), node.edge_index() + i),
                e,
            );
        }
    }
    panic!("no edge");
}

fn grid(n: u32) -> (Arc<GraphReader>, Vec<PointLL>) {
    let mut nodes = Vec::new();
    for row in 0..n {
        for col in 0..n {
            nodes.push(PointLL::new(
                5.1 + f64::from(col) * 0.001,
                52.1 + f64::from(row) * 0.001,
            ));
        }
    }
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    let n = n as usize;
    for row in 0..n {
        for col in 0..n {
            let i = row * n + col;
            if col + 1 < n {
                spec.road(i, i + 1, "row");
            }
            if row + 1 < n {
                spec.road(i, i + n, "col");
            }
        }
    }
    (Arc::new(common::build(&spec)), nodes)
}

fn loki() -> impl Fn(Arc<GraphReader>) -> LokiWorker {
    |reader| {
        let deps = LokiDeps {
            factory: Arc::new(TestFactory),
            connectivity: None,
            sample: None,
            route_matcher: None,
        };
        LokiWorker::new(&make_config(&ALL_ACTIONS), reader, deps).expect("worker")
    }
}

fn loc(p: PointLL) -> Location {
    Location {
        ll: Some(latlng(&p)),
        ..Default::default()
    }
}

fn auto_options(action: Action) -> Options {
    let mut options = Options {
        action: action as i32,
        costing_type: CostingType::Auto as i32,
        ..Default::default()
    };
    options.costings.insert(
        CostingType::Auto as i32,
        Costing {
            r#type: CostingType::Auto as i32,
            ..Default::default()
        },
    );
    options
}

fn simple_mode_costing() -> ModeCosting {
    let mut mc: ModeCosting = Default::default();
    mc[0] = Some(SimpleCost::ptr());
    mc
}

// ---------------------------------------------------------------------------------------------
// reach
// ---------------------------------------------------------------------------------------------

#[test]
fn reach_exact_expansion_on_a_chain() {
    let nodes: Vec<PointLL> = (0..10)
        .map(|i| PointLL::new(5.1 + f64::from(i) * 0.001, 52.1))
        .collect();
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    for i in 1..10 {
        spec.road(i - 1, i, "");
    }
    let reader = common::build(&spec);
    let (id, edge) = edge_between(&reader, nodes[4], nodes[5]);
    let costing = TestCost::ptr(u32::from(K_AUTO_ACCESS));
    let mut reach = Reach::new().with_exact_expansion(Box::new(DijkstrasReach::default()));
    // the conservative reach falls short of 50 so the exact expansion runs too
    assert_eq!(
        reach.reach(&edge, id, 50, &reader, &costing, K_INBOUND | K_OUTBOUND),
        DirectedReach::new(10, 10)
    );
    assert_eq!(
        reach.reach(&edge, id, 5, &reader, &costing, K_INBOUND | K_OUTBOUND),
        DirectedReach::new(5, 5)
    );
}

#[test]
fn reach_exact_expansion_one_way_dead_end() {
    let nodes = vec![
        PointLL::new(5.1, 52.1),
        PointLL::new(5.101, 52.1),
        PointLL::new(5.102, 52.1),
    ];
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    spec.road(0, 1, "");
    spec.edges.push(EdgeSpec::new(1, 2));
    spec.edges.push(EdgeSpec::new(2, 1).access(0));
    let reader = common::build(&spec);
    let (id, edge) = edge_between(&reader, nodes[1], nodes[2]);
    let costing = TestCost::ptr(u32::from(K_AUTO_ACCESS));
    let mut reach = Reach::new().with_exact_expansion(Box::new(DijkstrasReach::default()));
    let r = reach.reach(&edge, id, 50, &reader, &costing, K_INBOUND | K_OUTBOUND);
    assert_eq!(r.outbound, 1);
    assert_eq!(r.inbound, 2);
}

// ---------------------------------------------------------------------------------------------
// centroid
// ---------------------------------------------------------------------------------------------

#[test]
fn centroid_path_intersection_masks() {
    let mut i = PathIntersection::new(10, 7, 3);
    assert_eq!(i.edge_id, 7);
    assert!(!i.add_path(0));
    assert!(i.has_converged(0));
    assert!(!i.has_converged(1));
    assert!(!i.add_path(2));
    assert!(i.add_path(1));
    // the untracked paths are pre-flipped
    assert!(i.has_converged(5));

    // 64 and more locations use the upper mask; the C++ `1 << id` is an int shift
    let mut i = PathIntersection::new(1, 2, 66);
    for p in 0..65 {
        assert!(!i.add_path(p));
    }
    assert!(i.add_path(65));
}

#[test]
fn centroid_meets_on_a_shared_edge() {
    let (reader, nodes) = grid(4);
    let mut options = auto_options(Action::Centroid);
    options.locations = vec![
        loc(PointLL::new(5.1005, 52.1)),
        loc(PointLL::new(5.1025, 52.103)),
        loc(nodes[12]),
    ];
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };
    loki()(reader.clone()).route(&mut request).expect("loki");
    adjust_locations(&mut request);

    let mut mode_costing = simple_mode_costing();
    let mut centroid = Centroid::default();
    let mut dest = Location::default();
    let paths = centroid
        .expand(
            ExpansionType::Forward,
            &mut request,
            &reader,
            &mut mode_costing,
            TravelMode::Drive,
            &mut dest,
        )
        .unwrap();
    assert_eq!(paths.len(), 3);
    // the action sets the centroid's edge per path (either direction of the meeting edge)
    assert_eq!(dest.correlation.as_ref().unwrap().edges.len(), 1);
    let first_last = paths[0].last().unwrap().edgeid;
    let mut t = None;
    let opp = reader.get_opposing_edge_id(first_last, &mut t);
    for path in &paths {
        assert_ne!(path.as_slice(), []);
        let last = path.last().unwrap().edgeid;
        assert!(last == first_last || last == opp, "{last:?}");
        // costs accumulate along the path (the C++ halves the whole elapsed cost minus the
        // transition at the last edge)
        for w in path[..path.len() - 1].windows(2) {
            assert!(
                w[0].elapsed_cost.cost <= w[1].elapsed_cost.cost + 1e-3,
                "{path:?}"
            );
        }
    }
    assert_eq!(
        dest.correlation.as_ref().unwrap().edges[0].percent_along,
        0.5
    );
    centroid.clear();
}

// ---------------------------------------------------------------------------------------------
// expansion
// ---------------------------------------------------------------------------------------------

fn isochrone_api(
    reader: &Arc<GraphReader>,
    props: &[ExpansionProperties],
    dedupe: bool,
    skip_opposites: bool,
) -> Api {
    let mut options = auto_options(Action::Expansion);
    options.has_expansion_action = Some(proto::options::HasExpansionAction::ExpansionAction(
        Action::Isochrone as i32,
    ));
    options.locations = vec![loc(PointLL::new(5.1005, 52.1))];
    options.contours = vec![proto::Contour {
        has_time: Some(proto::contour::HasTime::Time(2.0)),
        ..Default::default()
    }];
    options.expansion_properties = props.iter().map(|p| *p as i32).collect();
    options.dedupe = dedupe;
    options.skip_opposites = skip_opposites;
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };
    loki()(reader.clone())
        .isochrones(&mut request)
        .expect("loki");
    request
}

fn run_isochrone_expansion(reader: &Arc<GraphReader>, request: &mut Api) -> String {
    let mut iso = Isochrone::default();
    let mut run = |api: &mut Api, cb: &thor::search_support::ExpansionCallback| {
        iso.set_inner_expansion_callback(Some(cb.clone()));
        let mut mode_costing = simple_mode_costing();
        let r = isochrones(&mut iso, api, reader, &mut mode_costing, TravelMode::Drive)
            .map(|o| assert!(o.is_none()));
        iso.set_inner_expansion_callback(None);
        iso.dijkstras.set_track_expansion(None);
        r
    };
    expansion(request, &mut run)
}

#[test]
fn expansion_isochrone_properties() {
    let (reader, _) = grid(4);
    let props = [
        ExpansionProperties::Duration,
        ExpansionProperties::Distance,
        ExpansionProperties::Cost,
        ExpansionProperties::EdgeStatus,
        ExpansionProperties::EdgeId,
        ExpansionProperties::PredEdgeId,
        ExpansionProperties::ExpansionType,
    ];
    let mut request = isochrone_api(&reader, &props, false, false);
    let algo = run_isochrone_expansion(&reader, &mut request);
    assert_eq!(algo, "dijkstras");
    let e = request.expansion.unwrap();
    let n = e.geometries.len();
    assert!(n > 0);
    for v in [
        e.durations.len(),
        e.distances.len(),
        e.costs.len(),
        e.edge_status.len(),
        e.edge_id.len(),
    ] {
        assert_eq!(v, n);
    }
    assert_eq!(e.pred_edge_id.len(), n);
    assert_eq!(e.expansion_type.len(), n);
    assert_eq!(e.flow_sources, [] as [u32; 0]);
    assert_eq!(e.travel_modes, [] as [i32; 0]);
    // dijkstras reports settled edges only
    assert!(
        e.edge_status
            .iter()
            .all(|&s| s == proto::expansion::EdgeStatus::Settled as i32)
    );
    // the first settled edges are origins without predecessor
    assert_eq!(e.pred_edge_id[0], GraphId::INVALID.value);
}

#[test]
fn expansion_no_properties_and_skip_opposites() {
    let (reader, _) = grid(4);
    let mut all = isochrone_api(&reader, &[ExpansionProperties::EdgeId], false, false);
    run_isochrone_expansion(&reader, &mut all);
    let all = all.expansion.unwrap();

    let mut none = isochrone_api(&reader, &[], false, false);
    run_isochrone_expansion(&reader, &mut none);
    let none = none.expansion.unwrap();
    assert_eq!(none.geometries.len(), all.geometries.len());
    assert_eq!(none.edge_id, [] as [u64; 0]);

    let mut skip = isochrone_api(&reader, &[ExpansionProperties::EdgeId], false, true);
    run_isochrone_expansion(&reader, &mut skip);
    let skip = skip.expansion.unwrap();
    assert!(skip.edge_id.len() < all.edge_id.len());

    let mut dedupe = isochrone_api(&reader, &[ExpansionProperties::EdgeId], true, false);
    run_isochrone_expansion(&reader, &mut dedupe);
    let dedupe = dedupe.expansion.unwrap();
    let unique: std::collections::HashSet<u64> = all.edge_id.iter().copied().collect();
    assert_eq!(dedupe.edge_id.len(), unique.len());
}

#[test]
fn expansion_costmatrix_statuses_and_index() {
    let (reader, _) = grid(3);
    let mut options = auto_options(Action::Expansion);
    options.has_expansion_action = Some(proto::options::HasExpansionAction::ExpansionAction(
        Action::SourcesToTargets as i32,
    ));
    options.sources = vec![loc(PointLL::new(5.1005, 52.1))];
    options.targets = vec![
        loc(PointLL::new(5.1015, 52.102)),
        loc(PointLL::new(5.1, 52.1015)),
    ];
    options.expansion_properties = vec![
        ExpansionProperties::EdgeStatus as i32,
        ExpansionProperties::ExpansionIndex as i32,
        ExpansionProperties::ExpansionType as i32,
    ];
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };
    loki()(reader.clone()).matrix(&mut request).expect("loki");
    adjust_locations(&mut request);

    let mut cm = CostMatrix::default();
    let mut run = |api: &mut Api, cb: &thor::search_support::ExpansionCallback| {
        cm.base.expansion_callback = Some(cb.clone());
        let mc = simple_mode_costing();
        let r = cm
            .source_to_target(api, &reader, &mc, TravelMode::Drive, 400_000.0)
            .map(|_| ());
        cm.base.expansion_callback = None;
        r
    };
    let algo = expansion(&mut request, &mut run);
    assert_eq!(algo, "costmatrix");
    let e = request.expansion.unwrap();
    let statuses: std::collections::HashSet<i32> = e.edge_status.iter().copied().collect();
    for s in [
        proto::expansion::EdgeStatus::Reached,
        proto::expansion::EdgeStatus::Settled,
        proto::expansion::EdgeStatus::Connected,
    ] {
        assert!(statuses.contains(&(s as i32)), "{s:?}");
    }
    // reverse trees are indexed by target
    assert!(e.expansion_index.contains(&1));
    assert!(
        e.expansion_type
            .contains(&(proto::expansion::ExpansionType::Reverse as i32))
    );
}

// ---------------------------------------------------------------------------------------------
// optimized route
// ---------------------------------------------------------------------------------------------

#[test]
fn optimized_route_reorders_locations() {
    let (reader, nodes) = grid(4);
    // first and last stay put; the middle ones are out of order along the bottom row
    let pts = [nodes[0], nodes[3], nodes[1], nodes[2], nodes[15]];
    let mut options = auto_options(Action::OptimizedRoute);
    options.locations = pts.iter().map(|p| loc(*p)).collect();
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };
    loki()(reader.clone()).matrix(&mut request).expect("loki");

    let mut mode_costing = simple_mode_costing();
    let mut cm = CostMatrix::default();
    let routed = Arc::new(Mutex::new(Vec::new()));
    let routed_c = routed.clone();
    let mut route = |api: &mut Api, _: &mut ModeCosting| {
        *routed_c.lock().unwrap() = api
            .options
            .as_ref()
            .unwrap()
            .locations
            .iter()
            .map(thor::search_support::location_ll)
            .collect::<Vec<_>>();
        Ok(())
    };
    let mut no_check = |_: &mut dyn sif::DynamicCost, _: &Options| None;
    optimized_route(
        &mut cm,
        &mut request,
        &reader,
        &mut mode_costing,
        TravelMode::Drive,
        400_000.0,
        None,
        &mut no_check,
        &mut route,
    )
    .unwrap();
    let order = routed.lock().unwrap().clone();
    let expected = [nodes[0], nodes[1], nodes[2], nodes[3], nodes[15]];
    assert_eq!(order.len(), 5);
    for (a, b) in order.iter().zip(expected) {
        assert!((a.lng() - b.lng()).abs() < 1e-6 && (a.lat() - b.lat()).abs() < 1e-6);
    }
}
