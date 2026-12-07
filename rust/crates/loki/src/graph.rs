//! The slice of `baldr::GraphReader` that loki uses.
//!
//! There is no Rust `GraphReader` yet, so loki is written against [`GraphAccess`]. Only
//! [`GraphAccess::get_graph_tile`] (from [`LimitedGraphReader`]) and
//! [`GraphAccess::get_tile_set`] must be implemented; every other method is a port of the
//! `src/baldr/graphreader.cc` / `graphreader.h` / `shortcut_recovery.h` helper of the same name
//! built on top of tile lookup.
//!
//! The C++ out-parameter `graph_tile_ptr& tile` is mirrored as `&mut Option<TilePtr>`: on
//! input it is a tile the caller already holds (reused when it is the right one), on output it
//! holds the tile of the returned object.

use std::collections::HashMap;
use std::sync::Arc;

use baldr::{DirectedEdge, GraphId, GraphTile, LimitedGraphReader, NodeInfo, TileHierarchy};

pub type TilePtr = Arc<GraphTile>;

/// `GraphReader::IncidentResult`.
#[derive(Debug, Clone)]
pub struct IncidentResult {
    pub tile: Arc<proto::IncidentsTile>,
    pub start_index: usize,
    pub end_index: usize,
}

/// `baldr::GraphReader` as seen by loki.
pub trait GraphAccess: LimitedGraphReader {
    /// `std::unordered_set<GraphId> GraphReader::GetTileSet() const`: every tile id (tile base)
    /// in the tileset, all levels. C++ iterates a hash set; implementations should return a
    /// deterministic order.
    fn get_tile_set(&self) -> Vec<GraphId>;

    /// `std::unordered_set<GraphId> GraphReader::GetTileSet(const uint8_t level) const`.
    fn get_tile_set_level(&self, level: u8) -> Vec<GraphId> {
        self.get_tile_set()
            .into_iter()
            .filter(|id| id.level() == u32::from(level))
            .collect()
    }

    /// `std::string GraphReader::GetTileSetLocation() const`: the extract or tile dir path.
    fn get_tile_set_location(&self) -> String {
        String::new()
    }

    /// `bool GraphReader::HasLiveTraffic()`.
    fn has_live_traffic(&self) -> bool {
        false
    }

    /// `IncidentResult GraphReader::GetIncidents(const GraphId& edge_id, graph_tile_ptr& tile)`:
    /// the incident tile of the edge's tile and the `[start, end)` range of its locations on
    /// the edge. Without incident tiles there are none.
    fn get_incidents(&self, _edge_id: GraphId) -> Option<IncidentResult> {
        None
    }

    /// `bool GraphReader::OverCommitted() const`.
    fn over_committed(&self) -> bool {
        false
    }

    /// `void GraphReader::Trim()`.
    fn trim(&self) {}

    /// `void GraphReader::ClearRetryableFailures()`.
    fn clear_retryable_failures(&self) {}

    /// `graph_tile_ptr& GetGraphTile(const GraphId& graphid, graph_tile_ptr& tile)`: reuses
    /// `tile` when it already is the tile of `graphid`; returns whether a tile is held.
    fn get_graph_tile_reuse(&self, graphid: GraphId, tile: &mut Option<TilePtr>) -> bool {
        let reuse = tile.as_ref().is_some_and(|t| t.id() == graphid.tile_base());
        if !reuse {
            *tile = self.get_graph_tile(graphid);
        }
        tile.is_some()
    }

    /// `const DirectedEdge* directededge(const GraphId& edgeid, graph_tile_ptr& tile)`.
    fn directededge(&self, edgeid: GraphId, tile: &mut Option<TilePtr>) -> Option<DirectedEdge> {
        if !self.get_graph_tile_reuse(edgeid, tile) {
            return None;
        }
        tile.as_ref()?
            .directededge(edgeid.id() as usize)
            .ok()
            .copied()
    }

    /// `const NodeInfo* nodeinfo(const GraphId& nodeid, graph_tile_ptr& tile)`.
    fn nodeinfo(&self, nodeid: GraphId, tile: &mut Option<TilePtr>) -> Option<NodeInfo> {
        if !self.get_graph_tile_reuse(nodeid, tile) {
            return None;
        }
        tile.as_ref()?.node(nodeid.id() as usize).ok().copied()
    }

