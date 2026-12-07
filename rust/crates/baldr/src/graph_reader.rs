//! Tile access interfaces shared by the reader implementations and their users.

use std::sync::Arc;

use crate::graph_id::GraphId;
use crate::graph_tile::GraphTile;

/// `graph_tile_ptr`: tiles are shared and immutable once loaded.
pub type GraphTilePtr = Arc<GraphTile>;

/// `baldr::LimitedGraphReader`: tile lookup only, as handed to costing.
pub trait LimitedGraphReader {
    /// The tile containing `graphid` (only its tile base is used), or `None` if it is absent.
    fn get_graph_tile(&self, graphid: GraphId) -> Option<GraphTilePtr>;
}
