//! `baldr::merge` (`valhalla/baldr/merge.h`, `src/baldr/merge.cc`): walks the graph and merges
//! chains of edges through nodes with exactly two neighbours into paths.

use baldr::edge_tracker::EdgeTracker;
use baldr::merge::{Path, Segment};
use baldr::{DirectedEdge, GraphId};

use crate::reader::GraphReader;

/// `detail::edge_collapser`.
pub struct EdgeCollapser<'a, M, A, F> {
    reader: &'a GraphReader,
    tracker: &'a mut EdgeTracker,
    edge_merge_pred: M,
    edge_allowed_pred: A,
    func: F,
}

impl<'a, M, A, F> EdgeCollapser<'a, M, A, F>
where
    M: Fn(&DirectedEdge) -> bool,
    A: Fn(&DirectedEdge) -> bool,
    F: FnMut(&Path),
{
    pub fn new(
        reader: &'a GraphReader,
        tracker: &'a mut EdgeTracker,
        edge_merge_pred: M,
        edge_allowed_pred: A,
        func: F,
    ) -> Self {
        Self {
            reader,
            tracker,
            edge_merge_pred,
            edge_allowed_pred,
            func,
        }
    }

    /// The outbound edges of `node_id` with their ids.
    fn edges(&self, node_id: GraphId) -> Vec<(DirectedEdge, GraphId)> {
        let Some(tile) = self.reader.get_graph_tile(node_id) else {
            return Vec::new();
        };
        let Ok(node) = tile.node(node_id.id() as usize) else {
            return Vec::new();
        };
        let start = node.edge_index();
        (start..start + node.edge_count())
            .filter_map(|idx| {
                let de = *tile.directededge(idx as usize).ok()?;
                Some((de, node_id.tile_base().offset(u64::from(idx))))
            })
            .collect()
    }

    fn tracked(&self, edge: GraphId) -> bool {
        self.tracker.get(&edge).ok().flatten().unwrap_or(false)
    }

    fn track(&mut self, edge: GraphId) {
        let _ = self.tracker.set(&edge);
    }

    /// `nodes_reachable_from`: the two nodes reachable from `node_id` when there are exactly
    /// two (through allowed edges, with no edge excluding the merge and no loop).
    pub fn nodes_reachable_from(&self, node_id: GraphId) -> Option<(GraphId, GraphId)> {
        self.reader.get_graph_tile(node_id)?;
        let mut first = GraphId::INVALID;
        let mut second = GraphId::INVALID;
        for (edge, _) in self.edges(node_id) {
            if !(self.edge_merge_pred)(&edge) {
                return None;
            }
            if !(self.edge_allowed_pred)(&edge) {
                continue;
            }
            if edge.endnode() == first || edge.endnode() == second {
                return None;
            }
            if first.is_valid() {
                if second.is_valid() {
                    // a third neighbour: a true junction
                    return None;
                }
                second = edge.endnode();
            } else {
                first = edge.endnode();
            }
        }
        (first.is_valid() && second.is_valid()).then_some((first, second))
    }

    /// `next_node_id`: given the previous node and the current one, the node after it.
    pub fn next_node_id(&self, last_node_id: GraphId, node_id: GraphId) -> GraphId {
        let Some((first, second)) = self.nodes_reachable_from(node_id) else {
            return GraphId::INVALID;
        };
        debug_assert!(first == last_node_id || second == last_node_id);
        if first == last_node_id { second } else { first }
    }

    /// `edge_between`: the allowed edge from `cur` to `next`, invalid if there is none.
    pub fn edge_between(&self, cur: GraphId, next: GraphId) -> GraphId {
        self.edges(cur)
            .into_iter()
            .find(|(edge, _)| edge.endnode() == next && (self.edge_allowed_pred)(edge))
            .map_or(GraphId::INVALID, |(_, id)| id)
    }

    /// `explore(node_id)`: builds the forward and reverse paths through `node_id` and hands both
    /// to the callback.
    pub fn explore(&mut self, node_id: GraphId) {
        let Some((n1, n2)) = self.nodes_reachable_from(node_id) else {
            return;
        };
        let e1 = self.edge_between(node_id, n1);
        if !e1.is_valid() || self.tracked(e1) {
            return;
        }
        let e2 = self.edge_between(node_id, n2);
        if !e2.is_valid() || self.tracked(e2) {
            return;
        }
        let mut forward = Path::from_node(node_id);
        let mut reverse = Path::from_node(node_id);
        // after a loop the second walk would produce overlapping edges
        let looped = self.explore_direction(node_id, n1, &mut forward, &mut reverse);
        if !looped {
            self.explore_direction(node_id, n2, &mut reverse, &mut forward);
        }
        (self.func)(&forward);
        (self.func)(&reverse);
    }

    /// Adds `prev -> cur` to `forward` and `cur -> prev` to `reverse`; false if either edge is
    /// missing.
    fn add_pair(
        &mut self,
        prev: GraphId,
        cur: GraphId,
        forward: &mut Path,
        reverse: &mut Path,
    ) -> bool {
        let e1 = self.edge_between(prev, cur);
        if !e1.is_valid() {
            return false;
        }
        forward.push_back(Segment::new(prev, e1, cur));
        self.track(e1);
        let e2 = self.edge_between(cur, prev);
        if !e2.is_valid() {
            return false;
        }
        reverse.push_front(Segment::new(cur, e2, prev));
        self.track(e2);
        true
    }

    /// `explore(prev, cur, forward, reverse)`: walks away from `prev` through `cur`; returns
    /// true when the walk comes back to where it started.
    pub fn explore_direction(
        &mut self,
        prev: GraphId,
        cur: GraphId,
        forward: &mut Path,
        reverse: &mut Path,
    ) -> bool {
        let original_node_id = prev;
        let (mut prev, mut cur) = (prev, cur);
        loop {
            if !self.add_pair(prev, cur, forward, reverse) {
                return false;
            }
            let maybe_next = self.next_node_id(prev, cur);
            if !maybe_next.is_valid() {
                return false;
            }
            prev = cur;
            cur = maybe_next;
            if cur == original_node_id {
                return self.add_pair(prev, cur, forward, reverse);
            }
        }
    }
}

