//! Port of `valhalla/loki/reach.h` and `src/loki/reach.cc`: how many nodes can be reached from
//! (outbound) and can reach (inbound) an edge, up to a limit.

use midgard::fast_hash::FastHashMap;

use baldr::{DirectedEdge, GraphId, GraphTile};
use proto::{Correlation, Location, PathEdge};
use sif::CostPtr;
use sif::dynamic_cost::{
    K_DISALLOW_CLOSURE, K_DISALLOW_END_RESTRICTION, K_DISALLOW_SHORTCUT,
    K_DISALLOW_SIMPLE_RESTRICTION, K_DISALLOW_START_RESTRICTION,
};

use crate::pbf::latlng;
use graph_reader::{GraphReader, GraphTilePtr};

pub const K_INBOUND: u8 = 1;
pub const K_OUTBOUND: u8 = 2;

/// `directed_reach`: two 16 bit bitfields, assignments truncate.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DirectedReach {
    pub outbound: u16,
    pub inbound: u16,
}

impl DirectedReach {
    /// Brace initialization `{outbound, inbound}` of the bitfields.
    pub fn new(outbound: u32, inbound: u32) -> Self {
        Self {
            outbound: outbound as u16,
            inbound: inbound as u16,
        }
    }
}

/// `ankerl::unordered_dense::set<uint64_t>`: values live in insertion order in a vector and
/// erasing swaps the last value into the hole, which decides the order `Reach` expands in.
#[derive(Debug, Default, Clone)]
pub struct DenseSet {
    values: Vec<u64>,
    index: FastHashMap<u64, usize>,
}

impl DenseSet {
    pub fn insert(&mut self, v: u64) -> bool {
        if self.index.contains_key(&v) {
            return false;
        }
        self.index.insert(v, self.values.len());
        self.values.push(v);
        true
    }

    pub fn contains(&self, v: u64) -> bool {
        self.index.contains_key(&v)
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn first(&self) -> Option<u64> {
        self.values.first().copied()
    }

    /// `erase(begin())`.
    pub fn erase_first(&mut self) {
        if self.values.is_empty() {
            return;
        }
        let removed = self.values.swap_remove(0);
        self.index.remove(&removed);
        if let Some(&moved) = self.values.first() {
            self.index.insert(moved, 0);
        }
    }

    pub fn clear(&mut self) {
        self.values.clear();
        self.index.clear();
    }

    pub fn reserve(&mut self, n: usize) {
        self.values.reserve(n);
        self.index.reserve(n);
    }
}

/// The hooks `thor::Dijkstras` calls back into while `Reach` drives it.
pub trait ReachVisitor {
    /// `ExpandingNode`: the node at index `node_index` of `tile` is expanded from.
    fn expanding_node(&mut self, tile: &GraphTile, node_index: u32);
    /// `ShouldExpand`: false stops the expansion.
    fn should_expand(&self) -> bool;
    /// `GetExpansionHints`: `(bucket_count, edge_label_reservation)`.
    fn expansion_hints(&self) -> (u32, u32);
}

/// `thor::Dijkstras::Compute<forward|reverse>` as used by `Reach::exact`. thor (Wave 3)
/// implements it; without it `Reach` only does its conservative expansion.
pub trait ReachExpansion: Send {
    /// Expands from `locations` (one fake location correlated to the edge) in the forward or
    /// reverse direction with the given costing, reporting to `visitor`. Clears its own state
    /// first (`Dijkstras::Clear`).
    fn compute(
        &mut self,
        locations: &[Location],
        reader: &GraphReader,
        costing: &CostPtr,
        forward: bool,
        visitor: &mut dyn ReachVisitor,
    );
}

/// `loki::Reach`.
pub struct Reach {
    locations: Vec<Location>,
    queue: DenseSet,
    done: DenseSet,
    max_reach: u32,
    transitions: usize,
    exact_expansion: Option<Box<dyn ReachExpansion>>,
}

impl Default for Reach {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Reach {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reach")
            .field("max_reach", &self.max_reach)
            .finish_non_exhaustive()
    }
}

impl ReachVisitor for Reach {
    fn expanding_node(&mut self, tile: &GraphTile, node_index: u32) {
        // compute the nodes id
        let mut node_id = tile.header().graphid();
        node_id.set_id(node_index);
        // mark the node and if its a new one then mark its doppelganger on the other levels
        if self.done.insert(node_id.value)
            && let Ok(node) = tile.node(node_index as usize)
            && let Ok(transitions) = tile.node_transitions(node)
        {
            for trans in transitions {
                self.done.insert(trans.endnode().value);
                self.transitions += 1;
            }
        }
    }

    fn should_expand(&self) -> bool {
        self.done.len().wrapping_sub(self.transitions) < self.max_reach as usize
    }

