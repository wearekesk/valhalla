// Graph reachability — determines how far a vehicle can travel from an edge.
//
// Ported from `valhalla/loki/reach.h` + `src/loki/reach.cc`.
//
// Used during location correlation to filter candidates by whether they
// lead to a reachable destination. An edge with zero outbound reach
// (e.g., a dead-end road or destination-only street) may be deprioritised.
//
// This module depends on `thor::Dijkstras` (the pathfinding base class).
// Since thor is not yet ported, this is a stub that provides the interface.

use baldr::{DirectedEdge, GraphId};

/// Direction mask for reach queries.
pub const K_INBOUND: u8 = 1;
pub const K_OUTBOUND: u8 = 2;

/// Directed reach — how far a vehicle can travel in each direction from an edge.
///
/// Ported from `loki::directed_reach` (C++ bit-packed: 16-bit outbound + 16-bit inbound).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirectedReach {
    pub outbound: u16,
    pub inbound: u16,
}

/// Reach finder — computes graph reachability from a given edge.
///
/// Ported from `loki::Reach` which extends `thor::Dijkstras`.
///
/// The algorithm:
/// 1. Seed the expansion with the edge's end node (outbound) or start node (inbound).
/// 2. Do a simple BFS-like expansion, counting nodes visited.
/// 3. If the max reach limit is not met, fall back to an exact Dijkstra expansion.
///
/// Currently a stub — the full implementation requires `thor::Dijkstras`.
pub struct Reach {
    max_reach: u32,
    queue: std::collections::VecDeque<GraphId>,
    done: std::collections::HashSet<u64>,
    transitions: usize,
}

impl Reach {
    /// Create a new reach finder.
    pub fn new() -> Self {
        Self {
            max_reach: 0,
            queue: std::collections::VecDeque::new(),
            done: std::collections::HashSet::new(),
            transitions: 0,
        }
    }

    /// Compute reach for a given edge.
    ///
    /// # Arguments
    /// * `edge` — the directed edge to measure from
    /// * `edge_id` — GraphId of the edge
    /// * `max_reach` — maximum nodes to count
    /// * `direction` — K_INBOUND, K_OUTBOUND, or both
    ///
    /// # Returns
    /// Directed reach in both directions.
    pub fn compute(
        &mut self,
        edge: &DirectedEdge,
        edge_id: GraphId,
        max_reach: u32,
        direction: u8,
    ) -> DirectedReach {
        let mut reach = DirectedReach::default();

        if max_reach == 0 {
            return reach;
        }

        self.max_reach = max_reach;
        self.clear();

        // Stub: in the full implementation, this would:
        // 1. Seed the expansion with edge->endnode() for outbound, edge->begnode() for inbound
        // 2. Expand using Allowed() checks from the costing model
        // 3. Count nodes until queue is empty or max_reach is reached
        // 4. Fall back to exact Dijkstra expansion if conservative estimate didn't reach max_reach

        // Conservative estimate — always returns 0 until thor is ported.
        // This means location correlation will not filter by reach.
        reach.outbound = 0;
        reach.inbound = 0;

        reach
    }

    /// Clear internal state for a new computation.
    fn clear(&mut self) {
        self.queue.clear();
        self.done.clear();
        self.transitions = 0;
    }
}
