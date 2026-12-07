//! `valhalla/meili/stateid.h`.

/// `kInvalidTime`
pub const K_INVALID_TIME: u32 = u32::MAX;

/// `StateId`: a candidate (`id`) of the measurement at `time`. The C++ union packs
/// `{time:32, id:32}` over a `uint64_t`, so [`StateId::value`] has the time in the low bits.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StateId {
    time: u32,
    id: u32,
}

impl Default for StateId {
    /// The invalid state id (`{kInvalidTime, 0}`).
    fn default() -> Self {
        Self {
            time: K_INVALID_TIME,
            id: 0,
        }
    }
}

impl StateId {
    pub const fn new(time: u32, id: u32) -> Self {
        Self { time, id }
    }

    pub const fn time(&self) -> u32 {
        self.time
    }

    pub const fn id(&self) -> u32 {
        self.id
    }

    /// `IsValid`
    pub const fn is_valid(&self) -> bool {
        self.time != K_INVALID_TIME
    }

    /// `value()`: the 64 bits of the union.
    pub const fn value(&self) -> u64 {
        self.time as u64 | ((self.id as u64) << 32)
    }
}
