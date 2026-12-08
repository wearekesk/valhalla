//! Port of `valhalla/baldr/graphid.h` and `src/baldr/graphid.cc`.

use crate::error::{Error, Result};
use crate::graphconstants::{K_MAX_GRAPH_ID, K_MAX_GRAPH_TILE_ID};
use crate::tile_hierarchy::TileHierarchy;

pub const K_MAX_GRAPH_HIERARCHY: u32 = 7;
pub const K_INVALID_GRAPH_ID: u64 = 0x3fff_ffff_ffff;
pub const K_ID_INCREMENT: u64 = 1 << 25;

/// Identifier of a tile, node or edge: 3-bit level | 22-bit tile id | 21-bit id.
///
/// Ordering and equality are on the packed value, as in C++.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(transparent)]
pub struct GraphId {
    pub value: u64,
}

const _: () = assert!(std::mem::size_of::<GraphId>() == 8);

impl Default for GraphId {
    fn default() -> Self {
        Self::INVALID
    }
}

impl GraphId {
    pub const INVALID: Self = Self {
        value: K_INVALID_GRAPH_ID,
    };

    /// Builds an id from its parts. Errors with the C++ `logic_error` text when out of range.
    pub const fn try_new(tileid: u32, level: u32, id: u32) -> Result<Self, &'static str> {
        if tileid > K_MAX_GRAPH_TILE_ID {
            return Err("Tile id out of valid range");
        }
        if level > K_MAX_GRAPH_HIERARCHY {
            return Err("Level out of valid range");
        }
        if id > K_MAX_GRAPH_ID {
            return Err("Id out of valid range");
        }
        Ok(Self {
            value: level as u64 | ((tileid as u64) << 3) | ((id as u64) << 25),
        })
    }

    /// Builds an id from its parts.
    ///
    /// # Panics
    /// When a part is out of range (a C++ `logic_error`); use [`GraphId::try_new`] for untrusted input.
    #[must_use]
    pub const fn new(tileid: u32, level: u32, id: u32) -> Self {
        match Self::try_new(tileid, level, id) {
            Ok(g) => g,
            Err(msg) => panic!("{}", msg),
        }
    }

    /// Port of the validating `explicit GraphId(uint64_t)` constructor.
    pub const fn try_from_value(value: u64) -> Result<Self, &'static str> {
        let g = Self { value };
        if g.tileid() > K_MAX_GRAPH_TILE_ID {
            return Err("Tile id out of valid range");
        }
        if g.level() > K_MAX_GRAPH_HIERARCHY {
            return Err("Level out of valid range");
        }
        if g.id() > K_MAX_GRAPH_ID {
            return Err("Id out of valid range");
        }
        Ok(g)
    }

    /// Wraps a packed value without validation. Every value below 2^46 is a valid id, which is
    /// what tile fields hold.
    #[inline]
    #[must_use]
    pub const fn from_value(value: u64) -> Self {
        Self { value }
    }

    #[inline]
    #[must_use]
    pub const fn tileid(self) -> u32 {
        ((self.value & 0x1ff_fff8) >> 3) as u32
    }

    #[inline]
    #[must_use]
    pub const fn level(self) -> u32 {
        (self.value & 0x7) as u32
    }

    #[inline]
    #[must_use]
    pub const fn id(self) -> u32 {
        ((self.value & 0x3fff_fe00_0000) >> 25) as u32
    }

    #[inline]
    pub fn set_id(&mut self, id: u32) {
        self.value = (self.value & 0x1ff_ffff) | (u64::from(id & 0x1f_ffff) << 25);
    }

    #[inline]
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.value != K_INVALID_GRAPH_ID
    }

    #[inline]
    #[must_use]
    pub const fn tile_base(self) -> Self {
        Self {
            value: self.value & 0x1ff_ffff,
        }
    }

    #[inline]
    #[must_use]
    pub const fn tile_value(self) -> u32 {
        (self.value & 0x1ff_ffff) as u32
    }

    /// `operator++`: advance the id by one (no range check, like C++).
    #[inline]
    pub fn increment(&mut self) {
        self.value = self.value.wrapping_add(K_ID_INCREMENT);
    }

    /// `operator+`: a new id `offset` further along in the same tile.
    ///
    /// # Panics
    /// When the resulting id is out of range, as the C++ constructor throws.
    #[must_use]
    pub fn offset(self, offset: u64) -> Self {
        let id = u64::from(self.id()) + offset;
        let id = u32::try_from(id).unwrap_or(u32::MAX);
        Self::new(self.tileid(), self.level(), id)
    }

    /// `operator+=`: wraps within the 21-bit id field like `set_id`.
    pub fn add_assign(&mut self, offset: u32) {
        self.set_id(self.id().wrapping_add(offset));
    }

    /// `GraphId::cache_comparator`: level, then tile, then id.
    #[must_use]
    pub fn cache_cmp(a: &Self, b: &Self) -> std::cmp::Ordering {
        a.level()
            .cmp(&b.level())
            .then(a.tileid().cmp(&b.tileid()))
            .then(a.id().cmp(&b.id()))
    }

    /// The value `std::hash<GraphId>` produces (murmur3 finalizer).
    #[inline]
    #[must_use]
    pub const fn hash_value(self) -> u64 {
        let mut v = self.value;
        v ^= v >> 33;
        v = v.wrapping_mul(0xff51_afd7_ed55_8ccd);
        v ^= v >> 33;
        v = v.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        v ^= v >> 33;
        v
    }

    /// Port of `explicit GraphId(const std::string&)`: parses `level/tileid/id`.
    pub fn from_string(value: &str) -> Result<Self> {
        let parts: Vec<&str> = value.split('/').collect();
        let mut values = Vec::with_capacity(parts.len());
        for p in parts {
            values.push(stoul(p).ok_or_else(|| Error::logic("stoul"))?);
        }
        if values.len() != 3 {
            return Err(Error::logic(
                "Tile string format does not match level/tile/id",
            ));
        }
        Self::try_new(values[1], values[0], values[2]).map_err(Error::logic)
    }

    /// Port of `GraphId::FromTilePath`: recovers the tile id from a path such as
    /// `foo/2/000/791/317.gph.gz`. Only `/` is a separator.
    pub fn from_tile_path(path: &str) -> Result<Self> {
        let invalid = || Error::runtime(format!("Invalid tile path: {path}"));
        let fname = path.as_bytes();
        let mut pos = fname.iter().rposition(|&c| c == b'/').ok_or_else(invalid)?;
        while pos < fname.len() && (fname[pos] == b'/' || fname[pos].is_ascii_digit()) {
            pos += 1;
        }
        if pos != fname.len() && fname[pos] != b'.' {
            return Err(invalid());
        }

        let mut digits: Vec<u32> = Vec::new();
        let mut last = pos;
        // Walk backwards over `ddd/ddd/.../l` groups; `pos` wraps below zero to end the loop like
        // the unsigned arithmetic in the C++.
        loop {
            pos = pos.wrapping_sub(1);
            if pos >= last {
                break;
            }
            let c = fname[pos];
            if !c.is_ascii_digit() {
                return Err(invalid());
            }
            if pos == 0 || fname[pos - 1] == b'/' {
                let dist = last - pos;
                if dist != 3 && dist != 1 {
                    return Err(invalid());
                }
                digits.push(atoi(&fname[pos..last]));
                if dist == 1 {
                    break;
                }
                // a 3-digit group at the very start has no level before it
                if pos == 0 {
                    return Err(invalid());
                }
                pos -= 1;
                last = pos;
            }
        }

        let level = *digits.last().ok_or_else(invalid)?;
        let tile_level = u8::try_from(level)
            .ok()
            .and_then(|l| TileHierarchy::get_tiling(l).ok())
            .ok_or_else(invalid)?;
        digits.pop();
        let max_id = midgard::Tiles::max_tile_id(&tile_level.tile_bounds(), tile_level.tile_size());
        let parts = suffix_digit_groups(max_id);
        if digits.len() != parts {
            return Err(invalid());
        }
        let mut multiplier: u64 = 1;
        let mut id: u64 = 0;
        for digit in digits {
            id += u64::from(digit) * multiplier;
            multiplier *= 1000;
        }
        if id > u64::from(max_id) {
            return Err(invalid());
        }
        Self::try_new(id as u32, level, 0).map_err(Error::logic)
    }
}

