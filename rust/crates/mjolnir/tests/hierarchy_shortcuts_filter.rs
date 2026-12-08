//! The hierarchy, shortcut and filter stages on small synthetic local-level tilesets.
//!
//! Upstream covers these stages only through gurka (`test_filter.cc`, `test_shortcut.cc`,
//! `test_hierarchy*`), which needs the full build; these tests build the local level directly
//! with `GraphTileBuilder`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use std::path::Path;

use baldr::graphconstants::{
    K_ALL_ACCESS, K_AUTO_ACCESS, K_PEDESTRIAN_ACCESS, RoadClass, Traversability, Use,
};
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy};
use midgard::PointLL;
use mjolnir::graphtilebuilder::{GraphTileBuilder, read_tile};

struct Edge {
    from: usize,
    to: usize,
    way: u64,
    rc: RoadClass,
    use_: Use,
    access: u32,
}

/// Writes a level 2 tile with the given nodes and (bidirectional) edges.
fn build_local_tile(dir: &Path, nodes: &[PointLL], edges: &[Edge]) -> GraphId {
    let local = TileHierarchy::levels().last().unwrap();
    let tile_id = TileHierarchy::get_graph_id(&nodes[0], local.level);
    let base_ll = local.tiles.base(tile_id.tileid() as i32);
    let mut tb = GraphTileBuilder::new(dir, tile_id, false, true).unwrap();
    tb.header_builder_mut().set_base_ll(base_ll);

    // outbound (edge index, forward) per node in insertion order
    let mut outbound: Vec<Vec<(usize, bool)>> = vec![Vec::new(); nodes.len()];
    for (i, e) in edges.iter().enumerate() {
        outbound[e.from].push((i, true));
        outbound[e.to].push((i, false));
    }
    let local_idx = |node: usize, edge: usize, fwd: bool| -> u32 {
        outbound[node]
            .iter()
            .position(|&(i, f)| i == edge && f == fwd)
            .unwrap() as u32
    };
    for (n, ll) in nodes.iter().enumerate() {
        let mut node = NodeInfo::new(
            base_ll,
            *ll,
            u32::from(K_ALL_ACCESS),
            baldr::graphconstants::NodeType::default(),
            false,
            false,
            false,
            false,
        );
        node.set_edge_index(tb.directededges_ref().len() as u32)
            .unwrap();
        node.set_edge_count(outbound[n].len() as u32);
        node.set_local_edge_count(outbound[n].len() as u32);
        node.set_drive_on_right(true);
        for (k, &(ei, fwd)) in outbound[n].iter().enumerate() {
            let e = &edges[ei];
            let (a, b) = if fwd { (e.from, e.to) } else { (e.to, e.from) };
            let shape = [nodes[a], nodes[b]];
            let rshape = [nodes[b], nodes[a]];
            let mut de = DirectedEdge::default();
            de.set_endnode(GraphId::new(tile_id.tileid(), tile_id.level(), b as u32));
            de.set_length(nodes[a].distance(&nodes[b])).unwrap();
            de.set_classification(e.rc);
            de.set_use(e.use_);
            de.set_speed(100);
            de.set_forwardaccess(e.access);
            de.set_reverseaccess(e.access);
            de.set_localedgeidx(k as u32);
            de.set_opp_local_idx(local_idx(b, ei, !fwd));
            let (offset, added) = tb.add_edge_info(
                ei as u32,
                GraphId::new(tile_id.tileid(), tile_id.level(), a as u32),
                GraphId::new(tile_id.tileid(), tile_id.level(), b as u32),
                e.way,
                0.0,
                0,
                0,
                if fwd { &shape } else { &rshape },
                &[format!("way {}", e.way).into_bytes()],
                &[],
                &[],
                0,
                false,
            );
            de.set_edgeinfo_offset(offset).unwrap();
            de.set_forward(added);
            node.set_heading(k as u32, nodes[a].heading(&nodes[b]).round() as u32);
            let t = if e.access & u32::from(K_AUTO_ACCESS) != 0 {
                Traversability::Both
            } else {
                Traversability::None
            };
            node.set_local_driveability(k as u32, t);
            tb.directededges().push(de);
        }
        tb.nodes().push(node);
    }
    tb.store_tile_data().unwrap();
    tile_id
}

fn config(dir: &Path, extra: &serde_json::Value) -> config::Config {
    let mut mj = serde_json::json!({"tile_dir": dir.to_str().unwrap(), "concurrency": 1});
    for (k, v) in extra.as_object().unwrap() {
        mj[k] = v.clone();
    }
    config::Config::from_value(serde_json::json!({ "mjolnir": mj })).unwrap()
}

