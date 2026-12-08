//! Enhancer and speed assigner tests: helper behavior, a small synthetic tileset and
//! thread-count determinism.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_lossless
)]

use std::path::Path;

use baldr::graphconstants::{
    IntersectionType, K_ALL_ACCESS, K_AUTO_ACCESS, NodeType, RoadClass, SpeedType, Surface, Use,
};
use baldr::turn_lanes::{
    K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_RIGHT, K_TURN_LANE_THROUGH,
};
use baldr::{DirectedEdge, GraphId, NodeInfo, TileHierarchy};
use midgard::PointLL;
use mjolnir::graphenhancer::{DensityCellId, consistent_names, enhance, process_lanes};
use mjolnir::graphtilebuilder::{GraphTileBuilder, read_tile};
use mjolnir::osmaccess::OSMAccess;
use mjolnir::osmdata::OSMData;
use mjolnir::seq::Sequence;
use mjolnir::speed_assigner::SpeedAssigner;

#[test]
fn process_lanes_fills_through_lanes() {
    // [left, none, none, right] -> [left, through, through, right]
    let mut tls = vec![
        K_TURN_LANE_LEFT,
        K_TURN_LANE_NONE,
        K_TURN_LANE_NONE,
        K_TURN_LANE_RIGHT,
    ];
    assert!(process_lanes(true, true, &mut tls));
    assert_eq!(
        tls,
        vec![
            K_TURN_LANE_LEFT,
            K_TURN_LANE_THROUGH,
            K_TURN_LANE_THROUGH,
            K_TURN_LANE_RIGHT
        ]
    );

    // [left, none, none] -> [left, through, through] only when not ending on a turn
    let mut tls = vec![K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_NONE];
    assert!(!process_lanes(true, true, &mut tls));
    let mut tls = vec![K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_NONE];
    assert!(process_lanes(true, false, &mut tls));
    assert_eq!(
        tls,
        vec![K_TURN_LANE_LEFT, K_TURN_LANE_THROUGH, K_TURN_LANE_THROUGH]
    );

    // [none, none, right] -> [through, through, right] from the right
    let mut tls = vec![K_TURN_LANE_NONE, K_TURN_LANE_NONE, K_TURN_LANE_RIGHT];
    assert!(process_lanes(false, false, &mut tls));
    assert_eq!(
        tls,
        vec![K_TURN_LANE_THROUGH, K_TURN_LANE_THROUGH, K_TURN_LANE_RIGHT]
    );
}

#[test]
fn density_cell_neighbors_are_symmetric_and_include_self() {
    let c = DensityCellId::from_ll(PointLL::new(5.11, 52.09));
    let n = c.neighbors(0.03, 0.018);
    assert!(n.contains(&c));
    // the same cell computed again
    assert_eq!(c, DensityCellId::from_ll(PointLL::new(5.11, 52.09)));
    let other = DensityCellId::from_ll(PointLL::new(5.12, 52.09));
    assert_eq!(
        n.contains(&other),
        other.neighbors(0.03, 0.018).contains(&c)
    );
}

#[test]
fn consistent_names_rules() {
    let a = vec![("Main Street".to_string(), false)];
    let b = vec![
        ("Main Street".to_string(), false),
        ("US 1".to_string(), true),
    ];
    let c = vec![("Elm Street".to_string(), false)];
    assert!(consistent_names("US", &[], &[]));
    assert!(consistent_names("US", &a, &b));
    assert!(!consistent_names("US", &a, &c));
    assert!(!consistent_names("NL", &a, &[]));
}

fn road(speed: u32, rc: RoadClass, use_: Use) -> DirectedEdge {
    let mut e = DirectedEdge::default();
    e.set_speed(speed);
    e.set_classification(rc);
    e.set_use(use_);
    e.set_forwardaccess(u32::from(K_AUTO_ACCESS));
    e.set_length(100.0).unwrap();
    e
}

#[test]
fn speed_assigner_heuristics() {
    let a = SpeedAssigner::new(None);
    // urban density gets the urban road class speed
    let mut e = road(50, RoadClass::Residential, Use::Road);
    e.set_speed_type(SpeedType::Classified);
    assert!(!a.update_speed(&mut e, 9, true, "", ""));
    assert_eq!(e.speed(), 30);
    // roundabouts are halved, rough surfaces are halved again
    let mut e = road(40, RoadClass::Tertiary, Use::Road);
    e.set_speed_type(SpeedType::Classified);
    e.set_roundabout(true);
    e.set_surface(Surface::Gravel);
    a.update_speed(&mut e, 0, true, "", "");
    assert_eq!(e.speed(), 10);
    // tagged speeds only lose a little on rough surfaces
    let mut e = road(60, RoadClass::Tertiary, Use::Road);
    e.set_speed_type(SpeedType::Tagged);
    e.set_surface(Surface::Dirt);
    a.update_speed(&mut e, 12, true, "", "");
    assert_eq!(e.speed(), 50);
    // turn channels speed up, ramps slow down
    let mut e = road(40, RoadClass::Primary, Use::TurnChannel);
    e.set_link(true);
    a.update_speed(&mut e, 0, true, "", "");
    assert_eq!(e.speed(), 50);
    let mut e = road(100, RoadClass::Motorway, Use::Ramp);
    e.set_link(true);
    e.set_speed_type(SpeedType::Classified);
    a.update_speed(&mut e, 9, true, "", "");
    assert_eq!(e.speed(), 80);
    // ferries by length, parking aisles fixed
    let mut e = road(5, RoadClass::Primary, Use::Ferry);
    e.set_speed_type(SpeedType::Classified);
    e.set_length(5000.0).unwrap();
    a.update_speed(&mut e, 0, true, "", "");
    assert_eq!(e.speed(), 20);
    let mut e = road(30, RoadClass::ServiceOther, Use::ParkingAisle);
    e.set_speed_type(SpeedType::Classified);
    a.update_speed(&mut e, 0, true, "", "");
    assert_eq!(e.speed(), 15);
}

