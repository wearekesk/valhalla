//! Port of `valhalla/baldr/graphtileheader.h` / `src/baldr/graphtileheader.cc` (272 bytes).

use crate::bitfield;
use crate::error::{Error, Result};
use crate::graph_id::GraphId;
use crate::graphconstants::{
    K_MAX_DENSITY, K_MAX_GRAPH_ID, K_MAX_TRANSFERS, K_MAX_TRANSIT_DEPARTURES, K_MAX_TRANSIT_ROUTES,
    K_MAX_TRANSIT_SCHEDULES, K_MAX_TRANSIT_STOPS, K_TILE_HASH_BITS,
};
use midgard::PointLL;

pub const K_EMPTY_SLOTS: usize = 10;
pub const K_MAX_VERSION_SIZE: usize = 16;
pub const K_MAX_QUALITY_MEASURE: u32 = 15;
pub const K_MAX_NODE_TRANSITIONS: u32 = 4_194_303;
pub const K_MAX_SIGNS: u32 = 16_777_215;
pub const K_BINS_DIM: usize = 5;
pub const K_BIN_COUNT: usize = K_BINS_DIM * K_BINS_DIM;

/// `VALHALLA_VERSION` of the C++ release this port mirrors; written into new tile headers.
pub const VALHALLA_VERSION: &str = "3.9.3";
pub const VALHALLA_VERSION_MAJOR: u32 = 3;

/// Summary information about a graph tile: counts and offsets of every section.
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct GraphTileHeader {
    w0: u64,
    base_ll: [f32; 2],
    version: [u8; K_MAX_VERSION_SIZE],
    dataset_id: u64,
    w1: u64,
    w2: u32,
    w3: u32,
    w4: u64,
    w5: u64,
    w6: u64,
    spareword0: u64,
    checksum: u64,
    complex_restriction_forward_offset: u32,
    complex_restriction_reverse_offset: u32,
    edgeinfo_offset: u32,
    textlist_offset: u32,
    date_created: u32,
    bin_offsets: [u32; K_BIN_COUNT],
    lane_connectivity_offset: u32,
    predictedspeeds_offset: u32,
    tile_size: u32,
    boundingcircles_offset: u32,
    empty_slots: [u32; K_EMPTY_SLOTS],
}

const _: () = assert!(std::mem::size_of::<GraphTileHeader>() == 272);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, base_ll) == 8);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, dataset_id) == 32);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, w2) == 48);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, checksum) == 88);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, bin_offsets) == 116);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, tile_size) == 224);
const _: () = assert!(std::mem::offset_of!(GraphTileHeader, empty_slots) == 232);

bitfield! { GraphTileHeader {
    w0: u64 {
        graphid_bits -> u64, set_graphid_bits: 46,
        pub density -> u32, set_density_bits: 4,
        pub name_quality -> u32, set_name_quality_bits: 4,
        pub speed_quality -> u32, set_speed_quality_bits: 4,
        pub exit_quality -> u32, set_exit_quality_bits: 4,
        pub has_elevation -> bool, pub set_has_elevation: 1,
        pub has_ext_directededge -> bool, pub set_has_ext_directededge: 1,
    }
    w1: u64 {
        pub nodecount -> u32, set_nodecount_bits: 21,
        pub directededgecount -> u32, set_directededgecount_bits: 21,
        pub predictedspeeds_count -> u32, set_predictedspeeds_count_bits: 21,
        spare1 -> u64, set_spare1: 1,
    }
    w2: u32 {
        pub transitioncount -> u32, set_transitioncount_bits: 22,
        spare3 -> u32, set_spare3: 10,
    }
    w3: u32 {
        pub turnlane_count -> u32, pub set_turnlane_count: 21,
        spare4 -> u32, set_spare4: 11,
    }
    w4: u64 {
        pub transfercount -> u32, set_transfercount_bits: 16,
        spare2 -> u64, set_spare2: 7,
        pub departurecount -> u32, set_departurecount_bits: 24,
        pub stopcount -> u32, set_stopcount_bits: 16,
        spare5 -> u64, set_spare5: 1,
    }
    w5: u64 {
        pub routecount -> u32, set_routecount_bits: 12,
        pub schedulecount -> u32, set_schedulecount_bits: 12,
        pub signcount -> u32, set_signcount_bits: 24,
        spare6 -> u64, set_spare6: 16,
    }
    w6: u64 {
        pub access_restriction_count -> u32, pub set_access_restriction_count: 24,
        pub admincount -> u32, pub set_admincount: 16,
        spare7 -> u64, set_spare7: 24,
    }
}}

