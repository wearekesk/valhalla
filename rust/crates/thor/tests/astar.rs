//! Port of `test/astar.cc`.
//!
//! The `make_tile` graph (three ASCII maps built with mjolnir upstream) is rebuilt with the
//! synthetic tile builder of `tests/common`, so durations are checked against the costing of
//! that graph rather than the C++ literals. Tests on fixture tilesets go through loki and the
//! thor worker; odin has no port yet, so maneuver/street-name expectations are checked on the
//! trip leg edges (the C++ expectations are kept in comments).
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::similar_names
)]

mod astar_support;
mod common;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use astar_support::{
    AstarTile, RouteTester, astar_tile, fixture_dir, leg_street_names, locate, locate_spec,
    make_config, make_tile, mode_costing, set_hierarchy_limits, tile_id,
};
use baldr::{
    DirectedEdge, GraphId, GraphTile, K_AUTO_ACCESS, K_INVALID_LABEL, NodeInfo, RoadClass, Surface,
    TileHierarchy, TimeInfo, TransitDeparture,
};
use common::GraphSpec;
use errors::ValhallaError;
use midgard::{Coord as _, PointLL};
use proto::costing::Type;
use proto::{Api, Location, Options};
use sif::{
    BDEdgeLabel, Cost, DynamicCost, DynamicCostBase, EdgeLabel, InternalTurn, ModeCosting,
    TravelMode,
};
use thor::bidirectional_astar::{BidirectionalAStar, is_bridging_edge_restricted};
use thor::pathalgorithm::{PathAlgorithm, PathInfo, make_time_info};
use thor::timedep_forward::TimeDepForward;
use thor::timedep_reverse::TimeDepReverse;
use thor::worker::ThorWorker;

// ---------------------------------------------------------------------------------------------
// make_tile tests

enum TrivialPathTest {
    /// the duration of the edge with this index of the test tile
    #[allow(dead_code)]
    MatchesEdge(u32),
    /// the duration of a fraction of an edge: (directed edge, start, end)
    PartialEdge(GraphId, f64, f64),
}

