//! Port of `valhalla/baldr/directededge.h` / `src/baldr/directededge.cc` (48 bytes on disk).

use crate::bitfield;
use crate::bitfield::{overwrite_bit, overwrite_bits};
use crate::error::{Error, Result};
use crate::graph_id::GraphId;
use crate::graphconstants::{
    CycleLane, HOVEdgeType, K_ALL_ACCESS, K_AUTO_ACCESS, K_HOV_ACCESS, K_MAX_ASSUMED_SPEED,
    K_MAX_CURVATURE_FACTOR, K_MAX_DENSITY, K_MAX_EDGE_INFO_OFFSET, K_MAX_EDGE_LENGTH,
    K_MAX_GRADE_FACTOR, K_MAX_LANE_COUNT, K_MAX_SHORTCUTS_FROM_NODE, K_MAX_STOP_IMPACT,
    K_MAX_TURN_RESTRICTION_EDGES, K_MIN_EDGE_LENGTH, RoadClass, SacScale, SpeedType, Surface, Use,
};
use crate::node_info::{K_MAX_EDGES_PER_NODE, K_MAX_LOCAL_EDGE_INDEX};
use crate::turn::TurnType;

/// One direction of a road segment.
#[derive(Clone, Copy, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct DirectedEdge {
    w0: u64,
    w1: u64,
    w2: u64,
    w3: u64,
    w4: u64,
    /// `StopOrLine` union: either stop impact (24) + edge_to_right (8), or a transit line id.
    stopimpact: u32,
    w5: u32,
}

const _: () = assert!(std::mem::size_of::<DirectedEdge>() == 48);
const _: () = assert!(std::mem::align_of::<DirectedEdge>() == 8);

bitfield! { DirectedEdge {
    w0: u64 {
        endnode_bits -> u64, set_endnode_bits: 46,
        pub restrictions -> u32, set_restrictions_bits: 8,
        pub opp_index -> u32, pub set_opp_index: 7,
        pub forward -> bool, pub set_forward: 1,
        pub leaves_tile -> bool, pub set_leaves_tile: 1,
        pub ctry_crossing -> bool, pub set_ctry_crossing: 1,
    }
    w1: u64 {
        pub edgeinfo_offset -> u64, set_edgeinfo_offset_bits: 25,
        pub access_restriction -> u64, set_access_restriction_bits: 12,
        pub start_restriction -> u32, pub set_start_restriction: 12,
        pub end_restriction -> u32, pub set_end_restriction: 12,
        pub part_of_complex_restriction -> bool, pub set_complex_restriction: 1,
        pub destonly -> bool, pub set_dest_only: 1,
        pub not_thru -> bool, pub set_not_thru: 1,
    }
    w2: u64 {
        pub speed -> u32, set_speed_bits: 8,
        pub free_flow_speed -> u32, set_free_flow_speed_bits: 8,
        pub constrained_flow_speed -> u32, set_constrained_flow_speed_bits: 8,
        pub truck_speed -> u32, set_truck_speed_bits: 8,
        pub name_consistency -> u8, pub set_name_consistency: 8,
        pub use_type -> Use, pub set_use: 6,
        pub lanecount -> u32, set_lanecount_bits: 4,
        pub density -> u32, set_density_bits: 4,
        pub classification -> RoadClass, pub set_classification: 3,
        pub surface -> Surface, pub set_surface: 3,
        pub toll -> bool, pub set_toll: 1,
        pub roundabout -> bool, pub set_roundabout: 1,
        pub truck_route -> bool, pub set_truck_route: 1,
        pub has_predicted_speed -> bool, pub set_has_predicted_speed: 1,
    }
    w3: u64 {
        pub forwardaccess -> u32, set_forwardaccess_bits: 12,
        pub reverseaccess -> u32, set_reverseaccess_bits: 12,
        max_up_slope_bits -> u32, set_max_up_slope_bits: 5,
        max_down_slope_bits -> u32, set_max_down_slope_bits: 5,
        pub sac_scale -> SacScale, pub set_sac_scale: 3,
        pub cyclelane -> CycleLane, pub set_cyclelane: 2,
        pub bike_network -> bool, pub set_bike_network: 1,
        pub use_sidepath -> bool, pub set_use_sidepath: 1,
        pub dismount -> bool, pub set_dismount: 1,
        pub sidewalk_left -> bool, pub set_sidewalk_left: 1,
        pub sidewalk_right -> bool, pub set_sidewalk_right: 1,
        pub shoulder -> bool, pub set_shoulder: 1,
        pub laneconnectivity -> bool, pub set_laneconnectivity: 1,
        pub turnlanes -> bool, pub set_turnlanes: 1,
        pub sign -> bool, pub set_sign: 1,
        pub internal -> bool, pub set_internal: 1,
        pub tunnel -> bool, pub set_tunnel: 1,
        pub bridge -> bool, pub set_bridge: 1,
        pub traffic_signal -> bool, pub set_traffic_signal: 1,
        spare1 -> u64, set_spare1: 1,
        pub deadend -> bool, pub set_deadend: 1,
        pub bss_connection -> bool, pub set_bss_connection: 1,
        pub stop_sign -> bool, pub set_stop_sign: 1,
        pub yield_sign -> bool, pub set_yield_sign: 1,
        pub hov_type -> HOVEdgeType, pub set_hov_type: 1,
        pub indoor -> bool, pub set_indoor: 1,
        pub lit -> bool, pub set_lit: 1,
        pub destonly_hgv -> bool, pub set_dest_only_hgv: 1,
        spare4 -> u64, set_spare4: 3,
    }
    w4: u64 {
        turntype_bits -> u32, set_turntype_bits: 24,
        edge_to_left_bits -> u32, set_edge_to_left_bits: 8,
        pub length -> u32, set_length_bits: 24,
        pub weighted_grade -> u32, set_weighted_grade_bits: 4,
        pub curvature -> u32, set_curvature_bits: 4,
    }
    stopimpact: u32 {
        stopimpact_bits -> u32, set_stopimpact_bits: 24,
        edge_to_right_bits -> u32, set_edge_to_right_bits: 8,
    }
    w5: u32 {
        pub localedgeidx -> u32, set_localedgeidx_bits: 7,
        pub opp_local_idx -> u32, set_opp_local_idx_bits: 7,
        pub shortcut -> u32, set_shortcut_bits: 7,
        pub superseded -> u32, set_superseded_bits: 7,
        pub is_shortcut -> bool, set_is_shortcut: 1,
        pub speed_type -> SpeedType, pub set_speed_type: 1,
        pub named -> bool, pub set_named: 1,
        pub link -> bool, pub set_link: 1,
    }
}}

