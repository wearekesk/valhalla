//! Port of `valhalla/baldr/nodeinfo.h` / `src/baldr/nodeinfo.cc` (32 bytes on disk).

use crate::bitfield;
use crate::bitfield::overwrite_bits;
use crate::error::{Error, Result};
use crate::graphconstants::{
    IntersectionType, K_ALL_ACCESS, K_MAX_DENSITY, K_MAX_GRAPH_ID, NodeType, Traversability,
};
use midgard::PointLL;

pub const K_MAX_EDGES_PER_NODE: u32 = 127;
pub const K_MAX_ADMINS_PER_TILE: u32 = 4095;
pub const K_MAX_TIME_ZONE_ID_EXT1: u32 = 1023;
pub const K_MAX_LOCAL_EDGE_INDEX: u32 = 7;
pub const K_NODE_MAX_STORED_ELEVATION: u32 = 32767;
pub const K_NODE_ELEVATION_PRECISION: f32 = 0.25;
pub const K_NODE_MIN_ELEVATION: f32 = -500.0;
pub const K_NODE_MAX_ELEVATION: f32 =
    K_NODE_MIN_ELEVATION + (K_NODE_ELEVATION_PRECISION * K_NODE_MAX_STORED_ELEVATION as f32);
pub const K_HEADING_SHRINK_FACTOR: f32 = 255.0 / 359.0;
pub const K_HEADING_EXPAND_FACTOR: f32 = 359.0 / 255.0;

/// An intersection: its position, access, and the range of its outbound directed edges.
#[derive(Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct NodeInfo {
    w0: u64,
    w1: u64,
    w2: u64,
    /// Per-local-edge headings, or a transit connection way id / packed point (bit 63 set).
    headings: u64,
}

const _: () = assert!(std::mem::size_of::<NodeInfo>() == 32);

bitfield! { NodeInfo {
    w0: u64 {
        lat_offset -> u32, set_lat_offset: 22,
        lat_offset7 -> u32, set_lat_offset7: 4,
        lon_offset -> u32, set_lon_offset: 22,
        lon_offset7 -> u32, set_lon_offset7: 4,
        pub access -> u16, set_access_bits: 12,
    }
    w1: u64 {
        pub edge_index -> u32, set_edge_index_bits: 21,
        pub edge_count -> u32, set_edge_count_bits: 7,
        pub admin_index -> u32, set_admin_index_bits: 12,
        timezone_bits -> u32, set_timezone_bits: 9,
        pub intersection -> IntersectionType, pub set_intersection: 4,
        pub node_type -> NodeType, pub set_type: 4,
        pub density -> u32, set_density_bits: 4,
        pub traffic_signal -> bool, pub set_traffic_signal: 1,
        pub mode_change -> bool, pub set_mode_change: 1,
        pub named_intersection -> bool, pub set_named_intersection: 1,
    }
    w2: u64 {
        pub transition_index -> u32, pub set_transition_index: 21,
        pub transition_count -> u32, pub set_transition_count: 3,
        local_driveability_bits -> u32, set_local_driveability_bits: 16,
        local_edge_count_bits -> u32, set_local_edge_count_bits: 3,
        pub drive_on_right -> bool, pub set_drive_on_right: 1,
        pub tagged_access -> bool, pub set_tagged_access: 1,
        pub private_access -> bool, pub set_private_access: 1,
        pub cash_only_toll -> bool, pub set_cash_only_toll: 1,
        elevation_bits -> u32, set_elevation_bits: 15,
        timezone_ext_1 -> u32, set_timezone_ext_1: 1,
        spare2 -> u64, set_spare2: 1,
    }
}}

impl std::fmt::Debug for NodeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeInfo")
            .field("edge_index", &self.edge_index())
            .field("edge_count", &self.edge_count())
            .field("access", &self.access())
            .field("type", &self.node_type())
            .field("transition_index", &self.transition_index())
            .field("transition_count", &self.transition_count())
            .finish_non_exhaustive()
    }
}