/// `assert_is_trivial_path`: the path has `expected_num_paths` edges and (summing the elapsed
/// times like the C++, as integers) the expected duration.
fn assert_is_trivial_path(
    astar: &mut dyn PathAlgorithm,
    g: &AstarTile,
    origin: &mut Location,
    dest: &mut Location,
    expected_num_paths: usize,
    assert_type: &TrivialPathTest,
    costing: Type,
) -> i32 {
    let (_fx, reader) = make_tile(g);
    let (_, mut mc, mode) = mode_costing(costing, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let mut time_info_location = origin.clone();
    let time_info = make_time_info(&mut time_info_location, &reader);

    let paths = astar
        .get_best_path(origin, dest, &reader, &mc, mode, &Options::default())
        .unwrap();

    let mut time: i32 = 0;
    if let Some(path) = paths.first() {
        for p in path {
            time = (time as f32 + p.elapsed_cost.secs) as i32;
        }
        assert_eq!(path.len(), expected_num_paths);
    }

    let tile = reader.get_graph_tile(tile_id()).unwrap();
    let cost = mc[mode.0 as usize].as_ref().unwrap();
    let expected_time = match *assert_type {
        TrivialPathTest::MatchesEdge(idx) => {
            let edge = tile.directededge(idx as usize).unwrap();
            let mut edgeid = tile.id();
            edgeid.set_id(idx);
            cost.edge_cost(edge, edgeid, &tile).secs as i32
        }
        TrivialPathTest::PartialEdge(edgeid, start, end) => {
            let edge = tile.directededge(edgeid.id() as usize).unwrap();
            let mut flow = 0u8;
            cost.partial_edge_cost_at(
                edge,
                edgeid,
                &tile,
                &time_info,
                &mut flow,
                start as f32,
                end as f32,
            )
            .secs as i32
        }
    };
    assert_ne!(
        expected_time, 0,
        "Expected time is 0, your test probably has a logic error"
    );
    assert!(
        (time - expected_time).abs() <= 1,
        "time in seconds: {time} vs {expected_time}"
    );
    time
}

/// The correlated candidate of `location` on directed edge `id`.
fn percent_along(location: &Location, id: GraphId) -> f64 {
    location
        .correlation
        .as_ref()
        .unwrap()
        .edges
        .iter()
        .find(|e| e.graph_id == id.value)
        .map(|e| e.percent_along)
        .unwrap()
}

/// `TestTrivialPath`: a path from 1 to 2 (both on a-b) succeeds, even if the edges at the other
/// end come first in the candidates.
fn test_trivial_path(astar: &mut dyn PathAlgorithm) {
    let g = astar_tile();
    let mut locs = locate_spec(&g.spec, &[g.points["1"], g.points["2"]]);
    for loc in &mut locs {
        "2019-11-21T13:05".clone_into(&mut loc.date_time);
    }
    let ab = g.spec.edge_id(g.ways["ab"], true);
    let start = percent_along(&locs[0], ab);
    let end = percent_along(&locs[1], ab);
    let (o, d) = locs.split_at_mut(1);
    // upstream: DurationEqualTo 3116 on the mjolnir built tile
    assert_is_trivial_path(
        astar,
        &g,
        &mut o[0],
        &mut d[0],
        1,
        &TrivialPathTest::PartialEdge(ab, start, end),
        Type::Auto,
    );
}

#[test]
fn astar_test_trivial_path_forward() {
    let mut astar = TimeDepForward::default();
    test_trivial_path(&mut astar);
}

#[test]
fn astar_test_trivial_path_reverse() {
    let mut astar = TimeDepReverse::default();
    test_trivial_path(&mut astar);
}

#[test]
fn astar_test_trivial_path_triangle() {
    let g = astar_tile();
    let mut locs = locate_spec(&g.spec, &[g.points["4"], g.points["5"]]);
    let ef = g.spec.edge_id(g.ways["ef"], true);
    let start = percent_along(&locs[0], ef);
    let end = percent_along(&locs[1], ef);
    let mut astar = TimeDepForward::default();
    let (o, d) = locs.split_at_mut(1);
    // upstream: DurationEqualTo 4231 (pedestrian) on the mjolnir built tile
    assert_is_trivial_path(
        &mut astar,
        &g,
        &mut o[0],
        &mut d[0],
        1,
        &TrivialPathTest::PartialEdge(ef, start, end),
        Type::Pedestrian,
    );
}

/// `TestPartialDuration`: a partial duration when starting on a partial edge (1 on a-b to 3 on
/// b-d).
fn test_partial_duration(astar: &mut dyn PathAlgorithm) -> (Vec<GraphId>, i32) {
    let g = astar_tile();
    let (_fx, reader) = make_tile(&g);
    let (_, mut mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let mut locs = locate_spec(&g.spec, &[g.points["1"], g.points["3"]]);
    let (o, d) = locs.split_at_mut(1);
    let paths = astar
        .get_best_path(
            &mut o[0],
            &mut d[0],
            &reader,
            &mc,
            mode,
            &Options::default(),
        )
        .unwrap();
    let path = &paths[0];
    assert_eq!(path.len(), 2);
    let mut time: i32 = 0;
    for p in path {
        time = (time as f32 + p.elapsed_cost.secs) as i32;
    }

    // upstream: DurationEqualTo 7911; here the elapsed times sum to at least the two partial
    // edge costs (plus the transition at b)
    let tile = reader.get_graph_tile(tile_id()).unwrap();
    let cost = mc[mode.0 as usize].as_ref().unwrap();
    let ab = g.spec.edge_id(g.ways["ab"], true);
    let bd = g.spec.edge_id(g.ways["bd"], true);
    let first = cost
        .partial_edge_cost(
            tile.directededge(ab.id() as usize).unwrap(),
            ab,
            &tile,
            percent_along(&o[0], ab) as f32,
            1.0,
        )
        .secs;
    let second = cost
        .partial_edge_cost(
            tile.directededge(bd.id() as usize).unwrap(),
            bd,
            &tile,
            0.0,
            percent_along(&d[0], bd) as f32,
        )
        .secs;
    assert!(
        time as f32 + 1.0 >= first + (first + second),
        "{time} {first} {second}"
    );
    (path.iter().map(|p| p.edgeid).collect(), time)
}

#[test]
fn astar_test_partial_duration_forward() {
    let g = astar_tile();
    let (edges, time) = test_partial_duration(&mut TimeDepForward::default());
    assert_eq!(
        edges,
        vec![
            g.spec.edge_id(g.ways["ab"], true),
            g.spec.edge_id(g.ways["bd"], true)
        ]
    );
    let (_, rtime) = test_partial_duration(&mut TimeDepReverse::default());
    assert!((time - rtime).abs() <= 1, "{time} vs {rtime}");
}

#[test]
fn astar_test_partial_duration_reverse() {
    let g = astar_tile();
    let (edges, _) = test_partial_duration(&mut TimeDepReverse::default());
    assert_eq!(
        edges,
        vec![
            g.spec.edge_id(g.ways["ab"], true),
            g.spec.edge_id(g.ways["bd"], true)
        ]
    );
}

#[test]
fn astar_test_backtrack_complex_restriction_forward_detour_after_restriction() {
    // a detour _after_ a partial complex restriction is found (the bayfront tests detour
    // _before_ the restriction)
    let g = astar_tile();
    let (_fx, reader) = make_tile(&g);
    let verify_paths = |paths: &[PathInfo]| {
        let walked: Vec<&str> = paths.iter().map(|p| g.way_name(p.edgeid)).collect();
        assert_eq!(
            walked,
            vec!["kh", "hi", "ij", "mj", "lm", "il"],
            "Wrong path"
        );
    };
    let (_, mut mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let mut locs = locate_spec(&g.spec, &[g.points["6"], g.points["7"]]);
    "2019-11-21T13:05".clone_into(&mut locs[0].date_time);

    let run = |astar: &mut dyn PathAlgorithm| {
        let mut origin = locs[0].clone();
        let mut dest = locs[1].clone();
        let paths = astar
            .get_best_path(
                &mut origin,
                &mut dest,
                &reader,
                &mc,
                mode,
                &Options::default(),
            )
            .unwrap();
        paths.into_iter().next().unwrap()
    };
    verify_paths(&run(&mut TimeDepForward::default()));
    verify_paths(&run(&mut TimeDepReverse::default()));
    verify_paths(&run(&mut BidirectionalAStar::default()));
}

#[test]
fn astar_test_complex_restriction_short_path_fake() {
    // Bidirectional connects the two trees when the connecting edge is part of a complex
    // restriction; start and end on a partial restriction must not trigger it
    let g = astar_tile();
    let (_fx, reader) = make_tile(&g);
    let (_, mut mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let mut locs = locate_spec(&g.spec, &[g.points["n"], g.points["i"]]);
    "2019-11-21T13:05".clone_into(&mut locs[0].date_time);
    let mut origin = locs[0].clone();
    let mut dest = locs[1].clone();

    let mut astar = BidirectionalAStar::default();
    let paths = astar
        .get_best_path(
            &mut origin,
            &mut dest,
            &reader,
            &mc,
            mode,
            &Options::default(),
        )
        .unwrap();
    let visited: Vec<u32> = paths.iter().flatten().map(|p| p.edgeid.id()).collect();
    let expected: Vec<u32> = [("nk", "k"), ("kh", "h"), ("hi", "i")]
        .iter()
        .map(|(w, n)| g.find_edge(&reader, w, n).0.id())
        .collect();
    assert_eq!(
        visited, expected,
        "Unexpected edges in case 1 of bidirectional a*"
    );

    // switch origin and destination: the reversed path
    astar.clear();
    let mut origin = locs[1].clone();
    let mut dest = locs[0].clone();
    let paths = astar
        .get_best_path(
            &mut origin,
            &mut dest,
            &reader,
            &mc,
            mode,
            &Options::default(),
        )
        .unwrap();
    let visited: Vec<u32> = paths.iter().flatten().map(|p| p.edgeid.id()).collect();
    let expected: Vec<u32> = [("hi", "h"), ("kh", "k"), ("nk", "n")]
        .iter()
        .map(|(w, n)| g.find_edge(&reader, w, n).0.id())
        .collect();
    assert_eq!(
        visited, expected,
        "Unexpected edges in case 1 of bidirectional a*"
    );
}

#[test]
fn astar_test_is_bridging_edge_restricted() {
    // IsBridgingEdgeRestricted with known inputs
    let g = astar_tile();
    let (_fx, reader) = make_tile(&g);
    let (_, mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    let costing = mc[mode.0 as usize].as_ref().unwrap();
    let mut edge_labels_fwd: Vec<BDEdgeLabel> = Vec::new();
    let mut edge_labels_rev: Vec<BDEdgeLabel> = Vec::new();

    let dijkstra_label = |pred: u32, id: GraphId, opp: GraphId, edge: &DirectedEdge| {
        BDEdgeLabel::with_path_distance(
            pred,
            id,
            opp,
            edge,
            Cost::default(),
            TravelMode::Drive,
            Cost::default(),
            0,
            false,
            false,
            true,
            InternalTurn::NoTurn,
            0,
            0,
            false,
            false,
            0,
        )
    };
    let astar_label = |pred: u32, id: GraphId, opp: GraphId, edge: &DirectedEdge| {
        BDEdgeLabel::new(
            pred,
            id,
            opp,
            edge,
            Cost::default(),
            0.0,
            0.0,
            TravelMode::Drive,
            Cost::default(),
            false,
            false,
            true,
            InternalTurn::NoTurn,
            0,
            0,
            false,
            false,
            0,
        )
    };

    let (nk, edge_nk, nk_opp, _) = g.find_edge(&reader, "nk", "k");
    let mut edge_nk = *edge_nk;
    edge_nk.set_complex_restriction(true);
    edge_labels_fwd.push(dijkstra_label(K_INVALID_LABEL, nk, nk_opp, &edge_nk));
    let (kh, edge_kh, kh_opp, _) = g.find_edge(&reader, "kh", "h");
    let mut edge_kh = *edge_kh;
    edge_kh.set_complex_restriction(true);
    edge_labels_fwd.push(dijkstra_label(
        edge_labels_fwd.len() as u32 - 1,
        kh,
        kh_opp,
        &edge_kh,
    ));
    // the fwd_pred of the bridging check
    let (hi, edge_hi, ih, edge_ih) = g.find_edge(&reader, "hi", "i");
    let (mut edge_hi, mut edge_ih) = (*edge_hi, *edge_ih);
    edge_hi.set_complex_restriction(true);
    let fwd_pred = astar_label(edge_labels_fwd.len() as u32 - 1, hi, ih, &edge_hi);

    let (il, edge_il, il_opp, _) = g.find_edge(&reader, "il", "i");
    let mut edge_il = *edge_il;
    edge_il.set_complex_restriction(true);
    edge_labels_rev.push(dijkstra_label(K_INVALID_LABEL, il, il_opp, &edge_il));
    // the rev_pred of the bridging check (the opposing edge found with hi)
    edge_ih.set_complex_restriction(true);
    let rev_pred = astar_label(edge_labels_rev.len() as u32 - 1, ih, hi, &edge_ih);

    assert!(
        is_bridging_edge_restricted(
            &reader,
            &edge_labels_fwd,
            &edge_labels_rev,
            &fwd_pred,
            &rev_pred,
            costing.as_ref(),
        )
        .unwrap()
    );
}

#[test]
fn complex_restriction_walk_vias() {
    let g = astar_tile();
    let (_fx, reader) = make_tile(&g);
    let (_, mut mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let access_mode = u64::from(mc[mode.0 as usize].as_ref().unwrap().access_mode());
    let tile = reader.get_graph_tile(tile_id()).unwrap();

    let locs = locate_spec(&g.spec, &[g.points["7"]]);
    let edges = &locs[0].correlation.as_ref().unwrap().edges;
    assert_eq!(edges.len(), 2, "Expected 2 edges in snapping response");

    // the forward or backward edge that the restriction ends on
    let first_id = GraphId::from_value(edges[0].graph_id);
    let last_id = GraphId::from_value(edges[edges.len() - 1].graph_id);
    let cr = tile
        .get_complex_restrictions(true, first_id, access_mode)
        .iter()
        .next()
        .or_else(|| {
            tile.get_complex_restrictions(true, last_id, access_mode)
                .iter()
                .next()
        })
        .expect("Failed to find the target edge of the test restriction");

    let locs = locate_spec(&g.spec, &[g.points["V"]]);
    let v_edges = &locs[0].correlation.as_ref().unwrap().edges;
    assert_eq!(
        v_edges.len(),
        2,
        "Expected only 2 edges in snapping response"
    );
    let mut expected_vias = Vec::new();
    for pe in [&v_edges[0], &v_edges[v_edges.len() - 1]] {
        let id = GraphId::from_value(pe.graph_id);
        if tile
            .directededge(id.id() as usize)
            .unwrap()
            .part_of_complex_restriction()
        {
            expected_vias.push(id);
        }
    }
    assert!(
        expected_vias.len() <= 2,
        "Found too many edges - max should be 2"
    );
    assert!(!expected_vias.is_empty(), "Failed to find the via edge");

    // walk all vias
    let mut walked_vias = Vec::new();
    cr.walk_vias(|via| {
        walked_vias.push(via);
        baldr::complex_restriction::WalkingVia::KeepWalking
    });
    assert_eq!(walked_vias.len(), 1);
    assert!(
        expected_vias.contains(&walked_vias[0]),
        "Did not walk expected vias"
    );
}

// ---------------------------------------------------------------------------------------------
// shortcut recosting (gurka built upstream, synthetic shortcuts here)

fn base_edge(de: &mut DirectedEdge, speed: u32, class: RoadClass) {
    common::drivable(de, true);
    de.set_classification(class);
    de.set_speed(speed);
}

/// Level-1 base and shortcut edges between level-2 access roads: 1 -> A (level 2, transition
/// up at A), the level-1 graph, E -> 2 (level 2, transition at E).
struct ShortcutMap {
    spec: GraphSpec,
    /// way name -> spec
    ways: std::collections::HashMap<&'static str, usize>,
}

fn shortcut_hierarchy_limits() -> serde_json::Value {
    // "hack hierarchy limits to allow to go through the shortcut"
    let mut hl = serde_json::Map::new();
    for level in TileHierarchy::levels() {
        hl.insert(
            level.level.to_string(),
            serde_json::json!({"max_up_transitions": 0, "expand_within_distance": 0}),
        );
    }
    serde_json::json!({ "auto": { "hierarchy_limits": hl } })
}

/// The nodes on the line through the map, with level 2 copies of 1 A E 2.
fn shortcut_nodes(
    spec: &mut GraphSpec,
    layout: &[(&'static str, f64, f64)],
) -> std::collections::HashMap<&'static str, usize> {
    let t1 = common::tile_at(5.2, 52.1, 1);
    let t2 = common::tile_at(5.2, 52.1, 2);
    let mut nodes = std::collections::HashMap::new();
    for &(name, lng, lat) in layout {
        let tile = if matches!(name, "1" | "2" | "A2" | "E2") {
            t2
        } else {
            t1
        };
        nodes.insert(name, spec.node(tile, lng, lat));
    }
    spec.nodes[nodes["A2"]].transitions.push(nodes["A"]);
    spec.nodes[nodes["A"]].transitions.push(nodes["A2"]);
    spec.nodes[nodes["E2"]].transitions.push(nodes["E"]);
    spec.nodes[nodes["E"]].transitions.push(nodes["E2"]);
    nodes
}

/// Upper level edges carry the local edge index of their base level node, so the level-1 edges
/// at the transition nodes A and E must not reuse the index of the level-2 access edge.
fn shift_local_indices(spec: &mut GraphSpec, node: usize) {
    for k in 0..spec.edges.len() {
        let (a, b) = (spec.edges[k].a, spec.edges[k].b);
        for (from, to, forward) in [(a, b, true), (b, a, false)] {
            if from == node {
                spec.modify(k, forward, |de| de.set_localedgeidx(de.localedgeidx() + 1));
            }
            if to == node {
                spec.modify(k, forward, |de| {
                    de.set_opp_local_idx(de.opp_local_idx() + 1);
                });
            }
        }
    }
}

fn length(spec: &GraphSpec, a: usize, b: usize) -> u32 {
    spec.nodes[a].ll.distance(&spec.nodes[b].ll).round() as u32
}

/// ```text
///            X-----------Y
///           /             \
///     1----A               E---2
///           \             /
///            B--C--------D
/// ```
/// with shortcuts A -> C (over A-B-C) and C -> E (over C-D-E) and back.
fn recost_map() -> ShortcutMap {
    let mut spec = GraphSpec::default();
    let nodes = shortcut_nodes(
        &mut spec,
        &[
            ("1", 5.190, 52.100),
            ("A2", 5.200, 52.100),
            ("A", 5.200, 52.100),
            ("X", 5.205, 52.104),
            ("Y", 5.235, 52.104),
            ("B", 5.205, 52.096),
            ("C", 5.210, 52.096),
            ("D", 5.235, 52.096),
            ("E", 5.240, 52.100),
            ("E2", 5.240, 52.100),
            ("2", 5.250, 52.100),
        ],
    );
    let n = |s: &str| nodes[s];
    let mut ways = std::collections::HashMap::new();
    // shortcuts first so they are the first edges of their begin nodes (local index 0 at A
    // and E, mask 1; at C the shortcut C -> E is index 0 / mask 1 and C -> A index 1 / mask 2)
    let ce = spec.edge_with(
        n("C"),
        n("E"),
        length(&spec, n("C"), n("D")) + length(&spec, n("D"), n("E")),
        |de, _| {
            base_edge(de, 80, RoadClass::Primary);
            de.set_shortcut(1);
        },
    );
    let ac = spec.edge_with(
        n("A"),
        n("C"),
        length(&spec, n("A"), n("B")) + length(&spec, n("B"), n("C")),
        |de, fwd| {
            base_edge(de, 80, RoadClass::Motorway);
            de.set_shortcut(if fwd { 1 } else { 2 });
        },
    );
    ways.insert("CDE", ce);
    ways.insert("ABC", ac);
    let mut way =
        |spec: &mut GraphSpec, name: &'static str, a: &str, b: &str, attrs: common::EdgeFn| {
            let l = length(spec, n(a), n(b));
            ways.insert(name, spec.edge_with(n(a), n(b), l, attrs));
        };
    way(&mut spec, "AB", "A", "B", |de, fwd| {
        base_edge(de, 80, RoadClass::Motorway);
        de.set_constrained_flow_speed(10);
        if fwd {
            de.set_superseded(1);
        }
    });
    way(&mut spec, "BC", "B", "C", |de, fwd| {
        base_edge(de, 80, RoadClass::Motorway);
        de.set_constrained_flow_speed(10);
        if !fwd {
            de.set_superseded(2);
        }
    });
    way(&mut spec, "CD", "C", "D", |de, fwd| {
        base_edge(de, 80, RoadClass::Primary);
        de.set_constrained_flow_speed(10);
        if fwd {
            de.set_superseded(1);
        }
    });
    way(&mut spec, "DE", "D", "E", |de, fwd| {
        base_edge(de, 80, RoadClass::Primary);
        de.set_constrained_flow_speed(10);
        if !fwd {
            de.set_superseded(1);
        }
    });
    way(&mut spec, "AX", "A", "X", |de, _| {
        base_edge(de, 70, RoadClass::Motorway);
    });
    way(&mut spec, "XY", "X", "Y", |de, _| {
        base_edge(de, 70, RoadClass::Trunk);
    });
    way(&mut spec, "YE", "Y", "E", |de, _| {
        base_edge(de, 80, RoadClass::Primary);
    });
    way(&mut spec, "1A", "1", "A2", |de, _| {
        base_edge(de, 50, RoadClass::Secondary);
    });
    way(&mut spec, "E2", "E2", "2", |de, _| {
        base_edge(de, 50, RoadClass::Secondary);
    });
    shift_local_indices(&mut spec, nodes["A"]);
    shift_local_indices(&mut spec, nodes["E"]);
    ShortcutMap { spec, ways }
}

fn route_shortcut_map(
    m: &ShortcutMap,
) -> (
    common::Fixture,
    graph_reader::GraphReader,
    Vec<PathInfo>,
    ModeCosting,
    TravelMode,
) {
    let fx = common::write_fixture(&m.spec);
    let reader = common::reader(&fx);
    let (_, mc, mode) = mode_costing(Type::Auto, &shortcut_hierarchy_limits());
    let one = m.ways["1A"];
    let two = m.ways["E2"];
    let mut origin = common::location(vec![common::spec_path_edge(&m.spec, one, true, 0.0)]);
    let mut dest = common::location(vec![common::spec_path_edge(&m.spec, two, true, 1.0)]);
    let mut astar = BidirectionalAStar::default();
    let path = astar
        .get_best_path(
            &mut origin,
            &mut dest,
            &reader,
            &mc,
            mode,
            &Options::default(),
        )
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    (fx, reader, path, mc, mode)
}

#[test]
fn bidi_astar_test_recost_path() {
    let m = recost_map();
    let (_fx, reader, path, mc, mode) = route_shortcut_map(&m);
    // before continuing check that ABC and CDE are actually shortcuts
    let abc = m.spec.edge_id(m.ways["ABC"], true);
    let cde = m.spec.edge_id(m.ways["CDE"], true);
    assert!(reader.directededge(abc, &mut None).unwrap().is_shortcut());
    assert!(reader.directededge(cde, &mut None).unwrap().is_shortcut());
    assert_eq!(reader.recover_shortcut(abc).len(), 2);
    assert_eq!(reader.recover_shortcut(cde).len(), 2);

    // the final path doesn't contain shortcuts
    for info in &path {
        assert!(
            !reader
                .directededge(info.edgeid, &mut None)
                .unwrap()
                .is_shortcut(),
            "Final path shouldn't contain shortcuts"
        );
    }
    assert_eq!(path.len(), 6, "Final path has wrong number of edges");

    // the final path really was recosted: compare the edge durations from length and speed
    let cost = mc[mode.0 as usize].as_ref().unwrap();
    let edge_duration = |id: GraphId| {
        let tile = reader.get_graph_tile(id).unwrap();
        let edge = tile.directededge(id.id() as usize).unwrap();
        let speed_meters_per_sec = (1000.0f32 / 3600.0)
            * tile.get_speed(
                edge,
                cost.base().flow_mask(),
                baldr::time_info::K_INVALID_SECONDS_OF_WEEK,
                false,
                None,
                0,
            ) as f32;
        edge.length() as f32 / speed_meters_per_sec
    };
    for (i, way) in ["AB", "BC", "CD", "DE"].iter().enumerate() {
        let id = m.spec.edge_id(m.ways[way], true);
        assert_eq!(path[i + 1].edgeid, id, "Not expected edge in the path");
        let d =
            (path[i + 1].elapsed_cost - path[i].elapsed_cost - path[i + 1].transition_cost).secs;
        assert!(
            (d - edge_duration(id)).abs() < 0.1,
            "{way}: {d} vs {}",
            edge_duration(id)
        );
    }
}

/// ```text
///            X---Z-------Y
///           /             \
///     1----A               E---2
///           \             /
///            B--C--------D
/// ```
/// with two shortcuts A -> E: over A-B-C-D-E (faster) and over A-X-Z-Y-E.
fn recost_map_2() -> ShortcutMap {
    let mut spec = GraphSpec::default();
    let nodes = shortcut_nodes(
        &mut spec,
        &[
            ("1", 5.190, 52.100),
            ("A2", 5.200, 52.100),
            ("A", 5.200, 52.100),
            ("X", 5.205, 52.104),
            ("Z", 5.215, 52.104),
            ("Y", 5.235, 52.104),
            ("B", 5.205, 52.096),
            ("C", 5.210, 52.096),
            ("D", 5.235, 52.096),
            ("E", 5.240, 52.100),
            ("E2", 5.240, 52.100),
            ("2", 5.250, 52.100),
        ],
    );
    let n = |s: &str| nodes[s];
    let sum = |spec: &GraphSpec, ns: &[&str]| {
        ns.windows(2)
            .map(|w| length(spec, n(w[0]), n(w[1])))
            .sum::<u32>()
    };
    let mut ways = std::collections::HashMap::new();
    let l1 = sum(&spec, &["A", "B", "C", "D", "E"]);
    let l2 = sum(&spec, &["A", "X", "Z", "Y", "E"]);
    let s1 = spec.edge_with(n("A"), n("E"), l1, |de, _| {
        base_edge(de, 80, RoadClass::Primary);
        de.set_shortcut(1);
    });
    let s2 = spec.edge_with(n("A"), n("E"), l2, |de, _| {
        base_edge(de, 35, RoadClass::Primary);
        de.set_shortcut(2);
    });
    ways.insert("ABCDE", s1);
    ways.insert("AXZYE", s2);
    let mut way =
        |spec: &mut GraphSpec, name: &'static str, a: &str, b: &str, attrs: common::EdgeFn| {
            let l = length(spec, n(a), n(b));
            ways.insert(name, spec.edge_with(n(a), n(b), l, attrs));
        };
    way(&mut spec, "AB", "A", "B", |de, fwd| {
        base_edge(de, 80, RoadClass::Primary);
        if fwd {
            de.set_superseded(1);
        }
    });
    way(&mut spec, "AX", "A", "X", |de, fwd| {
        base_edge(de, 40, RoadClass::Primary);
        if fwd {
            de.set_superseded(2);
        }
    });
    way(&mut spec, "BC", "B", "C", |de, _| {
        base_edge(de, 80, RoadClass::Primary);
    });
    way(&mut spec, "CD", "C", "D", |de, _| {
        base_edge(de, 80, RoadClass::Primary);
    });
    way(&mut spec, "DE", "D", "E", |de, fwd| {
        base_edge(de, 80, RoadClass::Primary);
        if !fwd {
            de.set_superseded(1);
        }
    });
    way(&mut spec, "XZ", "X", "Z", |de, _| {
        base_edge(de, 40, RoadClass::Primary);
    });
    way(&mut spec, "ZY", "Z", "Y", |de, _| {
        base_edge(de, 30, RoadClass::Primary);
    });
    way(&mut spec, "YE", "Y", "E", |de, fwd| {
        base_edge(de, 30, RoadClass::Primary);
        if !fwd {
            de.set_superseded(2);
        }
    });
    way(&mut spec, "1A", "1", "A2", |de, _| {
        base_edge(de, 50, RoadClass::Secondary);
    });
    way(&mut spec, "E2", "E2", "2", |de, _| {
        base_edge(de, 50, RoadClass::Secondary);
    });
    shift_local_indices(&mut spec, nodes["A"]);
    shift_local_indices(&mut spec, nodes["E"]);
    ShortcutMap { spec, ways }
}

#[test]
fn bidi_astar_test_recost_path_2() {
    let m = recost_map_2();
    let (_fx, reader, path, _mc, _mode) = route_shortcut_map(&m);
    let s1 = reader
        .directededge(m.spec.edge_id(m.ways["ABCDE"], true), &mut None)
        .unwrap();
    let s2 = reader
        .directededge(m.spec.edge_id(m.ways["AXZYE"], true), &mut None)
        .unwrap();
    assert!(s1.is_shortcut(), "Expected ABCDE to be a shortcut");
    assert!(s2.is_shortcut(), "Expected AXYE to be a shortcut");
    assert_ne!(
        s1.shortcut(),
        s2.shortcut(),
        "Expected different shortcut masks"
    );
    assert!(s1.speed() > s2.speed());
    assert_eq!(
        reader.recover_shortcut(m.spec.edge_id(m.ways["ABCDE"], true)),
        ["AB", "BC", "CD", "DE"]
            .iter()
            .map(|w| m.spec.edge_id(m.ways[w], true))
            .collect::<Vec<_>>()
    );

    // the base edges of the path (upstream names 1A, ABC, CDE, E2 are the OSM ways)
    let names: Vec<&str> = path
        .iter()
        .map(|info| {
            assert!(
                !reader
                    .directededge(info.edgeid, &mut None)
                    .unwrap()
                    .is_shortcut(),
                "Final path shouldn't contain shortcuts"
            );
            *m.ways
                .iter()
                .find(|(_, k)| m.spec.edge_id(**k, true) == info.edgeid)
                .unwrap()
                .0
        })
        .collect();
    assert_eq!(names, vec!["1A", "AB", "BC", "CD", "DE", "E2"]);
}

#[test]
fn bidi_astar_test_clear_reserved_memory() {
    let config =
        config::Config::from_value(serde_json::json!({"clear_reserved_memory": true})).unwrap();
    let mut astar = BidirectionalAStar::new(&config);
    astar.clear();
    assert_eq!(astar.edgelabels_capacity(), (0, 0));
}

#[test]
fn bidi_astar_test_max_reserved_labels_count() {
    let config = config::Config::from_value(
        serde_json::json!({"max_reserved_labels_count_bidir_astar": 10}),
    )
    .unwrap();
    let mut astar = BidirectionalAStar::new(&config);
    astar.clear();
    let (f, r) = astar.edgelabels_capacity();
    let max = astar.base().max_reserved_labels_count as usize;
    assert!(f <= max && r <= max);
}

// ---------------------------------------------------------------------------------------------
// StandAlone.AstarReverseTimeTrackingTest

/// A costing that records the time info of the first `EdgeCost` call of each edge.
struct SimpleCost {
    base: DynamicCostBase,
    time_infos: Mutex<Vec<TimeInfo>>,
    seen_edges: Mutex<HashSet<GraphId>>,
}

impl SimpleCost {
    fn new(costing: &proto::Costing) -> Self {
        Self {
            base: DynamicCostBase::new(
                costing,
                TravelMode::Drive,
                u32::from(K_AUTO_ACCESS),
                false,
                Arc::new(baldr::TzConditionalEvaluator),
            ),
            time_infos: Mutex::new(Vec::new()),
            seen_edges: Mutex::new(HashSet::new()),
        }
    }
}

impl DynamicCost for SimpleCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allowed(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        _tile: &GraphTile,
        edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !(!self.is_accessible(edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || (pred.restrictions() & (1 << edge.localedgeidx())) != 0
            || edge.surface() == Surface::Impassable
            || self.base.is_user_avoid_edge(edgeid)
            || (!self.base.allow_destination_only && !pred.destonly() && edge.destonly()))
    }
    fn allowed_reverse(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        _tile: &GraphTile,
        opp_edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !(!self.is_accessible(opp_edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || (opp_edge.restrictions() & (1 << pred.opp_local_idx())) != 0
            || opp_edge.surface() == Surface::Impassable
            || self.base.is_user_avoid_edge(opp_edgeid)
            || (!self.base.allow_destination_only && !pred.destonly() && opp_edge.destonly()))
    }
    fn edge_cost_transit(
        &self,
        _edge: &DirectedEdge,
        _departure: Option<&TransitDeparture>,
        _curr_time: u32,
    ) -> sif::Result<Cost> {
        Err(sif::Error::Runtime(
            "We shouldnt be testing transit edges".to_string(),
        ))
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        _tile: &GraphTile,
        time_info: &TimeInfo,
        _flow_sources: &mut u8,
    ) -> Cost {
        // only keep the time infos when an edge is first reached
        if self.seen_edges.lock().unwrap().insert(edgeid) {
            self.time_infos.lock().unwrap().push(*time_info);
        }
        let sec = edge.length() as f32;
        Cost::new(sec / 10.0, sec)
    }
    fn transition_cost(
        &self,
        _edge: &DirectedEdge,
        _node: &NodeInfo,
        _pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn baldr::LimitedGraphReader,
        _edge_destonly: bool,
    ) -> Cost {
        Cost::new(5.0, 5.0)
    }
    fn transition_cost_reverse(
        &self,
        _idx: u32,
        _node: &NodeInfo,
        _opp_edge: &DirectedEdge,
        _opp_pred_edge: &DirectedEdge,
        _pred_label: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn baldr::LimitedGraphReader,
        _has_measured_speed: bool,
        _internal_turn: InternalTurn,
        _opp_edge_destonly: bool,
    ) -> Cost {
        Cost::new(5.0, 5.0)
    }
    fn a_star_cost_factor(&self) -> f32 {
        0.1
    }
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        _edgeid: GraphId,
        _mask: u16,
    ) -> bool {
        let access_mask = if self.base.ignore_access {
            u32::from(baldr::K_ALL_ACCESS)
        } else {
            self.base.access_mask
        };
        let accessible = (edge.forwardaccess() & access_mask) != 0
            || (self.base.ignore_oneways && (edge.reverseaccess() & access_mask) != 0);
        !edge.is_shortcut() && accessible
    }
}

impl SimpleCost {
    fn is_accessible(&self, edge: &DirectedEdge) -> bool {
        self.base.is_accessible_base(edge)
    }
}

/// Counts of (invalid, valid) recorded time infos and the maximum seconds from now.
fn time_info_stats(cost: &SimpleCost) -> (u64, u64, u64) {
    let infos = cost.time_infos.lock().unwrap();
    let invalid = infos.iter().filter(|t| !t.valid).count() as u64;
    let valid = infos.iter().filter(|t| t.valid).count() as u64;
    // std::max_element: the first of the maxima
    let max = infos
        .iter()
        .fold(None::<&TimeInfo>, |m, t| match m {
            Some(m) if t.seconds_from_now <= m.seconds_from_now => Some(m),
            _ => Some(t),
        })
        .map_or(0, |t| t.seconds_from_now);
    (invalid, valid, max)
}

#[test]
fn stand_alone_astar_reverse_time_tracking_test() {
    // A-------1---B-----C-----D-----E-----F---2------G  (gridsize 100)
    let t = common::tile_at(5.2, 52.1, 2);
    let mut spec = GraphSpec::default();
    let deg = 100.0 / (111_320.0 * (52.1f64).to_radians().cos());
    let col = |c: f64| 5.2 + c * deg;
    let names = ["A", "B", "C", "D", "E", "F", "G"];
    let cols = [0.0, 12.0, 18.0, 24.0, 30.0, 36.0, 47.0];
    let ns: Vec<usize> = cols.iter().map(|&c| spec.node(t, col(c), 52.1)).collect();
    let mut ways = Vec::new();
    for w in ns.windows(2) {
        let l = spec.nodes[w[0]].ll.distance(&spec.nodes[w[1]].ll).round() as u32;
        ways.push(spec.edge_with(w[0], w[1], l, |de, _| {
            common::drivable(de, true);
            de.set_classification(RoadClass::Primary);
        }));
    }
    let _ = names;
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let p1 = 8.0 / 12.0;
    let p2 = 4.0 / 11.0;
    let locations = || {
        let one = proto::Location {
            date_time: "current".to_string(),
            ..common::location(vec![
                common::spec_path_edge(&spec, ways[0], true, p1),
                common::spec_path_edge(&spec, ways[0], false, 1.0 - p1),
            ])
        };
        let two = common::location(vec![
            common::spec_path_edge(&spec, ways[5], true, p2),
            common::spec_path_edge(&spec, ways[5], false, 1.0 - p2),
        ]);
        (one, two)
    };

    let run = |rtt: proto::options::ReverseTimeTracking| {
        let mut options = Options {
            costing_type: Type::Auto as i32,
            date_time_type: proto::options::DateTimeType::Current as i32,
            reverse_time_tracking: rtt as i32,
            ..Default::default()
        };
        let mut warnings = Vec::new();
        sif::parse_costing_options(
            &serde_json::Value::Null,
            "/costing_options",
            &mut options,
            &mut warnings,
        )
        .unwrap();
        let (mut origin, mut dest) = locations();
        options.locations = vec![origin.clone(), dest.clone()];
        let mut api = Api {
            options: Some(options.clone()),
            ..Default::default()
        };
        ThorWorker::adjust_locations(&mut api);
        let adjusted = api.options.unwrap().locations;
        origin.correlation.clone_from(&adjusted[0].correlation);
        dest.correlation.clone_from(&adjusted[1].correlation);

        let mut cost = SimpleCost::new(&options.costings[&options.costing_type]);
        {
            let config = config::Config::default();
            let hl_config =
                thor::worker::parse_hierarchy_limits_from_config(&config, "costmatrix", true);
            let mut limits = cost.base().hierarchy_limits().to_vec();
            thor::worker::check_hierarchy_limits(
                &mut limits,
                &mut cost,
                &proto::costing::Options::default(),
                &hl_config,
                false,
                true,
            );
            cost.base_mut().set_hierarchy_limits(limits);
        }
        let cost = Arc::new(cost);
        let mut mode_costing = ModeCosting::default();
        mode_costing[0] = Some(Arc::clone(&cost) as sif::CostPtr);
        let mut astar = BidirectionalAStar::default();
        let paths = astar
            .get_best_path(
                &mut origin,
                &mut dest,
                &reader,
                &mode_costing,
                TravelMode::Drive,
                &options,
            )
            .unwrap();
        assert_ne!(paths.len(), 0);
        time_info_stats(&cost)
    };

    // with rtt_heuristic (default), no invalid time should ever be passed
    let (invalid, valid, max) = run(proto::options::ReverseTimeTracking::RttHeuristic);
    assert_eq!(invalid, 0);
    assert_eq!(valid, 5);
    assert_eq!(max, 1005);

    // with rtt_disabled some invalid times should have been passed
    let (invalid, valid, max) = run(proto::options::ReverseTimeTracking::RttDisabled);
    assert_eq!(invalid, 2);
    assert_eq!(valid, 3);
    assert_eq!(max, 1005);
}

// ---------------------------------------------------------------------------------------------
// fixture tests (loki + thor worker; odin is not ported, so street names come from the leg)

fn tester(fixture: &str) -> RouteTester {
    let dir = fixture_dir(fixture);
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    RouteTester::new(&make_config(&dir))
}

fn no_path_message() -> String {
    ValhallaError::from_code(442).message
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn astar_test_trivial_path_no_uturns() {
    let mut t = tester("utrecht_tiles");
    let api = t
        .test(r#"{"costing":"pedestrian","locations":[{"lon":5.114587,"lat":52.095957},{"lon":5.114506,"lat":52.096141}]}"#)
        .unwrap();
    // upstream: directions().routes(0).legs(0).summary().time() == 0 (within 0.001)
    let leg = &api.trip.unwrap().routes[0].legs[0];
    let secs = leg
        .node
        .last()
        .and_then(|n| n.cost.as_ref())
        .and_then(|c| c.elapsed_cost.as_ref())
        .map_or(0.0, |c| c.seconds);
    assert!(secs.abs() < 0.001, "{secs}");
}

#[test]
#[ignore = "needs whitelion fixture (xtask fixtures)"]
fn astar_test_oneway() {
    let mut t = tester("whitelion_tiles");
    // onewayness: South-West to North-East works
    let api = t
        .test(r#"{"locations":[{"lat":51.455768530466514,"lon":-2.5954368710517883},{"lat":51.456082740244824,"lon":-2.595050632953644}],"costing":"auto"}"#)
        .unwrap();
    let trip = api.trip.unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1);
    // upstream maneuver street names: {"Quay Street", ""}
    assert_eq!(
        leg_street_names(&trip.routes[0].legs[0]),
        vec!["Quay Street"]
    );
}

#[test]
#[ignore = "needs whitelion fixture (xtask fixtures)"]
fn astar_test_oneway_wrong_way() {
    let mut t = tester("whitelion_tiles");
    // oneway wrong way, North-east to South-West: no route
    let err = t
        .test(r#"{"locations":[{"lat":51.456082740244824,"lon":-2.595050632953644},{"lat":51.455768530466514,"lon":-2.5954368710517883}],"costing":"auto"}"#)
        .unwrap_err();
    assert_eq!(err.message, no_path_message());
}

const DEADEND_REQUEST: &str = r#"{"locations":[{"lat":51.45562646682483,"lon":-2.5952598452568054},{"lat":51.455143447135974,"lon":-2.5958767533302307}],"costing":"auto""#;

/// The dead end route: Bell Lane, Small Street, Quay Street (with a u-turn on Quay Street).
fn check_deadend(api: Api) {
    let trip = api.trip.unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1);
    // upstream maneuver street names: {"Bell Lane", "Small Street", "Quay Street", "", ""}
    // with the u-turn on Quay Street
    let names = leg_street_names(&trip.routes[0].legs[0]);
    assert_eq!(&names[..3], ["Bell Lane", "Small Street", "Quay Street"]);
}

#[test]
#[ignore = "needs whitelion fixture (xtask fixtures)"]
fn astar_test_deadend() {
    let mut t = tester("whitelion_tiles");
    check_deadend(t.test(&format!("{DEADEND_REQUEST}}}")).unwrap());
}

#[test]
#[ignore = "needs whitelion_reverse fixture (xtask fixtures)"]
fn astar_test_time_dep_forward_with_current_time() {
    let mut t = tester("whitelion_tiles_reverse");
    let api = t
        .test(&format!(r#"{DEADEND_REQUEST},"date_time":{{"type":0}}}}"#))
        .unwrap();
    let trip = api.trip.unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1, "Should have 1 leg");
    let names = leg_street_names(&trip.routes[0].legs[0]);
    assert_eq!(&names[..3], ["Bell Lane", "Small Street", "Quay Street"]);
}

#[test]
#[ignore = "needs whitelion_reverse fixture (xtask fixtures)"]
fn astar_test_deadend_timedep_forward() {
    let mut t = tester("whitelion_tiles_reverse");
    check_deadend(
        t.test(&format!(
            r#"{DEADEND_REQUEST},"date_time":{{"type":1,"value":"2019-11-21T11:05"}}}}"#
        ))
        .unwrap(),
    );
}

#[test]
#[ignore = "needs whitelion fixture (xtask fixtures)"]
fn astar_test_deadend_timedep_reverse() {
    let mut t = tester("whitelion_tiles");
    check_deadend(
        t.test(&format!(
            r#"{DEADEND_REQUEST},"date_time":{{"type":2,"value":"2019-11-21T11:05"}}}}"#
        ))
        .unwrap(),
    );
}

#[test]
#[ignore = "needs roma fixture (xtask fixtures)"]
fn astar_test_time_restricted_road_bidirectional() {
    // "Via Montebello" in Rome is time restricted: a time independent route uses it and is
    // marked as time restricted
    let mut t = tester("roma_tiles");
    let api = t
        .test(r#"{"locations":[{"lat":41.90550,"lon":12.50090},{"lat":41.90477,"lon":12.49914}],"costing":"auto"}"#)
        .unwrap();
    let trip = api.trip.unwrap();
    let leg = &trip.routes[0].legs[0];
    assert_eq!(trip.routes[0].legs.len(), 1);
    // upstream maneuver street names: {"Via Goito", "Via Montebello", ""}
    assert_eq!(leg_street_names(leg), vec!["Via Goito", "Via Montebello"]);
    assert!(
        leg.node[1].edge.as_ref().unwrap().has_time_restrictions,
        "Expected leg to have time_restriction"
    );
    // upstream also checks the serialized JSON: maneuver 0 not time restricted, maneuver 1,
    // the leg summary and the trip summary time restricted
    assert!(!leg.node[0].edge.as_ref().unwrap().has_time_restrictions);
}

fn route_on_timerestricted(costing: &str, hour: i16) -> Result<Api, ValhallaError> {
    // Via Montebello: auto yes, motor_vehicle:conditional no @ (Mo-Sa 07:00-16:00),
    // pedestrian no, pedestrian:conditional yes @ (Mo-Sa 08:00-15:00)
    let mut t = tester("roma_tiles");
    t.test(&format!(
        r#"{{"locations":[{{"lat":41.90550,"lon":12.50090}},{{"lat":41.90477,"lon":12.49914}}],"costing":"{costing}","date_time":{{"type":1,"value":"2020-01-16T{hour}:05"}}}}"#
    ))
}

fn test_route_restricted(costing: &str, hour: i16) {
    match route_on_timerestricted(costing, hour) {
        Ok(_) => panic!("Found a route when no route was expected"),
        Err(e) => assert_eq!(e.message, no_path_message()),
    }
}

#[test]
#[ignore = "needs roma fixture (xtask fixtures)"]
fn astar_test_time_restricted_road_denied_on_timedep() {
    // a car at hour 11 should be denied
    test_route_restricted("auto", 11);
    // a pedestrian at hour 22 should be denied
    test_route_restricted("pedestrian", 22);
}

fn test_route_allowed(costing: &str, hour: i16) {
    let api = route_on_timerestricted(costing, hour).unwrap();
    let trip = api.trip.unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1, "Should have 1 leg");
    let leg = &trip.routes[0].legs[0];
    let secs = leg
        .node
        .last()
        .and_then(|n| n.cost.as_ref())
        .and_then(|c| c.elapsed_cost.as_ref())
        .map_or(0.0, |c| c.seconds);
    assert!(secs != 0.0, "Time shouldn't be 0");
}

#[test]
#[ignore = "needs roma fixture (xtask fixtures)"]
fn astar_test_time_restricted_road_allowed_on_timedep() {
    // a pedestrian at hour 13 should be allowed
    test_route_allowed("pedestrian", 13);
    // a car at hour 22 should be allowed
    test_route_allowed("auto", 22);
}

fn test_backtrack_complex_restriction(date_time_type: i32) {
    // https://github.com/valhalla/valhalla/issues/2103
    let mut t = tester("bayfront_singapore_tiles");
    let request = match date_time_type {
        // bidirectional search
        0 => {
            r#"{"locations":[{"lat":1.282185,"lon":103.859650,"street":"Sheares Link"},{"lat":1.282493,"lon":103.859421,"street":"Sheares Link"}],"costing":"auto"}"#
        }
        // forward search
        1 => {
            r#"{"locations":[{"lat":1.282185,"lon":103.859650,"street":"Sheares Link"},{"lat":1.282493,"lon":103.859421,"street":"Sheares Link"}],"costing":"auto","date_time":{"type":1,"value":"2019-05-02T15:00"}}"#
        }
        // backward search with slightly different coordinates
        _ => {
            r#"{"locations":[{"lat":1.282366,"lon":-256.140661,"street":"Sheares Link","minimum_reachability":0},{"lat":1.282355,"lon":-256.140414,"street":"Sheares Link"}],"costing":"auto","date_time":{"type":2,"value":"2019-05-02T15:00"}}"#
        }
    };
    let api = t.test(request).unwrap();
    let trip = api.trip.unwrap();
    let leg = &trip.routes[0].legs[0];
    let correct_shape = match date_time_type {
        0 | 1 => {
            "kggmA_{abeEyDbIaBtCp@Z|d@pYfGdCp]xRnCzArDlB{C`FqDyBwC_BsYmP}KoGsAw@wJmGcUcLo@[qFaDz@aB"
        }
        _ => {
            "wrgmAsgabeEy@hBqFaDkBcA_WcNkBw@iX_OuJ}EcIgFcVgL}ZgJoVeE^yEy@uBb@PvQfE|b@bLdIpDd`@|Sh\\vQ~XxNfB~@pC}E"
        }
    };
    assert!(
        encoded_shape_equality(&leg.shape, correct_shape),
        "Did not find expected shape. Found \n{}\nbut expected \n{correct_shape}",
        leg.shape
    );
    // upstream maneuver street names: {"Sheares Link", "Bayfront Avenue", "Bayfront Avenue",
    // "Sheares Link", ""}
    let names = leg_street_names(leg);
    assert_eq!(names.first().map(String::as_str), Some("Sheares Link"));
    assert_eq!(names.last().map(String::as_str), Some("Sheares Link"));
    assert!(names.iter().any(|n| n == "Bayfront Avenue"));
}

/// `test::encoded_shape_equality`: both polyline6 shapes decode to approximately equal points.
fn encoded_shape_equality(a: &str, b: &str) -> bool {
    let a: Vec<PointLL> = midgard::encoded::decode(a.as_bytes(), 1e-6).unwrap();
    let b: Vec<PointLL> = midgard::encoded::decode(b.as_bytes(), 1e-6).unwrap();
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.approximately_equal(y))
}

#[test]
#[ignore = "needs bayfront_singapore fixture (xtask fixtures)"]
fn astar_test_backtrack_complex_restriction_forward() {
    test_backtrack_complex_restriction(1);
}

#[test]
#[ignore = "needs bayfront_singapore fixture (xtask fixtures)"]
fn astar_test_backtrack_complex_restriction_reverse() {
    // the reverse condition is triggered via slightly tweaked start/end coordinates
    test_backtrack_complex_restriction(2);
}

#[test]
#[ignore = "needs bayfront_singapore fixture (xtask fixtures)"]
fn astar_test_backtrack_complex_restriction_bidirectional() {
    test_backtrack_complex_restriction(0);
}

fn timed_access_restriction_ny(mode: &str, datetime: &str) -> Api {
    // bicycle:conditional and motor_vehicle:conditional no @ (Su 08:00-18:00)
    let mut t = tester("ny_ar_tiles");
    t.test(&format!(
        r#"{{"locations":[{{"lat":40.71835519823214,"lon":-73.99010449658817}},{{"lat":40.72136384343179,"lon":-73.98817330609745}}],"costing":"{mode}","date_time":{{"type":1,"value":"{datetime}"}}}}"#
    ))
    .unwrap()
}

/// Upstream counts maneuvers: 3 is start (Orchard St), the turn onto the destination street
/// and the destination; here the distinct street names along the leg are counted instead, as
/// for the pa routes (3 maneuvers = 2 street names).
fn three_maneuvers(api: &Api) -> bool {
    let trip = api.trip.as_ref().unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1, "Should have 1 leg");
    leg_street_names(&trip.routes[0].legs[0]).len() == 2
}

#[test]
#[ignore = "needs ny_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_access_restriction_1() {
    assert!(
        three_maneuvers(&timed_access_restriction_ny("bicycle", "2018-05-13T19:14")),
        "This route should remain on Orchard St."
    );
}

#[test]
#[ignore = "needs ny_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_access_restriction_2() {
    assert!(
        three_maneuvers(&timed_access_restriction_ny("bicycle", "2018-05-14T17:14")),
        "This route should remain on Orchard St."
    );
}

#[test]
#[ignore = "needs ny_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_access_restriction_3() {
    assert!(
        three_maneuvers(&timed_access_restriction_ny(
            "pedestrian",
            "2018-05-13T17:14"
        )),
        "This route should remain on Orchard St."
    );
}

#[test]
#[ignore = "needs ny_ar fixture (xtask fixtures)"]
fn astar_test_timed_access_restriction_1() {
    assert!(
        !three_maneuvers(&timed_access_restriction_ny("bicycle", "2018-05-13T17:14")),
        "This route should turn L onto Delancey St. because of restriction."
    );
}

#[test]
#[ignore = "needs ny_ar fixture (xtask fixtures)"]
fn astar_test_timed_access_restriction_2() {
    assert!(
        !three_maneuvers(&timed_access_restriction_ny("auto", "2018-05-13T17:14")),
        "This route should turn L onto Delancey St. because of restriction."
    );
}

fn timed_conditional_restriction_pa(mode: &str, datetime: &str) -> Api {
    // restriction:conditional no_right_turn @ (Mo-Fr 07:00-09:00)
    let mut t = tester("pa_ar_tiles");
    t.test(&format!(
        r#"{{"locations":[{{"lat":40.234100,"lon":-76.933037}},{{"lat":40.234734,"lon":-76.932022}}],"costing":"{mode}","date_time":{{"type":1,"value":"{datetime}"}}}}"#
    ))
    .unwrap()
}

fn timed_conditional_restriction_nh(mode: &str, datetime: &str) -> Result<Api, ValhallaError> {
    // hgv:conditional no @ (19:00-06:00)
    let mut t = tester("nh_ar_tiles");
    t.test(&format!(
        r#"{{"locations":[{{"lat":42.79615642306863,"lon":-71.43550157459686}},{{"lat":42.79873856769978,"lon":-71.43146753223846}}],"costing":"{mode}","costing_options":{{"truck":{{"height":"4.11","width":"2.6","length":"21.64","weight":"21.77","axle_load":"9.07","hazmat":false}}}},"date_time":{{"type":1,"value":"{datetime}"}}}}"#
    ))
}

#[test]
#[ignore = "needs pa_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_conditional_restriction_1() {
    // upstream: 3 maneuvers, "This route should turn R onto Dickinson Ave."
    let api = timed_conditional_restriction_pa("auto", "2018-11-01T06:30");
    assert_eq!(
        leg_street_names(&api.trip.unwrap().routes[0].legs[0]).len(),
        2
    );
}

#[test]
#[ignore = "needs pa_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_conditional_restriction_2() {
    // upstream: 3 maneuvers, "This route should turn R onto Dickinson Ave."
    let api = timed_conditional_restriction_pa("auto", "2018-11-01T10:00");
    assert_eq!(
        leg_street_names(&api.trip.unwrap().routes[0].legs[0]).len(),
        2
    );
}

#[test]
#[ignore = "needs nh_ar fixture (xtask fixtures)"]
fn astar_test_timed_no_conditional_restriction_3() {
    // upstream: at most 3 maneuvers, "This route should turn R onto Old Derry Rd."
    let api = timed_conditional_restriction_nh("truck", "2018-05-02T18:00").unwrap();
    assert!(leg_street_names(&api.trip.unwrap().routes[0].legs[0]).len() <= 2);
}

#[test]
#[ignore = "needs pa_ar fixture (xtask fixtures)"]
fn astar_test_timed_conditional_restriction_1() {
    // upstream: not 3 maneuvers, "This route should turn L onto Dickinson Ave."
    let api = timed_conditional_restriction_pa("auto", "2018-11-01T07:00");
    assert_ne!(
        leg_street_names(&api.trip.unwrap().routes[0].legs[0]).len(),
        2
    );
}

#[test]
#[ignore = "needs pa_ar fixture (xtask fixtures)"]
fn astar_test_timed_conditional_restriction_2() {
    // upstream: not 3 maneuvers, "This route should turn L onto Dickinson Ave."
    let api = timed_conditional_restriction_pa("auto", "2018-11-01T09:00");
    assert_ne!(
        leg_street_names(&api.trip.unwrap().routes[0].legs[0]).len(),
        2
    );
}

#[test]
#[ignore = "needs nh_ar fixture (xtask fixtures)"]
fn astar_test_timed_conditional_restriction_3() {
    match timed_conditional_restriction_nh("truck", "2018-05-02T20:00") {
        Ok(_) => panic!("Found a route when no route was expected"),
        Err(e) => assert_eq!(e.message, no_path_message()),
    }
}

#[test]
#[ignore = "needs melborne fixture (xtask fixtures)"]
fn astar_test_complex_restriction_short_path_melborne() {
    let mut t = tester("melborne_tiles");
    // "Route around the block" due to a complex restriction, fixed by IsBridgingEdgeRestricted
    let api = t
        .test(r#"{"locations":[{"lat":-37.627860699397075,"lon":145.365825588286},{"lat":-37.62842169939707,"lon":145.36587158828598}],"costing":"auto"}"#)
        .unwrap();
    let leg = &api.trip.unwrap().routes[0].legs[0];
    assert!(encoded_shape_equality(
        &leg.shape,
        "~{rwfAmslgtGxNkUvDtDtLjM"
    ));
    // "X-crossing", fixed by IsBridgingEdgeRestricted
    let api = t
        .test(r#"{"locations":[{"lat":-37.62403769939707,"lon":145.360320588286},{"lat":-37.624804699397075,"lon":145.36041758828597}],"costing":"auto"}"#)
        .unwrap();
    let leg = &api.trip.unwrap().routes[0].legs[0];
    assert!(encoded_shape_equality(
        &leg.shape,
        "rmkwfAwzagtGlAgCnB}CfHcKzLk@lPbQ"
    ));
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn astar_bi_dir_trivial() {
    // the trivial path of a bidirectional search is trimmed to the part between origin and
    // destination
    let dir = fixture_dir("utrecht_tiles");
    let reader = graph_reader::GraphReader::new(&common::dir_config(&dir)).unwrap();
    let (options, mut mc, mode) = mode_costing(Type::Auto, &serde_json::Value::Null);
    set_hierarchy_limits(&mut mc, mode, "bidirectional_astar");
    let mut locs = locate(
        &reader,
        &[
            PointLL::new(5.12696, 52.09701),
            PointLL::new(5.12700, 52.09709),
        ],
        &options,
    );
    let (o, d) = locs.split_at_mut(1);
    let mut astar = BidirectionalAStar::default();
    let path = astar
        .get_best_path(
            &mut o[0],
            &mut d[0],
            &reader,
            &mc,
            mode,
            &Options::default(),
        )
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(path.len(), 1);
    assert!(path[0].elapsed_cost.cost < 1.0);
    assert!(path[0].elapsed_cost.secs < 1.0);
}