impl Default for DirectedEdge {
    /// Matches the C++ default member initializers (`weighted_grade_ = 6`, everything else 0).
    fn default() -> Self {
        let mut e: Self = bytemuck::Zeroable::zeroed();
        e.set_weighted_grade_bits(6);
        e
    }
}

impl std::fmt::Debug for DirectedEdge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectedEdge")
            .field("endnode", &self.endnode())
            .field("opp_index", &self.opp_index())
            .field("edgeinfo_offset", &self.edgeinfo_offset())
            .field("length", &self.length())
            .field("speed", &self.speed())
            .field("use", &self.use_type())
            .field("classification", &self.classification())
            .field("forwardaccess", &self.forwardaccess())
            .field("reverseaccess", &self.reverseaccess())
            .field("is_shortcut", &self.is_shortcut())
            .finish_non_exhaustive()
    }
}

impl DirectedEdge {
    #[inline]
    #[must_use]
    pub fn endnode(&self) -> GraphId {
        GraphId::from_value(self.endnode_bits())
    }

    #[inline]
    pub fn set_endnode(&mut self, endnode: GraphId) {
        self.set_endnode_bits(endnode.value);
    }

    #[must_use]
    pub fn has_flow_speed(&self) -> bool {
        self.free_flow_speed() > 0
            || self.constrained_flow_speed() > 0
            || self.has_predicted_speed()
    }

    pub fn set_free_flow_speed(&mut self, speed: u32) {
        if speed > u32::from(K_MAX_ASSUMED_SPEED) {
            tracing::warn!("Exceeding maximum.  Free flow speed: {speed}");
            self.set_free_flow_speed_bits(u32::from(K_MAX_ASSUMED_SPEED));
        } else {
            self.set_free_flow_speed_bits(speed);
        }
    }

