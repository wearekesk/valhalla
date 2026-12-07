// GraphTileHeader from valhalla/baldr/graphtileheader.h
// Binary tile header with counts and offsets for all tile sections.

use crate::constants::*;
use crate::graph_id::GraphId;
use midgard::pointll::PointLL;

/// Empty slots in header
pub const K_EMPTY_SLOTS: usize = 6;
/// Max version string size
pub const K_MAX_VERSION_SIZE: usize = 64;
/// Max quality measure
pub const K_MAX_QUALITY_MEASURE: u32 = 16777215;
/// Max node transitions
pub const K_MAX_NODE_TRANSITIONS: u32 = 16777215;
/// Max signs
pub const K_MAX_SIGNS: u32 = 16777215;
/// Edge bin dimensions
pub const K_BINS_DIM: usize = 17;
pub const K_BIN_COUNT: usize = K_BINS_DIM * K_BINS_DIM;

/// GraphTileHeader — binary tile header.
///
/// Contains counts for all tile sections plus offset pointers.
/// Defines the memory layout of a tile. Binary layout is frozen.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C, packed)]
pub struct GraphTileHeader {
    // === GRAPHID & QUALITY (32 bytes) ===
    /// GraphId (64 bits)
    pub graphid: u64,
    /// Density (64 bits — first byte is density)
    pub density: u64,
    /// Name quality (64 bits)
    pub name_quality: u64,
    /// Speed quality (64 bits)
    pub speed_quality: u64,
    /// Exit quality (64 bits)
    pub exit_quality: u64,
    /// Has elevation (1 bit)
    pub has_elevation: bool,
    /// Has extended directededge (1 bit)
    pub has_ext_directededge: bool,

    // === BASE LL (16 bytes) ===
    /// Base lat/lng (2 x float32)
    pub base_ll: [f32; 2],

    // === VERSION & DATASET (80 bytes) ===
    /// Version string (64 bytes)
    pub version: [u8; K_MAX_VERSION_SIZE],
    /// Dataset ID (64 bits)
    pub dataset_id: u64,

    // === COUNTS (128 bytes) ===
    /// Node count (64 bits)
    pub nodecount: u64,
    /// Directed edge count (64 bits)
    pub directededgecount: u64,
    /// Predicted speeds count (64 bits)
    pub predictedspeeds_count: u64,
    /// Spare1 (64 bits)
    pub spare1: u64,
    /// Transition count (32 bits)
    pub transitioncount: u32,
    /// Spare3 (32 bits)
    pub spare3: u32,
    /// Turn lane count (32 bits)
    pub turnlane_count: u32,
    /// Spare4 (32 bits)
    pub spare4: u32,
    /// Transfer count (64 bits)
    pub transfercount: u64,
    /// Spare2 (64 bits)
    pub spare2: u64,
    /// Departure count (64 bits)
    pub departurecount: u64,
    /// Stop count (64 bits)
    pub stopcount: u64,
    /// Spare5 (64 bits)
    pub spare5: u64,
    /// Route count (64 bits)
    pub routecount: u64,
    /// Schedule count (64 bits)
    pub schedulecount: u64,
    /// Sign count (64 bits)
    pub signcount: u64,
    /// Spare6 (64 bits)
    pub spare6: u64,
    /// Access restriction count (64 bits)
    pub access_restriction_count: u64,
    /// Admin count (64 bits)
    pub admincount: u64,
    /// Spare7 (64 bits)
    pub spare7: u64,

    // === CHECKSUM & OFFSETS (64 bytes) ===
    /// Spare word 0 (64 bits)
    pub spareword0: u64,
    /// Checksum (64 bits): build_id << 48 | per_tile_data_hash
    pub checksum: u64,
    /// Complex restriction forward offset (32 bits)
    pub complex_restriction_forward_offset: u32,
    /// Complex restriction reverse offset (32 bits)
    pub complex_restriction_reverse_offset: u32,
    /// Edge info offset (32 bits)
    pub edgeinfo_offset: u32,
    /// Text list offset (32 bits)
    pub textlist_offset: u32,
    /// Date created (32 bits)
    pub date_created: u32,

    // === EDGE BINS (68 bytes) ===
    /// Edge bin offsets (17*17 u32s = 289 u32s)
    pub bin_offsets: [u32; K_BIN_COUNT],

    // === LANE CONNECTIVITY & PREDICTED SPEEDS (8 bytes) ===
    /// Lane connectivity offset (32 bits)
    pub lane_connectivity_offset: u32,
    /// Predicted speeds offset (32 bits)
    pub predictedspeeds_offset: u32,

    // === TILE SIZE & BOUNDING CIRCLES (8 bytes) ===
    /// Tile size (32 bits)
    pub tile_size: u32,
    /// Bounding circles offset (32 bits)
    pub boundingcircles_offset: u32,

    // === EMPTY SLOTS ===
    /// Empty slots for future expansion
    pub empty_slots: [u64; K_EMPTY_SLOTS],
}

impl GraphTileHeader {
    /// Size in bytes
    pub const SIZE: usize = 948;

    /// Default value for empty slots
    fn default_empty_slots() -> [u64; K_EMPTY_SLOTS] {
        [0; K_EMPTY_SLOTS]
    }

    /// Default for bin offsets
    fn default_bin_offsets() -> [u32; K_BIN_COUNT] {
        [0; K_BIN_COUNT]
    }

