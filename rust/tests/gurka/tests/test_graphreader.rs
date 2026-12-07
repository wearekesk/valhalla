//! Port of `test/gurka/test_graphreader.cc`.

#![allow(clippy::too_many_lines, clippy::ref_option)]

use graph_reader::{GraphReader, GraphTilePtr};
use gurka::detail::map_to_coordinates;
use gurka::{buildtiles_with, find_edge_by_nodes, find_node};
use midgard::pointll::PointLL;

fn tile_id(tile: &Option<GraphTilePtr>) -> baldr::GraphId {
    tile.as_ref().expect("tile set").id()
}

#[test]
fn graph_reader_modify_tile_pointer_by_reference() {
    // 2km long way crosses a tile boundary at the prime meridian due to 1km offset from null island
    let ascii_map = "A------------------B";
    let ways = gurka::ways! { "AB" => {"highway" => "motorway", "name" => "81"} };
    let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(-0.01, -0.01));
    let incident_dir = test_utils::resolve("test/data/graphreader_tileboundary");
    let incident_log = format!("{incident_dir}/log");
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Vec::new(),
        "test/data/graphreader_tileboundary",
        [
            ("mjolnir.incident_dir", incident_dir.as_str()),
            ("mjolnir.incident_log", incident_log.as_str()),
        ],
    );

    // both sets of edges that cross the tile boundary from left to right and right to left
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let mut ltr = find_edge_by_nodes(&reader, &layout, "A", "B");
    let mut rtl = find_edge_by_nodes(&reader, &layout, "B", "A");
    let mut l = find_node(&reader, &layout, "A");
    let mut r = find_node(&reader, &layout, "B");

    // all methods that use/modify a reference to tile pointer with two calls for cache miss and hit
    for _ in 0..2 {
        let (edge_id, edge) = (ltr.0, ltr.1.clone());
        let (opp_edge_id, opp_edge) = (rtl.0, rtl.1.clone());
        let begin_node_id = l;
        let end_node_id = r;

        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_graph_tile_reuse(begin_node_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_opposing_edge_id(edge_id, &mut tile);
                assert_eq!(opp_edge_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            let (_, actual_op_edge) = reader.get_opposing_edge_with(edge_id, &mut tile);
            assert_eq!(opp_edge_id.tile_base(), tile_id(&tile));
            assert_eq!(Some(*opp_edge), actual_op_edge.as_deref().copied());
            reader.get_opposing_edge_id(edge_id, &mut tile);
            assert_eq!(opp_edge_id.tile_base(), tile_id(&tile));
            assert_eq!(Some(*opp_edge), actual_op_edge.as_deref().copied());
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_opposing_edge(edge_id, &mut tile);
                assert_eq!(opp_edge_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_opposing_edge_of(&edge, &mut tile);
                assert_eq!(opp_edge_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_end_node(&edge, &mut tile);
                assert_eq!(end_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_begin_node_id(&edge, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.are_edges_connected_forward(edge_id, opp_edge_id, &mut tile);
                assert_eq!(end_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.nodeinfo(begin_node_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.directededge(edge_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_directed_edge_nodes_by_id(edge_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.edge_endnode(edge_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.edge_startnode(edge_id, &mut tile);
                assert_eq!(end_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                let _ = reader.edgeinfo(edge_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_timezone(begin_node_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }
        {
            let mut tile = None;
            for _ in 0..2 {
                reader.get_incidents(begin_node_id, &mut tile);
                assert_eq!(begin_node_id.tile_base(), tile_id(&tile));
            }
        }

        // swap left and right
        std::mem::swap(&mut ltr, &mut rtl);
        std::mem::swap(&mut l, &mut r);
    }
}
