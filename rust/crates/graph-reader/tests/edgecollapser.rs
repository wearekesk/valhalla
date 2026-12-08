//! Port of `test/edgecollapser.cc`: `merge::merge` over hand built tiles. C++ puts the tiles
//! straight into the reader's cache; here they are written to a tile directory.

use std::collections::{BTreeSet, HashMap};

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graphconstants::NodeType;
use baldr::{
    DirectedEdge, GraphId, GraphTile, GraphTileHeader, K_ALL_ACCESS, NodeInfo, RoadClass,
    TileHierarchy,
};
use graph_reader::GraphReader;
use midgard::PointLL;

#[derive(Default)]
struct GraphTileBuilder {
    nodes: Vec<NodeInfo>,
    edges: Vec<DirectedEdge>,
    tiles: HashMap<GraphId, Vec<u8>>,
}

impl GraphTileBuilder {
    fn append_node(
        &mut self,
        base_ll: PointLL,
        lon: f32,
        lat: f32,
        edge_count: u32,
        first_edge: u32,
    ) {
        let mut node = NodeInfo::new(
            base_ll,
            PointLL::new(f64::from(lon), f64::from(lat)),
            u32::from(K_ALL_ACCESS),
            NodeType::StreetIntersection,
            false,
            true,
            false,
            false,
        );
        node.set_edge_count(edge_count);
        node.set_edge_index(first_edge).unwrap();
        self.nodes.push(node);
    }

    fn append_edge(&mut self, endnode: GraphId, length: u32) {
        let mut edge = DirectedEdge::default();
        edge.set_endnode(endnode);
        edge.set_length(f64::from(length)).unwrap();
        edge.set_forwardaccess(u32::from(K_ALL_ACCESS));
        edge.set_reverseaccess(u32::from(K_ALL_ACCESS));
        edge.set_classification(RoadClass::Residential);
        self.edges.push(edge);
    }

    fn commit_tile(&mut self, id: GraphId) {
        let nodes: &[u8] = bytemuck::cast_slice(&self.nodes);
        let edges: &[u8] = bytemuck::cast_slice(&self.edges);
        let size = std::mem::size_of::<GraphTileHeader>() + nodes.len() + edges.len();
        let mut header = GraphTileHeader::default();
        header.set_graphid(id);
        header.set_nodecount(u32::try_from(self.nodes.len()).unwrap());
        header.set_directededgecount(u32::try_from(self.edges.len()).unwrap());
        header.set_end_offset(u32::try_from(size).unwrap());
        let mut mem = Vec::with_capacity(size);
        mem.extend_from_slice(bytemuck::bytes_of(&header));
        mem.extend_from_slice(nodes);
        mem.extend_from_slice(edges);
        self.tiles.insert(id, mem);
        self.nodes.clear();
        self.edges.clear();
    }
}

/// `test_graph_reader`: a reader holding exactly `tiles`.
fn test_graph_reader(tiles: &HashMap<GraphId, Vec<u8>>) -> (tempfile::TempDir, GraphReader) {
    let dir = tempfile::tempdir().unwrap();
    for (id, mem) in tiles {
        let p = dir
            .path()
            .join(GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, mem).unwrap();
    }
    let conf =
        config::Config::from_value(serde_json::json!({ "tile_dir": dir.path().to_str().unwrap() }))
            .unwrap();
    let reader = GraphReader::new(&conf).unwrap();
    (dir, reader)
}

/// C++ `GraphId + uint64_t`: offsets the id within the tile.
fn plus(id: GraphId, i: u64) -> GraphId {
    id.offset(i)
}

/// Runs `merge::merge` over the tile and returns the number of paths; every edge of
/// `0..edge_count` must be on exactly one path.
fn merged_paths(base_id: GraphId, reader: &GraphReader, edge_count: u64) -> usize {
    let mut count = 0;
    let mut edges: BTreeSet<GraphId> = (0..edge_count).map(|i| plus(base_id, i)).collect();
    graph_reader::merge::merge(
        &[base_id],
        reader,
        |_| true,
        |_| true,
        |p| {
            count += 1;
            for id in &p.edges {
                assert!(
                    edges.remove(id),
                    "Edge not found - either invalid or duplicate!"
                );
            }
        },
    );
    assert!(edges.is_empty(), "Some edges left over!");
    count
}