    /// Construct from raw tile bytes.
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(
            bytes.len() >= Self::SIZE,
            "GraphTileHeader requires {} bytes",
            Self::SIZE
        );
        unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const Self) }
    }

    /// Get the GraphId.
    #[inline]
    pub fn graphid(&self) -> GraphId {
        GraphId::from_raw(self.graphid)
    }

    /// Get density.
    #[inline]
    pub fn density(&self) -> u32 {
        (self.density & 0xF) as u32
    }

    /// Get name quality.
    #[inline]
    pub fn name_quality(&self) -> u32 {
        (self.name_quality & 0xFFFFFF) as u32
    }

    /// Get speed quality.
    #[inline]
    pub fn speed_quality(&self) -> u32 {
        (self.speed_quality & 0xFFFFFF) as u32
    }

    /// Get exit quality.
    #[inline]
    pub fn exit_quality(&self) -> u32 {
        (self.exit_quality & 0xFFFFFF) as u32
    }

    /// Has elevation data.
    #[inline]
    pub fn has_elevation(&self) -> bool {
        self.has_elevation
    }

    /// Has extended directed edge.
    #[inline]
    pub fn has_ext_directededge(&self) -> bool {
        self.has_ext_directededge
    }

    /// Base lat/lng.
    #[inline]
    pub fn base_ll(&self) -> PointLL {
        PointLL::new(self.base_ll[0] as f64, self.base_ll[1] as f64)
    }

    /// Version string.
    pub fn version(&self) -> String {
        let end = self
            .version
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.version.len());
        String::from_utf8_lossy(&self.version[..end]).to_string()
    }

    /// Dataset ID.
    #[inline]
    pub fn dataset_id(&self) -> u64 {
        self.dataset_id
    }

    /// Node count.
    #[inline]
    pub fn nodecount(&self) -> u32 {
        (self.nodecount & 0x1FFFFF) as u32 // 21 bits
    }

    /// Directed edge count.
    #[inline]
    pub fn directededgecount(&self) -> u32 {
        (self.directededgecount & 0x1FFFFF) as u32 // 21 bits
    }

    /// Has bounding circles.
    #[inline]
    pub fn has_bounding_circles(&self) -> bool {
        self.boundingcircles_offset != 0
    }

    /// Predicted speeds count.
    #[inline]
    pub fn predictedspeeds_count(&self) -> u32 {
        (self.predictedspeeds_count & 0x1FFFFF) as u32 // 21 bits
    }

    /// Transition count.
    #[inline]
    pub fn transitioncount(&self) -> u32 {
        self.transitioncount
    }

    /// Sign count.
    #[inline]
    pub fn signcount(&self) -> u32 {
        (self.signcount & 0x1FFFFF) as u32 // 21 bits
    }

    /// Departure count.
    #[inline]
    pub fn departurecount(&self) -> u32 {
        (self.departurecount & 0x1FFFFF) as u32 // 21 bits
    }

    /// Stop count.
    #[inline]
    pub fn stopcount(&self) -> u32 {
        (self.stopcount & 0xFFFF) as u32 // 16 bits
    }

    /// Route count.
    #[inline]
    pub fn routecount(&self) -> u32 {
        (self.routecount & 0xFFF) as u32 // 12 bits
    }

    /// Schedule count.
    #[inline]
    pub fn schedulecount(&self) -> u32 {
        (self.schedulecount & 0xFFF) as u32 // 12 bits
    }

    /// Transfer count.
    #[inline]
    pub fn transfercount(&self) -> u32 {
        (self.transfercount & 0xFFFF) as u32 // 16 bits
    }

    /// Access restriction count.
    #[inline]
    pub fn access_restriction_count(&self) -> u32 {
        (self.access_restriction_count & 0xFFFF) as u32 // 16 bits
    }

    /// Admin count.
    #[inline]
    pub fn admincount(&self) -> u32 {
        (self.admincount & 0xFFFF) as u32 // 16 bits
    }

    /// Complex restriction forward offset.
    #[inline]
    pub fn complex_restriction_forward_offset(&self) -> u32 {
        self.complex_restriction_forward_offset
    }

    /// Complex restriction reverse offset.
    #[inline]
    pub fn complex_restriction_reverse_offset(&self) -> u32 {
        self.complex_restriction_reverse_offset
    }

    /// Edge info offset.
    #[inline]
    pub fn edgeinfo_offset(&self) -> u32 {
        self.edgeinfo_offset
    }

    /// Text list offset.
    #[inline]
    pub fn textlist_offset(&self) -> u32 {
        self.textlist_offset
    }

    /// Date created (Unix timestamp).
    #[inline]
    pub fn date_created(&self) -> u32 {
        self.date_created
    }

    /// Get edge bin offset for a given bin index.
    #[inline]
    pub fn bin_offset(&self, i: usize) -> u32 {
        if i < K_BIN_COUNT {
            self.bin_offsets[i]
        } else {
            0
        }
    }

    /// Lane connectivity offset.
    #[inline]
    pub fn lane_connectivity_offset(&self) -> u32 {
        self.lane_connectivity_offset
    }

    /// Turn lane count.
    #[inline]
    pub fn turnlane_count(&self) -> u32 {
        self.turnlane_count
    }

    /// Predicted speeds offset.
    #[inline]
    pub fn predictedspeeds_offset(&self) -> u32 {
        self.predictedspeeds_offset
    }

    /// End offset (tile size).
    #[inline]
    pub fn end_offset(&self) -> u32 {
        self.tile_size
    }

    /// Bounding circle offset.
    #[inline]
    pub fn bounding_circle_offset(&self) -> u32 {
        self.boundingcircles_offset
    }

    /// Tile checksum (48-bit data hash).
    #[inline]
    pub fn tile_checksum(&self) -> u64 {
        self.checksum & 0xFFFFFFFFFFFF // 48 bits
    }

    /// Build ID (16 bits).
    #[inline]
    pub fn build_id(&self) -> u16 {
        (self.checksum >> 48) as u16
    }
}
