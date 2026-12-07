// GraphId from valhalla/baldr/graphid.h
// 64-bit identifier: 3-bit level + 22-bit tile ID + 21-bit ID within tile.

use crate::constants::*;
use std::hash::{Hash, Hasher};

/// Maximum of 8 (0-7) graph hierarchies supported.
pub const K_MAX_GRAPH_HIERARCHY_ID: u32 = 7;

/// Invalid GraphId value (all non-spare bits set)
pub const K_INVALID_GRAPH_ID: u64 = 0x3fffffffffff;

/// Value used to increment an Id by 1
pub const K_ID_INCREMENT: u64 = 1 << 25;

/// Identifier of a node or edge within the tiled, hierarchical graph.
///
/// Bit layout (64-bit little-endian, matching C++ GCC/Clang):
///   bits  0-2: hierarchy level (3 bits)
///   bits 3-24: tile ID (22 bits)
///   bits 25-45: ID within tile (21 bits)
///   bits 46-63: spare
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphId {
    pub value: u64,
}

impl GraphId {
    /// Default constructor — invalid ID.
    #[inline]
    pub fn new() -> Self {
        Self {
            value: K_INVALID_GRAPH_ID,
        }
    }

    /// Constructor with tileid, level, and id.
    #[inline]
    pub fn from_parts(tileid: u32, level: u32, id: u32) -> Self {
        if tileid as u64 > K_MAX_GRAPH_TILE_ID as u64 {
            panic!("Tile id out of valid range");
        }
        if level > K_MAX_GRAPH_HIERARCHY_ID {
            panic!("Level out of valid range");
        }
        if id as u64 > K_MAX_GRAPH_ID as u64 {
            panic!("Id out of valid range");
        }
        Self {
            value: (level as u64) | ((tileid as u64) << 3) | ((id as u64) << 25),
        }
    }

    /// Constructor from raw 64-bit value.
    #[inline]
    pub fn from_raw(value: u64) -> Self {
        let tileid = (value & 0x1fffff8) >> 3;
        let level = value & 0x7;
        let id = (value & 0x3ffffe000000) >> 25;
        if tileid > K_MAX_GRAPH_TILE_ID as u64 {
            panic!("Tile id out of valid range");
        }
        if level > K_MAX_GRAPH_HIERARCHY_ID as u64 {
            panic!("Level out of valid range");
        }
        if id > K_MAX_GRAPH_ID as u64 {
            panic!("Id out of valid range");
        }
        Self { value }
    }

    /// Get the tile ID.
    #[inline]
    pub fn tileid(&self) -> u32 {
        ((self.value & 0x1fffff8) >> 3) as u32
    }

    /// Get the hierarchy level.
    #[inline]
    pub fn level(&self) -> u32 {
        (self.value & 0x7) as u32
    }

    /// Get the identifier within the hierarchy level.
    #[inline]
    pub fn id(&self) -> u32 {
        ((self.value & 0x3ffffe000000) >> 25) as u32
    }

    /// Set the ID portion.
    #[inline]
    pub fn set_id(&mut self, id: u32) {
        self.value = (self.value & 0x1ffffff) | ((id as u64 & 0x1fffff) << 25);
    }

    /// Returns true if the ID is valid.
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.value != K_INVALID_GRAPH_ID
    }

    /// Returns a GraphId omitting the id within the level (tile_base).
    #[inline]
    pub fn tile_base(&self) -> Self {
        Self {
            value: self.value & 0x1ffffff,
        }
    }

    /// Returns a 32-bit value of level + tileid.
    #[inline]
    pub fn tile_value(&self) -> u32 {
        (self.value & 0x1ffffff) as u32
    }

    /// Post-increment.
    #[inline]
    pub fn next(&self) -> Self {
        Self {
            value: self.value + K_ID_INCREMENT,
        }
    }

    /// Advance the id by offset.
    #[inline]
    pub fn advance(&self, offset: u32) -> Self {
        Self::from_parts(self.tileid(), self.level(), self.id() + offset)
    }

    /// Less than for sorting.
    #[inline]
    pub fn lt(&self, rhs: &Self) -> bool {
        self.value < rhs.value
    }

    /// Returns the raw 64-bit value.
    #[inline]
    pub fn value(&self) -> u64 {
        self.value
    }

    /// Cache-friendly comparison: by level, then tileid, then id.
    pub fn cache_comparator(a: Self, b: Self) -> bool {
        let a_level = a.level();
        let b_level = b.level();
        if a_level != b_level {
            return a_level < b_level;
        }
        let a_tile = a.tileid();
        let b_tile = b.tileid();
        if a_tile != b_tile {
            return a_tile < b_tile;
        }
        a.id() < b.id()
    }
}

impl std::fmt::Display for GraphId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.level(), self.tileid(), self.id())
    }
}

impl From<GraphId> for u64 {
    fn from(id: GraphId) -> Self {
        id.value
    }
}

impl From<u64> for GraphId {
    fn from(value: u64) -> Self {
        Self::from_raw(value)
    }
}

impl Hash for GraphId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Simplified murmur3 hash for 64-bit, matching C++ std::hash specialization.
        let mut v = self.value;
        v ^= v >> 33;
        v = v.wrapping_mul(0xff51afd7ed558ccd_u64);
        v ^= v >> 33;
        v = v.wrapping_mul(0xc4ceb9fe1a85ec53_u64);
        v ^= v >> 33;
        state.write_u64(v);
    }
}

impl Ord for GraphId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.value.cmp(&other.value)
    }
}

impl PartialOrd for GraphId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
