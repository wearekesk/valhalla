// DirectedEdge placeholder — full binary layout defined in valhalla/baldr/directededge.h
// ~250 bitfield members, frozen binary layout, 64 bytes (512 bits) per edge.
//
// For the full implementation, each bitfield must match C++ GCC/Clang packing
// on little-endian exactly. This stub provides the struct definition needed
// by reader.rs and other modules until the full binary parser is added.

use crate::graph_id::GraphId;

/// DirectedEdge — one direction of a road segment.
///
/// Binary layout: 64 bytes (512 bits), bit-packed matching C++ layout.
/// Only fields needed by reader.rs are implemented here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DirectedEdge {
    // Packed representation (matches C++ bitfield layout)
    // Fields accessed via methods for now; full bit-parsing added later.
    _data: u64,
}

impl DirectedEdge {
    /// Size in bytes — must match C++
    pub const SIZE: usize = 64;

    /// Construct from raw tile bytes.
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(bytes.len() >= 8, "DirectedEdge needs at least 8 bytes");
        Self {
            _data: u64::from_le_bytes(bytes[..8].try_into().unwrap_or([0; 8])),
        }
    }

    /// Get the end node GraphId.
    #[inline]
    pub fn endnode(&self) -> GraphId {
        // Top 46 bits of first 6 bytes (little-endian)
        // Full implementation: extract 46-bit field
        GraphId::default()
    }

    /// Free flow speed in kph.
    #[inline]
    pub fn free_flow_speed(&self) -> u32 {
        0
    }

    /// Constrained flow speed in kph.
    #[inline]
    pub fn constrained_flow_speed(&self) -> u32 {
        0
    }

    /// Has predicted speed data.
    #[inline]
    pub fn has_predicted_speed(&self) -> bool {
        false
    }

    /// Edge info offset.
    #[inline]
    pub fn edgeinfo_offset(&self) -> u64 {
        0
    }

    /// Access restriction mask.
    #[inline]
    pub fn access_restriction(&self) -> u32 {
        0
    }

    /// Has sign.
    #[inline]
    pub fn sign(&self) -> bool {
        false
    }

    /// Has lane connectivity.
    #[inline]
    pub fn laneconnectivity(&self) -> bool {
        false
    }

    /// Length in meters.
    #[inline]
    pub fn length(&self) -> u32 {
        0
    }

    /// Weighted grade (per mille).
    #[inline]
    pub fn weighted_grade(&self) -> i32 {
        0
    }

    /// Max up slope (degrees).
    #[inline]
    pub fn max_up_slope(&self) -> i32 {
        0
    }

    /// Max down slope (degrees).
    #[inline]
    pub fn max_down_slope(&self) -> i32 {
        0
    }

    /// Curvature factor.
    #[inline]
    pub fn curvature(&self) -> u32 {
        0
    }

    /// Is dead end.
    #[inline]
    pub fn deadend(&self) -> bool {
        false
    }

    /// Is toll road.
    #[inline]
    pub fn toll(&self) -> bool {
        false
    }

    /// Is destination only.
    #[inline]
    pub fn destonly(&self) -> bool {
        false
    }

    /// Is destination only for HGV.
    #[inline]
    pub fn destonly_hgv(&self) -> bool {
        false
    }

    /// Is tunnel.
    #[inline]
    pub fn tunnel(&self) -> bool {
        false
    }

    /// Is bridge.
    #[inline]
    pub fn bridge(&self) -> bool {
        false
    }

    /// Is indoor.
    #[inline]
    pub fn indoor(&self) -> bool {
        false
    }

    /// HOV type.
    #[inline]
    pub fn hov_type(&self) -> u8 {
        0
    }

    /// Is HOV only.
    #[inline]
    pub fn is_hov_only(&self) -> bool {
        false
    }

    /// Is roundabout.
    #[inline]
    pub fn roundabout(&self) -> bool {
        false
    }

    /// Has traffic signal.
    #[inline]
    pub fn traffic_signal(&self) -> bool {
        false
    }

    /// Has stop sign.
    #[inline]
    pub fn stop_sign(&self) -> bool {
        false
    }

    /// Has yield sign.
    #[inline]
    pub fn yield_sign(&self) -> bool {
        false
    }

    /// Is forward direction.
    #[inline]
    pub fn forward(&self) -> bool {
        true
    }

    /// Is not through.
    #[inline]
    pub fn not_thru(&self) -> bool {
        false
    }

    /// Index of opposite edge.
    #[inline]
    pub fn opp_index(&self) -> u32 {
        0
    }

    /// Cycle lane type.
    #[inline]
    pub fn cyclelane(&self) -> u8 {
        0
    }

    /// Is bike network.
    #[inline]
    pub fn bike_network(&self) -> bool {
        false
    }

    /// Is truck route.
    #[inline]
    pub fn truck_route(&self) -> bool {
        false
    }

    /// Lane count.
    #[inline]
    pub fn lanecount(&self) -> u32 {
        0
    }

    /// Restrictions mask.
    #[inline]
    pub fn restrictions(&self) -> u32 {
        0
    }

    /// Use type.
    #[inline]
    pub fn use_(&self) -> u8 {
        0
    }

    /// Can form shortcut.
    #[inline]
    pub fn can_form_shortcut(&self) -> bool {
        true
    }

    /// Is road (not path, cycleway, etc.).
    #[inline]
    pub fn is_road(&self) -> bool {
        true
    }

    /// Is transit line.
    #[inline]
    pub fn is_transit_line(&self) -> bool {
        false
    }

    /// Speed type.
    #[inline]
    pub fn speed_type(&self) -> u8 {
        0
    }

    /// Is country crossing.
    #[inline]
    pub fn ctry_crossing(&self) -> bool {
        false
    }

    /// Forward access mask.
    #[inline]
    pub fn forwardaccess(&self) -> u32 {
        0
    }

    /// Reverse access mask.
    #[inline]
    pub fn reverseaccess(&self) -> u32 {
        0
    }

    /// Speed in kph.
    #[inline]
    pub fn speed(&self) -> u32 {
        0
    }

    /// Truck speed in kph.
    #[inline]
    pub fn truck_speed(&self) -> u32 {
        0
    }

    /// Road class.
    #[inline]
    pub fn classification(&self) -> u8 {
        0
    }

    /// SAC scale.
    #[inline]
    pub fn sac_scale(&self) -> u8 {
        0
    }

    /// Name consistency flag.
    #[inline]
    pub fn name_consistency(&self) -> bool {
        true
    }

    /// Is unpaved.
    #[inline]
    pub fn unpaved(&self) -> bool {
        false
    }

    /// Surface type.
    #[inline]
    pub fn surface(&self) -> u8 {
        0
    }

    /// Is link road.
    #[inline]
    pub fn link(&self) -> bool {
        false
    }

    /// Is internal intersection edge.
    #[inline]
    pub fn internal(&self) -> bool {
        false
    }

    /// Start restriction index.
    #[inline]
    pub fn start_restriction(&self) -> u32 {
        0
    }

    /// End restriction index.
    #[inline]
    pub fn end_restriction(&self) -> u32 {
        0
    }

    /// Is part of complex restriction.
    #[inline]
    pub fn part_of_complex_restriction(&self) -> bool {
        false
    }

    /// Is shoulder.
    #[inline]
    pub fn shoulder(&self) -> bool {
        false
    }

    /// Is dismount.
    #[inline]
    pub fn dismount(&self) -> bool {
        false
    }

    /// Use sidepath.
    #[inline]
    pub fn use_sidepath(&self) -> bool {
        false
    }

    /// Density at edge.
    #[inline]
    pub fn density(&self) -> u32 {
        0
    }

    /// Has name.
    #[inline]
    pub fn named(&self) -> bool {
        false
    }

    /// Sidewalk left.
    #[inline]
    pub fn sidewalk_left(&self) -> bool {
        false
    }

    /// Sidewalk right.
    #[inline]
    pub fn sidewalk_right(&self) -> bool {
        false
    }

    /// Turn type.
    #[inline]
    pub fn turntype(&self) -> u32 {
        0
    }

    /// Edge to left.
    #[inline]
    pub fn edge_to_left(&self) -> bool {
        false
    }

    /// Stop impact.
    #[inline]
    pub fn stopimpact(&self) -> u32 {
        0
    }

    /// Line ID (for transit).
    #[inline]
    pub fn lineid(&self) -> u32 {
        0
    }

    /// Edge to right.
    #[inline]
    pub fn edge_to_right(&self) -> bool {
        false
    }

    /// Local edge index.
    #[inline]
    pub fn localedgeidx(&self) -> u32 {
        0
    }

    /// Opposite local index.
    #[inline]
    pub fn opp_local_idx(&self) -> u32 {
        0
    }

    /// Hierarchy level (for shortcuts).
    #[inline]
    pub fn shortcut(&self) -> u32 {
        0
    }

    /// Road class for shortcuts.
    #[inline]
    pub fn hierarchy_roadclass(&self) -> u8 {
        0
    }

    /// Is shortcut.
    #[inline]
    pub fn is_shortcut(&self) -> bool {
        false
    }

    /// Superseded count.
    #[inline]
    pub fn superseded(&self) -> u32 {
        0
    }

    /// Superseded index.
    #[inline]
    pub fn superseded_idx(&self) -> u32 {
        0
    }

    /// Leaves tile.
    #[inline]
    pub fn leaves_tile(&self) -> bool {
        false
    }

    /// Is BSS connection.
    #[inline]
    pub fn bss_connection(&self) -> bool {
        false
    }

    /// Is lit.
    #[inline]
    pub fn lit(&self) -> bool {
        false
    }
}

/// Extended DirectedEdge for additional data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct DirectedEdgeExt {
    pub spare0: u64,
}

impl DirectedEdgeExt {
    pub const SIZE: usize = 8;
}
