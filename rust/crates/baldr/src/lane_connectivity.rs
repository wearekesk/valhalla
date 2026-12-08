//! Port of `valhalla/baldr/laneconnectivity.h` / `src/baldr/laneconnectivity.cc` (24 bytes).

use crate::bitfield;
use crate::error::{Error, Result};

pub const K_MAX_LANES_PER_CONNECTION_BITS: usize = 4;
pub const K_MAX_LANES_PER_CONNECTION: usize = (1 << K_MAX_LANES_PER_CONNECTION_BITS) - 1;

/// Up to 15 lane numbers (1..=15), 4 bits each.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct LaneConnectivityLanes {
    value: u64,
}

/// `midgard::to_int`: optional `+`/`-`, then digits; trailing text is ignored.
fn to_int(s: &str) -> Result<i32> {
    let invalid = || Error::Logic(format!("Invalid int value: {s}"));
    let (had_plus, body) = match s.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    let digits_start = usize::from(body.starts_with('-'));
    let end = body[digits_start..]
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .map_or(body.len(), |p| p + digits_start);
    if end == digits_start {
        return Err(invalid());
    }
    let v: i32 = body[..end].parse().map_err(|_| invalid())?;
    if had_plus && v < 0 {
        return Err(invalid());
    }
    Ok(v)
}

impl LaneConnectivityLanes {
    /// Parses `"1|2|3"`. A non-numeric item is a `Logic` error (C++ `invalid_argument`), an out of
    /// range lane or too many lanes a `Runtime` error (C++ `out_of_range`).
    pub fn new(lanes: &str) -> Result<Self> {
        let mut l = Self { value: 0 };
        for (n, t) in lanes.split('|').enumerate() {
            // `to_int` returns an int that the C++ narrows to uint8_t.
            let lane = to_int(t)? as u8;
            l.set_lane((n + 1) as u8, lane)?;
        }
        Ok(l)
    }

    #[must_use]
    pub fn value(&self) -> u64 {
        self.value
    }

    fn set_lane(&mut self, n: u8, lane: u8) -> Result<()> {
        if n == 0
            || usize::from(n) > K_MAX_LANES_PER_CONNECTION
            || usize::from(lane) > K_MAX_LANES_PER_CONNECTION
        {
            return Err(Error::runtime("lane or index out of bounds"));
        }
        self.value |= u64::from(lane) << ((usize::from(n) - 1) * K_MAX_LANES_PER_CONNECTION_BITS);
        Ok(())
    }

    fn get_lane(&self, n: usize) -> u8 {
        ((self.value >> ((n - 1) * K_MAX_LANES_PER_CONNECTION_BITS))
            & K_MAX_LANES_PER_CONNECTION as u64) as u8
    }
}

impl std::fmt::Display for LaneConnectivityLanes {
    /// Non-zero lanes joined by `|`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut first = true;
        for i in 1..=K_MAX_LANES_PER_CONNECTION {
            let lane = self.get_lane(i);
            if lane != 0 {
                if !first {
                    f.write_str("|")?;
                }
                write!(f, "{lane}")?;
                first = false;
            }
        }
        Ok(())
    }
}

/// Lane-level connection from a way's lanes into a directed edge's lanes.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct LaneConnectivity {
    w0: u64,
    to_lanes: LaneConnectivityLanes,
    from_lanes: LaneConnectivityLanes,
}

const _: () = assert!(std::mem::size_of::<LaneConnectivity>() == 24);

bitfield! { LaneConnectivity {
    w0: u64 {
        pub to -> u32, pub set_to: 22,
        pub from -> u64, set_from: 42,
    }
}}

impl LaneConnectivity {
    pub fn new(idx: u32, from: u64, to_lanes: &str, from_lanes: &str) -> Result<Self> {
        let mut c = Self {
            w0: 0,
            to_lanes: LaneConnectivityLanes::new(to_lanes)?,
            from_lanes: LaneConnectivityLanes::new(from_lanes)?,
        };
        c.set_to(idx);
        c.set_from(from);
        if from >= (1u64 << 42) {
            return Err(Error::runtime("from way_id is too large"));
        }
        Ok(c)
    }

    #[must_use]
    pub fn from_lanes(&self) -> String {
        self.from_lanes.to_string()
    }

    #[must_use]
    pub fn to_lanes(&self) -> String {
        self.to_lanes.to_string()
    }

    /// The C++ `operator<`: by `to` edge index.
    #[must_use]
    pub fn cpp_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.to().cmp(&other.to())
    }
}