/// `explicit operator uint64_t()` of `PointLL`: 32-bit lon, 31-bit lat at 7 digits.
#[must_use]
pub fn pointll_to_u64(p: PointLL) -> u64 {
    // C++ truncates each coordinate to an integer before adding the offset.
    let lon = ((p.lng() * 1e7) as i64 as u64).wrapping_add(1_800_000_000) & ((1u64 << 32) - 1);
    let lat = ((p.lat() * 1e7) as i64 as u64).wrapping_add(900_000_000) & ((1u64 << 31) - 1);
    (lon << 31) | lat
}

/// `explicit GeoPoint(uint64_t)`.
#[must_use]
pub fn pointll_from_u64(encoded: u64) -> PointLL {
    let lon = (((encoded >> 31) & ((1u64 << 32) - 1)) as i64 as f64 - 180.0 * 1e7) * 1e-7;
    let lat = (((encoded & ((1u64 << 31) - 1)) as i64) as f64 - 90.0 * 1e7) * 1e-7;
    PointLL::new(lon, lat)
}

impl NodeInfo {
    /// Port of the full C++ constructor.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn new(
        tile_corner: PointLL,
        ll: PointLL,
        access: u32,
        node_type: NodeType,
        traffic_signal: bool,
        tagged_access: bool,
        private_access: bool,
        cash_only_toll: bool,
    ) -> Self {
        let mut n = Self::default();
        n.set_latlng(tile_corner, ll);
        n.set_access(access);
        n.set_type(node_type);
        n.set_traffic_signal(traffic_signal);
        n.set_tagged_access(tagged_access);
        n.set_private_access(private_access);
        n.set_cash_only_toll(cash_only_toll);
        n
    }

    /// Absolute position given the tile's base (south-west) corner.
    #[inline]
    #[must_use]
    pub fn latlng(&self, tile_corner: PointLL) -> PointLL {
        PointLL::new(
            tile_corner.lng()
                + (f64::from(self.lon_offset()) * 1e-6 + f64::from(self.lon_offset7()) * 1e-7),
            tile_corner.lat()
                + (f64::from(self.lat_offset()) * 1e-6 + f64::from(self.lat_offset7()) * 1e-7),
        )
    }

    pub fn set_latlng(&mut self, tile_corner: PointLL, ll: PointLL) {
        self.set_lat_offset(0);
        if ll.lat() > tile_corner.lat() {
            let lat = ((ll.lat() - tile_corner.lat()) / 1e-7).round();
            let hi = (lat / 10.0) as u32;
            self.set_lat_offset(hi);
            self.set_lat_offset7((lat - f64::from(self.lat_offset()) * 10.0) as u32);
        }
        self.set_lon_offset(0);
        if ll.lng() > tile_corner.lng() {
            let lon = ((ll.lng() - tile_corner.lng()) / 1e-7).round();
            let hi = (lon / 10.0) as u32;
            self.set_lon_offset(hi);
            self.set_lon_offset7((lon - f64::from(self.lon_offset()) * 10.0) as u32);
        }
    }

    pub fn set_edge_index(&mut self, edge_index: u32) -> Result<()> {
        if edge_index > K_MAX_GRAPH_ID {
            return Err(Error::runtime("NodeInfo: edge index exceeds max"));
        }
        self.set_edge_index_bits(edge_index);
        Ok(())
    }

    pub fn set_edge_count(&mut self, edge_count: u32) {
        if edge_count > K_MAX_EDGES_PER_NODE {
            tracing::error!("NodeInfo: edge count exceeds max: {edge_count}");
            self.set_edge_count_bits(K_MAX_EDGES_PER_NODE);
        } else {
            self.set_edge_count_bits(edge_count);
        }
    }

    pub fn set_access(&mut self, access: u32) {
        if access > u32::from(K_ALL_ACCESS) {
            tracing::error!("NodeInfo: access exceeds maximum allowed: {access}");
            self.set_access_bits((access & u32::from(K_ALL_ACCESS)) as u16);
        } else {
            self.set_access_bits(access as u16);
        }
    }

    pub fn set_admin_index(&mut self, admin_index: u16) {
        if u32::from(admin_index) > K_MAX_ADMINS_PER_TILE {
            tracing::error!("NodeInfo: admin index exceeds max: {admin_index}");
            self.set_admin_index_bits(K_MAX_ADMINS_PER_TILE);
        } else {
            self.set_admin_index_bits(u32::from(admin_index));
        }
    }

    /// Time zone index (9 bits plus one extension bit).
    #[must_use]
    pub fn timezone(&self) -> u32 {
        self.timezone_bits() | (self.timezone_ext_1() << 9)
    }

    pub fn set_timezone(&mut self, tz_idx: u32) -> Result<()> {
        if tz_idx > K_MAX_TIME_ZONE_ID_EXT1 {
            return Err(Error::runtime(format!(
                "NodeInfo: timezone index exceeds max: {tz_idx}"
            )));
        }
        self.set_timezone_bits(tz_idx & ((1 << 9) - 1));
        self.set_timezone_ext_1((tz_idx & (1 << 9)) >> 9);
        Ok(())
    }

    #[must_use]
    pub fn local_driveability(&self, localidx: u32) -> Traversability {
        let s = localidx * 2;
        Traversability(((self.local_driveability_bits() & 3u32.wrapping_shl(s)) >> s) as u8)
    }

    pub fn set_local_driveability(&mut self, localidx: u32, t: Traversability) {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Exceeding max local index on set_local_driveability - skip");
        } else {
            let v = overwrite_bits(self.local_driveability_bits(), u32::from(t.0), localidx, 2);
            self.set_local_driveability_bits(v);
        }
    }

    pub fn set_density(&mut self, density: u32) {
        self.set_density_bits(density.min(K_MAX_DENSITY));
    }

    #[must_use]
    pub fn can_contract(&self) -> bool {
        let t = self.node_type();
        self.edge_count() >= 2
            && self.intersection() != IntersectionType::Fork
            && t != NodeType::Gate
            && t != NodeType::TollBooth
            && t != NodeType::TollGantry
            && t != NodeType::SumpBuster
    }

    #[must_use]
    pub fn is_transit(&self) -> bool {
        self.node_type() == NodeType::MultiUseTransitPlatform
    }

    /// Number of regular edges across all levels.
    #[must_use]
    pub fn local_edge_count(&self) -> u32 {
        self.local_edge_count_bits() + 1
    }

    pub fn set_local_edge_count(&mut self, n: u32) {
        if n > K_MAX_LOCAL_EDGE_INDEX + 1 {
            self.set_local_edge_count_bits(K_MAX_LOCAL_EDGE_INDEX);
        } else if n == 0 {
            tracing::error!("Node with 0 local edges found");
        } else {
            self.set_local_edge_count_bits(n - 1);
        }
    }

    /// Elevation in meters at 0.25 m precision.
    #[must_use]
    pub fn elevation(&self) -> f32 {
        K_NODE_MIN_ELEVATION + (self.elevation_bits() as f32 * K_NODE_ELEVATION_PRECISION)
    }

    pub fn set_elevation(&mut self, elevation: f32) {
        if elevation < K_NODE_MIN_ELEVATION {
            self.set_elevation_bits(0);
        } else {
            let elev =
                ((elevation - K_NODE_MIN_ELEVATION) / K_NODE_ELEVATION_PRECISION).round() as u32;
            self.set_elevation_bits(elev.min(K_NODE_MAX_STORED_ELEVATION));
        }
    }

    /// Transit stop index; shares storage with `transition_index`.
    #[must_use]
    pub fn stop_index(&self) -> u32 {
        self.transition_index()
    }

    pub fn set_stop_index(&mut self, stop_index: u32) {
        self.set_transition_index(stop_index);
    }

    #[must_use]
    pub fn connecting_wayid(&self) -> u64 {
        if self.headings >> 63 != 0 {
            0
        } else {
            self.headings
        }
    }

    pub fn set_connecting_wayid(&mut self, wayid: u64) -> Result<()> {
        if wayid >> 63 != 0 {
            return Err(Error::logic(
                "Way ids larger than 63 bits are not allowed for transit connections",
            ));
        }
        self.headings = wayid;
        Ok(())
    }

    /// The transit connection point, or an invalid point when none is stored.
    #[must_use]
    pub fn connecting_point(&self) -> PointLL {
        if self.headings >> 63 != 0 {
            pointll_from_u64(self.headings)
        } else {
            PointLL::default()
        }
    }

    pub fn set_connecting_point(&mut self, p: PointLL) -> Result<()> {
        if !p.in_range() {
            return Err(Error::logic(
                "Invalid coordinates are not allowed for transit connections",
            ));
        }
        self.headings = pointll_to_u64(p) | (1u64 << 63);
        Ok(())
    }

    /// Heading in degrees of the local edge at `localidx` (0 when out of range).
    #[inline]
    #[must_use]
    pub fn heading(&self, localidx: u32) -> u32 {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::debug!(
                "Local index {localidx} exceeds max value of {K_MAX_LOCAL_EDGE_INDEX}, returning heading of 0"
            );
            return 0;
        }
        let shift = u64::from(localidx) * 8;
        let raw = (self.headings & (255u64 << shift)) >> shift;
        (raw as f32 * K_HEADING_EXPAND_FACTOR).round() as u32
    }

    /// Ors the compressed heading into its slot, like the C++ (an existing value is not cleared).
    pub fn set_heading(&mut self, localidx: u32, heading: u32) {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Local index exceeds max in set_heading, skip");
        } else {
            let hdg = ((heading % 360) as f32 * K_HEADING_SHRINK_FACTOR).round() as u64;
            self.headings |= hdg << (u64::from(localidx) * 8);
        }
    }

    /// The raw headings word.
    #[must_use]
    pub fn headings(&self) -> u64 {
        self.headings
    }
}