fn chain(n: usize) -> Vec<PointLL> {
    (0..n)
        .map(|i| PointLL::new(5.101 + 0.002 * i as f64, 52.101))
        .collect()
}

fn find_node(tile: &GraphTile, ll: PointLL) -> usize {
    tile.nodes()
        .iter()
        .position(|n| n.latlng(tile.header().base_ll()).distance(&ll) < 0.5)
        .expect("node")
}

fn motorway_chain(dir: &Path, n: usize) -> GraphId {
    let nodes = chain(n);
    let edges: Vec<Edge> = (0..n - 1)
        .map(|i| Edge {
            from: i,
            to: i + 1,
            way: 100,
            rc: RoadClass::Motorway,
            use_: Use::Road,
            access: u32::from(K_ALL_ACCESS),
        })
        .collect();
    build_local_tile(dir, &nodes, &edges)
}

#[test]
fn hierarchy_promotes_motorways_and_removes_empty_local_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let local = motorway_chain(dir.path(), 5);
    let pt = config(dir.path(), &serde_json::json!({}));
    mjolnir::hierarchybuilder::build(
        &pt,
        &dir.path().join("n2o.bin"),
        &dir.path().join("o2n.bin"),
    )
    .unwrap();

    // every edge is a motorway, so the local tile has no nodes left and is removed
    assert!(read_tile(dir.path(), local).unwrap().is_none());
    let nodes = chain(5);
    let highway_id = TileHierarchy::get_graph_id(&nodes[0], 0);
    let hw = read_tile(dir.path(), highway_id)
        .unwrap()
        .expect("highway tile");
    assert_eq!(hw.header().nodecount(), 5);
    assert_eq!(hw.header().directededgecount(), 8);
    for (i, ll) in nodes.iter().enumerate() {
        let n = hw.node(find_node(&hw, *ll)).unwrap();
        assert_eq!(n.edge_count(), if i == 0 || i == 4 { 1 } else { 2 });
        // no other levels: no transitions
        assert_eq!(n.transition_count(), 0);
    }
    for e in hw.directed_edges() {
        assert_eq!(e.endnode().level(), 0);
        assert!(!e.is_shortcut());
        assert_eq!(e.opp_index(), 0);
    }
}

#[test]
fn shortcuts_contract_a_motorway_chain() {
    let dir = tempfile::tempdir().unwrap();
    motorway_chain(dir.path(), 5);
    let pt = config(dir.path(), &serde_json::json!({}));
    mjolnir::hierarchybuilder::build(
        &pt,
        &dir.path().join("n2o.bin"),
        &dir.path().join("o2n.bin"),
    )
    .unwrap();
    mjolnir::shortcutbuilder::build(&pt).unwrap();

    let nodes = chain(5);
    let highway_id = TileHierarchy::get_graph_id(&nodes[0], 0);
    let hw = read_tile(dir.path(), highway_id)
        .unwrap()
        .expect("highway tile");
    // 8 base edges plus one shortcut in each direction
    assert_eq!(hw.header().directededgecount(), 10);
    let shortcuts: Vec<&DirectedEdge> = hw
        .directed_edges()
        .iter()
        .filter(|e| e.is_shortcut())
        .collect();
    assert_eq!(shortcuts.len(), 2);
    let total: u32 = (0..4)
        .map(|i| nodes[i].distance(&nodes[i + 1]).round() as u32)
        .sum();
    let start = hw.node(find_node(&hw, nodes[0])).unwrap();
    let first = hw.directededge(start.edge_index() as usize).unwrap();
    assert!(first.is_shortcut());
    assert_eq!(first.shortcut(), 1);
    assert!((i64::from(first.length()) - i64::from(total)).abs() <= 2);
    assert_eq!(first.endnode().id() as usize, find_node(&hw, nodes[4]));
    let base = hw.directededge(start.edge_index() as usize + 1).unwrap();
    assert_eq!(base.superseded(), 1);
    // the shortcut shape runs through every node of the chain
    let shape = hw.edgeinfo(first).unwrap().shape().unwrap();
    assert_eq!(shape.len(), 5);
}