    pub fn set_constrained_flow_speed(&mut self, speed: u32) {
        if speed > u32::from(K_MAX_ASSUMED_SPEED) {
            tracing::warn!("Exceeding maximum.  Constrained flow speed: {speed}");
            self.set_constrained_flow_speed_bits(u32::from(K_MAX_ASSUMED_SPEED));
        } else {
            self.set_constrained_flow_speed_bits(speed);
        }
    }

    pub fn set_edgeinfo_offset(&mut self, offset: u32) -> Result<()> {
        if offset > K_MAX_EDGE_INFO_OFFSET {
            tracing::error!("Exceeded maximum edgeinfo offset: {offset}");
            return Err(Error::runtime(
                "DirectedEdge: exceeded maximum edgeinfo offset",
            ));
        }
        self.set_edgeinfo_offset_bits(u64::from(offset));
        Ok(())
    }

    pub fn set_access_restriction(&mut self, access: u32) {
        self.set_access_restriction_bits(u64::from(access));
    }

    /// Sets the length in meters, rounded and clamped to at least 1.
    pub fn set_length(&mut self, length: f64) -> Result<()> {
        if length > f64::from(K_MAX_EDGE_LENGTH) {
            tracing::error!("Exceeding max. edge length: {length}");
            return Err(Error::runtime(
                "DirectedEdgeBuilder: exceeded maximum edge length",
            ));
        }
        self.set_length_bits((length.round() as u32).max(K_MIN_EDGE_LENGTH));
        Ok(())
    }

    pub fn set_weighted_grade(&mut self, factor: u32) {
        if factor > K_MAX_GRADE_FACTOR {
            tracing::warn!("Exceeding max. weighted grade factor: {factor}");
            self.set_weighted_grade_bits(6);
        } else {
            self.set_weighted_grade_bits(factor);
        }
    }

    #[must_use]
    pub fn max_up_slope(&self) -> i32 {
        let v = self.max_up_slope_bits() as i32;
        if v & 0x10 == 0 {
            v
        } else {
            16 + ((v & 0xf) * 4)
        }
    }

    pub fn set_max_up_slope(&mut self, slope: f32) {
        let bits = if slope < 0.0 {
            0
        } else if slope < 16.0 {
            slope.ceil() as u32
        } else if slope < 76.0 {
            0x10 | ((slope - 16.0) * 0.25).ceil() as u32
        } else {
            0x1f
        };
        self.set_max_up_slope_bits(bits);
    }

    #[must_use]
    pub fn max_down_slope(&self) -> i32 {
        let v = self.max_down_slope_bits() as i32;
        if v & 0x10 == 0 {
            -v
        } else {
            -(16 + ((v & 0xf) * 4))
        }
    }

    pub fn set_max_down_slope(&mut self, slope: f32) {
        let bits = if slope > 0.0 {
            0
        } else if slope > -16.0 {
            (-slope).ceil() as u32
        } else if slope > -76.0 {
            0x10 | ((-slope - 16.0) * 0.25).ceil() as u32
        } else {
            0x1f
        };
        self.set_max_down_slope_bits(bits);
    }

    pub fn set_curvature(&mut self, factor: u32) {
        if factor > K_MAX_CURVATURE_FACTOR {
            tracing::warn!("Exceeding max. curvature factor: {factor}");
            self.set_curvature_bits(0);
        } else {
            self.set_curvature_bits(factor);
        }
    }

    #[must_use]
    pub fn is_hov_only(&self) -> bool {
        (self.forwardaccess() & u32::from(K_HOV_ACCESS)) != 0
            && (self.forwardaccess() & u32::from(K_AUTO_ACCESS)) == 0
    }

    pub fn set_lanecount(&mut self, lanecount: u32) {
        if lanecount > K_MAX_LANE_COUNT {
            tracing::warn!("Exceeding maximum lane count: {lanecount}");
            self.set_lanecount_bits(K_MAX_LANE_COUNT);
        } else if lanecount == 0 {
            self.set_lanecount_bits(1);
        } else {
            self.set_lanecount_bits(lanecount);
        }
    }