impl NodeInfo {
    /// `NodeInfo::json`: the members of an already open object; `tile` is the node's tile.
    ///
    /// # Errors
    /// The node's admin record is missing from `tile`.
    pub fn json(
        &self,
        tile: &crate::graph_tile::GraphTile,
        writer: &mut json::WriterWrapper,
    ) -> Result<()> {
        use crate::graphconstants::{
            IntersectionType, K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS,
            K_HOV_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS,
            NodeType,
        };
        let ll = self.latlng(tile.header().base_ll());

        writer.set_precision(6);
        writer.kv("lon", &ll.first);
        writer.kv("lat", &ll.second);
        writer.set_precision(2);
        writer.kv("elevation", &self.elevation());
        writer.set_precision(3);

        writer.kv("edge_count", &u64::from(self.edge_count()));

        let access = self.access();
        let has = |mask: u16| access & mask != 0;
        writer.start_object_named("access");
        writer.kv("bicycle", &has(K_BICYCLE_ACCESS));
        writer.kv("bus", &has(K_BUS_ACCESS));
        writer.kv("car", &has(K_AUTO_ACCESS));
        writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
        writer.kv("HOV", &has(K_HOV_ACCESS));
        writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
        writer.kv("taxi", &has(K_TAXI_ACCESS));
        writer.kv("truck", &has(K_TRUCK_ACCESS));
        writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
        writer.end_object();

        writer.kv("tagged_access", &self.tagged_access());
        writer.kv(
            "intersection_type",
            IntersectionType::as_str(self.intersection()),
        );

        let admin = tile.admininfo(self.admin_index() as usize)?;
        writer.start_object_named("administrative");
        writer.kv("iso_3166-1", admin.country_iso());
        writer.kv("country", admin.country_text());
        writer.kv("iso_3166-2", admin.state_iso());
        writer.kv("state", admin.state_text());
        if let Some(tz) = crate::datetime::get_tz_db().from_index(self.timezone() as usize) {
            writer.kv("time_zone_name", tz.name());
        }
        writer.end_object();

        writer.kv("density", &u64::from(self.density()));
        writer.kv("local_edge_count", &u64::from(self.local_edge_count()));
        writer.kv("drive_on_right", &self.drive_on_right());
        writer.kv("mode_change", &self.mode_change());
        writer.kv("private_access", &self.private_access());
        writer.kv("traffic_signal", &self.traffic_signal());
        writer.kv("type", NodeType::as_str(self.node_type()));
        writer.kv("transition_count", &u64::from(self.transition_count()));
        writer.kv("named_intersection", &self.named_intersection());

        if self.is_transit() {
            writer.kv("stop_index", &u64::from(self.stop_index()));
        }
        Ok(())
    }
}