#[test]
fn filter_drops_pedestrian_edges_and_aggregates() {
    let dir = tempfile::tempdir().unwrap();
    let nodes = vec![
        PointLL::new(5.101, 52.101),
        PointLL::new(5.103, 52.101),
        PointLL::new(5.105, 52.101),
        PointLL::new(5.103, 52.103),
    ];
    let auto_only = u32::from(K_AUTO_ACCESS);
    let edges = vec![
        Edge {
            from: 0,
            to: 1,
            way: 7,
            rc: RoadClass::Residential,
            use_: Use::Road,
            access: auto_only,
        },
        Edge {
            from: 1,
            to: 2,
            way: 7,
            rc: RoadClass::Residential,
            use_: Use::Road,
            access: auto_only,
        },
        Edge {
            from: 1,
            to: 3,
            way: 8,
            rc: RoadClass::ServiceOther,
            use_: Use::Footway,
            access: u32::from(K_PEDESTRIAN_ACCESS),
        },
    ];
    let tile_id = build_local_tile(dir.path(), &nodes, &edges);
    let run = |concurrency: usize| {
        let d = tempfile::tempdir().unwrap();
        copy_dir(dir.path(), d.path());
        let pt = config(d.path(), &serde_json::json!({"include_pedestrian": false}));
        rayon::ThreadPoolBuilder::new()
            .num_threads(concurrency)
            .build()
            .unwrap()
            .install(|| mjolnir::graphfilter::filter(&pt))
            .unwrap();
        let bytes = std::fs::read(mjolnir::graphtilebuilder::tile_path(d.path(), tile_id).unwrap())
            .unwrap();
        (d, bytes)
    };
    let (d, one) = run(1);
    let (_d4, four) = run(4);
    assert_eq!(one, four, "output must not depend on the thread count");

    let t = read_tile(d.path(), tile_id).unwrap().expect("tile");
    // the footway and its dead end node are gone, and the middle node is aggregated away
    assert_eq!(t.header().nodecount(), 2);
    assert_eq!(t.header().directededgecount(), 2);
    let total = nodes[0].distance(&nodes[2]);
    for (i, e) in t.directed_edges().iter().enumerate() {
        assert!(
            (f64::from(e.length()) - total).abs() <= 1.0,
            "edge {i} length {}",
            e.length()
        );
        assert_eq!(e.endnode().id() as usize, 1 - i);
        assert_eq!(e.opp_local_idx(), 0);
        assert_eq!(t.edgeinfo(e).unwrap().shape().unwrap().len(), 3);
    }
}

fn copy_dir(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dst = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&dst).unwrap();
            copy_dir(&entry.path(), &dst);
        } else {
            std::fs::copy(entry.path(), dst).unwrap();
        }
    }
}

#[test]
fn hierarchy_adds_transitions_between_levels() {
    let dir = tempfile::tempdir().unwrap();
    let nodes = vec![
        PointLL::new(5.101, 52.101),
        PointLL::new(5.103, 52.101),
        PointLL::new(5.103, 52.103),
    ];
    let all = u32::from(K_ALL_ACCESS);
    let edges = vec![
        Edge {
            from: 0,
            to: 1,
            way: 1,
            rc: RoadClass::Motorway,
            use_: Use::Road,
            access: all,
        },
        Edge {
            from: 1,
            to: 2,
            way: 2,
            rc: RoadClass::Residential,
            use_: Use::Road,
            access: all,
        },
    ];
    let local = build_local_tile(dir.path(), &nodes, &edges);
    let pt = config(dir.path(), &serde_json::json!({}));
    mjolnir::hierarchybuilder::build(
        &pt,
        &dir.path().join("n2o.bin"),
        &dir.path().join("o2n.bin"),
    )
    .unwrap();
    let lt = read_tile(dir.path(), local).unwrap().expect("local tile");
    let hw = read_tile(dir.path(), TileHierarchy::get_graph_id(&nodes[0], 0))
        .unwrap()
        .expect("highway tile");
    assert_eq!(lt.header().nodecount(), 2);
    assert_eq!(hw.header().nodecount(), 2);
    let lb = *lt.node(find_node(&lt, nodes[1])).unwrap();
    let hb = *hw.node(find_node(&hw, nodes[1])).unwrap();
    assert_eq!(lb.transition_count(), 1);
    assert_eq!(hb.transition_count(), 1);
    let up = lt.transitions()[lb.transition_index() as usize];
    assert!(up.up());
    assert_eq!(up.endnode().level(), 0);
    let down = hw.transitions()[hb.transition_index() as usize];
    assert!(!down.up());
    assert_eq!(down.endnode().level(), 2);
    let ll = lt
        .node(down.endnode().id() as usize)
        .unwrap()
        .latlng(lt.header().base_ll());
    assert!(ll.distance(&nodes[1]) < 0.5);
}
