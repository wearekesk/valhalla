//! `GraphReader` graph helpers over synthetic multi-tile graphs: opposing edges across tiles,
//! connectivity, level transitions, traffic attached from every source, speeds, the tile set,
//! concurrent loading and error reporting.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

mod common;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::traffic_tile::TrafficSpeed;
use baldr::{
    DirectedEdge, GraphId, GraphTile, K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK,
    K_DEFAULT_FLOW_MASK, K_FREE_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK, K_NO_FLOW_MASK,
    K_PREDICTED_FLOW_MASK,
};
use common::{GraphSpec, TwoTiles, config, dir_config, two_tiles, write_fixture};
use graph_reader::{GraphReader, take_last_error};
use midgard::{AABB2, PointLL};
use serde_json::json;
use tile_store::header::empty_traffic_tile;
use tile_store::tar::{Member, build_extract, write_indexed_tar};
use tile_store::{SourceInfo, SourceKind, StoreError, TileBytes, TileKey, TileSource};

fn reader_for(g: &TwoTiles) -> (common::Fixture, GraphReader) {
    let f = write_fixture(&g.spec);
    let r = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    (f, r)
}

#[test]
fn opposing_edges_across_tiles() {
    let g = two_tiles();
    let (_f, reader) = reader_for(&g);
    let fwd = g.spec.edge_id(g.a2b0, true);
    let rev = g.spec.edge_id(g.a2b0, false);
    assert_eq!(fwd.tile_base(), g.tile_a);
    assert_eq!(rev.tile_base(), g.tile_b);

    let mut opp_tile = None;
    assert_eq!(reader.get_opposing_edge_id(fwd, &mut opp_tile), rev);
    assert_eq!(opp_tile.as_ref().unwrap().id(), g.tile_b);
    let mut opp_tile = None;
    assert_eq!(reader.get_opposing_edge_id(rev, &mut opp_tile), fwd);
    assert_eq!(opp_tile.as_ref().unwrap().id(), g.tile_a);

    let (id, edge) = reader.get_opposing_edge_with(fwd, &mut None);
    assert_eq!(id, rev);
    let edge = edge.unwrap();
    assert_eq!(edge.endnode(), g.spec.node_id(g.a2));
    assert!(edge.leaves_tile());
    let de = reader.directededge(fwd, &mut None).unwrap();
    assert_eq!(reader.get_opposing_edge_of(&de, &mut None).unwrap(), edge);

    // in-tile pairs
    let a0a1 = g.spec.edge_id(g.a0a1, true);
    assert_eq!(
        reader.get_opposing_edge_id(a0a1, &mut None),
        g.spec.edge_id(g.a0a1, false)
    );

    // start and end nodes
    assert_eq!(reader.edge_startnode(fwd, &mut None), g.spec.node_id(g.a2));
    assert_eq!(reader.edge_endnode(fwd, &mut None), g.spec.node_id(g.b0));
    let tile_a = reader.get_graph_tile(g.tile_a).unwrap();
    let fwd_edge = *tile_a.directededge(fwd.id() as usize).unwrap();
    assert_eq!(
        reader.get_directed_edge_nodes(&tile_a, &fwd_edge),
        (g.spec.node_id(g.a2), g.spec.node_id(g.b0))
    );
    let mut t = None;
    assert_eq!(
        reader.get_directed_edge_nodes_by_id(rev, &mut t),
        (g.spec.node_id(g.b0), g.spec.node_id(g.a2))
    );
    assert_eq!(t.unwrap().id(), g.tile_b);

    let mut begin_tile = None;
    assert_eq!(
        reader.get_begin_node_id(&fwd_edge, &mut begin_tile),
        g.spec.node_id(g.a2)
    );
    assert_eq!(begin_tile.unwrap().id(), g.tile_a);

    let mut end_tile = None;
    let end = reader.get_end_node(&fwd_edge, &mut end_tile).unwrap();
    assert_eq!(end_tile.unwrap().id(), g.tile_b);
    assert_eq!(end.timezone(), 34);

    // density of the begin node, time zones
    assert_eq!(reader.get_edge_density(a0a1), 3);
    assert_eq!(reader.get_edge_density(g.spec.edge_id(g.a0a1, false)), 7);
    assert_eq!(reader.get_timezone(g.spec.node_id(g.a2), &mut None), 12);
    assert_eq!(reader.get_timezone_from_edge(fwd, &mut None), 12);
    assert_eq!(reader.get_timezone_from_edge(rev, &mut None), 34);

    // nodeinfo/directededge reuse the held tile
    let mut held = Some(tile_a.clone());
    assert!(reader.nodeinfo(g.spec.node_id(g.a0), &mut held).is_some());
    assert!(Arc::ptr_eq(held.as_ref().unwrap(), &tile_a));
    assert!(reader.nodeinfo(g.spec.node_id(g.b1), &mut held).is_some());
    assert_eq!(held.unwrap().id(), g.tile_b);

    // invalid and missing
    assert_eq!(
        reader.get_opposing_edge_id(GraphId::INVALID, &mut None),
        GraphId::INVALID
    );
    assert_eq!(
        reader.edge_startnode(GraphId::new(5, 2, 0), &mut None),
        GraphId::INVALID
    );
    assert!(
        reader
            .directededge(GraphId::new(g.tile_a.tileid(), 2, 999), &mut None)
            .is_none()
    );
}