    /// `GraphId GetOpposingEdgeId(const GraphId& edgeid, graph_tile_ptr& opp_tile)`.
    fn get_opposing_edge_id(&self, edgeid: GraphId, opp_tile: &mut Option<TilePtr>) -> GraphId {
        // If you cant get the tile you get an invalid id
        let mut tile = opp_tile.clone();
        if !self.get_graph_tile_reuse(edgeid, &mut tile) {
            return GraphId::INVALID;
        }
        let Some(directededge) = tile
            .as_ref()
            .and_then(|t| t.directededge(edgeid.id() as usize).ok().copied())
        else {
            return GraphId::INVALID;
        };
        // For now return an invalid Id if this is a transit edge
        if directededge.is_transit_line() {
            return GraphId::INVALID;
        }
        // If edge leaves the tile get the end node's tile
        let mut id = directededge.endnode();
        if !self.get_graph_tile_reuse(id, opp_tile) {
            return GraphId::INVALID;
        }
        let Some(node) = opp_tile
            .as_ref()
            .and_then(|t| t.node(id.id() as usize).ok().copied())
        else {
            return GraphId::INVALID;
        };
        id.set_id(node.edge_index() + directededge.opp_index());
        id
    }

    /// `GetOpposingEdgeId(const GraphId& edgeid, const DirectedEdge*& opp_edge, graph_tile_ptr&
    /// opp_tile)`: the id and a copy of the opposing edge.
    fn get_opposing_edge_with(
        &self,
        edgeid: GraphId,
        opp_tile: &mut Option<TilePtr>,
    ) -> (GraphId, Option<DirectedEdge>) {
        let opp_edgeid = self.get_opposing_edge_id(edgeid, opp_tile);
        if !opp_edgeid.is_valid() {
            return (opp_edgeid, None);
        }
        let opp_edge = opp_tile
            .as_ref()
            .and_then(|t| t.directededge(opp_edgeid.id() as usize).ok().copied());
        (opp_edgeid, opp_edge)
    }

    /// `const DirectedEdge* GetOpposingEdge(const GraphId& edgeid, graph_tile_ptr& opp_tile)`.
    fn get_opposing_edge(
        &self,
        edgeid: GraphId,
        opp_tile: &mut Option<TilePtr>,
    ) -> Option<DirectedEdge> {
        self.get_opposing_edge_with(edgeid, opp_tile).1
    }

    /// `const NodeInfo* GetEndNode(const DirectedEdge* edge, graph_tile_ptr& end_node_tile)`.
    fn get_end_node(
        &self,
        edge: &DirectedEdge,
        end_node_tile: &mut Option<TilePtr>,
    ) -> Option<NodeInfo> {
        self.nodeinfo(edge.endnode(), end_node_tile)
    }

    /// `GraphId GetBeginNodeId(const DirectedEdge* edge, graph_tile_ptr& begin_node_tile)`.
    fn get_begin_node_id(
        &self,
        edge: &DirectedEdge,
        begin_node_tile: &mut Option<TilePtr>,
    ) -> GraphId {
        // grab the end node maybe in an adjacent tile
        let mut maybe_other_tile = begin_node_tile.clone();
        let Some(node) = self.nodeinfo(edge.endnode(), &mut maybe_other_tile) else {
            return GraphId::INVALID;
        };
        // grab the opp edge also could be in this adjacent tile
        let Some(opp_edge) = maybe_other_tile.as_ref().and_then(|t| {
            t.directededge((node.edge_index() + edge.opp_index()) as usize)
                .ok()
                .copied()
        }) else {
            return GraphId::INVALID;
        };
        // grab the end node of the opp_edge, it should be in the original tile
        self.get_graph_tile_reuse(opp_edge.endnode(), begin_node_tile);
        opp_edge.endnode()
    }

    /// `GraphId edge_startnode(const GraphId& edgeid, graph_tile_ptr& tile)`.
    fn edge_startnode(&self, edgeid: GraphId, tile: &mut Option<TilePtr>) -> GraphId {
        let opp_edgeid = self.get_opposing_edge_id(edgeid, tile);
        if opp_edgeid.is_valid()
            && let Some(de) = self.directededge(opp_edgeid, tile)
        {
            return de.endnode();
        }
        GraphId::INVALID
    }

    /// `reader.edgeinfo(edgeid).GetNames()`. C++ throws when the edge cannot be found.
    fn edgeinfo_names(&self, edgeid: GraphId) -> Result<Vec<String>, String> {
        let mut tile = None;
        let edge = self
            .directededge(edgeid, &mut tile)
            .ok_or_else(|| format!("Cannot find edgeinfo for edge: {edgeid}"))?;
        let tile = tile.ok_or_else(|| format!("Cannot find edgeinfo for edge: {edgeid}"))?;
        tile.edgeinfo(&edge)
            .and_then(|ei| ei.get_names())
            .map_err(|e| e.to_string())
    }

