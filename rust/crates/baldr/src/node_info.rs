// NodeInfo from valhalla/baldr/nodeinfo.h
// Bit-packed intersection metadata in tile binary format.

use crate::constants::*;
use midgard::pointll::PointLL;

/// Maximum edges per node
pub const K_MAX_EDGES_PER_NODE: u32 = 16777215; // 24 bits
/// Maximum admins per tile
pub const K_MAX_ADMINS_PER_TILE: u32 = 16777215; // 24 bits
/// Max timezone ID extension
pub const K_MAX_TIMEZONE_ID_EXT1: u32 = 65535; // 16 bits
/// Maximum local edge index
pub const K_MAX_LOCAL_EDGE_INDEX: u32 = 2097151; // 21 bits

// Elevation: 5 bits, bin size 0.5m, range -16m to 224m
pub const K_NODE_MAX_STORED_ELEVATION: u32 = 31; // 5 bits
pub const K_NODE_ELEVATION_PRECISION: f32 = 0.5;
pub const K_NODE_MIN_ELEVATION: f32 = -16.0;
pub const K_NODE_MAX_ELEVATION: f32 =
    K_NODE_MIN_ELEVATION + (K_NODE_ELEVATION_PRECISION * K_NODE_MAX_STORED_ELEVATION as f32);

// Heading shrink/expand factors
pub const K_HEADING_SHRINK_FACTOR: f32 = 65536.0;
pub const K_HEADING_EXPAND_FACTOR: f32 = 1.0 / K_HEADING_SHRINK_FACTOR;

/// NodeInfo — packed intersection metadata.
///
/// Binary layout (96 bytes total, 768 bits):
/// This struct must match the C++ layout exactly for zero-copy tile reading.
/// Fields are packed sequentially as they appear in the C++ struct.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct NodeInfo {
    // === LAT/LNG OFFSETS (16 bytes) ===
    /// Lat offset (6 bytes, 7-bit delta encoding)
    pub lat_offset: u64,
    /// Lat offset 7-bit variant (2 bytes)
    pub lat_offset7: u16,
    /// Lng offset (6 bytes, 7-bit delta encoding)
    pub lon_offset: u64,
    /// Lng offset 7-bit variant (2 bytes)
    pub lon_offset7: u16,

    // === ACCESS & EDGE INFO (12 bytes) ===
    /// Access flags (32 bits): tagged access, private, cash-only toll, etc.
    pub access: u32,
    /// Edge index within tile (24 bits)
    pub edge_index: u32,
    /// Edge count (8 bits)
    pub edge_count: u8,

    // === ADMIN & TIMEZONE (8 bytes) ===
    /// Admin index (24 bits)
    pub admin_index: u32,
    /// Timezone ID (16 bits)
    pub timezone: u16,

    // === INTERSECTION & TYPE (4 bytes) ===
    /// Intersection type (4 bits)
    pub intersection: u8,
    /// Node type (4 bits)
    pub node_type: u8,

    // === DENSITY (4 bytes) ===
    /// Density (4 bits)
    pub density: u8,

    // === FLAGS (4 bytes) ===
    /// Traffic signal (1 bit)
    pub traffic_signal: bool,
    /// Mode change (1 bit)
    pub mode_change: bool,
    /// Named intersection (1 bit)
    pub named: bool,
    /// Local driveability (2 bits)
    pub local_driveability: u8,
    /// Spare (22 bits)
    pub _spare: u32,

    // === TRANSITION INFO (8 bytes) ===
    /// Transition index (32 bits)
    pub transition_index: u32,
    /// Transition count (8 bits)
    pub transition_count: u8,

    // === LOCAL EDGE COUNT & DRIVE SIDE (4 bytes) ===
    /// Local edge count (21 bits)
    pub local_edge_count: u32,
    /// Drive on right (1 bit)
    pub drive_on_right: bool,
    /// Tagged access (1 bit)
    pub tagged_access: bool,
    /// Private access (1 bit)
    pub private_access: bool,
    /// Cash only toll (1 bit)
    pub cash_only_toll: bool,

    // === ELEVATION & TIMEZONE EXT (8 bytes) ===
    /// Elevation (5 bits)
    pub elevation: u8,
    /// Timezone ID ext1 (16 bits)
    pub timezone_ext1: u16,
    /// Spare2 (43 bits)
    pub spare2: u64,

    // === HEADINGS (8 bytes) ===
    /// Headings (48 bits)
    pub headings: u64,
}

impl NodeInfo {
    /// Size in bytes — must match C++
    pub const SIZE: usize = 96;