#[test]
fn opposing_edge_missing_end_tile() {
    // a regional extract: the edge leaves into a tile that is not there
    let g = two_tiles();
    let mut tiles = g.spec.build();
    tiles.remove(&g.tile_b);
    let tmp = tempfile::tempdir().unwrap();
    common::write_tiles(tmp.path(), &tiles);
    let reader = GraphReader::new(&dir_config(tmp.path())).unwrap();
    let fwd = g.spec.edge_id(g.a2b0, true);
    assert_eq!(
        reader.get_opposing_edge_id(fwd, &mut None),
        GraphId::INVALID
    );
    let tile_a = reader.get_graph_tile(g.tile_a).unwrap();
    let de = *tile_a.directededge(fwd.id() as usize).unwrap();
    assert_eq!(
        reader.get_directed_edge_nodes(&tile_a, &de),
        (GraphId::INVALID, g.spec.node_id(g.b0))
    );
    assert_eq!(reader.get_edge_density(fwd), 0);
}

#[test]
fn transit_lines_have_no_opposing_edge() {
    let tile = common::tile_at(5.1, 52.1, 2);
    let mut spec = GraphSpec::default();
    let a = spec.node(tile, 5.1, 52.1);
    let b = spec.node(tile, 5.11, 52.1);
    let k = spec.edge_with(a, b, 100, |de, _| de.set_use(baldr::Use::Rail));
    let f = write_fixture(&spec);
    let reader = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    assert_eq!(
        reader.get_opposing_edge_id(spec.edge_id(k, true), &mut None),
        GraphId::INVALID
    );
}

#[test]
fn edges_connected() {
    let g = two_tiles();
    let (_f, reader) = reader_for(&g);
    let e = |k, fwd| g.spec.edge_id(k, fwd);
    // a0->a1 and a1->a2 share a1
    assert!(reader.are_edges_connected(e(g.a0a1, true), e(g.a1a2, true)));
    // opposite directions still share a node
    assert!(reader.are_edges_connected(e(g.a0a1, false), e(g.a1a3, true)));
    assert!(reader.are_edges_connected(e(g.a1a2, true), e(g.a2b0, false)));
    // across the tile boundary
    assert!(reader.are_edges_connected(e(g.a2b0, true), e(g.b0b1, true)));
    // not adjacent
    assert!(!reader.are_edges_connected(e(g.a0a1, true), e(g.b0b1, true)));
    assert!(!reader.are_edges_connected(e(g.a0a1, true), GraphId::new(1, 2, 0)));

    let mut tile = None;
    assert!(reader.are_edges_connected_forward(e(g.a0a1, true), e(g.a1a2, true), &mut tile));
    assert!(reader.are_edges_connected_forward(e(g.a2b0, true), e(g.b0b1, true), &mut tile));
    assert_eq!(tile.unwrap().id(), g.tile_b);
    // the reverse of a1->a2 does not leave a1
    assert!(!reader.are_edges_connected_forward(e(g.a0a1, true), e(g.a1a2, false), &mut None));
    assert!(!reader.are_edges_connected_forward(e(g.a0a1, false), e(g.a1a2, true), &mut None));
}

