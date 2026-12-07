//! Port of `test/recover_shortcut.cc` (utrecht fixture), plus the same checks on a synthetic
//! level-1 graph with shortcuts.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

mod common;

use baldr::{DirectedEdge, GraphId, K_AUTO_ACCESS, RoadClass, TileHierarchy};
use common::{GraphSpec, config};
use graph_reader::{GraphReader, ShortcutRecovery};
use midgard::{Coord, PointLL};
use serde_json::json;

fn utrecht_config() -> config::Config {
    let dir_buf = std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data/utrecht_tiles");
    let dir = dir_buf.to_str().unwrap();
    config(
        json!({ "tile_dir": dir, "tile_extract": "", "traffic_extract": format!("{dir}/traffic.tar") }),
    )
}

fn recover(reader: &GraphReader, recovery: &ShortcutRecovery) -> (usize, usize) {
    let mut total = 0usize;
    let mut bad = 0usize;
    for level in TileHierarchy::levels() {
        // no shortcuts on level 2 and up
        if level.level > 1 {
            continue;
        }
        for tileid in reader.get_tile_set_level(level.level) {
            if reader.over_committed() {
                reader.trim();
            }
            let tile = reader.get_graph_tile(tileid).unwrap();
            for (j, edge) in tile.directed_edges().iter().enumerate() {
                // skip non-shortcuts and shortcuts we never traverse
                if !edge.is_shortcut()
                    || (edge.forwardaccess() & u32::from(K_AUTO_ACCESS) == 0
                        && edge.reverseaccess() & u32::from(K_AUTO_ACCESS) == 0)
                {
                    continue;
                }
                let mut shortcut_shape = tile.edgeinfo(edge).unwrap().shape().unwrap();
                if !edge.forward() {
                    shortcut_shape.reverse();
                }
                let mut shortcutid = tileid;
                shortcutid.set_id(j as u32);
                let edgeids = recovery.get(shortcutid, reader);
                if edgeids[0] == shortcutid {
                    bad += 1;
                    total += 1;
                    continue;
                }

                // the shape along the recovered edges
                let mut recovered_shape: Vec<PointLL> = Vec::new();
                for edgeid in edgeids {
                    let t = reader.get_graph_tile(edgeid).unwrap();
                    let de = t.directededge(edgeid.id() as usize).unwrap();
                    let mut de_shape = t.edgeinfo(de).unwrap().shape().unwrap();
                    if !de.forward() {
                        de_shape.reverse();
                    }
                    let skip = usize::from(!recovered_shape.is_empty());
                    recovered_shape.extend_from_slice(&de_shape[skip..]);
                }
                if shortcut_shape.len() != recovered_shape.len() {
                    bad += 1;
                    total += 1;
                    continue;
                }
                if shortcut_shape
                    .iter()
                    .zip(&recovered_shape)
                    .any(|(a, b)| !a.approximately_equal(b))
                {
                    bad += 1;
                }
                total += 1;
            }
        }
    }
    (bad, total)
}

fn recover_test(reader: &GraphReader, cache: bool) {
    let recovery = ShortcutRecovery::new(cache.then_some(reader));
    let (bad, total) = recover(reader, &recovery);
    assert!(total > 0);
    assert!(
        bad as f64 / total as f64 <= 0.001,
        "More than 0.1% is too much: {bad}/{total}"
    );
}

fn check_false_negatives(reader: &GraphReader) {
    for level in TileHierarchy::levels() {
        if level.level > 1 {
            continue;
        }
        for tile_id in reader.get_tile_set_level(level.level) {
            let tile = reader.get_graph_tile(tile_id).unwrap();
            let mut edge_id = tile_id;
            for i in 0..tile.header().directededgecount() {
                let directed_edge = tile.directededge(i as usize).unwrap();
                if directed_edge.is_shortcut() {
                    for edge_of_shortcut in reader.recover_shortcut(edge_id) {
                        // the shortcut an edge belongs to is always found, and is this one
                        let shortcut_id = reader.get_shortcut(edge_of_shortcut);
                        assert!(shortcut_id.is_valid());
                        let directed_shortcut =
                            reader.directededge(shortcut_id, &mut None).unwrap();
                        assert!(directed_shortcut.is_shortcut());
                        assert_eq!(shortcut_id, edge_id);
                    }
                }
                edge_id.increment();
            }
        }
    }
}

