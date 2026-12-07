//! The graph-independent part of `valhalla/baldr/merge.h` / `src/baldr/merge.cc`: the `segment`
//! and `path` types. The `edge_collapser` and `merge()` walk need the graph reader and live with
//! it (tile-store agent).

use std::collections::VecDeque;

use crate::graph_id::GraphId;

/// A start node, end node and the edge between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub start: GraphId,
    pub edge: GraphId,
    pub end: GraphId,
}

impl Segment {
    #[must_use]
    pub fn new(start: GraphId, edge: GraphId, end: GraphId) -> Self {
        Self { start, edge, end }
    }

    #[must_use]
    pub fn start(&self) -> GraphId {
        self.start
    }

    #[must_use]
    pub fn end(&self) -> GraphId {
        self.end
    }

    #[must_use]
    pub fn edge(&self) -> GraphId {
        self.edge
    }
}

/// A start node, end node and the contiguous edges between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    pub start: GraphId,
    pub end: GraphId,
    pub edges: VecDeque<GraphId>,
}

impl Path {
    /// `path(segment)`
    #[must_use]
    pub fn from_segment(s: Segment) -> Self {
        let mut edges = VecDeque::new();
        edges.push_back(s.edge);
        Self {
            start: s.start,
            end: s.end,
            edges,
        }
    }

    /// `path(node_id)`: an empty path at a node.
    #[must_use]
    pub fn from_node(node_id: GraphId) -> Self {
        Self {
            start: node_id,
            end: node_id,
            edges: VecDeque::new(),
        }
    }

    /// Append a segment starting where the path ends.
    pub fn push_back(&mut self, s: Segment) {
        debug_assert_eq!(s.start, self.end);
        self.end = s.end;
        self.edges.push_back(s.edge);
    }

    /// Prepend a segment ending where the path starts.
    pub fn push_front(&mut self, s: Segment) {
        debug_assert_eq!(s.end, self.start);
        self.start = s.start;
        self.edges.push_front(s.edge);
    }
}
