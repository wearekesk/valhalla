// Valhalla meili — State identifiers for HMM map matching.
//
// Ported from `valhalla/meili/stateid.h`.
//
// `StateId` packs a time index (measurement index) and a state ID (candidate index within that
// measurement) into a single u64 for efficient hashing and comparison. This mirrors the C++
// bitfield layout: 32 bits for time, 32 bits for id.

use std::fmt;

/// Sentinel value meaning "invalid / not set".
const K_INVALID_TIME: u32 = u32::MAX;

/// Identifier for an HMM state at a specific GPS measurement index.
///
/// In the HMM, each GPS measurement has multiple candidate edges ("states"). A `StateId` pinpoints
/// exactly which candidate at which measurement index.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct StateId {
    /// Packed time (32 bits) and id (32 bits).
    value: u64,
}

impl StateId {
    /// Invalid/empty state ID.
    pub const fn new() -> Self {
        Self {
            value: (K_INVALID_TIME as u64) << 32,
        }
    }

    /// Create from time (measurement index) and id (candidate index).
    pub const fn new_with(time: u32, id: u32) -> Self {
        Self {
            value: (time as u64) << 32 | id as u64,
        }
    }

    /// Measurement index this state belongs to.
    #[inline]
    pub const fn time(&self) -> u32 {
        (self.value >> 32) as u32
    }

    /// Candidate index within the measurement.
    #[inline]
    pub const fn id(&self) -> u32 {
        (self.value & 0xFFFF_FFFF) as u32
    }

    /// Whether this StateId is valid (not the sentinel).
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.time() != K_INVALID_TIME
    }

    /// Raw u64 value (for hashing / serialization).
    #[inline]
    pub const fn value(&self) -> u64 {
        self.value
    }
}

impl Default for StateId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for StateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_valid() {
            write!(f, "StateId({}, {})", self.time(), self.id())
        } else {
            write!(f, "StateId(invalid)")
        }
    }
}

/// Pair of StateIds, used as a key in transition cost caches.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct StateIdPair {
    /// First (source) state.
    pub first: StateId,
    /// Second (destination) state.
    pub second: StateId,
}

impl fmt::Debug for StateIdPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.first, self.second)
    }
}