/// `merge::merge`: calls `func` with every path of mergeable edges in `tiles`; each edge ends up
/// in exactly one path. `edge_merge_pred` false at a node prevents merging there,
/// `edge_allowed_pred` false keeps an edge off every path.
pub fn merge(
    tiles: &[GraphId],
    reader: &GraphReader,
    edge_merge_pred: impl Fn(&DirectedEdge) -> bool,
    edge_allowed_pred: impl Fn(&DirectedEdge) -> bool,
    mut func: impl FnMut(&Path),
) {
    let mut tracker = reader.create_edge_tracker(tiles);
    {
        let mut e = EdgeCollapser::new(
            reader,
            &mut tracker,
            &edge_merge_pred,
            &edge_allowed_pred,
            &mut func,
        );
        for &tile_id in tiles {
            let Some(tile) = reader.get_graph_tile(tile_id) else {
                continue;
            };
            let mut node_id = GraphId::new(tile_id.tileid(), tile_id.level(), 0);
            for _ in 0..tile.header().nodecount() {
                e.explore(node_id);
                node_id.increment();
            }
            if reader.over_committed() {
                reader.trim();
            }
        }
    }

    // the single edges that remain
    for &tile_id in tiles {
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        let mut edge_id = GraphId::new(tile_id.tileid(), tile_id.level(), 0);
        for edge in tile.directed_edges() {
            if !tracker.get(&edge_id).ok().flatten().unwrap_or(false) && edge_allowed_pred(edge) {
                // the start node is invalid when the end node's tile is missing (regional extract)
                let (start, end) = reader.get_directed_edge_nodes(&tile, edge);
                let p = Path::from_segment(Segment::new(start, edge_id, end));
                if p.start.is_valid() {
                    func(&p);
                }
            }
            edge_id.increment();
        }
        if reader.over_committed() {
            reader.trim();
        }
    }
}
