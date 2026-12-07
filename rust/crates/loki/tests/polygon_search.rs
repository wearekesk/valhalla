//! Synthetic-tile tests of `edges_in_rings` (`src/loki/polygon_search.cc`); upstream covers it
//! through gurka (`test_avoids.cc`).

mod common;

use std::collections::HashSet;

use baldr::{GraphId, K_ALL_ACCESS};
use graph_reader::GraphReader;
use loki::pbf::latlng;
use loki::polygon_search::edges_in_rings;
use midgard::PointLL;
use proto::{Levels, Options, Ring};

use common::{GraphSpec, TestCost};

/// A grid of 3x3 nodes 0.01 degrees apart around (5.1, 52.1).
fn grid() -> (GraphReader, Vec<PointLL>) {
    let mut nodes = Vec::new();
    for row in 0..3 {
        for col in 0..3 {
            nodes.push(PointLL::new(
                5.1 + f64::from(col) * 0.01,
                52.1 + f64::from(row) * 0.01,
            ));
        }
    }
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            if col < 2 {
                spec.road(i, i + 1, "");
            }
            if row < 2 {
                spec.road(i, i + 3, "");
            }
        }
    }
    (common::build(&spec), nodes)
}

fn ring(points: &[(f64, f64)]) -> Ring {
    Ring {
        coords: points
            .iter()
            .map(|(x, y)| latlng(&PointLL::new(*x, *y)))
            .collect(),
    }
}

fn options(rings: Vec<Ring>) -> Options {
    Options {
        exclude_polygons: rings,
        ..Default::default()
    }
}

fn run(reader: &GraphReader, options: &Options) -> Result<HashSet<GraphId>, errors::ValhallaError> {
    edges_in_rings(
        options,
        reader,
        &TestCost::ptr(u32::from(K_ALL_ACCESS)),
        1_000_000.0,
        1000,
    )
}

#[test]
fn polygon_search_crossing_ring() {
    let (reader, _) = grid();
    // a small box around the middle of the bottom left horizontal road
    let o = options(vec![ring(&[
        (5.104, 52.099),
        (5.106, 52.099),
        (5.106, 52.101),
        (5.104, 52.101),
    ])]);
    let edges = run(&reader, &o).unwrap();
    // both directions of that road
    assert_eq!(edges.len(), 2, "{edges:?}");
    let mut tile = None;
    for id in &edges {
        let e = GraphReader::directededge(&reader, *id, &mut tile).unwrap();
        assert!(e.length() > 600);
    }
}

#[test]
fn polygon_search_contained_edges() {
    let (reader, _) = grid();
    // everything of the grid is inside
    let o = options(vec![ring(&[
        (5.09, 52.09),
        (5.13, 52.09),
        (5.13, 52.13),
        (5.09, 52.13),
        (5.09, 52.09),
    ])]);
    let edges = run(&reader, &o).unwrap();
    assert_eq!(edges.len(), 24);
    // nothing of the grid is inside
    let o = options(vec![ring(&[
        (6.09, 52.09),
        (6.13, 52.09),
        (6.13, 52.13),
        (6.09, 52.13),
    ])]);
    assert!(run(&reader, &o).unwrap().is_empty());
}

#[test]
fn polygon_search_levels() {
    let (reader, _) = grid();
    let mut o = options(vec![ring(&[
        (5.104, 52.099),
        (5.106, 52.099),
        (5.106, 52.101),
        (5.104, 52.101),
    ])]);
    // the edges have no levels, so a level filter keeps them
    o.exclude_levels = vec![Levels { levels: vec![0.0] }];
    assert!(run(&reader, &o).unwrap().is_empty());
}

#[test]
fn polygon_search_limits() {
    let (reader, _) = grid();
    // bogus input is ignored
    assert!(run(&reader, &options(vec![])).unwrap().is_empty());
    assert!(
        run(&reader, &options(vec![Ring::default()]))
            .unwrap()
            .is_empty()
    );

    let o = options(vec![ring(&[(179.9, 0.0), (-179.9, 0.0), (-179.9, 1.0)])]);
    assert_eq!(run(&reader, &o).unwrap_err().code, 177);

    let o = options(vec![ring(&[
        (5.0, 52.0),
        (5.2, 52.0),
        (5.2, 52.2),
        (5.0, 52.2),
    ])]);
    let e = edges_in_rings(
        &o,
        &reader,
        &TestCost::ptr(u32::from(K_ALL_ACCESS)),
        10000.0,
        100,
    )
    .unwrap_err();
    assert_eq!(e.code, 167);
    assert!(e.message.ends_with(": 10000 meters"), "{}", e.message);

    let e =
        edges_in_rings(&o, &reader, &TestCost::ptr(u32::from(K_ALL_ACCESS)), 1e9, 4).unwrap_err();
    assert_eq!(e.code, 176);
    assert!(e.message.ends_with(": 4"), "{}", e.message);
}