/// Number of 3-digit groups needed to print `max_id`.
pub(crate) fn suffix_digit_groups(max_id: u32) -> usize {
    let mut parts = (f64::from(max_id.max(1))).log10() as usize + 1;
    if !parts.is_multiple_of(3) {
        parts += 3 - (parts % 3);
    }
    parts / 3
}

fn atoi(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |acc, &b| {
        acc.wrapping_mul(10).wrapping_add(u32::from(b - b'0'))
    })
}

/// `std::stoul` on a whole component: leading whitespace, optional sign, then digits; trailing
/// garbage is ignored.
fn stoul(s: &str) -> Option<u32> {
    let t = s.trim_start();
    let t = t.strip_prefix('+').unwrap_or(t);
    let end = t
        .bytes()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(t.len());
    if end == 0 {
        return None;
    }
    t[..end]
        .parse::<u64>()
        .ok()
        .and_then(|v| u32::try_from(v).ok())
}

impl std::hash::Hash for GraphId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.value);
    }
}

impl std::fmt::Display for GraphId {
    /// `level/tileid/id`, honouring width/fill/alignment like `std::format`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(&format!("{}/{}/{}", self.level(), self.tileid(), self.id()))
    }
}

impl std::fmt::Debug for GraphId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_valid() {
            write!(f, "GraphId({self})")
        } else {
            f.write_str("GraphId(invalid)")
        }
    }
}

impl From<GraphId> for u64 {
    fn from(g: GraphId) -> u64 {
        g.value
    }
}

impl std::str::FromStr for GraphId {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Self::from_string(s)
    }
}

impl GraphId {
    /// `GraphId::json`: the members of an already open object, none when invalid.
    pub fn json(&self, writer: &mut json::WriterWrapper) {
        if self.is_valid() {
            writer.kv("level", &u64::from(self.level()));
            writer.kv("tile_id", &u64::from(self.tileid()));
            writer.kv("id", &u64::from(self.id()));
            writer.kv("value", &self.value);
        }
    }
}