    /// Construct from raw tile bytes.
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(
            bytes.len() >= Self::SIZE,
            "NodeInfo requires {} bytes",
            Self::SIZE
        );
        unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const Self) }
    }

    /// Get lat/lng as PointLL (decode from offsets).
    /// Base coordinate is passed from the tile header.
    pub fn latlng(&self, base_ll: PointLL) -> PointLL {
        let lat =
            base_ll.lat() + self.lat_offset() as f64 * midgard::constants::K_METERS_PER_DEGREE_LAT;
        let lng = base_ll.lng()
            + self.lon_offset() as f64 * midgard::constants::K_METERS_PER_DEGREE_LNG_AT_EQUATOR;
        PointLL::new(lat, lng)
    }

    /// Lat offset (decoded 6-byte value).
    #[inline]
    pub fn lat_offset(&self) -> i32 {
        // 7-bit delta encoding: bits 0-6 of each of 6 bytes
        let mut val = 0i32;
        let mut sign = 1i32;
        let raw = self.lat_offset;
        for i in 0..6 {
            let byte = ((raw >> (i * 8)) & 0xFF) as u8;
            if i == 0 && byte & 0x40 != 0 {
                sign = -1;
            }
            val |= ((byte & 0x3F) as i32) << (i * 7);
        }
        val * sign
    }

    /// Lng offset (decoded 6-byte value).
    #[inline]
    pub fn lon_offset(&self) -> i32 {
        let mut val = 0i32;
        let mut sign = 1i32;
        let raw = self.lon_offset;
        for i in 0..6 {
            let byte = ((raw >> (i * 8)) & 0xFF) as u8;
            if i == 0 && byte & 0x40 != 0 {
                sign = -1;
            }
            val |= ((byte & 0x3F) as i32) << (i * 7);
        }
        val * sign
    }

    /// Edge index within tile.
    #[inline]
    pub fn edge_index(&self) -> u32 {
        self.edge_index
    }

    /// Edge count.
    #[inline]
    pub fn edge_count(&self) -> u8 {
        self.edge_count
    }

    /// Access flags.
    #[inline]
    pub fn access(&self) -> u16 {
        // Return first 16 bits as access mask
        (self.access & 0xFFFF) as u16
    }

    /// Intersection type.
    #[inline]
    pub fn intersection(&self) -> IntersectionType {
        IntersectionType::from_u8(self.intersection)
    }

    /// Admin index.
    #[inline]
    pub fn admin_index(&self) -> u32 {
        self.admin_index
    }

    /// Timezone ID.
    #[inline]
    pub fn timezone(&self) -> u32 {
        self.timezone as u32
    }

    /// Local driveability.
    #[inline]
    pub fn local_driveability(&self) -> Traversability {
        match self.local_driveability & 0x3 {
            0 => Traversability::None,
            1 => Traversability::Forward,
            2 => Traversability::Backward,
            _ => Traversability::Both,
        }
    }

    /// Density.
    #[inline]
    pub fn density(&self) -> u32 {
        self.density as u32
    }

    /// Node type.
    #[inline]
    pub fn type_(&self) -> NodeType {
        NodeType::from_u8(self.node_type)
    }

    /// Can this node be contracted (for shortcuts)?
    #[inline]
    pub fn can_contract(&self) -> bool {
        // A node can be contracted if it's a street intersection with exactly 2 edges
        self.type_() == NodeType::StreetIntersection && self.edge_count() == 2
    }

    /// Is this a transit node?
    #[inline]
    pub fn is_transit(&self) -> bool {
        matches!(
            self.type_(),
            NodeType::TransitEgress | NodeType::TransitStation | NodeType::MultiUseTransitPlatform
        )
    }

    /// Local edge count.
    #[inline]
    pub fn local_edge_count(&self) -> u32 {
        self.local_edge_count & 0x1FFFFF // 21 bits
    }

    /// Drive on right.
    #[inline]
    pub fn drive_on_right(&self) -> bool {
        self.drive_on_right
    }

    /// Elevation in meters.
    #[inline]
    pub fn elevation(&self) -> f32 {
        K_NODE_MIN_ELEVATION + (self.elevation as f32 * K_NODE_ELEVATION_PRECISION)
    }

    /// Tagged access.
    #[inline]
    pub fn tagged_access(&self) -> bool {
        self.tagged_access
    }

    /// Private access.
    #[inline]
    pub fn private_access(&self) -> bool {
        self.private_access
    }

    /// Cash only toll.
    #[inline]
    pub fn cash_only_toll(&self) -> bool {
        self.cash_only_toll
    }

    /// Mode change.
    #[inline]
    pub fn mode_change(&self) -> bool {
        self.mode_change
    }

    /// Named intersection.
    #[inline]
    pub fn named_intersection(&self) -> bool {
        self.named
    }

    /// Traffic signal.
    #[inline]
    pub fn traffic_signal(&self) -> bool {
        self.traffic_signal
    }

    /// Transition index.
    #[inline]
    pub fn transition_index(&self) -> u32 {
        self.transition_index
    }

    /// Transition count.
    #[inline]
    pub fn transition_count(&self) -> u32 {
        self.transition_count as u32
    }

    /// Heading in 1/65536 degrees.
    #[inline]
    pub fn heading(&self) -> u32 {
        // Top 16 bits of headings field
        ((self.headings >> 32) & 0xFFFF) as u32
    }

    /// Connecting way ID (40 bits from headings + spare2).
    #[inline]
    pub fn connecting_wayid(&self) -> u64 {
        (self.headings & 0xFFFFFFFFFFFF) | ((self.spare2 & 0xFFFF) << 48)
    }

    /// Connecting point lat/lng (from lat_offset7 + lon_offset7).
    #[inline]
    pub fn connecting_point(&self, base_ll: PointLL) -> PointLL {
        let lat = base_ll.lat()
            + self.lat_offset7 as f64 * midgard::constants::K_METERS_PER_DEGREE_LAT
                / K_HEADING_SHRINK_FACTOR as f64;
        let lng = base_ll.lng()
            + self.lon_offset7 as f64 * midgard::constants::K_METERS_PER_DEGREE_LNG_AT_EQUATOR
                / K_HEADING_SHRINK_FACTOR as f64;
        PointLL::new(lat, lng)
    }
}