#[test]
fn edges_connected_through_level_transitions() {
    let t2 = common::tile_at(5.1, 52.1, 2);
    let t1 = common::tile_at(5.1, 52.1, 1);
    let mut spec = GraphSpec::default();
    let a0 = spec.node(t2, 5.10, 52.10);
    let a1 = spec.node(t2, 5.12, 52.10);
    let l0 = spec.node(t1, 5.12, 52.10);
    let l1 = spec.node(t1, 5.14, 52.10);
    spec.nodes[a1].transitions = vec![l0];
    spec.nodes[l0].transitions = vec![a1];
    let local = spec.edge(a0, a1, 100);
    let arterial = spec.edge(l0, l1, 100);
    let f = write_fixture(&spec);
    let reader = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    let e1 = spec.edge_id(local, true);
    let e2 = spec.edge_id(arterial, true);
    assert!(reader.are_edges_connected(e1, e2));
    assert!(reader.are_edges_connected(e2, e1));
    let mut tile = None;
    assert!(reader.are_edges_connected_forward(e1, e2, &mut tile));
    assert_eq!(tile.unwrap().id(), t1);
    assert!(!reader.are_edges_connected_forward(e1, spec.edge_id(arterial, false), &mut None));
}

#[test]
fn edge_info_and_shapes() {
    let g = two_tiles();
    let (_f, reader) = reader_for(&g);
    let fwd = g.spec.edge_id(g.a1a3, true);
    let mut tile = None;
    let ei = reader.edgeinfo(fwd, &mut tile).unwrap();
    assert_eq!(ei.wayid(), 1000 + g.a1a3 as u64);
    assert_eq!(
        reader.edgeinfo_names(fwd).unwrap(),
        vec![format!("e{}", g.a1a3)]
    );
    assert_eq!(
        reader
            .edgeinfo_names(GraphId::new(g.tile_a.tileid(), 2, 500))
            .unwrap_err(),
        format!(
            "Cannot find edgeinfo for edge: {}",
            GraphId::new(g.tile_a.tileid(), 2, 500).value
        )
    );

    let shape = reader.encoded_edge_shape(fwd);
    let pts: Vec<PointLL> = midgard::encoded::decode_default(&shape).unwrap();
    assert!((pts[0].lng() - 5.22).abs() < 1e-6 && (pts[0].lat() - 52.10).abs() < 1e-6);
    assert!((pts[1].lat() - 52.12).abs() < 1e-6);
    assert_eq!(reader.encoded_edge_shape(GraphId::new(3, 2, 0)), "");
}

#[test]
fn reversed_shape_follows_the_edge_direction() {
    let tile = common::tile_at(5.1, 52.1, 2);
    let mut spec = GraphSpec::default();
    let a = spec.node(tile, 5.1, 52.1);
    let b = spec.node(tile, 5.11, 52.12);
    // the stored shape runs a -> b; the reverse edge claims it is stored against its direction
    let k = spec.edge_with(a, b, 100, |de, fwd| de.set_forward(!fwd));
    let f = write_fixture(&spec);
    let reader = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    let pts: Vec<PointLL> =
        midgard::encoded::decode_default(&reader.encoded_edge_shape(spec.edge_id(k, true)))
            .unwrap();
    assert!((pts[0].lat() - 52.12).abs() < 1e-6, "{pts:?}");
}