impl Default for GraphTileHeader {
    /// Zeroed with the version string set, like the C++ constructor.
    fn default() -> Self {
        let mut h: Self = bytemuck::Zeroable::zeroed();
        h.set_version(VALHALLA_VERSION);
        h
    }
}

impl std::fmt::Debug for GraphTileHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphTileHeader")
            .field("graphid", &self.graphid())
            .field("version", &self.version())
            .field("nodecount", &self.nodecount())
            .field("directededgecount", &self.directededgecount())
            .field("end_offset", &self.end_offset())
            .finish_non_exhaustive()
    }
}

macro_rules! plain_u32 {
    ($($get:ident, $set:ident;)*) => {$(
        #[inline]
        #[must_use]
        pub fn $get(&self) -> u32 { self.$get }
        #[inline]
        pub fn $set(&mut self, offset: u32) { self.$get = offset; }
    )*};
}

impl GraphTileHeader {
    #[must_use]
    pub fn graphid(&self) -> GraphId {
        GraphId::from_value(self.graphid_bits())
    }

    pub fn set_graphid(&mut self, graphid: GraphId) {
        self.set_graphid_bits(graphid.value);
    }

    pub fn set_density(&mut self, density: u32) {
        self.set_density_bits(density.min(K_MAX_DENSITY));
    }

    pub fn set_name_quality(&mut self, q: u32) {
        self.set_name_quality_bits(q.min(K_MAX_QUALITY_MEASURE));
    }

    pub fn set_speed_quality(&mut self, q: u32) {
        self.set_speed_quality_bits(q.min(K_MAX_QUALITY_MEASURE));
    }

    pub fn set_exit_quality(&mut self, q: u32) {
        self.set_exit_quality_bits(q.min(K_MAX_QUALITY_MEASURE));
    }

    /// South-west corner of the tile, stored as two floats.
    #[must_use]
    pub fn base_ll(&self) -> PointLL {
        PointLL::new(f64::from(self.base_ll[0]), f64::from(self.base_ll[1]))
    }

    pub fn set_base_ll(&mut self, ll: PointLL) {
        self.base_ll = [ll.lng() as f32, ll.lat() as f32];
    }

    /// The version string, up to the first NUL.
    #[must_use]
    pub fn version(&self) -> &str {
        let end = self
            .version
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(K_MAX_VERSION_SIZE);
        std::str::from_utf8(&self.version[..end]).unwrap_or("")
    }

    /// The raw 16 version bytes.
    #[must_use]
    pub fn version_bytes(&self) -> &[u8; K_MAX_VERSION_SIZE] {
        &self.version
    }

    /// Copies at most 16 bytes and always NUL-terminates the last byte.
    pub fn set_version(&mut self, version: &str) {
        self.version = [0; K_MAX_VERSION_SIZE];
        let n = version.len().min(K_MAX_VERSION_SIZE);
        self.version[..n].copy_from_slice(&version.as_bytes()[..n]);
        self.version[K_MAX_VERSION_SIZE - 1] = 0;
    }

    #[must_use]
    pub fn dataset_id(&self) -> u64 {
        self.dataset_id
    }

    pub fn set_dataset_id(&mut self, id: u64) {
        self.dataset_id = id;
    }

    pub fn set_nodecount(&mut self, count: u32) {
        if count > K_MAX_GRAPH_ID {
            tracing::error!("Tile exceeded maximum node count: {count}");
        }
        self.set_nodecount_bits(count);
    }

    pub fn set_directededgecount(&mut self, count: u32) {
        if count > K_MAX_GRAPH_ID {
            tracing::error!("Tile exceeded maximum directededge count: {count}");
        }
        self.set_directededgecount_bits(count);
    }

    #[must_use]
    pub fn has_bounding_circles(&self) -> bool {
        self.boundingcircles_offset != 0 && self.boundingcircles_offset != self.tile_size
    }

    pub fn set_predictedspeeds_count(&mut self, count: u32) {
        if count > K_MAX_GRAPH_ID {
            tracing::error!("Tile exceeded maximum predicted speed count: {count}");
        }
        self.set_predictedspeeds_count_bits(count);
    }

    pub fn set_transitioncount(&mut self, count: u32) {
        if count > K_MAX_NODE_TRANSITIONS {
            tracing::error!("Tile exceeded maximum node transition count: {count}");
        }
        self.set_transitioncount_bits(count);
    }

    pub fn set_signcount(&mut self, count: u32) {
        if count > K_MAX_SIGNS {
            tracing::error!("Tile exceeded maximum node transition count: {count}");
        }
        self.set_signcount_bits(count);
    }

