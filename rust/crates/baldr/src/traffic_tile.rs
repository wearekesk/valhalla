//! Port of `valhalla/baldr/traffictile.h`: live traffic speeds, written in place by external
//! processes while routing reads them.

use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;

use crate::bitfield;
use crate::error::{Error, Result};
use crate::graph_tile_header::VALHALLA_VERSION_MAJOR;
use crate::graphconstants::K_MAX_TRAFFIC_SPEED;

pub const TRAFFIC_TILE_VERSION: u32 = VALHALLA_VERSION_MAJOR;
pub const UNKNOWN_TRAFFIC_SPEED_RAW: u32 = (1 << 7) - 1;
pub const MAX_TRAFFIC_SPEED_KPH: u32 = (UNKNOWN_TRAFFIC_SPEED_RAW - 1) << 1;
pub const UNKNOWN_TRAFFIC_SPEED_KPH: u32 = UNKNOWN_TRAFFIC_SPEED_RAW << 1;
pub const UNKNOWN_CONGESTION_VAL: u8 = 0;
pub const MAX_CONGESTION_VAL: u8 = 63;

const _: () = assert!(MAX_TRAFFIC_SPEED_KPH == K_MAX_TRAFFIC_SPEED as u32);

/// Live speed record for one directed edge (8 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TrafficSpeed {
    w0: u64,
}

const _: () = assert!(std::mem::size_of::<TrafficSpeed>() == 8);

bitfield! { TrafficSpeed {
    w0: u64 {
        pub overall_encoded_speed -> u32, pub set_overall_encoded_speed: 7,
        pub encoded_speed1 -> u32, pub set_encoded_speed1: 7,
        pub encoded_speed2 -> u32, pub set_encoded_speed2: 7,
        pub encoded_speed3 -> u32, pub set_encoded_speed3: 7,
        pub breakpoint1 -> u32, pub set_breakpoint1: 8,
        pub breakpoint2 -> u32, pub set_breakpoint2: 8,
        pub congestion1 -> u32, pub set_congestion1: 6,
        pub congestion2 -> u32, pub set_congestion2: 6,
        pub congestion3 -> u32, pub set_congestion3: 6,
        pub has_incidents -> bool, pub set_has_incidents: 1,
        spare -> u64, set_spare: 1,
    }
}}

/// `INVALID_SPEED`: returned when there is no usable traffic tile.
pub const INVALID_SPEED: TrafficSpeed = TrafficSpeed {
    w0: UNKNOWN_TRAFFIC_SPEED_RAW as u64
        | ((UNKNOWN_TRAFFIC_SPEED_RAW as u64) << 7)
        | ((UNKNOWN_TRAFFIC_SPEED_RAW as u64) << 14)
        | ((UNKNOWN_TRAFFIC_SPEED_RAW as u64) << 21),
};

impl TrafficSpeed {
    #[allow(clippy::too_many_arguments, clippy::similar_names)]
    #[must_use]
    pub fn new(
        overall: u32,
        s1: u32,
        s2: u32,
        s3: u32,
        b1: u32,
        b2: u32,
        c1: u32,
        c2: u32,
        c3: u32,
        incidents: bool,
    ) -> Self {
        let mut t = Self { w0: 0 };
        t.set_overall_encoded_speed(overall);
        t.set_encoded_speed1(s1);
        t.set_encoded_speed2(s2);
        t.set_encoded_speed3(s3);
        t.set_breakpoint1(b1);
        t.set_breakpoint2(b2);
        t.set_congestion1(c1);
        t.set_congestion2(c2);
        t.set_congestion3(c3);
        t.set_has_incidents(incidents);
        t
    }

    #[inline]
    #[must_use]
    pub const fn from_bits(w0: u64) -> Self {
        Self { w0 }
    }