#[test]
fn tile_set_existence_and_headers() {
    let g = two_tiles();
    let (f, reader) = reader_for(&g);
    assert_eq!(reader.get_tile_set(), vec![g.tile_a, g.tile_b]);
    assert_eq!(reader.get_tile_set_level(2).len(), 2);
    assert_eq!(reader.get_tile_set_level(1), Vec::<GraphId>::new());
    assert!(reader.does_tile_exist(g.tile_a));
    assert!(reader.does_tile_exist(GraphId::new(g.tile_b.tileid(), 2, 17)));
    assert!(!reader.does_tile_exist(GraphId::new(5, 2, 0)));
    assert!(!reader.does_tile_exist(GraphId::INVALID));
    assert!(!reader.does_tile_exist(GraphId::new(0, 6, 0)));

    let h = reader.get_graph_tile_header(g.tile_a).unwrap();
    assert_eq!(h.graphid(), g.tile_a);
    assert!(
        !reader.cache().contains(g.tile_a),
        "the header read does not cache the tile"
    );
    assert!(
        reader
            .get_graph_tile_header(GraphId::new(5, 2, 0))
            .is_none()
    );
    assert!(reader.get_graph_tile_header(GraphId::INVALID).is_none());

    assert_eq!(reader.tile_dir(), f.tile_dir.to_str().unwrap());
    assert_eq!(reader.tile_extract(), "");
    assert_eq!(reader.get_tile_set_location(), f.tile_dir.to_str().unwrap());
    assert_eq!(reader.max_concurrent_users(), 1);
    assert!(!reader.has_live_traffic());

    let ll = PointLL::new(5.21, 52.11);
    assert_eq!(reader.get_graph_tile_at_local(&ll).unwrap().id(), g.tile_a);
    assert!(reader.get_graph_tile_at(&ll, 1).is_none());

    let tiles =
        reader.get_graph_tiles(&[g.tile_a, g.tile_b, GraphId::new(5, 2, 0), GraphId::INVALID]);
    assert_eq!(
        tiles.iter().map(Option::is_some).collect::<Vec<_>>(),
        vec![true, true, false, false]
    );
    assert!(reader.cache().contains(g.tile_b));
}

#[test]
fn extract_and_dir_agree() {
    let g = two_tiles();
    let f = write_fixture(&g.spec);
    let tar = f.tmp.path().join("tiles.tar");
    build_extract(&f.tile_dir, &tar, None).unwrap();
    let dir = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    let ext = GraphReader::new(&config(json!({
        "tile_dir": f.tile_dir.to_str().unwrap(),
        "tile_extract": tar.to_str().unwrap(),
        "data_processing": {"scan_tar": true},
    })))
    .unwrap();
    assert_eq!(ext.tile_extract(), tar.to_str().unwrap());
    assert_eq!(ext.tile_dir(), "");
    assert_eq!(ext.get_tile_set_location(), tar.to_str().unwrap());
    assert!(ext.tile_extract_checksum().is_some());
    assert_eq!(dir.get_tile_set(), ext.get_tile_set());
    for id in dir.get_tile_set() {
        let a = dir.get_graph_tile(id).unwrap();
        let b = ext.get_graph_tile(id).unwrap();
        assert_eq!(a.bytes(), b.bytes());
        assert_eq!(ext.get_graph_tile_header(id).unwrap(), *a.header());
    }
    // the extract does not fall through to the tile dir
    let extra = common::tile_at(-70.0, -30.0, 2);
    let mut spec = GraphSpec::default();
    spec.node(extra, -70.0, -30.0);
    common::write_tiles(&f.tile_dir, &spec.build());
    assert!(dir.get_graph_tile(extra).is_some());
    assert!(ext.get_graph_tile(extra).is_none());
    assert!(!ext.does_tile_exist(extra));
    // extract tiles count as AVERAGE_MM_TILE_SIZE
    assert_eq!(ext.cache().size(), 2 * graph_reader::AVERAGE_MM_TILE_SIZE);
}

fn traffic_tar(
    path: &std::path::Path,
    tiles: &BTreeMap<GraphId, Vec<u8>>,
    speeds: &BTreeMap<GraphId, BTreeMap<u32, TrafficSpeed>>,
) {
    let members: Vec<Member<'static>> = tiles
        .iter()
        .map(|(id, t)| {
            let edges = tile_store::header::directededgecount(t).unwrap();
            let mut v = empty_traffic_tile(*id, edges);
            if let Some(s) = speeds.get(id) {
                for (&idx, sp) in s {
                    let off = 32 + 8 * idx as usize;
                    v[off..off + 8].copy_from_slice(&sp.to_bits().to_le_bytes());
                }
            }
            Member {
                name: GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap(),
                data: v.into(),
            }
        })
        .collect();
    write_indexed_tar(&members, path, 0).unwrap();
}

