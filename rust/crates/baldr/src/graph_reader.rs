//! Tile access interfaces shared by the reader implementations and their users.

use std::sync::Arc;

use crate::directed_edge::DirectedEdge;
use crate::graph_id::GraphId;
use crate::graph_tile::GraphTile;

/// `graph_tile_ptr`: tiles are shared and immutable once loaded.
pub type GraphTilePtr = Arc<GraphTile>;

/// A directed edge inside its tile, the `const DirectedEdge*` the C++ reader returns. It derefs to
/// the tile's own record, so the lookups keyed by the edge's address (`IsClosed`,
/// `trafficspeed`, `GetSpeed`) find it; a copied `DirectedEdge` would not.
#[derive(Clone)]
pub struct TileEdge {
    tile: GraphTilePtr,
    index: usize,
}

impl TileEdge {
    /// The edge at `index` of `tile`, `None` if out of range.
    #[must_use]
    pub fn new(tile: GraphTilePtr, index: usize) -> Option<Self> {
        (index < tile.directed_edges().len()).then_some(Self { tile, index })
    }

    /// The tile holding the edge.
    #[must_use]
    pub fn tile(&self) -> &GraphTilePtr {
        &self.tile
    }

    /// The edge's index within its tile.
    #[must_use]
    pub fn index(&self) -> usize {
        self.index
    }
}

impl std::ops::Deref for TileEdge {
    type Target = DirectedEdge;

    fn deref(&self) -> &DirectedEdge {
        &self.tile.directed_edges()[self.index]
    }
}

impl PartialEq for TileEdge {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl std::fmt::Debug for TileEdge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// `baldr::LimitedGraphReader`: tile lookup only, as handed to costing.
pub trait LimitedGraphReader {
    /// The tile containing `graphid` (only its tile base is used), or `None` if it is absent.
    fn get_graph_tile(&self, graphid: GraphId) -> Option<GraphTilePtr>;
}
