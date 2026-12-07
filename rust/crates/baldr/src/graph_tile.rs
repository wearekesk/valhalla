// GraphTile from valhalla/baldr/graphtile.h
// Container for all tile data: header, nodes, edges, edgeinfo, etc.

use crate::edge_info::EdgeInfo;
use crate::graph_id::GraphId;
use crate::node_info::NodeInfo;
use crate::tile_header::{GraphTileHeader, K_BIN_COUNT};
use midgard::aabb2::AABB2;
use midgard::pointll::PointLL;
use std::sync::Arc;

/// DirectedEdge placeholder — defined in directed_edge module.
/// We use a forward declaration pattern since directed_edge depends on graph_tile for some types.
/// In the full implementation, this would be `use crate::directed_edge::DirectedEdge;`

/// NodeTransition placeholder — from nodetransition.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct NodeTransition {
    /// GraphId of target node (46 bits) + up flag (1 bit) = 47 bits
    pub value: u64,
}

impl NodeTransition {
    pub const SIZE: usize = 8;

    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(bytes.len() >= Self::SIZE);
        unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const Self) }
    }

    #[inline]
    pub fn node_graphid(&self) -> GraphId {
        GraphId::from_raw(self.value & 0x7FFFFFFFFFF) // 43 bits
    }

    #[inline]
    pub fn is_up(&self) -> bool {
        (self.value >> 43) & 1 == 1
    }
}

/// AdminInfo from admin.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct AdminInfo {
    /// ISO country code offset in text list (varies)
    pub country_name_offset: u32,
    /// ISO state/province code offset (varies)
    pub state_name_offset: u32,
}

impl AdminInfo {
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut raw = [0u8; 8];
        raw[..bytes.len()].copy_from_slice(bytes);
        Self {
            country_name_offset: u32::from_le_bytes(raw[0..4].try_into().unwrap()),
            state_name_offset: u32::from_le_bytes(raw[4..8].try_into().unwrap()),
        }
    }

    #[inline]
    pub fn country_name_offset(&self) -> u32 {
        self.country_name_offset
    }

    #[inline]
    pub fn state_name_offset(&self) -> u32 {
        self.state_name_offset
    }
}

/// Sign from sign.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct Sign {
    /// Index in sign list (varies)
    pub sign_index: u32,
    /// Sign type
    pub sign_type: u8,
    /// Text offset in text list
    pub text_offset: u32,
}

impl Sign {
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut raw = [0u8; 8];
        raw[..bytes.len()].copy_from_slice(bytes);
        Self {
            sign_index: u32::from_le_bytes(raw[0..4].try_into().unwrap()),
            sign_type: raw[4],
            text_offset: u32::from_le_bytes(raw[5..8].try_into().unwrap()),
        }
    }
}

/// AccessRestriction from complexrestriction.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct AccessRestriction {
    /// From GraphId
    pub from_graphid: u64,
    /// To GraphId
    pub to_graphid: u64,
    /// Via GraphId list offset
    pub via_offset: u32,
    /// Via count
    pub via_count: u32,
}

/// ComplexRestriction from complexrestriction.h
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct ComplexRestriction {
    /// From GraphId (46 bits + 18 spare)
    pub from: u64,
    /// To GraphId
    pub to: u64,
    /// Via list offset within tile
    pub via_offset: u32,
    /// Via count
    pub via_count: u32,
    /// Mode mask
    pub modes: u64,
    /// Forward flag
    pub forward: bool,
}

/// TransitDeparture from transit tile
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TransitDeparture {
    pub stop_graphid: u32,
    pub route_graphid: u32,
    pub block_id: u32,
    pub trip_graphid: u32,
    pub departure_time: u32,
    pub arrival_time: u32,
    pub schedule_id: u32,
    pub sequence_number: u16,
    pub transfer_type: u8,
    pub service_id: u8,
}

/// TransitStop
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TransitStop {
    pub one_stop_id: [u8; 256],
    pub graphid: u64,
}

impl Default for TransitStop {
    fn default() -> Self {
        Self {
            one_stop_id: [0u8; 256],
            graphid: 0,
        }
    }
}

/// TransitRoute
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TransitRoute {
    pub one_stop_id: [u8; 256],
    pub operator_graphid: u64,
    pub route_name_offset: u32,
}

impl Default for TransitRoute {
    fn default() -> Self {
        Self {
            one_stop_id: [0u8; 256],
            operator_graphid: 0,
            route_name_offset: 0,
        }
    }
}

/// TransitSchedule
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TransitSchedule {
    pub service_id: u32,
    pub exception_type: u8,
    pub exception_date: [u8; 4],
}