#[test]
fn edge_collapser_test_collapse_edge_simple() {
    let base_id = TileHierarchy::get_graph_id(&PointLL::new(0.0, 0.0), 0);

    // simplest graph with a collapsible node:
    //
    //         /---(edge 0)-->\       /---(edge 1)-->\
    // (node 0)                (node 1)              (node 2)
    //         \<--(edge 2)---/       \<--(edge 3)---/
    let base_ll = PointLL::new(0.0, 0.0);
    let mut builder = GraphTileBuilder::default();
    builder.append_node(base_ll, 0.00, 0.0, 1, 0);
    builder.append_node(base_ll, 0.01, 0.0, 2, 1);
    builder.append_node(base_ll, 0.02, 0.0, 1, 3);

    builder.append_edge(plus(base_id, 1), 1113);
    builder.append_edge(plus(base_id, 2), 1113);
    builder.append_edge(plus(base_id, 0), 1113);
    builder.append_edge(plus(base_id, 1), 1113);

    builder.commit_tile(base_id);
    assert_eq!(builder.tiles.len(), 1);

    let (_dir, reader) = test_graph_reader(&builder.tiles);
    assert_eq!(
        merged_paths(base_id, &reader, 4),
        2,
        "Should have collapsed to 2 paths."
    );
}

#[test]
fn edge_collapser_test_collapse_edge_junction() {
    let base_id = TileHierarchy::get_graph_id(&PointLL::new(0.0, 0.0), 0);

    // simplest graph with a non-collapsible node:
    //
    //         /---(edge 0)-->\       /---(edge 1)-->\
    // (node 0)                (node 1)              (node 2)
    //         \<--(edge 2)---/  /  \ \<--(edge 4)---/
    //                          |   |
    //                 (edge 5) ^   v (edge 3)
    //                          |   |
    //                           \  /
    //                         (node 3)
    let base_ll = PointLL::new(0.0, 0.0);
    let mut builder = GraphTileBuilder::default();
    builder.append_node(base_ll, 0.00, 0.00, 1, 0);
    builder.append_node(base_ll, 0.01, 0.00, 3, 1);
    builder.append_node(base_ll, 0.02, 0.00, 1, 4);
    builder.append_node(base_ll, 0.00, 0.01, 1, 5);

    builder.append_edge(plus(base_id, 1), 1113);
    builder.append_edge(plus(base_id, 2), 1113);
    builder.append_edge(plus(base_id, 0), 1113);
    builder.append_edge(plus(base_id, 3), 1113);
    builder.append_edge(plus(base_id, 1), 1113);
    builder.append_edge(plus(base_id, 1), 1113);

    builder.commit_tile(base_id);
    assert_eq!(builder.tiles.len(), 1);

    let (_dir, reader) = test_graph_reader(&builder.tiles);
    assert_eq!(
        merged_paths(base_id, &reader, 6),
        6,
        "Should have not collapsed, leaving 6 original paths."
    );
}

#[test]
fn edge_collapser_test_collapse_edge_chain() {
    let base_id = TileHierarchy::get_graph_id(&PointLL::new(0.0, 0.0), 0);

    // graph with 3 collapsible edges, all chained together. (e.g: think of the
    // middle segment as a bridge).
    //
    //     /---(e0)-->\    /---(e1)-->\    /---(e3)-->\
    // (n0)            (n1)            (n2)            (n3)
    //     \<--(e2)---/    \<--(e4)---/    \<--(e5)---/
    let base_ll = PointLL::new(0.0, 0.0);
    let mut builder = GraphTileBuilder::default();
    builder.append_node(base_ll, 0.00, 0.0, 1, 0);
    builder.append_node(base_ll, 0.01, 0.0, 2, 1);
    builder.append_node(base_ll, 0.02, 0.0, 2, 3);
    builder.append_node(base_ll, 0.03, 0.0, 1, 5);

    builder.append_edge(plus(base_id, 1), 1113);
    builder.append_edge(plus(base_id, 2), 1113);
    builder.append_edge(plus(base_id, 0), 1113);
    builder.append_edge(plus(base_id, 3), 1113);
    builder.append_edge(plus(base_id, 1), 1113);
    builder.append_edge(plus(base_id, 2), 1113);

    builder.commit_tile(base_id);
    assert_eq!(builder.tiles.len(), 1);

    let (_dir, reader) = test_graph_reader(&builder.tiles);
    assert_eq!(
        merged_paths(base_id, &reader, 6),
        2,
        "Should have collapsed to 2 paths."
    );
}