    pub fn set_restrictions(&mut self, mask: u32) {
        if mask >= (1 << K_MAX_TURN_RESTRICTION_EDGES) {
            self.set_restrictions_bits(mask & ((1 << K_MAX_TURN_RESTRICTION_EDGES) - 1));
        } else {
            self.set_restrictions_bits(mask);
        }
    }

    #[must_use]
    pub fn can_form_shortcut(&self) -> bool {
        let u = self.use_type();
        !self.is_shortcut()
            && !self.bss_connection()
            && u != Use::TransitConnection
            && u != Use::EgressConnection
            && u != Use::PlatformConnection
            && u != Use::Construction
    }

    #[must_use]
    pub fn is_road(&self) -> bool {
        matches!(self.use_type(), Use::Road | Use::ServiceRoad)
    }

    /// `IsTransitLine`.
    #[must_use]
    pub fn is_transit_line(&self) -> bool {
        matches!(self.use_type(), Use::Rail | Use::Bus)
    }

    pub fn set_forwardaccess(&mut self, modes: u32) {
        if modes > u32::from(K_ALL_ACCESS) {
            tracing::error!("DirectedEdge: forward access exceeds maximum allowed: {modes}");
            self.set_forwardaccess_bits(modes & u32::from(K_ALL_ACCESS));
        } else {
            self.set_forwardaccess_bits(modes);
        }
    }

    /// Sets forward and reverse access to all modes.
    pub fn set_all_forward_access(&mut self) {
        self.set_forwardaccess_bits(u32::from(K_ALL_ACCESS));
        self.set_reverseaccess_bits(u32::from(K_ALL_ACCESS));
    }

    pub fn set_reverseaccess(&mut self, modes: u32) {
        if modes > u32::from(K_ALL_ACCESS) {
            tracing::error!("DirectedEdge: reverse access exceeds maximum allowed: {modes}");
            self.set_reverseaccess_bits(modes & u32::from(K_ALL_ACCESS));
        } else {
            self.set_reverseaccess_bits(modes);
        }
    }

    pub fn set_speed(&mut self, speed: u32) {
        self.set_speed_bits(speed.min(u32::from(K_MAX_ASSUMED_SPEED)));
    }

    pub fn set_truck_speed(&mut self, speed: u32) {
        self.set_truck_speed_bits(speed.min(u32::from(K_MAX_ASSUMED_SPEED)));
    }

    /// `name_consistency(idx)`: is the name consistent with the local edge at `idx`?
    #[must_use]
    pub fn name_consistency_at(&self, idx: u32) -> bool {
        u32::from(self.name_consistency()) & 1u32.wrapping_shl(idx) != 0
    }