    fn expansion_hints(&self) -> (u32, u32) {
        (self.max_reach * 50, self.max_reach * 10)
    }
}

impl Reach {
    pub fn new() -> Self {
        // Mock up the Location struct with the important stuff missing
        let path_edge = PathEdge {
            distance: 0.0,
            begin_node: false,
            end_node: false,
            ..Default::default()
        };
        let location = Location {
            correlation: Some(Correlation {
                edges: vec![path_edge],
                ..Default::default()
            }),
            ..Default::default()
        };
        Self {
            locations: vec![location],
            queue: DenseSet::default(),
            done: DenseSet::default(),
            max_reach: 0,
            transitions: 0,
            exact_expansion: None,
        }
    }

    /// Installs the exact expansion (`thor::Dijkstras`).
    #[must_use]
    pub fn with_exact_expansion(mut self, expansion: Box<dyn ReachExpansion>) -> Self {
        self.exact_expansion = Some(expansion);
        self
    }

    pub fn set_exact_expansion(&mut self, expansion: Option<Box<dyn ReachExpansion>>) {
        self.exact_expansion = expansion;
    }

    fn clear(&mut self) {
        self.queue.clear();
        self.queue.reserve(self.max_reach as usize);
        self.done.clear();
        self.done.reserve(self.max_reach as usize);
        self.transitions = 0;
    }

    fn enqueue(
        &mut self,
        node_id: GraphId,
        reader: &GraphReader,
        costing: &CostPtr,
        tile: &mut Option<GraphTilePtr>,
    ) {
        // skip nodes which are done or invalid
        if !node_id.is_valid() || self.done.contains(node_id.value) {
            return;
        }
        // if the node isnt accessible bail
        if !reader.get_graph_tile_reuse(node_id, tile) {
            return;
        }
        let Some(t) = tile.as_ref() else {
            return;
        };
        let Ok(node) = t.node(node_id.id() as usize) else {
            return;
        };
        if !costing.allowed_node(node) {
            return;
        }
        // otherwise we enqueue it
        self.queue.insert(node_id.value);
        // and we enqueue it on the other levels
        if let Ok(transitions) = t.node_transitions(node) {
            for transition in transitions {
                // skip nodes which are done already
                if self.done.contains(transition.endnode().value) {
                    continue;
                }
                self.queue.insert(transition.endnode().value);
                // and we remember how many duplicates we enqueued
                self.transitions += 1;
            }
        }
    }

    // size_t arithmetic: re-enqueuing an already queued transition end node still counts as a
    // transition, so the subtraction can wrap
    fn count(&self) -> usize {
        (self.queue.len() + self.done.len()).wrapping_sub(self.transitions)
    }