    #[inline]
    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.w0
    }

    #[inline]
    #[must_use]
    pub fn speed_valid(&self) -> bool {
        self.breakpoint1() != 0 && self.overall_encoded_speed() != UNKNOWN_TRAFFIC_SPEED_RAW
    }

    /// The whole edge is closed.
    #[inline]
    #[must_use]
    pub fn closed(&self) -> bool {
        self.breakpoint1() != 0 && self.overall_encoded_speed() == 0
    }

    /// Whether subsegment 0, 1 or 2 is closed; other indices are a logic error.
    pub fn closed_subsegment(&self, subsegment: usize) -> Result<bool> {
        if !self.speed_valid() {
            return Ok(false);
        }
        let max = u32::from(MAX_CONGESTION_VAL);
        match subsegment {
            0 => Ok(self.encoded_speed1() == 0 || self.congestion1() == max),
            1 => Ok(self.breakpoint1() < 255
                && (self.encoded_speed2() == 0 || self.congestion2() == max)),
            2 => Ok(self.breakpoint2() < 255
                && (self.encoded_speed3() == 0 || self.congestion3() == max)),
            _ => Err(Error::logic("Bad subsegment")),
        }
    }

    /// Overall speed in kph (2 kph resolution); truncated to 8 bits like the C++ `uint8_t`.
    #[inline]
    #[must_use]
    pub fn get_overall_speed(&self) -> u8 {
        (self.overall_encoded_speed() << 1) as u8
    }

    /// Speed of subsegment 0, 1 or 2, or `UNKNOWN_TRAFFIC_SPEED_KPH` (as `u8`) when invalid.
    pub fn get_speed(&self, subsegment: usize) -> Result<u8> {
        if !self.speed_valid() {
            return Ok(UNKNOWN_TRAFFIC_SPEED_KPH as u8);
        }
        match subsegment {
            0 => Ok((self.encoded_speed1() << 1) as u8),
            1 => Ok((self.encoded_speed2() << 1) as u8),
            2 => Ok((self.encoded_speed3() << 1) as u8),
            _ => Err(Error::logic("Bad subsegment")),
        }
    }
}

/// Header of a traffic tile (32 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TrafficTileHeader {
    pub tile_id: u64,
    /// Seconds since epoch.
    pub last_update: u64,
    pub directed_edge_count: u32,
    pub traffic_tile_version: u32,
    pub spare2: u32,
    pub spare3: u32,
}

const _: () = assert!(std::mem::size_of::<TrafficTileHeader>() == 32);

/// Read-only view of a traffic tile whose bytes may be changed concurrently by another process.
///
/// Every header and speed word is read with a relaxed atomic load, never through a `&[T]`, so a
/// writer storing whole words concurrently is observed as either the old or the new value.
#[derive(Clone, Default)]
pub struct TrafficTile {
    memory: Option<Bytes>,
}

impl std::fmt::Debug for TrafficTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrafficTile")
            .field("present", &self.is_present())
            .finish()
    }
}

impl TrafficTile {
    /// Wraps traffic memory. The buffer must be 8-byte aligned and hold at least the header.
    pub fn new(memory: Bytes) -> Result<Self> {
        if !(memory.as_ptr() as usize).is_multiple_of(8) {
            return Err(Error::runtime("Traffic tile memory is not 8-byte aligned"));
        }
        if memory.len() < std::mem::size_of::<TrafficTileHeader>() {
            return Err(Error::runtime("Traffic tile is smaller than its header"));
        }
        Ok(Self {
            memory: Some(memory),
        })
    }

    /// A tile with no traffic memory: every lookup yields `INVALID_SPEED`.
    #[must_use]
    pub fn empty() -> Self {
        Self { memory: None }
    }

    /// `operator()`: is there traffic memory?
    #[must_use]
    pub fn is_present(&self) -> bool {
        self.memory.is_some()
    }

    #[inline]
    #[allow(clippy::cast_ptr_alignment)] // `new` rejects memory that is not 8-byte aligned
    fn load_word(mem: &Bytes, word: usize) -> u64 {
        // SAFETY: `new` checked 8-byte alignment; callers bound `word` by the buffer length; the
        // buffer is kept alive by `mem`. Only atomic loads touch the memory.
        unsafe {
            AtomicU64::from_ptr(mem.as_ptr().cast::<u64>().add(word).cast_mut())
                .load(Ordering::Relaxed)
        }
    }

    /// A snapshot of the header (each word read atomically).
    #[must_use]
    pub fn header(&self) -> Option<TrafficTileHeader> {
        let mem = self.memory.as_ref()?;
        let w: [u64; 4] = std::array::from_fn(|i| Self::load_word(mem, i));
        Some(bytemuck::cast(w))
    }

    /// `trafficspeed`: `INVALID_SPEED` without a tile or on a version mismatch, an error when the
    /// offset is beyond the tile's edge count.
    pub fn trafficspeed(&self, directed_edge_offset: u32) -> Result<TrafficSpeed> {
        let Some(mem) = self.memory.as_ref() else {
            return Ok(INVALID_SPEED);
        };
        let header = self.header().unwrap_or_default();
        if header.traffic_tile_version != TRAFFIC_TILE_VERSION {
            return Ok(INVALID_SPEED);
        }
        if directed_edge_offset >= header.directed_edge_count {
            return Err(Error::runtime(format!(
                "TrafficSpeed requested for edgeid beyond bounds of tile (offset: {directed_edge_offset}, edge count: {})",
                header.directed_edge_count
            )));
        }
        let word = 4 + directed_edge_offset as usize;
        if (word + 1) * 8 > mem.len() {
            return Err(Error::runtime("Traffic tile is truncated"));
        }
        Ok(TrafficSpeed::from_bits(Self::load_word(mem, word)))
    }
}