    /// `GraphId GraphReader::GetShortcut(const GraphId& id)`: the shortcut superseding `id`.
    fn get_shortcut(&self, id: GraphId) -> GraphId {
        // No shortcuts on the local level or transit level.
        let local_level = TileHierarchy::levels().last().map_or(2, |l| l.level);
        if id.level() >= u32::from(local_level) {
            return GraphId::INVALID;
        }
        // If this edge is a shortcut return this edge Id
        let Some(mut tile) = self.get_graph_tile(id) else {
            return GraphId::INVALID;
        };
        let Ok(directededge) = tile.directededge(id.id() as usize) else {
            return GraphId::INVALID;
        };
        if directededge.is_shortcut() {
            return id;
        }

        // Walk backwards along the opposing directed edge until a shortcut beginning is found or
        // to get the continuing edge until a node that starts the shortcut is found or there are
        // 2 or more other regular edges at the node. Edges are identified by their GraphId where
        // the C++ compares pointers.
        let mut edgeid = id;
        let mut node: Option<NodeInfo> = None;
        let mut opp_tile = None;
        let first_id = self.get_opposing_edge_id(id, &mut opp_tile);
        let first_de = if first_id.is_valid() {
            opp_tile
                .as_ref()
                .and_then(|t| t.directededge(first_id.id() as usize).ok().copied())
        } else {
            None
        };
        let first = first_de.map(|de| (first_id, de));
        loop {
            let mut shortcut_at_node = false;
            let cont: Option<(GraphId, DirectedEdge)> = if let Some(n) = node {
                let c = continuing_edge(&tile, edgeid, &n, &mut shortcut_at_node);
                if c.is_some() && c.map(|x| x.0) == first.map(|x| x.0) {
                    break;
                }
                c
            } else {
                first
            };
            let Some((_, cont_de)) = cont else {
                break;
            };

            // Get the end node and end node tile
            let endnode = cont_de.endnode();
            if cont_de.leaves_tile() {
                match self.get_graph_tile(endnode.tile_base()) {
                    Some(t) => tile = t,
                    None => break,
                }
            }
            let Ok(n) = tile.node(endnode.id() as usize).copied() else {
                break;
            };
            node = Some(n);

            // Get the opposing edge Id and its directed edge
            let idx = n.edge_index() + cont_de.opp_index();
            edgeid = GraphId::new(endnode.tileid(), endnode.level(), idx);
            let Ok(de) = tile.directededge(idx as usize).copied() else {
                break;
            };

            // If this edge is itself not the beginning of a shortcut, but we encountered another
            // shortcut it means we must have started the traversal outside a shortcuts internal
            // edges
            if de.superseded() == 0 && shortcut_at_node {
                break;
            }
            if de.superseded() != 0 {
                // Get the shortcut edge Id that supersedes this edge
                let idx = n.edge_index() + de.superseded_idx() - 1;
                return GraphId::new(endnode.tileid(), endnode.level(), idx);
            }
        }
        GraphId::INVALID
    }

    /// `std::vector<GraphId> GraphReader::RecoverShortcut(const GraphId& shortcutid)` with the
    /// recovery done on the fly (`shortcut_recovery_t::recover_shortcut`).
    fn recover_shortcut(&self, shortcut_id: GraphId) -> Vec<GraphId> {
        recover_shortcut(self, shortcut_id)
    }
}

/// The continuing edge lambda of `GetShortcut`: `None` when there is not exactly one.
fn continuing_edge(
    tile: &GraphTile,
    edgeid: GraphId,
    nodeinfo: &NodeInfo,
    shortcut_at_node: &mut bool,
) -> Option<(GraphId, DirectedEdge)> {
    let mut idx = nodeinfo.edge_index();
    let mut found: Option<(GraphId, DirectedEdge)> = None;
    let mut multiple = false;
    *shortcut_at_node = false;
    for _ in 0..nodeinfo.edge_count() {
        let Ok(de) = tile.directededge(idx as usize).copied() else {
            break;
        };
        *shortcut_at_node = *shortcut_at_node || de.is_shortcut();
        if idx == edgeid.id() || !de.can_form_shortcut() {
            idx += 1;
            continue;
        }
        if found.is_some() {
            multiple = true;
            idx += 1;
            continue;
        }
        let mut id = tile.id();
        id.set_id(idx);
        found = Some((id, de));
        idx += 1;
    }
    if multiple { None } else { found }
}