#[test]
fn traffic_is_attached_from_every_source() {
    let g = two_tiles();
    let f = write_fixture(&g.spec);
    let edge = g.spec.edge_id(g.a0a1, true);
    // full coverage at 40 kph, plus incidents
    let live = TrafficSpeed::new(20, 20, 0, 0, 255, 0, 0, 0, 0, true);
    let speeds = BTreeMap::from([(g.tile_a, BTreeMap::from([(edge.id(), live)]))]);
    let traffic = f.tmp.path().join("traffic.tar");
    traffic_tar(&traffic, &f.tiles, &speeds);
    let tar = f.tmp.path().join("tiles.tar");
    build_extract(&f.tile_dir, &tar, None).unwrap();

    let configs = [
        json!({"tile_dir": f.tile_dir.to_str().unwrap(), "traffic_extract": traffic.to_str().unwrap()}),
        json!({"tile_extract": tar.to_str().unwrap(), "traffic_extract": traffic.to_str().unwrap()}),
    ];
    for c in configs {
        let reader = GraphReader::new(&config(c.clone())).unwrap();
        assert!(reader.has_live_traffic(), "{c}");
        let tile = reader.get_graph_tile(edge).unwrap();
        let de = tile.directededge(edge.id() as usize).unwrap();
        assert!(tile.traffic().is_present());
        assert_eq!(tile.trafficspeed(de), live);
        assert_eq!(
            tile.get_speed(de, K_DEFAULT_FLOW_MASK, 3600, false, None, 0),
            40,
            "{c}"
        );
        // live speeds are not used without a time or without the current flow bit
        assert_eq!(
            tile.get_speed(
                de,
                K_DEFAULT_FLOW_MASK,
                K_INVALID_SECONDS_OF_WEEK,
                false,
                None,
                0
            ),
            50
        );
        assert_eq!(
            tile.get_speed(de, K_CONSTRAINED_FLOW_MASK, 3600, false, None, 0),
            50
        );
        // the other edges have no live speed
        let other = tile.directededge(edge.id() as usize + 1).unwrap();
        assert!(!tile.trafficspeed(other).speed_valid());
    }
    let reader = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    assert!(!reader.get_graph_tile(edge).unwrap().traffic().is_present());
}

fn speed_tile() -> (GraphTile, u32) {
    let tile = common::tile_at(5.1, 52.1, 2);
    let mut spec = GraphSpec::default();
    let a = spec.node(tile, 5.1, 52.1);
    let b = spec.node(tile, 5.11, 52.1);
    let k = spec.edge_with(a, b, 100, |de, _| {
        de.set_speed(60);
        de.set_constrained_flow_speed(35);
        de.set_free_flow_speed(45);
    });
    spec.edges[k].predicted = Some(23.0);
    let bytes = spec.build().remove(&tile).unwrap();
    (
        GraphTile::new(tile, bytes::Bytes::from(bytes)).unwrap(),
        spec.edge_id(k, true).id(),
    )
}

/// The speed cases of `test/predictive_traffic.cc` on a synthetic edge.
#[test]
fn get_speed_sources() {
    let (tile, idx) = speed_tile();
    let de = tile.directededge(idx as usize).unwrap();
    let constrained_second_of_day: u64 = 7 * 3600 + 1;
    for actual in [
        tile.get_speed_default(de),
        tile.get_speed(
            de,
            K_CONSTRAINED_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0,
        ),
        tile.get_speed(de, K_CONSTRAINED_FLOW_MASK, 25201, false, None, 0),
    ] {
        assert_eq!(actual, 35, "constrained speeds not equal");
    }
    for actual in [
        tile.get_speed(
            de,
            K_FREE_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0,
        ),
        tile.get_speed(de, K_FREE_FLOW_MASK, 86400, false, None, 0),
        tile.get_speed(de, K_FREE_FLOW_MASK, 0, false, None, 0),
    ] {
        assert_eq!(actual, 45, "freeflow speeds not equal");
    }
    assert_eq!(
        tile.get_speed(
            de,
            K_PREDICTED_FLOW_MASK,
            constrained_second_of_day,
            false,
            None,
            0
        ),
        23
    );
    assert_eq!(
        tile.get_speed(
            de,
            K_PREDICTED_FLOW_MASK,
            constrained_second_of_day + 604_800,
            false,
            None,
            0
        ),
        23
    );

    let mut flow_sources = 0u8;
    let _ = tile.get_speed(
        de,
        K_PREDICTED_FLOW_MASK,
        constrained_second_of_day,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert_ne!(flow_sources & K_PREDICTED_FLOW_MASK, 0);
    let _ = tile.get_speed(
        de,
        K_CONSTRAINED_FLOW_MASK,
        constrained_second_of_day,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert_eq!(flow_sources & K_PREDICTED_FLOW_MASK, 0);
    assert_eq!(flow_sources, K_CONSTRAINED_FLOW_MASK);
    let _ = tile.get_speed(
        de,
        K_NO_FLOW_MASK,
        constrained_second_of_day,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert_eq!(flow_sources, K_NO_FLOW_MASK);

    // truck speed caps the edge speed; a copy of the edge works too
    let mut new_de: DirectedEdge = *de;
    assert_eq!(new_de.truck_speed(), 0);
    assert_eq!(
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            true,
            None,
            0
        ),
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0
        )
    );
    assert_ne!(
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0
        ),
        10
    );
    new_de.set_truck_speed(10);
    assert_eq!(
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            true,
            None,
            0
        ),
        10
    );
}

