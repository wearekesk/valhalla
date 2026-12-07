//! Port of `valhalla/baldr/edgetracker.h` and `src/baldr/edgetracker.cc`.
//!
//! `edge_tracker::create(tiles, reader)` only reads each tile's directed edge count; that part is
//! [`EdgeTracker::from_tile_counts`], so the graph reader is not needed here
//! (`GraphReader::create_edge_tracker` wires the two).

use std::collections::HashMap;

use crate::graph_id::GraphId;

/// `bitset_t::set/get` got an id past the end.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("id out of bounds")]
pub struct OutOfBounds;

/// One bit per id (`bitset_t`).
#[derive(Debug, Clone, Default)]
pub struct Bitset {
    bits: Vec<u64>,
}

const BITS_PER_VALUE: u64 = 64;

impl Bitset {
    #[must_use]
    pub fn new(size: usize) -> Self {
        Self {
            bits: vec![0; size.div_ceil(BITS_PER_VALUE as usize)],
        }
    }

    fn end_id(&self) -> u64 {
        self.bits.len() as u64 * BITS_PER_VALUE
    }

    /// # Errors
    /// `id` is not below the capacity (rounded up to 64).
    pub fn set(&mut self, id: u64) -> Result<(), OutOfBounds> {
        if id >= self.end_id() {
            return Err(OutOfBounds);
        }
        self.bits[(id / BITS_PER_VALUE) as usize] |= 1u64 << (id % BITS_PER_VALUE);
        Ok(())
    }

    /// # Errors
    /// `id` is not below the capacity (rounded up to 64).
    pub fn get(&self, id: u64) -> Result<bool, OutOfBounds> {
        if id >= self.end_id() {
            return Err(OutOfBounds);
        }
        Ok(self.bits[(id / BITS_PER_VALUE) as usize] & (1u64 << (id % BITS_PER_VALUE)) != 0)
    }
}

/// Compact visited-set of edge `GraphId`s over a set of tiles (`edge_tracker`).
#[derive(Debug, Clone, Default)]
pub struct EdgeTracker {
    /// global edge count at the start of each tile
    pub edges_in_tiles: HashMap<GraphId, u64>,
    pub edge_set: Bitset,
}

impl EdgeTracker {
    /// Build from `(tile_id, directededgecount)` in tile iteration order.
    pub fn from_tile_counts<I: IntoIterator<Item = (GraphId, u32)>>(tiles: I) -> Self {
        let mut edge_count: u64 = 0;
        let mut edges_in_tiles = HashMap::new();
        for (tile_id, count) in tiles {
            // emplace: the first occurrence of a tile wins
            edges_in_tiles.entry(tile_id).or_insert(edge_count);
            edge_count += u64::from(count);
        }
        Self {
            edges_in_tiles,
            edge_set: Bitset::new(edge_count as usize),
        }
    }

    fn index(&self, edge_id: GraphId) -> Option<u64> {
        self.edges_in_tiles
            .get(&edge_id.tile_base())
            .map(|base| u64::from(edge_id.id()) + base)
    }

    /// Whether the edge was marked; `None` if its tile is not tracked (an assert upstream).
    ///
    /// # Errors
    /// Edge index past the tracked edges.
    pub fn get(&self, edge_id: &GraphId) -> Result<Option<bool>, OutOfBounds> {
        self.index(*edge_id)
            .map(|i| self.edge_set.get(i))
            .transpose()
    }

    /// Mark the edge; returns false if its tile is not tracked (an assert upstream).
    ///
    /// # Errors
    /// Edge index past the tracked edges.
    pub fn set(&mut self, edge_id: &GraphId) -> Result<bool, OutOfBounds> {
        match self.index(*edge_id) {
            Some(i) => self.edge_set.set(i).map(|()| true),
            None => Ok(false),
        }
    }
}
