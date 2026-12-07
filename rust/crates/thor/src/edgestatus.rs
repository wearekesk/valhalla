//! Port of `valhalla/thor/edgestatus.h`: per-tile arrays of edge label status.
//!
//! C++ hands out `EdgeStatusInfo*` into a per-tile array and walks it alongside a node's
//! directed edges. Here [`EdgeStatus::get_ptr`] returns an [`EdgeStatusRef`] (array slot and
//! index) that is advanced the same way and dereferenced with [`EdgeStatus::at`] /
//! [`EdgeStatus::at_mut`], without a map lookup.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

use baldr::{GraphId, GraphTile, K_MAX_MULTI_PATH_ID};

/// `SHIFT_path_id`: the 7 bit path id or'd above the tile/level id.
#[inline]
#[must_use]
pub const fn shift_path_id(path_id: u8) -> u32 {
    (path_id as u32) << 25
}

/// Edge label status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EdgeSet {
    /// Not yet encountered in the search, or encountered but reset by a complex restriction.
    #[default]
    UnreachedOrReset = 0,
    /// The shortest path to this edge has been found.
    Permanent = 1,
    /// Encountered, but a shorter path could still be found.
    Temporary = 2,
    /// Encountered but thrown out of consideration.
    Skipped = 3,
}

impl EdgeSet {
    #[inline]
    const fn from_bits(v: u32) -> Self {
        match v & 3 {
            0 => Self::UnreachedOrReset,
            1 => Self::Permanent,
            2 => Self::Temporary,
            _ => Self::Skipped,
        }
    }
}

/// Status and edge label index of one edge: `index_ : 28`, `set_ : 4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EdgeStatusInfo(u32);

impl EdgeStatusInfo {
    #[inline]
    #[must_use]
    pub const fn new(set: EdgeSet, index: u32) -> Self {
        Self((index & 0x0fff_ffff) | ((set as u32) << 28))
    }

    #[inline]
    #[must_use]
    pub const fn index(self) -> u32 {
        self.0 & 0x0fff_ffff
    }

    #[inline]
    #[must_use]
    pub const fn set(self) -> EdgeSet {
        EdgeSet::from_bits(self.0 >> 28)
    }

    #[inline]
    pub fn set_set(&mut self, set: EdgeSet) {
        self.0 = (self.0 & 0x0fff_ffff) | ((set as u32) << 28);
    }
}

/// A position in one tile's status array, the counterpart of C++ `EdgeStatusInfo*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeStatusRef {
    slot: u32,
    index: u32,
}

impl EdgeStatusRef {
    /// `++ptr`: the status of the next directed edge in the tile.
    #[inline]
    pub fn increment(&mut self) {
        self.index += 1;
    }
}

/// Identity hash for the `u32` tile keys (C++ `std::hash<uint32_t>` is the identity).
#[derive(Default)]
pub struct IdentityHasher(u64);

impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | u64::from(b);
        }
    }
    fn write_u32(&mut self, i: u32) {
        self.0 = u64::from(i);
    }
}

type KeyMap = HashMap<u32, u32, BuildHasherDefault<IdentityHasher>>;

/// `thor::EdgeStatus`.
#[derive(Debug, Default)]
pub struct EdgeStatus {
    /// tile key (tile value | shifted path id) -> slot in `arrays`
    keys: KeyMap,
    arrays: Vec<Box<[EdgeStatusInfo]>>,
}

impl EdgeStatus {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Drops every tile array.
    pub fn clear(&mut self) {
        self.keys.clear();
        self.arrays.clear();
    }

    #[inline]
    fn key(edgeid: GraphId, path_id: u8) -> u32 {
        debug_assert!(path_id <= K_MAX_MULTI_PATH_ID);
        edgeid.tile_value() | shift_path_id(path_id)
    }

    #[inline]
    fn slot_or_insert(&mut self, edgeid: GraphId, tile: &GraphTile, path_id: u8) -> u32 {
        let key = Self::key(edgeid, path_id);
        if let Some(&slot) = self.keys.get(&key) {
            return slot;
        }
        let count = tile.header().directededgecount() as usize;
        let slot = self.arrays.len() as u32;
        self.arrays
            .push(vec![EdgeStatusInfo::default(); count].into_boxed_slice());
        self.keys.insert(key, slot);
        slot
    }

    /// `Set`: sets the status of an edge, allocating its tile's array when needed.
    pub fn set(
        &mut self,
        edgeid: GraphId,
        set: EdgeSet,
        index: u32,
        tile: &GraphTile,
        path_id: u8,
    ) {
        let slot = self.slot_or_insert(edgeid, tile, path_id);
        self.arrays[slot as usize][edgeid.id() as usize] = EdgeStatusInfo::new(set, index);
    }

    /// `Update`: changes the set of an edge that was set before.
    ///
    /// # Errors
    /// "EdgeStatus Update on edge not previously set" when the edge's tile has no array.
    pub fn update(&mut self, edgeid: GraphId, set: EdgeSet, path_id: u8) -> Result<(), String> {
        match self.keys.get(&Self::key(edgeid, path_id)) {
            Some(&slot) => {
                self.arrays[slot as usize][edgeid.id() as usize].set_set(set);
                Ok(())
            }
            None => Err("EdgeStatus Update on edge not previously set".to_owned()),
        }
    }

    /// `Get`: the status of an edge (unreached when its tile has no array).
    #[inline]
    #[must_use]
    pub fn get(&self, edgeid: GraphId, path_id: u8) -> EdgeStatusInfo {
        self.keys
            .get(&Self::key(edgeid, path_id))
            .map_or_else(EdgeStatusInfo::default, |&slot| {
                self.arrays[slot as usize][edgeid.id() as usize]
            })
    }

    /// `GetPtr`: a handle on the status of an edge, allocating its tile's array when needed.
    #[inline]
    pub fn get_ptr(&mut self, edgeid: GraphId, tile: &GraphTile, path_id: u8) -> EdgeStatusRef {
        let slot = self.slot_or_insert(edgeid, tile, path_id);
        EdgeStatusRef {
            slot,
            index: edgeid.id(),
        }
    }

    #[inline]
    #[must_use]
    pub fn at(&self, r: EdgeStatusRef) -> EdgeStatusInfo {
        self.arrays[r.slot as usize][r.index as usize]
    }

    #[inline]
    pub fn at_mut(&mut self, r: EdgeStatusRef) -> &mut EdgeStatusInfo {
        &mut self.arrays[r.slot as usize][r.index as usize]
    }
}