#[test]
fn get_speed_blends_partial_live_speed() {
    let (tile, idx) = speed_tile();
    let bytes = tile.bytes().clone();
    let mut traffic = empty_traffic_tile(tile.id(), tile.header().directededgecount());
    // first third known at 20 kph (encoded 10), the rest unknown
    let live = TrafficSpeed::new(10, 10, 127, 127, 85, 170, 0, 0, 0, false);
    let off = 32 + 8 * idx as usize;
    traffic[off..off + 8].copy_from_slice(&live.to_bits().to_le_bytes());
    let traffic = baldr::TrafficTile::new(baldr::graph_tile::aligned_copy(&traffic)).unwrap();
    let tile = GraphTile::with_traffic(tile.id(), bytes, traffic).unwrap();
    let de = tile.directededge(idx as usize).unwrap();

    let mut sources = 0u8;
    // 1/3 of 20 kph blended with 2/3 of the 35 kph constrained speed (daytime)
    let s = tile.get_speed(
        de,
        K_CURRENT_FLOW_MASK | K_CONSTRAINED_FLOW_MASK,
        12 * 3600,
        false,
        Some(&mut sources),
        0,
    );
    let pct = (85.0f64 / 255.0) as f32;
    assert_eq!(s, (20.0 * pct + (1.0 - pct) * 35.0) as u32);
    assert_eq!(sources, K_CURRENT_FLOW_MASK | K_CONSTRAINED_FLOW_MASK);
    // the live share fades out over an hour
    assert_eq!(
        tile.get_speed(
            de,
            K_CURRENT_FLOW_MASK | K_CONSTRAINED_FLOW_MASK,
            12 * 3600,
            false,
            None,
            3600
        ),
        35
    );
    let half = pct * 0.5f32;
    assert_eq!(
        tile.get_speed(
            de,
            K_CURRENT_FLOW_MASK | K_CONSTRAINED_FLOW_MASK,
            12 * 3600,
            false,
            None,
            1800
        ),
        (20.0 * half + (1.0 - half) * 35.0) as u32
    );
    // with the predicted layer the remainder is the predicted speed
    let p = tile.get_speed(
        de,
        K_CURRENT_FLOW_MASK | K_PREDICTED_FLOW_MASK,
        12 * 3600,
        false,
        None,
        0,
    );
    assert!((21..=23).contains(&p), "{p}");
}

#[test]
fn minimum_bounding_box() {
    let g = two_tiles();
    let (_f, reader) = reader_for(&g);
    // only a1 is inside: the box spans its edges' shapes
    let bb = AABB2::new(5.215, 52.095, 5.225, 52.105);
    let min = reader.get_minimum_bounding_box(&bb);
    assert!((min.minx() - 5.20).abs() < 1e-6, "{min:?}");
    assert!((min.maxx() - 5.24).abs() < 1e-6);
    assert!((min.miny() - 52.10).abs() < 1e-6);
    assert!((min.maxy() - 52.12).abs() < 1e-6);
    // nothing inside
    let none = reader.get_minimum_bounding_box(&AABB2::new(-10.0, -10.0, -9.0, -9.0));
    assert!(!none.minpt().is_valid());
}