    /// `set_name_consistency(from, c)`.
    pub fn set_name_consistency_at(&mut self, idx: u32, c: bool) {
        if idx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Local index exceeds max in set_name_consistency, skip");
        } else {
            let v = overwrite_bit(u32::from(self.name_consistency()), u32::from(c), idx);
            self.set_name_consistency(v as u8);
        }
    }

    #[must_use]
    pub fn unpaved(&self) -> bool {
        self.surface() >= Surface::Compacted
    }

    pub fn set_density(&mut self, density: u32) {
        if density > K_MAX_DENSITY {
            tracing::debug!("Exceeding max. density: {density}");
            self.set_density_bits(K_MAX_DENSITY);
        } else {
            self.set_density_bits(density);
        }
    }

    #[must_use]
    pub fn turntype(&self, localidx: u32) -> TurnType {
        let shift = localidx * 3;
        TurnType(((self.turntype_bits() & 7u32.wrapping_shl(shift)) >> shift) as u8)
    }

    pub fn set_turntype(&mut self, localidx: u32, turntype: TurnType) {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Exceeding max local index in set_turntype. Skipping");
        } else {
            let v = overwrite_bits(self.turntype_bits(), u32::from(turntype.0), localidx, 3);
            self.set_turntype_bits(v);
        }
    }

    #[must_use]
    pub fn edge_to_left(&self, localidx: u32) -> bool {
        self.edge_to_left_bits() & 1u32.wrapping_shl(localidx) != 0
    }

    pub fn set_edge_to_left(&mut self, localidx: u32, left: bool) {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Exceeding max local index in set_edge_to_left. Skipping");
        } else {
            let v = overwrite_bits(self.edge_to_left_bits(), u32::from(left), localidx, 1);
            self.set_edge_to_left_bits(v);
        }
    }

    #[must_use]
    pub fn stopimpact(&self, localidx: u32) -> u32 {
        let shift = localidx * 3;
        (self.stopimpact_bits() & 7u32.wrapping_shl(shift)) >> shift
    }

    pub fn set_stopimpact(&mut self, localidx: u32, stopimpact: u32) {
        let value = if stopimpact > K_MAX_STOP_IMPACT {
            tracing::warn!("Exceeding maximum stop impact: {stopimpact}");
            K_MAX_STOP_IMPACT
        } else {
            stopimpact
        };
        self.set_stopimpact_bits(overwrite_bits(self.stopimpact_bits(), value, localidx, 3));
    }

    /// Transit line id; shares storage with stop impact and edge-to-right.
    #[must_use]
    pub fn lineid(&self) -> u32 {
        self.stopimpact
    }

    pub fn set_lineid(&mut self, lineid: u32) {
        self.stopimpact = lineid;
    }

    #[must_use]
    pub fn edge_to_right(&self, localidx: u32) -> bool {
        self.edge_to_right_bits() & 1u32.wrapping_shl(localidx) != 0
    }

    pub fn set_edge_to_right(&mut self, localidx: u32, right: bool) {
        if localidx > K_MAX_LOCAL_EDGE_INDEX {
            tracing::warn!("Exceeding max local index in set_edge_to_right. Skipping");
        } else {
            let v = overwrite_bits(self.edge_to_right_bits(), u32::from(right), localidx, 1);
            self.set_edge_to_right_bits(v);
        }
    }

    pub fn set_localedgeidx(&mut self, idx: u32) {
        if idx > K_MAX_EDGES_PER_NODE {
            tracing::warn!("Local Edge Index exceeds max: {idx}");
            self.set_localedgeidx_bits(K_MAX_EDGES_PER_NODE);
        } else {
            self.set_localedgeidx_bits(idx);
        }
    }

    pub fn set_opp_local_idx(&mut self, idx: u32) {
        if idx > K_MAX_EDGES_PER_NODE {
            tracing::warn!("Exceeding max edges in opposing local index: {idx}");
            self.set_opp_local_idx_bits(K_MAX_EDGES_PER_NODE);
        } else {
            self.set_opp_local_idx_bits(idx);
        }
    }

    /// Stores the road class that determines the edge's hierarchy level in the shortcut field.
    pub fn set_hierarchy_roadclass(&mut self, rc: RoadClass, reset: bool) {
        self.set_shortcut_bits(u32::from(rc.0));
        self.set_is_shortcut(!reset);
    }

    pub fn set_shortcut(&mut self, shortcut: u32) {
        if shortcut == 0 {
            tracing::warn!("Invalid shortcut mask = 0");
            return;
        }
        if shortcut <= K_MAX_SHORTCUTS_FROM_NODE {
            self.set_shortcut_bits(1 << (shortcut - 1));
        }
        self.set_is_shortcut(true);
    }

    /// 1-based index of the lowest set superseded bit, 0 if none (`ffs`).
    #[must_use]
    pub fn superseded_idx(&self) -> u32 {
        let s = self.superseded();
        if s == 0 { 0 } else { s.trailing_zeros() + 1 }
    }

    pub fn set_superseded(&mut self, superseded: u32) {
        if superseded > K_MAX_SHORTCUTS_FROM_NODE {
            tracing::warn!("Exceeding max shortcut edges from a node: {superseded}");
        } else if superseded == 0 {
            self.set_superseded_bits(0);
        } else {
            self.set_superseded_bits(1 << (superseded - 1));
        }
    }
}

/// Extended per-edge attribution; currently a single spare word.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct DirectedEdgeExt {
    spare0: u64,
}

const _: () = assert!(std::mem::size_of::<DirectedEdgeExt>() == 8);