    pub fn set_departurecount(&mut self, departures: u32) -> Result<()> {
        if departures > K_MAX_TRANSIT_DEPARTURES {
            return Err(Error::runtime(
                "Exceeding maximum number of transit departures per tile",
            ));
        }
        self.set_departurecount_bits(departures);
        Ok(())
    }

    pub fn set_stopcount(&mut self, stops: u32) -> Result<()> {
        if stops > K_MAX_TRANSIT_STOPS {
            return Err(Error::runtime(
                "Exceeding maximum number of transit stops per tile",
            ));
        }
        self.set_stopcount_bits(stops);
        Ok(())
    }

    pub fn set_routecount(&mut self, routes: u32) -> Result<()> {
        if routes > K_MAX_TRANSIT_ROUTES {
            return Err(Error::runtime(
                "Exceeding maximum number of transit routes per tile",
            ));
        }
        self.set_routecount_bits(routes);
        Ok(())
    }

    pub fn set_schedulecount(&mut self, schedules: u32) -> Result<()> {
        if schedules > K_MAX_TRANSIT_SCHEDULES {
            return Err(Error::runtime(
                "Exceeding maximum number of transit schedule entries per tile",
            ));
        }
        self.set_schedulecount_bits(schedules);
        Ok(())
    }

    pub fn set_transfercount(&mut self, transfers: u32) -> Result<()> {
        if transfers > K_MAX_TRANSFERS {
            return Err(Error::runtime(
                "Exceeding maximum number of transit transfer entries per tile",
            ));
        }
        self.set_transfercount_bits(transfers);
        Ok(())
    }

    plain_u32! {
        complex_restriction_forward_offset, set_complex_restriction_forward_offset;
        complex_restriction_reverse_offset, set_complex_restriction_reverse_offset;
        edgeinfo_offset, set_edgeinfo_offset;
        textlist_offset, set_textlist_offset;
        date_created, set_date_created;
        lane_connectivity_offset, set_lane_connectivity_offset;
        predictedspeeds_offset, set_predictedspeeds_offset;
    }

    /// `[begin, end)` edge-bin indices for the bin at `column`, `row`.
    pub fn bin_offset_at(&self, column: usize, row: usize) -> Result<(u32, u32)> {
        self.bin_offset(row * K_BINS_DIM + column)
    }

    /// `[begin, end)` edge-bin indices for bin `index`.
    pub fn bin_offset(&self, index: usize) -> Result<(u32, u32)> {
        if index < K_BIN_COUNT {
            let begin = if index == 0 {
                0
            } else {
                self.bin_offsets[index - 1]
            };
            Ok((begin, self.bin_offsets[index]))
        } else {
            Err(Error::runtime("Bin out of bounds"))
        }
    }

    #[must_use]
    pub fn edge_bin_offsets(&self) -> &[u32; K_BIN_COUNT] {
        &self.bin_offsets
    }

    pub fn set_edge_bin_offsets(&mut self, offsets: &[u32; K_BIN_COUNT]) {
        self.bin_offsets = *offsets;
    }

    /// Total tile size in bytes.
    #[must_use]
    pub fn end_offset(&self) -> u32 {
        self.tile_size
    }

    pub fn set_end_offset(&mut self, offset: u32) {
        self.tile_size = offset;
    }

    /// Offset of the bounding circles, or 0 when the tile has none.
    #[must_use]
    pub fn bounding_circle_offset(&self) -> u32 {
        if self.boundingcircles_offset == self.tile_size {
            0
        } else {
            self.boundingcircles_offset
        }
    }

    pub fn set_bounding_circle_offset(&mut self, offset: u32) {
        self.boundingcircles_offset = offset;
    }

    /// Low 48 bits of the checksum word: the per-tile data hash.
    #[must_use]
    pub fn tile_checksum(&self) -> u64 {
        self.checksum & ((1u64 << K_TILE_HASH_BITS) - 1)
    }

    pub fn set_raw_checksum(&mut self, checksum: u64) {
        self.checksum = checksum;
    }

    /// The raw checksum word (`build_id << 48 | tile hash`).
    #[must_use]
    pub fn raw_checksum(&self) -> u64 {
        self.checksum
    }

    /// High 16 bits of the checksum word: the tileset build id.
    #[must_use]
    pub fn build_id(&self) -> u16 {
        (self.checksum >> K_TILE_HASH_BITS) as u16
    }

    #[must_use]
    pub fn empty_slots(&self) -> &[u32; K_EMPTY_SLOTS] {
        &self.empty_slots
    }
}
