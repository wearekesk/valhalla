// Edge status tracking during path search.
//
// Ported from `valhalla/thor/edgestatus.h`.
//
// Tracks whether edges have been reached, are temporarily labeled,
// are permanently labeled (shortest path found), or were skipped.

use std::collections::HashMap;

use baldr::GraphId;

// Edge label status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EdgeSet {
    #[default]
    KUnreachedOrReset = 0, // Not yet encountered or reset due to complex restriction
    KPermanent = 1, // Shortest path to this edge has been found
    KTemporary = 2, // Edge encountered but shorter path may still exist
    KSkipped = 3,   // Edge encountered but thrown out of consideration
}

impl EdgeSet {
    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::KUnreachedOrReset,
            1 => Self::KPermanent,
            2 => Self::KTemporary,
            3 => Self::KSkipped,
            _ => Self::KUnreachedOrReset,
        }
    }
}

/// Stores the edge label status and its index in the EdgeLabels list.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgeStatusInfo {
    index: u32,
    set_: u32,
}

impl EdgeStatusInfo {
    pub fn new(set: EdgeSet, index: u32) -> Self {
        Self {
            index,
            set_: set as u32,
        }
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn set(&self) -> EdgeSet {
        EdgeSet::from_u8((self.set_ & 0xF) as u8)
    }
}

/// Class to define/lookup the status and index of an edge in the edge label
/// list during shortest path algorithms.
pub struct EdgeStatus {
    /// Edge status — keys are tile ID | path_id shift, values are arrays of EdgeStatusInfo.
    edgestatus: HashMap<u64, Vec<EdgeStatusInfo>>,
}

impl EdgeStatus {
    pub fn new() -> Self {
        Self {
            edgestatus: HashMap::new(),
        }
    }

    /// Clear the EdgeStatusInfo arrays and the edge status map.
    pub fn clear(&mut self) {
        self.edgestatus.clear();
    }

    /// Set the status of a directed edge given its GraphId.
    pub fn set(&mut self, edgeid: &GraphId, set: EdgeSet, index: u32, path_id: u8) {
        let tile_val: u64 = edgeid.tile_value() as u64;
        let key = tile_val | ((path_id as u64) << 25);
        let entry = self.edgestatus.entry(key).or_insert_with(Vec::new);
        if entry.is_empty() {
            // In production, sized to directededgecount from tile header.
            // Stub: grow as needed.
        }
        let id = edgeid.id();
        if id as usize >= entry.len() {
            entry.resize((id + 1) as usize, EdgeStatusInfo::default());
        }
        entry[id as usize] = EdgeStatusInfo::new(set, index);
    }

    /// Update the status (set) of a directed edge given its GraphId.
    pub fn update(&mut self, edgeid: &GraphId, set: EdgeSet, path_id: u8) {
        let tile_val: u64 = edgeid.tile_value() as u64;
        let key = tile_val | ((path_id as u64) << 25);
        if let Some(entry) = self.edgestatus.get_mut(&key) {
            let id = edgeid.id();
            if (id as usize) < entry.len() {
                entry[id as usize].set_ = set as u32;
            }
        }
    }

    /// Get the status info of a directed edge given its GraphId.
    pub fn get(&self, edgeid: &GraphId, path_id: u8) -> EdgeStatusInfo {
        let tile_val: u64 = edgeid.tile_value() as u64;
        let key = tile_val | ((path_id as u64) << 25);
        match self.edgestatus.get(&key) {
            Some(entry) => {
                let id = edgeid.id();
                if (id as usize) < entry.len() {
                    entry[id as usize]
                } else {
                    EdgeStatusInfo::default()
                }
            }
            None => EdgeStatusInfo::default(),
        }
    }
}