/// Counts graph tile loads.
struct Counting {
    inner: Arc<dyn TileSource>,
    loads: Mutex<BTreeMap<GraphId, usize>>,
    total: AtomicUsize,
}

impl TileSource for Counting {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        if let TileKey::Graph(id) = key {
            *self.loads.lock().unwrap().entry(id).or_default() += 1;
            self.total.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.inner.get(key)
    }
    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        self.inner.list(level)
    }
    fn tileset_id(&self) -> Option<u16> {
        None
    }
    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Dir,
            location: String::new(),
            tile_count: None,
            tileset_id: None,
        }
    }
}

#[test]
fn concurrent_get_from_64_threads_loads_each_tile_once() {
    let g = two_tiles();
    let f = write_fixture(&g.spec);
    let counting = Arc::new(Counting {
        inner: Arc::new(tile_store::DirSource::new(f.tile_dir.clone())),
        loads: Mutex::new(BTreeMap::new()),
        total: AtomicUsize::new(0),
    });
    for c in [
        json!({}),
        json!({"use_simple_mem_cache": true}),
        json!({"use_lru_mem_cache": true}),
    ] {
        counting.loads.lock().unwrap().clear();
        let reader =
            Arc::new(GraphReader::with_source(&config(c.clone()), counting.clone()).unwrap());
        let barrier = Arc::new(std::sync::Barrier::new(64));
        let handles: Vec<_> = (0..64)
            .map(|i| {
                let reader = reader.clone();
                let barrier = barrier.clone();
                let g_a = g.tile_a;
                let g_b = g.tile_b;
                let fwd = g.spec.edge_id(g.a2b0, true);
                std::thread::spawn(move || {
                    barrier.wait();
                    let id = if i % 2 == 0 { g_a } else { g_b };
                    let t = reader.get_graph_tile(id).unwrap();
                    assert_eq!(t.id(), id);
                    reader.get_opposing_edge_id(fwd, &mut None)
                })
            })
            .collect();
        let opp: Vec<GraphId> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert!(opp.iter().all(|&o| o == g.spec.edge_id(g.a2b0, false)));
        let loads = counting.loads.lock().unwrap().clone();
        assert_eq!(loads, BTreeMap::from([(g.tile_a, 1), (g.tile_b, 1)]), "{c}");
    }
}

/// A source failing every load with one error.
struct Failing(StoreError);

impl TileSource for Failing {
    fn get(&self, _: TileKey) -> Result<Option<TileBytes>, StoreError> {
        Err(self.0.clone())
    }
    fn tileset_id(&self) -> Option<u16> {
        None
    }
    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Dir,
            location: String::new(),
            tile_count: None,
            tileset_id: None,
        }
    }
}

#[test]
fn errors_cpp_throws_are_reported() {
    let id = GraphId::new(818_660, 2, 0);
    // 446: the remote tileset changed
    let reader = GraphReader::with_source(
        &config(json!({})),
        Arc::new(Failing(StoreError::TilesetChanged)),
    )
    .unwrap();
    let e = reader.try_get_graph_tile(id).unwrap_err();
    assert_eq!(e.code(), Some(446));
    let _ = take_last_error();
    assert!(reader.get_graph_tile(id).is_none());
    assert_eq!(take_last_error().unwrap().code(), Some(446));
    assert!(take_last_error().is_none());

    // transport failures are just missing tiles
    let reader = GraphReader::with_source(
        &config(json!({})),
        Arc::new(Failing(StoreError::Http {
            code: 503,
            url: "x".into(),
        })),
    )
    .unwrap();
    assert!(reader.try_get_graph_tile(id).unwrap().is_none());

    // a corrupt local tile throws in C++
    let g = two_tiles();
    let f = write_fixture(&g.spec);
    let p = f
        .tile_dir
        .join(GraphTile::file_suffix(g.tile_a, SUFFIX_NON_COMPRESSED, None).unwrap());
    let mut bytes = std::fs::read(&p).unwrap();
    bytes.truncate(bytes.len() - 8);
    std::fs::write(&p, bytes).unwrap();
    let reader = GraphReader::new(&dir_config(&f.tile_dir)).unwrap();
    let e = reader.try_get_graph_tile(g.tile_a).unwrap_err();
    assert!(e.to_string().contains("Mismatch in end offset"), "{e}");
    assert!(reader.get_graph_tile(g.tile_b).is_some());
}