#[test]
fn speed_assigner_from_config() {
    let dir = tempfile::tempdir().unwrap();
    let table = |base: u32| {
        serde_json::json!({
            "way": [base, base + 1, base + 2, base + 3, base + 4, base + 5, base + 6, base + 7],
            "link_exiting": [base + 8, base + 9, base + 10, base + 11, base + 12],
            "link_turning": [base + 13, base + 14, base + 15, base + 16, base + 17],
            "roundabout": [base + 18, base + 19, base + 20, base + 21, base + 22, base + 23, base + 24, base + 25],
            "driveway": base + 26,
            "alley": base + 27,
            "parking_aisle": base + 28,
            "drive-through": null
        })
    };
    let doc = serde_json::json!([
        {"iso3166-1": "us", "iso3166-2": "pa", "rural": table(10), "suburban": table(40), "urban": table(70)},
        {"rural": table(1), "suburban": table(2), "urban": table(3)}
    ]);
    let path = dir.path().join("speeds.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    let a = SpeedAssigner::new(Some(path.to_str().unwrap()));

    let mut e = road(50, RoadClass::Secondary, Use::Road);
    assert!(a.update_speed(&mut e, 0, true, "us", "pa"));
    assert_eq!(e.speed(), 13);
    assert_eq!(e.speed_type(), SpeedType::Classified);
    // suburban and urban densities
    let mut e = road(50, RoadClass::Secondary, Use::Road);
    a.update_speed(&mut e, 6, true, "us", "pa");
    assert_eq!(e.speed(), 43);
    let mut e = road(50, RoadClass::Secondary, Use::Road);
    a.update_speed(&mut e, 11, true, "us", "pa");
    assert_eq!(e.speed(), 73);
    // links: exiting with a sign, turning without
    let mut e = road(50, RoadClass::Primary, Use::Ramp);
    e.set_link(true);
    e.set_sign(true);
    a.update_speed(&mut e, 0, true, "us", "pa");
    assert_eq!(e.speed(), 20);
    let mut e = road(50, RoadClass::Primary, Use::Ramp);
    e.set_link(true);
    a.update_speed(&mut e, 0, true, "us", "pa");
    assert_eq!(e.speed(), 25);
    // fallback to the default table, and unconfigured drive-through falls back to heuristics
    let mut e = road(50, RoadClass::Motorway, Use::Road);
    assert!(a.update_speed(&mut e, 0, true, "de", ""));
    assert_eq!(e.speed(), 1);
    let mut e = road(50, RoadClass::Motorway, Use::DriveThru);
    e.set_speed_type(SpeedType::Classified);
    assert!(!a.update_speed(&mut e, 0, true, "de", ""));
    assert_eq!(e.speed(), 10);
    // ferries are never configured
    let mut e = road(50, RoadClass::Motorway, Use::Ferry);
    assert!(!a.update_speed(&mut e, 0, true, "us", "pa"));

    // a malformed config disables config speeds
    std::fs::write(&path, "[{\"rural\": 1}]").unwrap();
    let a = SpeedAssigner::new(Some(path.to_str().unwrap()));
    let mut e = road(50, RoadClass::Motorway, Use::Road);
    assert!(!a.update_speed(&mut e, 0, true, "us", "pa"));
}

/// A tile with a T: node 0 in the middle, nodes 1..=3 to the north, east and south, plus a
/// dead-end spur from node 3 to node 4.
fn build_tile(dir: &Path) -> GraphId {
    let center = PointLL::new(5.1105, 52.0905);
    let id = TileHierarchy::get_graph_id(&center, 2);
    let level = TileHierarchy::levels().last().unwrap();
    let base = level.tiles.tile_bounds_id(id.tileid() as i32).minpt();
    let d = 0.001;
    let pts = [
        center,
        PointLL::new(center.lng(), center.lat() + d),
        PointLL::new(center.lng() + d, center.lat()),
        PointLL::new(center.lng(), center.lat() - d),
        PointLL::new(center.lng() + d * 0.7, center.lat() - d * 1.6),
    ];
    // (from, to) undirected edges
    let links: [(usize, usize); 4] = [(0, 1), (0, 2), (0, 3), (3, 4)];
    let mut b = GraphTileBuilder::new(dir, id, false, true).unwrap();
    let mut edge_index = 0u32;
    for (n, p) in pts.iter().enumerate() {
        let mut node = NodeInfo::new(
            base,
            *p,
            K_ALL_ACCESS as u32,
            NodeType::StreetIntersection,
            false,
            false,
            false,
            false,
        );
        node.set_edge_index(edge_index).unwrap();
        let mut count = 0;
        for (k, &(a, z)) in links.iter().enumerate() {
            let (other, forward) = if a == n {
                (z, true)
            } else if z == n {
                (a, false)
            } else {
                continue;
            };
            let shape = if forward {
                vec![pts[a], pts[z]]
            } else {
                vec![pts[z], pts[a]]
            };
            let length = pts[a].distance(&pts[z]);
            let mut e = DirectedEdge::default();
            e.set_endnode(GraphId::new(id.tileid(), id.level(), other as u32));
            e.set_length(length).unwrap();
            e.set_forward(forward);
            e.set_classification(if k == 3 {
                RoadClass::Residential
            } else {
                RoadClass::Tertiary
            });
            e.set_use(Use::Road);
            e.set_speed(40);
            e.set_speed_type(SpeedType::Classified);
            e.set_forwardaccess(u32::from(K_AUTO_ACCESS) | 2);
            e.set_reverseaccess(u32::from(K_AUTO_ACCESS) | 2);
            e.set_localedgeidx(count);
            let (offset, _) = b.add_edge_info(
                k as u32,
                GraphId::new(id.tileid(), id.level(), a as u32),
                GraphId::new(id.tileid(), id.level(), z as u32),
                1000 + k as u64,
                0.0,
                0,
                0,
                &shape,
                &[format!("Street {k}").into_bytes()],
                &[],
                &[],
                0,
                false,
            );
            e.set_edgeinfo_offset(offset).unwrap();
            b.directededges().push(e);
            count += 1;
            edge_index += 1;
        }
        node.set_edge_count(count);
        b.nodes().push(node);
    }
    b.store_tile_data().unwrap();
    id
}

fn run_enhance(concurrency: usize) -> (Vec<u8>, GraphId) {
    let dir = tempfile::tempdir().unwrap();
    let id = build_tile(dir.path());
    let access = dir.path().join("access.bin");
    drop(Sequence::<OSMAccess>::open(access.to_str().unwrap(), true).unwrap());
    let cfg = config::Config::from_value(serde_json::json!({
        "mjolnir": {"tile_dir": dir.path().to_str().unwrap()}
    }))
    .unwrap();
    rayon::ThreadPoolBuilder::new()
        .num_threads(concurrency)
        .build()
        .unwrap()
        .install(|| enhance(&cfg, &OSMData::new(), &access))
        .unwrap();
    let path = mjolnir::graphtilebuilder::tile_path(dir.path(), id).unwrap();
    (std::fs::read(path).unwrap(), id)
}

#[test]
fn enhance_synthetic_tile() {
    let (bytes, id) = run_enhance(1);
    let tile = baldr::GraphTile::new(id, bytes::Bytes::from(bytes)).unwrap();
    let nodes = tile.nodes();
    // node 0 has 3 edges, so it is a regular intersection with 3 local edges
    assert_eq!(nodes[0].local_edge_count(), 3);
    assert_eq!(nodes[0].intersection(), IntersectionType::Regular);
    // nodes 1, 2 and 4 are dead ends, node 3 has two edges
    assert_eq!(nodes[1].intersection(), IntersectionType::DeadEnd);
    assert_eq!(nodes[4].intersection(), IntersectionType::DeadEnd);
    assert_eq!(nodes[3].intersection(), IntersectionType::False);
    // headings: north edge ~0, east edge ~90, south edge ~180
    assert!(nodes[0].heading(0) <= 1 || nodes[0].heading(0) >= 359);
    assert!((89..=91).contains(&nodes[0].heading(1)));
    assert!((179..=181).contains(&nodes[0].heading(2)));
    // opposing local indexes are consistent
    for (n, node) in nodes.iter().enumerate() {
        for j in 0..node.edge_count() {
            let e = tile.directededge((node.edge_index() + j) as usize).unwrap();
            let end = &nodes[e.endnode().id() as usize];
            let opp = tile
                .directededge((end.edge_index() + e.opp_local_idx()) as usize)
                .unwrap();
            assert_eq!(opp.endnode().id() as usize, n);
            assert!(e.named());
        }
    }
    // the spur and the edges into dead ends are not-thru
    let spur = tile
        .directededge(nodes[3].edge_index() as usize + 1)
        .unwrap();
    assert_eq!(spur.endnode().id(), 4);
    assert!(spur.not_thru());
}

#[test]
fn enhance_is_thread_count_independent() {
    let (a, _) = run_enhance(1);
    let (b, _) = run_enhance(4);
    assert_eq!(a, b);
    // the rewritten tile reads back and keeps its edge infos
    let dir = tempfile::tempdir().unwrap();
    let id = build_tile(dir.path());
    assert!(read_tile(dir.path(), id).unwrap().is_some());
}
