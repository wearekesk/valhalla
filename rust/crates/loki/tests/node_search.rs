//! Port of `test/node_search.cc`: a 100x100 grid over (0,0)-(0.5,0.5), both directions of every
//! edge, binned without bounding circles.

#![allow(
    clippy::similar_names,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

mod common;

use std::sync::OnceLock;

use graph_reader::GraphReader;
use loki::node_search::nodes_in_bbox;
use midgard::{AABB2, PointLL};

use common::{EdgeSpec, GraphSpec};

fn make_tile() -> &'static GraphReader {
    static READER: OnceLock<GraphReader> = OnceLock::new();
    READER.get_or_init(|| {
        let mut spec = GraphSpec::default();
        let rows = 100u32;
        let cols = 100u32;
        let (minx, miny, maxx, maxy) = (0.0f64, 0.0f64, 0.5f64, 0.5f64);
        let row_stride = ((maxy - miny) / f64::from(rows - 1)) as f32;
        let col_stride = ((maxx - minx) / f64::from(cols - 1)) as f32;
        for row in 0..rows {
            for col in 0..cols {
                spec.nodes.push(PointLL::new(
                    minx + f64::from(col_stride * col as f32),
                    miny + f64::from(row_stride * row as f32),
                ));
            }
        }
        // add horizontal edges
        for row in 0..rows {
            for col in 1..cols {
                let index = (row * cols + col - 1) as usize;
                spec.edges.push(EdgeSpec::new(index, index + 1));
                spec.edges.push(EdgeSpec::new(index + 1, index));
            }
        }
        // add vertical edges
        for row in 1..rows {
            for col in 0..cols {
                let index = ((row - 1) * cols + col) as usize;
                spec.edges.push(EdgeSpec::new(index, index + cols as usize));
                spec.edges.push(EdgeSpec::new(index + cols as usize, index));
            }
        }
        common::build(&spec)
    })
}

#[test]
fn search_test_single_node() {
    let reader = make_tile();
    // this should only find the node a 0,0
    let bbox = AABB2::new(-0.0025, -0.0025, 0.0025, 0.0025);
    let nodes = nodes_in_bbox(&bbox, reader);
    assert_eq!(nodes.len(), 1, "Expecting to find one node");
}

#[test]
fn search_test_small_node_block() {
    let reader = make_tile();
    // this should find the four nodes which form a square at the lower left of the grid. note
    // that the definition of AABB2::Contains would exclude nodes which lie on the right or top
    // boundaries.
    let bbox = AABB2::new(0.0, 0.0, 0.0051, 0.0051);
    let nodes = nodes_in_bbox(&bbox, reader);
    assert_eq!(nodes.len(), 4, "Expecting to find four nodes");
}

#[test]
fn search_test_node_at_tile_boundary() {
    let reader = make_tile();
    // this should find node which is at the tile boundary
    let bbox = AABB2::new(0.0, 0.250, 0.001, 0.253);
    let nodes = nodes_in_bbox(&bbox, reader);
    assert_eq!(nodes.len(), 1, "Expecting to find one node");
}

#[test]
fn search_test_opposite_in_another_tile() {
    // the start node of a "tweener" edge whose end node is in another tile is found through the
    // end node's tile, at the top right corner of the grid of tiles
    let reader = make_tile();
    let bbox = AABB2::new(0.5, 0.5, 0.51, 0.51);
    let nodes = nodes_in_bbox(&bbox, reader);
    assert_eq!(nodes.len(), 1, "Expecting to find one node");
}