/// `access_json` of `directededge.cc`
fn access_json(access: u32, writer: &mut json::WriterWrapper) {
    use crate::graphconstants::{
        K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS,
        K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS,
        K_WHEELCHAIR_ACCESS,
    };
    let has = |mask: u16| access & u32::from(mask) != 0;
    writer.kv("bicycle", &has(K_BICYCLE_ACCESS));
    writer.kv("bus", &has(K_BUS_ACCESS));
    writer.kv("car", &has(K_AUTO_ACCESS));
    writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
    writer.kv("HOV", &has(K_HOV_ACCESS));
    writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
    writer.kv("taxi", &has(K_TAXI_ACCESS));
    writer.kv("truck", &has(K_TRUCK_ACCESS));
    writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
    writer.kv("moped", &has(K_MOPED_ACCESS));
    writer.kv("motorcycle", &has(K_MOTORCYCLE_ACCESS));
}

impl DirectedEdge {
    /// `DirectedEdge::json`: the members of an already open object.
    pub fn json(&self, writer: &mut json::WriterWrapper) {
        use crate::graphconstants::{
            CycleLane, HOVEdgeType, RoadClass, SacScale, SpeedType, Surface, Use,
        };
        writer.start_object_named("end_node");
        self.endnode().json(writer);
        writer.end_object();

        writer.start_object_named("speeds");
        writer.kv("default", &u64::from(self.speed()));
        writer.kv("type", SpeedType::as_str(self.speed_type()));
        writer.kv("free_flow", &u64::from(self.free_flow_speed()));
        writer.kv(
            "constrained_flow",
            &u64::from(self.constrained_flow_speed()),
        );
        writer.kv("predicted", &self.has_predicted_speed());
        writer.end_object();

        writer.kv("access_restriction", &(self.access_restriction() != 0));

        writer.start_object_named("start_restriction");
        access_json(self.start_restriction(), writer);
        writer.end_object();
        writer.start_object_named("end_restriction");
        access_json(self.end_restriction(), writer);
        writer.end_object();

        writer.kv(
            "part_of_complex_restriction",
            &self.part_of_complex_restriction(),
        );
        writer.kv("has_sign", &self.sign());
        writer.kv("toll", &self.toll());
        writer.kv("destination_only", &self.destonly());
        writer.kv("destination_only_hgv", &self.destonly_hgv());
        writer.kv("tunnel", &self.tunnel());
        writer.kv("bridge", &self.bridge());
        writer.kv("round_about", &self.roundabout());
        writer.kv("traffic_signal", &self.traffic_signal());
        writer.kv("forward", &self.forward());
        writer.kv("not_thru", &self.not_thru());
        writer.kv("stop_sign", &self.stop_sign());
        writer.kv("yield_sign", &self.yield_sign());
        writer.kv("cycle_lane", CycleLane::as_str(self.cyclelane()));
        writer.kv("bike_network", &self.bike_network());
        writer.kv("truck_route", &self.truck_route());
        writer.kv("lane_count", &u64::from(self.lanecount()));
        writer.kv("country_crossing", &self.ctry_crossing());
        writer.kv("sidewalk_left", &self.sidewalk_left());
        writer.kv("sidewalk_right", &self.sidewalk_right());
        writer.kv("sac_scale", SacScale::as_str(self.sac_scale()));
        writer.kv("deadend", &self.deadend());

        writer.start_object_named("geo_attributes");
        writer.kv("length", &u64::from(self.length()));
        writer.set_precision(2);
        writer.kv(
            "weighted_grade",
            &((f64::from(self.weighted_grade()) - 6.0) / 0.6),
        );
        writer.kv("max_up_slope", &f64::from(self.max_up_slope()));
        writer.kv("max_down_slope", &f64::from(self.max_down_slope()));
        writer.set_precision(3);
        writer.kv("curvature", &u64::from(self.curvature()));
        writer.end_object();

        writer.start_object_named("access");
        access_json(self.forwardaccess(), writer);
        writer.end_object();

        writer.start_object_named("classification");
        writer.kv("classification", RoadClass::as_str(self.classification()));
        writer.kv("use", Use::as_str(self.use_type()));
        writer.kv("surface", Surface::as_str(self.surface()));
        writer.kv("link", &self.link());
        writer.kv("internal", &self.internal());
        writer.end_object();

        if self.is_hov_only() {
            writer.kv("hov_type", HOVEdgeType::as_str(self.hov_type()));
        }
    }
}