/// TransitTransfer
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TransitTransfer {
    pub from_stop: u32,
    pub to_stop: u32,
    pub transfer_type: u8,
    pub min_transfer_time: u16,
}

/// PredictedSpeeds
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct PredictedSpeeds {
    pub speed: u8,
    pub start_second: u16,
    pub end_second: u16,
    pub start_day: u8,
    pub end_day: u8,
}

/// DiscretizedBoundingCircle
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct DiscretizedBoundingCircle {
    pub lat: i32,
    pub lng: i32,
    pub radius: u16,
    pub num_points: u16,
}

/// LaneConnectivity
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct LaneConnectivity {
    pub from_edge: u32,
    pub to_edge: u32,
}

/// TurnLanes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C, packed)]
pub struct TurnLanes {
    pub count: u16,
    pub mask: u32,
}

/// TrafficTile placeholder for live traffic overlay
#[derive(Debug, Default)]
pub struct TrafficTile {
    pub data: Vec<u8>,
}

impl TrafficTile {
    #[inline]
    pub fn is_closed(&self) -> bool {
        !self.data.is_empty() && self.data[0] == 0xFF
    }
}

/// Memory management for tile data.
/// Tiles are either memory-mapped, from a tar extract, or loaded from disk.
#[derive(Debug)]
pub enum TileMemory {
    /// Memory-mapped file
    Mmap { data: Arc<Vec<u8>> },
    /// Loaded from tar extract
    Tar { data: Arc<Vec<u8>> },
    /// Remote tile (HTTP)
    Remote { data: Arc<Vec<u8>> },
}

impl TileMemory {
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Mmap { data } => data.as_slice(),
            Self::Tar { data } => data.as_slice(),
            Self::Remote { data } => data.as_slice(),
        }
    }
}

/// Safety: The caller must ensure that the bytes remain valid for the lifetime
/// of the returned slice (typically via TileMemory ownership). This is safe
/// because GraphTile stores the TileMemory which keeps the data alive.
unsafe fn to_static_slice(slice: &[u8]) -> &'static [u8] {
    std::mem::transmute::<&[u8], &'static [u8]>(slice)
}

/// GraphTile — container for all data within a single tile.
///
/// Provides access to nodes, directed edges, edge info, signs,
/// transit data, restrictions, and bounding information.
#[derive(Debug)]
pub struct GraphTile {
    /// Tile memory (mmap/tar/remote)
    memory: TileMemory,
    /// Parsed header
    header: GraphTileHeader,
    /// Nodes (pointers into tile memory)
    nodes: &'static [NodeInfo],
    /// Node transitions
    transitions: &'static [NodeTransition],
    /// Directed edges
    directededges: &'static [u8],
    /// Edge info data
    edgeinfo_data: &'static [u8],
    /// Text/name list
    textlist: &'static [u8],
    /// Edge bins (spatial index)
    edge_bins: &'static [u32],
    /// Admin info
    admins: &'static [u8],
    /// Complex restrictions
    complex_restriction_forward: &'static [u8],
    complex_restriction_reverse: &'static [u8],
    /// Signs
    signs: &'static [u8],
    /// Turn lanes
    turnlanes: &'static [u8],
    /// Bounding circles
    bounding_circles: &'static [u8],
    /// Lane connectivity
    lane_connectivity: &'static [u8],
    /// Traffic overlay
    traffic_tile: TrafficTile,
    /// Base lat/lng for coordinate decoding
    base_ll: PointLL,
}