    /// `operator()`: the in and outbound reach of `edge`, at most `max_reach`.
    pub fn reach(
        &mut self,
        edge: &DirectedEdge,
        edge_id: GraphId,
        max_reach: u32,
        reader: &GraphReader,
        costing: &CostPtr,
        direction: u8,
    ) -> DirectedReach {
        // no reach is needed
        let mut reach = DirectedReach::default();
        if max_reach == 0 {
            return reach;
        }
        self.max_reach = max_reach;

        // conservative estimates of forward and reverse reach
        let forward_disallow_mask = K_DISALLOW_END_RESTRICTION
            | K_DISALLOW_SIMPLE_RESTRICTION
            | K_DISALLOW_CLOSURE
            | K_DISALLOW_SHORTCUT;
        let reverse_disallow_mask = K_DISALLOW_START_RESTRICTION
            | K_DISALLOW_SIMPLE_RESTRICTION
            | K_DISALLOW_CLOSURE
            | K_DISALLOW_SHORTCUT;

        // seed the expansion with a place to start expanding from
        self.clear();
        let start_tile = reader.get_graph_tile(edge_id);
        let mut tile = start_tile.clone();
        if let Some(t) = &tile
            && costing.allowed_edge(
                edge,
                t,
                edge_id,
                K_DISALLOW_SIMPLE_RESTRICTION | K_DISALLOW_SHORTCUT,
            )
        {
            self.enqueue(edge.endnode(), reader, costing, &mut tile);
        }

        // get outbound reach by doing a simple forward expansion until you either hit the
        // max_reach or you can no longer expand
        while direction & K_OUTBOUND != 0
            && self.count() < max_reach as usize
            && !self.queue.is_empty()
        {
            // increase the reach and get the nodes id
            let Some(first) = self.queue.first() else {
                break;
            };
            self.done.insert(first);
            let node_id = GraphId::from_value(first);
            // pop the node from the queue
            self.queue.erase_first();
            // expand from the node
            if !reader.get_graph_tile_reuse(node_id, &mut tile) {
                continue;
            }
            let Some(t) = tile.clone() else {
                continue;
            };
            let Ok(node) = t.node(node_id.id() as usize).copied() else {
                continue;
            };
            let mut out_edge_id =
                GraphId::new(node_id.tileid(), node_id.level(), node.edge_index());
            let Ok(edges) = t.node_edges(node_id.id() as usize) else {
                continue;
            };
            for out_edge in edges {
                let out_id = out_edge_id;
                out_edge_id.increment();
                // if this edge is traversable we enqueue its end node
                if costing.allowed_edge(out_edge, &t, out_id, forward_disallow_mask) {
                    self.enqueue(out_edge.endnode(), reader, costing, &mut tile);
                }
            }
        }
        // settled nodes + will be settled nodes - duplicated transitions nodes
        reach.outbound = (self.count() as u32).min(max_reach) as u16;

        // seed the expansion with a place to start expanding from, tile may have changed
        self.clear();
        tile.clone_from(&start_tile);
        if let Some(t) = &tile
            && costing.allowed_edge(edge, t, edge_id, K_DISALLOW_SHORTCUT)
        {
            let begin = reader.get_begin_node_id(edge, &mut tile);
            self.enqueue(begin, reader, costing, &mut tile);
        }

        // get inbound reach by doing a simple reverse expansion until you either hit the
        // max_reach or you can no longer expand
        while direction & K_INBOUND != 0
            && self.count() < max_reach as usize
            && !self.queue.is_empty()
        {
            let Some(first) = self.queue.first() else {
                break;
            };
            self.done.insert(first);
            let node_id = GraphId::from_value(first);
            self.queue.erase_first();
            if !reader.get_graph_tile_reuse(node_id, &mut tile) {
                continue;
            }
            let Some(node_tile) = tile.clone() else {
                continue;
            };
            let Ok(node) = node_tile.node(node_id.id() as usize).copied() else {
                continue;
            };
            let mut in_edge_id = GraphId::new(node_id.tileid(), node_id.level(), node.edge_index());
            let Ok(edges) = node_tile.node_edges(node_id.id() as usize) else {
                continue;
            };
            for in_edge in edges {
                // get the opposing edge
                let (opp_edge_id, opp_edge) = reader.get_opposing_edge_with(in_edge_id, &mut tile);
                in_edge_id.increment();
                let Some(opp_edge) = opp_edge else {
                    continue;
                };
                // if this opposing edge is traversable we enqueue its begin node
                let allowed = tile.as_ref().is_some_and(|t| {
                    costing.allowed_edge(&opp_edge, t, opp_edge_id, reverse_disallow_mask)
                });
                if allowed {
                    self.enqueue(in_edge.endnode(), reader, costing, &mut tile);
                }
            }
        }
        reach.inbound = (self.count() as u32).min(max_reach) as u16;

        // if we didnt make the limit we should do an exact check for whichever directions we
        // didnt meet
        let retry_direction =
            (if direction & K_OUTBOUND != 0 && u32::from(reach.outbound) < max_reach {
                K_OUTBOUND
            } else {
                0
            }) | (if direction & K_INBOUND != 0 && u32::from(reach.inbound) < max_reach {
                K_INBOUND
            } else {
                0
            });
        if retry_direction != 0 {
            let retry = self.exact(edge, edge_id, max_reach, reader, costing, retry_direction);
            reach.outbound = reach.outbound.max(retry.outbound);
            reach.inbound = reach.inbound.max(retry.inbound);
        }
        reach
    }

    /// `exact`: the Dijkstras based reach. Without an installed [`ReachExpansion`] there is
    /// nothing more exact to run and the zero reach leaves the conservative result.
    fn exact(
        &mut self,
        edge: &DirectedEdge,
        edge_id: GraphId,
        max_reach: u32,
        reader: &GraphReader,
        costing: &CostPtr,
        _direction: u8,
    ) -> DirectedReach {
        let mut reach = DirectedReach::default();
        let Some(mut expansion) = self.exact_expansion.take() else {
            return reach;
        };

        let tile = reader.get_graph_tile(edge_id);
        let allowed = tile
            .as_ref()
            .is_some_and(|t| costing.allowed_edge(edge, t, edge_id, K_DISALLOW_SHORTCUT));
        let mut node_tile = tile.clone();
        let node = if allowed {
            reader.get_end_node(edge, &mut node_tile)
        } else {
            None
        };
        if let (true, Some(node), Some(t)) = (allowed, node, node_tile) {
            // fake up the input location
            let p = node.latlng(t.header().base_ll());
            let loc = &mut self.locations[0];
            loc.ll = Some(latlng(&p));
            if let Some(pe) = loc.correlation.as_mut().and_then(|c| c.edges.first_mut()) {
                pe.graph_id = edge_id.value;
                pe.ll = Some(latlng(&p));
            }
            let locations = self.locations.clone();

            // the C++ tests `direction | kOutbound`, which is always true, so both run
            self.clear();
            expansion.compute(&locations, reader, costing, true, self);
            reach.outbound =
                (self.done.len().wrapping_sub(self.transitions) as u32).min(max_reach) as u16;

            self.clear();
            expansion.compute(&locations, reader, costing, false, self);
            reach.inbound =
                (self.done.len().wrapping_sub(self.transitions) as u32).min(max_reach) as u16;
        }
        self.exact_expansion = Some(expansion);
        reach
    }
}