fn check_false_positives(reader: &GraphReader) {
    for level in TileHierarchy::levels() {
        if level.level > 1 {
            continue;
        }
        for tile_id in reader.get_tile_set_level(level.level) {
            let tile = reader.get_graph_tile(tile_id).unwrap();
            let mut edge_id = tile_id;
            for _ in 0..tile.header().directededgecount() {
                let shortcut_id = reader.get_shortcut(edge_id);
                if shortcut_id.is_valid() {
                    let directed_edge = reader.directededge(edge_id, &mut None).unwrap();
                    if directed_edge.is_shortcut() {
                        assert_eq!(shortcut_id, edge_id);
                    } else {
                        let directed_shortcut =
                            reader.directededge(shortcut_id, &mut None).unwrap();
                        assert!(directed_shortcut.is_shortcut());
                        assert!(reader.recover_shortcut(shortcut_id).contains(&edge_id));
                    }
                }
                edge_id.increment();
            }
        }
    }
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn recover_shortcut_test_recover_shortcut_edges_no_cache() {
    recover_test(&GraphReader::new(&utrecht_config()).unwrap(), false);
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn recover_shortcut_test_recover_shortcut_edges_cache() {
    recover_test(&GraphReader::new(&utrecht_config()).unwrap(), true);
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn get_shortcut_check_false_negatives() {
    check_false_negatives(&GraphReader::new(&utrecht_config()).unwrap());
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn get_shortcut_check_false_positives() {
    check_false_positives(&GraphReader::new(&utrecht_config()).unwrap());
}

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

/// A level-1 tile:
///
/// ```text
///   x0       x1                   y0       y1
///     \     /                       \     /
///       s0 ---- s1 ---- s2 ---- s3 --
///        \_____ shortcut _______/
/// ```
///
/// s0 and s3 are junctions, so s0 -> s3 and back are shortcuts over the three base edges.
struct ShortcutGraph {
    spec: GraphSpec,
    shortcut: usize,
    base: [usize; 3],
}

fn shortcut_graph() -> ShortcutGraph {
    let tile = common::tile_at(5.5, 52.5, 1);
    let mut spec = GraphSpec::default();
    let s0 = spec.node(tile, 5.50, 52.50);
    let s1 = spec.node(tile, 5.52, 52.50);
    let s2 = spec.node(tile, 5.54, 52.50);
    let s3 = spec.node(tile, 5.56, 52.50);
    let x0 = spec.node(tile, 5.49, 52.51);
    let x1 = spec.node(tile, 5.49, 52.49);
    let y0 = spec.node(tile, 5.57, 52.51);
    let y1 = spec.node(tile, 5.57, 52.49);
    // shortcuts are the first edges of their begin nodes
    let shortcut = spec.edge_with(s0, s3, 300, shortcut);
    // the base edges leaving s0 and s3 are superseded by the shortcut (local index 0)
    let b0 = spec.edge_with(s0, s1, 100, |de, fwd| {
        if fwd {
            first_superseded(de, fwd);
        } else {
            base(de, fwd);
        }
    });
    let b1 = spec.edge_with(s1, s2, 100, base);
    let b2 = spec.edge_with(s2, s3, 100, |de, fwd| {
        if fwd {
            base(de, fwd);
        } else {
            first_superseded(de, fwd);
        }
    });
    for (a, b) in [(s0, x0), (s0, x1), (s3, y0), (s3, y1)] {
        spec.edge_with(a, b, 100, base);
    }
    ShortcutGraph {
        spec,
        shortcut,
        base: [b0, b1, b2],
    }
}

fn shortcut_reader(cache: bool) -> (common::Fixture, GraphReader) {
    let g = shortcut_graph();
    let f = common::write_fixture(&g.spec);
    let reader = GraphReader::new(&config(json!({
        "tile_dir": f.tile_dir.to_str().unwrap(),
        "shortcut_caching": cache,
    })))
    .unwrap();
    (f, reader)
}

#[test]
fn synthetic_shortcuts_are_recovered() {
    let g = shortcut_graph();
    for cache in [false, true] {
        let (_f, reader) = shortcut_reader(cache);
        let sc = g.spec.edge_id(g.shortcut, true);
        let sc_rev = g.spec.edge_id(g.shortcut, false);
        assert!(reader.directededge(sc, &mut None).unwrap().is_shortcut());
        assert_eq!(sc.id(), 0);
        assert_eq!(
            reader.recover_shortcut(sc),
            g.base
                .iter()
                .map(|&k| g.spec.edge_id(k, true))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            reader.recover_shortcut(sc_rev),
            g.base
                .iter()
                .rev()
                .map(|&k| g.spec.edge_id(k, false))
                .collect::<Vec<_>>()
        );
        // not a shortcut: itself
        let plain = g.spec.edge_id(g.base[1], true);
        assert_eq!(reader.recover_shortcut(plain), vec![plain]);

        // every base edge resolves to its shortcut
        for &k in &g.base {
            assert_eq!(reader.get_shortcut(g.spec.edge_id(k, true)), sc, "{k}");
            assert_eq!(reader.get_shortcut(g.spec.edge_id(k, false)), sc_rev, "{k}");
        }
        assert_eq!(reader.get_shortcut(sc), sc);
        // side edges belong to no shortcut
        assert!(
            !reader
                .get_shortcut(g.spec.edge_id(g.base[2] + 1, true))
                .is_valid()
        );
        check_false_negatives(&reader);
        check_false_positives(&reader);
    }
}

#[test]
fn synthetic_shortcut_cache() {
    let g = shortcut_graph();
    let (_f, reader) = shortcut_reader(false);
    let recovery = ShortcutRecovery::new(Some(&reader));
    assert_eq!(recovery.len(), 2);
    assert_eq!(recovery.unrecovered(), 0);
    let sc = g.spec.edge_id(g.shortcut, true);
    assert_eq!(recovery.get(sc, &reader).len(), 3);
    assert!(ShortcutRecovery::new(None).is_empty());

    // no shortcuts on the local level
    let local = GraphId::new(0, 2, 0);
    assert!(!reader.get_shortcut(local).is_valid());
}

#[test]
fn shortcut_recovery_fails_on_length_mismatch() {
    let mut g = shortcut_graph();
    // a shortcut much longer than its edges
    g.spec.edges[g.shortcut].length = 900;
    let f = common::write_fixture(&g.spec);
    let reader = GraphReader::new(&common::dir_config(&f.tile_dir)).unwrap();
    let sc = g.spec.edge_id(g.shortcut, true);
    assert_eq!(reader.recover_shortcut(sc), vec![sc]);
    // and much shorter
    g.spec.edges[g.shortcut].length = 150;
    let f = common::write_fixture(&g.spec);
    let reader = GraphReader::new(&common::dir_config(&f.tile_dir)).unwrap();
    assert_eq!(reader.recover_shortcut(sc), vec![sc]);
}