impl GraphTile {
    /// Create a new GraphTile from raw tile bytes.
    ///
    /// # Safety
    /// The caller must ensure that `bytes` remains valid for the lifetime of this GraphTile.
    /// The returned GraphTile uses 'static lifetimes via transmute.
    pub unsafe fn from_bytes(memory: TileMemory, bytes: &[u8]) -> Self {
        // Parse header
        let header = GraphTileHeader::from_bytes(bytes);

        // Get base lat/lng
        let base_ll = header.base_ll();

        // Calculate offsets into tile memory
        let nodecount = header.nodecount() as usize;
        let directededgecount = header.directededgecount() as usize;
        let edgeinfo_offset = header.edgeinfo_offset() as usize;
        let textlist_offset = header.textlist_offset() as usize;
        let transitioncount = header.transitioncount() as usize;
        let signcount = header.signcount() as usize;

        // Node info starts right after header
        let node_start = GraphTileHeader::SIZE;
        let node_end = node_start + nodecount * NodeInfo::SIZE;
        let nodes = if nodecount > 0 && node_end <= bytes.len() {
            let node_bytes = &bytes[node_start..node_end];
            // Safety: NodeInfo is #[repr(C, packed)] with known size
            let len = node_bytes.len() / NodeInfo::SIZE;
            let ptr = node_bytes.as_ptr() as *const NodeInfo;
            unsafe { std::slice::from_raw_parts(ptr, len) }
        } else {
            &[]
        };

        // Transitions start after nodes
        let transition_start = node_end;
        let transition_end = transition_start + transitioncount * NodeTransition::SIZE;
        let transitions = if transitioncount > 0 && transition_end <= bytes.len() {
            let trans_bytes = &bytes[transition_start..transition_end];
            let len = trans_bytes.len() / NodeTransition::SIZE;
            let ptr = trans_bytes.as_ptr() as *const NodeTransition;
            unsafe { std::slice::from_raw_parts(ptr, len) }
        } else {
            &[]
        };

        // Directed edges start after transitions
        let edge_start = transition_end;
        // Each directed edge is 64 bytes (512 bits)
        let edge_end = edge_start + directededgecount * 64;
        let directededges = if directededgecount > 0 && edge_end <= bytes.len() {
            let edge_bytes = &bytes[edge_start..edge_end];
            unsafe { to_static_slice(edge_bytes) }
        } else {
            &[]
        };

        // Edge info starts at header-specified offset
        let edgeinfo_data = if edgeinfo_offset > 0 && edgeinfo_offset <= bytes.len() {
            let slice = &bytes[edgeinfo_offset..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Text list starts at header-specified offset
        let textlist = if textlist_offset > 0 && textlist_offset <= bytes.len() {
            let slice = &bytes[textlist_offset..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Edge bins start after header
        let bin_offset = GraphTileHeader::SIZE + K_BIN_COUNT * 4; // Each bin offset is u32
        let edge_bins_raw = if bin_offset + K_BIN_COUNT * 4 <= bytes.len() {
            &bytes[bin_offset..bin_offset + K_BIN_COUNT * 4]
        } else {
            &[]
        };
        let edge_bins = if !edge_bins_raw.is_empty() {
            let len = edge_bins_raw.len() / 4;
            let ptr = edge_bins_raw.as_ptr() as *const u32;
            unsafe { std::slice::from_raw_parts(ptr, len) }
        } else {
            &[]
        };

        // Admins after bins
        let admin_start = bin_offset + K_BIN_COUNT * 4;
        // Admin count is 16 bits
        let admins = if admin_start < bytes.len() {
            let slice = &bytes[admin_start..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Complex restrictions
        let cr_forward_offset = header.complex_restriction_forward_offset() as usize;
        let complex_restriction_forward =
            if cr_forward_offset > 0 && cr_forward_offset <= bytes.len() {
                let slice = &bytes[cr_forward_offset..];
                unsafe { to_static_slice(slice) }
            } else {
                &[]
            };

        let cr_reverse_offset = header.complex_restriction_reverse_offset() as usize;
        let complex_restriction_reverse =
            if cr_reverse_offset > 0 && cr_reverse_offset <= bytes.len() {
                let slice = &bytes[cr_reverse_offset..];
                unsafe { to_static_slice(slice) }
            } else {
                &[]
            };

        // Signs after complex restrictions
        let sign_start = cr_forward_offset.max(cr_reverse_offset);
        let signs = if sign_start + signcount * 4 <= bytes.len() {
            let slice = &bytes[sign_start..sign_start + signcount * 4];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Turn lanes after signs
        let turnlane_start = sign_start + signcount * 4;
        let turnlanes = if turnlane_start + 4 <= bytes.len() {
            let slice = &bytes[turnlane_start..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Bounding circles
        let bc_offset = header.bounding_circle_offset() as usize;
        let bounding_circles = if bc_offset > 0 && bc_offset <= bytes.len() {
            let slice = &bytes[bc_offset..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        // Lane connectivity
        let lc_offset = header.lane_connectivity_offset() as usize;
        let lane_connectivity = if lc_offset > 0 && lc_offset <= bytes.len() {
            let slice = &bytes[lc_offset..];
            unsafe { to_static_slice(slice) }
        } else {
            &[]
        };

        Self {
            memory,
            header,
            nodes,
            transitions,
            directededges,
            edgeinfo_data,
            textlist,
            edge_bins,
            admins,
            complex_restriction_forward,
            complex_restriction_reverse,
            signs,
            turnlanes,
            bounding_circles,
            lane_connectivity,
            traffic_tile: TrafficTile::default(),
            base_ll,
        }
    }

    /// Get the header.
    #[inline]
    pub fn header(&self) -> &GraphTileHeader {
        &self.header
    }

    /// Get the base lat/lng.
    #[inline]
    pub fn base_ll(&self) -> PointLL {
        self.base_ll
    }

    /// Get bounding box.
    pub fn bounding_box(&self) -> (PointLL, PointLL) {
        let ll = self.base_ll;
        // Simplified: just return a tiny box around base_ll
        // Full implementation would parse bounding circles
        let offset = 0.001; // ~100m
        (
            PointLL::new(ll.lat() - offset, ll.lng() - offset),
            PointLL::new(ll.lat() + offset, ll.lng() + offset),
        )
    }

    /// Get the GraphId of this tile.
    #[inline]
    pub fn id(&self) -> GraphId {
        self.header.graphid()
    }

    /// Get a node by local index.
    #[inline]
    pub fn node(&self, index: u32) -> Option<&NodeInfo> {
        self.nodes.get(index as usize)
    }

    /// Get node lat/lng by local index.
    pub fn get_node_ll(&self, index: u32) -> Option<PointLL> {
        self.node(index).map(|n| n.latlng(self.base_ll))
    }

    /// Get a directed edge by local index.
    #[inline]
    pub fn directededge(&self, index: u32) -> Option<&[u8]> {
        let start = (index as usize) * 64;
        let end = start + 64;
        if end <= self.directededges.len() {
            Some(&self.directededges[start..end])
        } else {
            None
        }
    }

    /// Get all directed edges as a span.
    #[inline]
    pub fn get_directed_edges(&self) -> &[u8] {
        self.directededges
    }

    /// Get edge info for a directed edge.
    pub fn edgeinfo(&self, edge_offset: u64) -> Option<EdgeInfo> {
        let offset = edge_offset as usize;
        if offset + 12 > self.edgeinfo_data.len() {
            return None; // EdgeInfoInner is 12 bytes minimum
        }

        let inner_bytes = &self.edgeinfo_data[offset..offset + 12];
        let inner = crate::edge_info::EdgeInfoInner::from_bytes(inner_bytes);

        // Name info starts right after EdgeInfoInner (12 bytes)
        let name_info_count = inner.name_count() as usize;
        let name_info_start = offset + 12;
        let name_info_end = name_info_start + name_info_count * 4; // NameInfo is 4 bytes
        let name_info_list = if name_info_end <= self.edgeinfo_data.len() {
            let ni_bytes = &self.edgeinfo_data[name_info_start..name_info_end];
            let len = ni_bytes.len() / 4;
            let ptr = ni_bytes.as_ptr() as *const crate::edge_info::NameInfo;
            unsafe { std::slice::from_raw_parts(ptr, len) }
        } else {
            &[]
        };

        // Encoded shape starts after name info
        let shape_size = inner.encoded_shape_size() as usize;
        let shape_start = name_info_end;
        let shape_end = shape_start + shape_size;
        let encoded_shape = if shape_end <= self.edgeinfo_data.len() {
            &self.edgeinfo_data[shape_start..shape_end]
        } else {
            &[]
        };

        Some(EdgeInfo::new(
            inner,
            name_info_list,
            encoded_shape,
            self.textlist,
        ))
    }

    /// Get all nodes.
    #[inline]
    pub fn get_nodes(&self) -> &[NodeInfo] {
        self.nodes
    }

    /// Get node transitions by node index.
    pub fn get_node_transitions(&self, node_index: u32) -> &[NodeTransition] {
        let node = match self.nodes.get(node_index as usize) {
            Some(n) => n,
            None => return &[],
        };
        let start = node.transition_index() as usize;
        let count = node.transition_count() as usize;
        if start + count <= self.transitions.len() {
            &self.transitions[start..start + count]
        } else {
            &[]
        }
    }

    /// Get edge bins for a given bin index.
    pub fn get_bin(&self, bin_index: usize) -> &[u32] {
        if bin_index >= K_BIN_COUNT {
            return &[];
        }
        let offset = self.edge_bins[bin_index] as usize;
        let next_offset = if bin_index + 1 < K_BIN_COUNT {
            self.edge_bins[bin_index + 1] as usize
        } else {
            self.edge_bins.len() * 4
        };
        let start = offset / 4; // Convert byte offset to element offset
        if start * 4 < self.edge_bins.len() * 4 {
            &self.edge_bins[start..]
        } else {
            &[]
        }
    }

    /// Get admin info.
    pub fn admininfo(&self) -> Option<AdminInfo> {
        if self.admins.len() >= 8 {
            Some(AdminInfo::from_bytes(&self.admins[..8]))
        } else {
            None
        }
    }

    /// Is tile closed (traffic tile indicates no data)?
    #[inline]
    pub fn is_closed(&self) -> bool {
        self.traffic_tile.is_closed()
    }

    /// Get raw tile memory slice.
    pub fn memory_slice(&self) -> &[u8] {
        self.memory.as_slice()
    }
}

/// Shared pointer to GraphTile
pub type GraphTilePtr = Arc<GraphTile>;