/// `shortcut_recovery_t::recover_shortcut`.
pub fn recover_shortcut<R: GraphAccess + ?Sized>(reader: &R, shortcut_id: GraphId) -> Vec<GraphId> {
    // grab the shortcut edge
    let Some(mut tile) = reader.get_graph_tile(shortcut_id) else {
        return vec![shortcut_id];
    };
    let Ok(shortcut) = tile.directededge(shortcut_id.id() as usize).copied() else {
        return vec![shortcut_id];
    };
    // bail if this isnt a shortcut
    if !shortcut.is_shortcut() {
        return vec![shortcut_id];
    }

    // loop over the edges leaving its begin node and find the superseded edge
    let mut begin_node = reader.edge_startnode(shortcut_id, &mut None);
    if !begin_node.is_valid() {
        return vec![shortcut_id];
    }
    let mut edges = Vec::new();
    if let Ok(node) = tile.node(begin_node.id() as usize) {
        let start = node.edge_index();
        for i in 0..node.edge_count() {
            let Ok(de) = tile.directededge((start + i) as usize) else {
                break;
            };
            if shortcut.shortcut() & de.superseded() != 0 {
                let mut id = tile.id();
                id.set_id(start + i);
                edges.push(id);
                break;
            }
        }
    }
    // bail if we couldnt find it
    let Some(&first) = edges.last() else {
        return vec![shortcut_id];
    };

    // seed the edge walking with the first edge
    let Ok(mut current_edge) = tile.directededge(first.id() as usize).copied() else {
        return vec![shortcut_id];
    };
    let mut accumulated_length: u32 = current_edge.length();

    // walk edges until we find the same ending node as the shortcut
    let mut edge_count: u32 = 1;
    let mut roundoff_error: u32 = 1;
    while current_edge.endnode() != shortcut.endnode() {
        // get the node at the end of the last edge we added
        let mut maybe_tile = Some(tile.clone());
        let Some(node) = reader.get_end_node(&current_edge, &mut maybe_tile) else {
            return vec![shortcut_id];
        };
        let Some(t) = maybe_tile else {
            return vec![shortcut_id];
        };
        tile = t;
        let node_index = current_edge.endnode().id();

        // check the edges leaving this node to see if we can find the one that is part of the
        // shortcut
        let mut found = None;
        for i in 0..node.edge_count() {
            let idx = node.edge_index() + i;
            let Ok(edge) = tile.directededge(idx as usize) else {
                break;
            };
            if begin_node != edge.endnode()
                && !edge.is_shortcut()
                && edge.forwardaccess() == shortcut.forwardaccess()
                && edge.reverseaccess() == shortcut.reverseaccess()
                && edge.sign() == shortcut.sign()
                && edge.use_type() == shortcut.use_type()
                && edge.classification() == shortcut.classification()
                && edge.roundabout() == shortcut.roundabout()
                && edge.link() == shortcut.link()
                && edge.toll() == shortcut.toll()
                && edge.destonly() == shortcut.destonly()
                && edge.destonly_hgv() == shortcut.destonly_hgv()
                && edge.unpaved() == shortcut.unpaved()
                && edge.surface() == shortcut.surface()
                && edge.use_type() != baldr::Use::Construction
            {
                let mut id = tile.id();
                id.set_id(idx);
                edges.push(id);
                found = Some(*edge);
                begin_node = tile.id();
                begin_node.set_id(node_index);
                accumulated_length += edge.length();
                break;
            }
        }

        // if we didnt add an edge or we went over the length we failed
        edge_count += 1;
        roundoff_error = (f64::from(edge_count) * 0.5).round() as u32 + 1;
        match found {
            Some(e) if accumulated_length <= shortcut.length() + roundoff_error => current_edge = e,
            _ => return vec![shortcut_id],
        }
    }

    // we somehow got to the end via a shorter path
    if accumulated_length < shortcut.length().wrapping_sub(roundoff_error) {
        return vec![shortcut_id];
    }
    edges
}

/// An in-memory [`GraphAccess`] over a map of tiles, for tests and small tools.
#[derive(Debug, Default, Clone)]
pub struct TileMapReader {
    pub tiles: HashMap<GraphId, TilePtr>,
}

impl TileMapReader {
    pub fn new(tiles: impl IntoIterator<Item = GraphTile>) -> Self {
        Self {
            tiles: tiles
                .into_iter()
                .map(|t| (t.id().tile_base(), Arc::new(t)))
                .collect(),
        }
    }
}

impl LimitedGraphReader for TileMapReader {
    fn get_graph_tile(&self, graphid: GraphId) -> Option<TilePtr> {
        if !graphid.is_valid() {
            return None;
        }
        self.tiles.get(&graphid.tile_base()).cloned()
    }
}

impl GraphAccess for TileMapReader {
    fn get_tile_set(&self) -> Vec<GraphId> {
        let mut ids: Vec<GraphId> = self.tiles.keys().copied().collect();
        ids.sort_by(GraphId::cache_cmp);
        ids
    }
}