#[test]
fn merge_collapses_chains() {
    let g = two_tiles();
    let (_f, reader) = reader_for(&g);
    let mut paths = Vec::new();
    graph_reader::merge::merge(
        &[g.tile_a, g.tile_b],
        &reader,
        |_| true,
        |_| true,
        |p| paths.push(p.clone()),
    );
    let e = |k, fwd| g.spec.edge_id(k, fwd);
    let n = |x| g.spec.node_id(x);
    // a1 has three neighbours, a2 and b0 two: a1 -> a2 -> b0 -> b1 and back are merged
    let fwd = paths
        .iter()
        .find(|p| p.start == n(g.a1) && p.end == n(g.b1))
        .expect("forward chain");
    assert_eq!(
        fwd.edges.iter().copied().collect::<Vec<_>>(),
        vec![e(g.a1a2, true), e(g.a2b0, true), e(g.b0b1, true)]
    );
    let rev = paths
        .iter()
        .find(|p| p.start == n(g.b1) && p.end == n(g.a1))
        .expect("reverse chain");
    assert_eq!(
        rev.edges.iter().copied().collect::<Vec<_>>(),
        vec![e(g.b0b1, false), e(g.a2b0, false), e(g.a1a2, false)]
    );
    // every edge is on exactly one path
    let mut all: Vec<GraphId> = paths.iter().flat_map(|p| p.edges.iter().copied()).collect();
    all.sort_unstable();
    let mut expected: Vec<GraphId> = (0..g.spec.edges.len())
        .flat_map(|k| [e(k, true), e(k, false)])
        .collect();
    expected.sort_unstable();
    assert_eq!(all, expected);
    assert_eq!(paths.len(), 6);

    // a merge predicate that refuses a2 splits the chain there
    let mut paths = Vec::new();
    let blocked = e(g.a2b0, true);
    let tile_a = reader.get_graph_tile(g.tile_a).unwrap();
    let blocked_edge = *tile_a.directededge(blocked.id() as usize).unwrap();
    graph_reader::merge::merge(
        &[g.tile_a, g.tile_b],
        &reader,
        |de| *de != blocked_edge,
        |_| true,
        |p| paths.push(p.clone()),
    );
    assert!(paths.iter().all(|p| p.edges.len() <= 2));
    let mut all: Vec<GraphId> = paths.iter().flat_map(|p| p.edges.iter().copied()).collect();
    all.sort_unstable();
    assert_eq!(all, expected);

    // edges not allowed are left out
    let mut paths = Vec::new();
    graph_reader::merge::merge(
        &[g.tile_a, g.tile_b],
        &reader,
        |_| true,
        |de| de.length() != 2220,
        |p| paths.push(p.clone()),
    );
    assert!(
        paths
            .iter()
            .all(|p| !p.edges.contains(&e(g.a1a3, true)) && !p.edges.contains(&e(g.a1a3, false)))
    );
}

#[test]
fn edge_tracker_spans_tiles() {
    let g = two_tiles();
    let (f, reader) = reader_for(&g);
    let mut t = reader.create_edge_tracker(&[g.tile_a, g.tile_b]);
    let edges_a = u64::from(
        graph_reader::LimitedGraphReader::get_graph_tile(&reader, g.tile_a)
            .unwrap()
            .header()
            .directededgecount(),
    );
    assert_eq!(t.edges_in_tiles[&g.tile_a], 0);
    assert_eq!(t.edges_in_tiles[&g.tile_b], edges_a);
    let b_edge = GraphId::new(g.tile_b.tileid(), 2, 1);
    assert_eq!(t.get(&b_edge).unwrap(), Some(false));
    assert!(t.set(&b_edge).unwrap());
    assert_eq!(t.get(&b_edge).unwrap(), Some(true));
    drop(f);
}
