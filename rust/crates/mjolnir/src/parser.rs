// OSM data structures for the tile builder
// Parsed from C++ headers: osmdata.h, osmnode.h, osmrestriction.h,
// osmlinguistic.h, uniquenames.h, pbfgraphparser.h, osmaccessrestriction.h

use std::collections::{HashMap, HashSet};

use crate::util::BuildStage;

// Re-export from baldr for convenience — these are the authoritative types
// (defined in baldr::constants and used throughout the tile format).
pub use baldr::constants::{NodeType, Surface};
pub use baldr::{RoadClass, Use};

// ─────────────────────────────────────────────────────────────────────────────
// OSMType — record type from PBF
// ─────────────────────────────────────────────────────────────────────────────

/// OSM record type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OSMType {
    Node = 0,
    Way,
    Relation,
}

impl OSMType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Node,
            1 => Self::Way,
            2 => Self::Relation,
            _ => Self::Node, // fallback
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Constants
// ─────────────────────────────────────────────────────────────────────────────

/// Maximum name index for nodes (2^21 - 1).
pub const K_MAX_NODE_NAME_INDEX: u32 = 2_097_151;

/// Maximum vias per restriction.
pub const K_MAX_VIAS_PER_RESTRICTION: usize = 8;

// ─────────────────────────────────────────────────────────────────────────────
// OSMNode — parsed node data (not serialized to tiles)
// ─────────────────────────────────────────────────────────────────────────────

/// OSM node information. Result of parsing an OSM node.
///
/// In C++ this is bitpacked into ~48 bytes. The Rust version uses regular
/// fields for clarity — OSMNode lives only in memory during tile build and
/// is never part of the frozen binary tile format.
#[derive(Clone, Copy, Debug, Default)]
pub struct OSMNode {
    /// OSM node ID.
    pub osmid: u64,

    /// Index into OSMData.node_names for the node's name.
    pub name_index: u32,

    /// Index into OSMData.node_names for the node's ref.
    pub ref_index: u32,

    /// Index into OSMData.node_names for the "exit to" name.
    pub exit_to_index: u32,

    /// Is this a named intersection?
    pub named_intersection: bool,

    /// Index into OSMData for linguistic info (pronunciations).
    pub linguistic_info_index: u32,

    /// Traffic signal present.
    pub traffic_signal: bool,
    pub forward_signal: bool,
    pub backward_signal: bool,

    /// Stop sign present.
    pub stop_sign: bool,
    pub forward_stop: bool,
    pub backward_stop: bool,

    /// Yield sign present.
    pub yield_sign: bool,
    pub forward_yield: bool,
    pub backward_yield: bool,

    /// Minor node (e.g., on a long way with many nodes).
    pub minor: bool,

    /// One-way direction tag present.
    pub direction: bool,

    /// Access mask (bitfield of vehicle types).
    pub access: u32,

    /// Node type (gate, bollard, toll booth, etc.).
    pub node_type: NodeType,

    /// Part of an intersection (end node of >1 way).
    pub intersection: bool,

    /// Non-link edge flag.
    pub non_link_edge: bool,

    /// Link edge flag.
    pub link_edge: bool,

    /// Link edge shorter than kMaxInternalLength.
    pub shortlink: bool,

    /// Non-ferry edge flag.
    pub non_ferry_edge: bool,

    /// Ferry edge flag.
    pub ferry_edge: bool,

    /// Node on a section doubled back on itself.
    pub flat_loop: bool,

    /// Urban area flag.
    pub urban: bool,

    /// Was access originally tagged with an OSM tag?
    pub tagged_access: bool,

    /// Private access flag.
    pub private_access: bool,

    /// Cash-only toll.
    pub cash_only_toll: bool,

    /// Synthetic node (created during parsing, not from OSM).
    pub synthetic: bool,

    /// Spare bits.
    pub spare: u32,

    /// Longitude at 7-digit precision: (lng + 180) * 1e7.
    pub lng7: u32,

    /// Latitude at 7-digit precision: (lat + 90) * 1e7.
    pub lat7: u32,
}

impl OSMNode {
    /// Create a new OSMNode with the given OSM ID and optional coordinates.
    pub fn new(osmid: u64, lat: f64, lng: f64) -> Self {
        let mut node = Self::default();
        node.osmid = osmid;
        node.set_latlng(lng, lat);
        node
    }

    /// Set lat/lng to fixed 7-digit precision.
    pub fn set_latlng(&mut self, lng: f64, lat: f64) {
        let lng_rounded = (lng + 180.0).round() * 1e7;
        self.lng7 = if lng_rounded >= 0.0 && lng_rounded <= 360e7 {
            lng_rounded as u32
        } else {
            u32::MAX
        };

        let lat_rounded = (lat + 90.0).round() * 1e7;
        self.lat7 = if lat_rounded >= 0.0 && lat_rounded <= 180e7 {
            lat_rounded as u32
        } else {
            u32::MAX
        };
    }

    /// Get the lat/lng of this node. Returns invalid PointLL if coordinates are corrupted.
    pub fn latlng(&self) -> Option<(f64, f64)> {
        if self.lng7 == u32::MAX || self.lat7 == u32::MAX {
            None
        } else {
            Some((
                self.lng7 as f64 * 1e-7 - 180.0,
                self.lat7 as f64 * 1e-7 - 90.0,
            ))
        }
    }

    /// Set the name index into the unique node names list.
    pub fn set_name_index(&mut self, index: u32) {
        if index > K_MAX_NODE_NAME_INDEX {
            panic!("OSMNode: exceeded maximum name index");
        }
        self.name_index = index;
    }

    /// Does the node have a name?
    pub fn has_name(&self) -> bool {
        self.name_index > 0
    }

    /// Set the ref index.
    pub fn set_ref_index(&mut self, index: u32) {
        if index > K_MAX_NODE_NAME_INDEX {
            panic!("OSMNode: exceeded maximum name index");
        }
        self.ref_index = index;
    }

    /// Does the node have ref information?
    pub fn has_ref(&self) -> bool {
        self.ref_index > 0
    }

    /// Set the exit_to index.
    pub fn set_exit_to_index(&mut self, index: u32) {
        if index > K_MAX_NODE_NAME_INDEX {
            panic!("OSMNode: exceeded maximum name index");
        }
        self.exit_to_index = index;
    }

    /// Does the node have exit_to information?
    pub fn has_exit_to(&self) -> bool {
        self.exit_to_index > 0
    }

    /// Get the access mask.
    pub fn access(&self) -> u32 {
        self.access
    }

    /// Set the node type.
    pub fn set_node_type(&mut self, node_type: NodeType) {
        self.node_type = node_type;
    }

    /// Get the node type.
    pub fn node_type(&self) -> NodeType {
        self.node_type
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMWayNode — node on a way
// ─────────────────────────────────────────────────────────────────────────────

/// Associates an OSMNode with an OSMWay (which way it's on, its index in the way).
#[derive(Clone, Debug)]
pub struct OSMWayNode {
    /// The node data.
    pub node: OSMNode,

    /// Index into OSMData.ways (which way this node belongs to).
    pub way_index: u32,

    /// Index into the way's shape (position within the way's node list).
    pub way_shape_node_index: u32,
}

/// Lightweight node coordinate for faster traversal where only shapes are needed.
#[derive(Clone, Copy, Debug, Default)]
pub struct OSMWayNodeShape {
    pub lng7: u32,
    pub lat7: u32,
}

impl OSMWayNodeShape {
    /// Get lat/lng. Returns None if coordinates are corrupted.
    pub fn latlng(&self) -> Option<(f64, f64)> {
        if self.lng7 == u32::MAX || self.lat7 == u32::MAX {
            None
        } else {
            Some((
                self.lng7 as f64 * 1e-7 - 180.0,
                self.lat7 as f64 * 1e-7 - 90.0,
            ))
        }
    }
}

/// BSS (bike-share station) node.
#[derive(Clone, Debug)]
pub struct OSMBSSNode {
    /// The node data.
    pub node: OSMNode,

    /// Index where serialized `BikeShareStationInfo` is stored in node_names.
    pub bss_info_index: u32,
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMWay (stub)
// ─────────────────────────────────────────────────────────────────────────────

/// OSMWay — represents a parsed OSM way (line string of nodes).
///
/// The C++ version is ~2750 lines with ~450 accessors covering dozens of name
////index fields, access booleans, speed fields, and road properties. The full
/// port is a significant undertaking. This stub captures the core fields needed
/// for initial compilation; the complete version should be added incrementally.
///
/// Names/refs are stored separately in UniqueNames (via OSMData.name_offset_map)
/// and referenced by index here, matching the C++ design.
#[derive(Clone, Debug, Default)]
pub struct OSMWay {
    /// OSM way ID.
    pub osmid: u64,

    /// Shape points (longitude, latitude) at 7-digit precision.
    pub shape: Vec<(u32, u32)>,

    /// Node indices into OSMData.way_nodes (indices into the way_nodes list).
    pub node_indices: Vec<u32>,

    // ── Name fields (indices into UniqueNames / OSMData.name_offset_map) ──
    /// Index of the primary street name.
    pub name_index: u32,

    /// Index of the reference number(s) (e.g., "I-95", "A1").
    pub ref_index: u32,

    /// Alternative name index.
    pub alt_name_index: u32,

    /// Official name index.
    pub official_name_index: u32,

    /// Tunnel name index.
    pub tunnel_name_index: u32,

    /// Destination name index.
    pub destination_index: u32,

    /// Junction name index.
    pub junction_name_index: u32,

    /// Directional variants (_left, _right, _forward, _backward).
    pub name_left_index: u32,
    pub name_right_index: u32,
    pub name_forward_index: u32,
    pub name_backward_index: u32,

    pub ref_left_index: u32,
    pub ref_right_index: u32,
    pub ref_forward_index: u32,
    pub ref_backward_index: u32,

    pub destination_left_index: u32,
    pub destination_right_index: u32,
    pub destination_forward_index: u32,
    pub destination_backward_index: u32,

    pub alt_name_left_index: u32,
    pub alt_name_right_index: u32,
    pub alt_name_forward_index: u32,
    pub alt_name_backward_index: u32,

    pub official_name_left_index: u32,
    pub official_name_right_index: u32,
    pub official_name_forward_index: u32,
    pub official_name_backward_index: u32,

    pub tunnel_name_left_index: u32,
    pub tunnel_name_right_index: u32,
    pub tunnel_name_forward_index: u32,
    pub tunnel_name_backward_index: u32,

    // ── Speed fields ──
    /// Base speed (kph).
    pub speed: f32,

    /// Speed limit (kph).
    pub speed_limit: f32,

    /// Forward direction speed.
    pub forward_speed: f32,

    /// Backward direction speed.
    pub backward_speed: f32,

    /// Truck speed (kph).
    pub truck_speed: f32,

    /// Forward truck speed.
    pub truck_speed_forward: f32,

    /// Backward truck speed.
    pub truck_speed_backward: f32,

    // ── Road classification ──
    /// Road class (motorway, trunk, primary, etc.).
    pub road_class: RoadClass,

    /// Road class backward (for one-way differences).
    pub road_class_backward: RoadClass,

    /// Use type (ramp, alley, parking_aisle, etc.).
    pub use_val: Use,

    /// Use type backward.
    pub use_backward: Use,

    // ── Surface and infrastructure ──
    /// Surface type (paved, compacted, dirt, etc.).
    pub surface: Surface,

    /// Number of lanes forward.
    pub lanes: u32,

    /// Number of lanes backward.
    pub lanes_backward: u32,

    /// Cycle lane left (none, shared, dedicated, separated).
    pub cyclelane_left: u8,

    /// Cycle lane right.
    pub cyclelane_right: u8,

    /// Turn channel (forms a continuous road with another way).
    pub turn_channel: bool,

    /// Roundabout.
    pub roundabout: bool,

    /// Bridge.
    pub bridge: bool,

    /// Tunnel.
    pub tunnel: bool,

    /// Toll road.
    pub toll: bool,

    /// Indoor.
    pub indoor: bool,

    /// Service road type (driveway, alley, parking_aisle, etc.).
    pub service_type: u8,

    /// SAC scale (hiking difficulty).
    pub sac_scale: u8,

    /// Level (for multi-level roads).
    pub level: i32,

    /// Indoor level.
    pub indoor_level: i32,

    /// Direction (one-way forward/backward).
    pub direction: u8,

    // ── OSM tags ──
    /// OSM oneway tag value.
    pub oneway: i8,

    /// OSM surface tag.
    pub osm_surface: u8,

    /// OSM bridge tag.
    pub osm_bridge: u8,

    /// OSM tunnel tag.
    pub osm_tunnel: u8,

    /// OSM ramp tag.
    pub osm_ramp: i8,

    /// OSM access tag value.
    pub osm_access: u8,

    /// OSM foot tag.
    pub osm_foot: u8,

    /// OSM bicycle tag.
    pub osm_bicycle: u8,

    /// OSM horse tag.
    pub osm_horse: u8,

    /// OSM motorcar tag.
    pub osm_motorcar: u8,

    /// OSM motor_vehicle tag.
    pub osm_motor_vehicle: u8,

    /// OSM vehicle tag.
    pub osm_vehicle: u8,

    /// OSM horse access.
    pub osm_horse_access: u8,

    /// OSM foot access.
    pub osm_foot_access: u8,

    /// OSM bicycle access.
    pub osm_bicycle_access: u8,

    /// OSM horse access.
    pub osm_horse_access_val: u8,

    /// OSM pedestrian access.
    pub osm_pedestrian: u8,

    /// OSM hgv (truck) tag.
    pub osm_hgv: u8,

    /// OSM maxheight tag.
    pub osm_maxheight: u32,

    /// OSM maxweight tag.
    pub osm_maxweight: u32,

    /// OSM maxlength tag.
    pub osm_maxlength: u32,

    /// OSM maxaxleload tag.
    pub osm_maxaxleload: u8,

    /// OSM hazmat tag.
    pub osm_hazmat: u8,

    /// OSM hazmat water tag.
    pub osm_hazmat_water: u8,

    /// OSM destination tag.
    pub osm_destination: u8,

    /// Osm destination forward.
    pub osm_destination_forward: u8,

    /// Osm destination backward.
    pub osm_destination_backward: u8,

    /// Osm destination one way.
    pub osm_destination_oneway: i8,

    /// OSM junction name.
    pub osm_junction_name: u8,

    /// OSM roundabout.
    pub osm_roundabout: u8,

    /// OSM layer tag.
    pub osm_layer: i8,

    /// OSM weight.
    pub osm_weight: u32,

    /// OSM turn lane tags.
    pub turn_lanes: String,

    /// OSM vehicle turn lanes.
    pub vehicle_turn_lanes: String,

    /// OSM foot turn lanes.
    pub foot_turn_lanes: String,

    /// OSM bicycle turn lanes.
    pub bicycle_turn_lanes: String,

    /// OSM service tag.
    pub service: String,

    /// OSM highway tag.
    pub highway: String,

    /// OSM railway tag.
    pub railway: String,

    /// OSM waterway tag.
    pub waterway: String,

    /// OSM man_made tag.
    pub man_made: String,

    /// OSM route_type.
    pub route_type: u8,

    /// OSM network (bicycle networks).
    pub network: u8,

    /// OSM MTB scale.
    pub mtb_scale: u8,

    /// OSM int_ref (international reference).
    pub int_ref_index: u32,

    /// OSM destination ref.
    pub destination_ref_index: u32,

    /// OSM destination street.
    pub destination_street_index: u32,

    /// OSM destination street to.
    pub destination_street_to_index: u32,

    /// OSM junction ref.
    pub junction_ref_index: u32,

    /// Is this way part of a relation?
    pub in_relation: bool,

    /// Forward speed from OSM maxspeed.
    pub forward_speed_from_maxspeed: bool,

    /// Backward speed from OSM maxspeed.
    pub backward_speed_from_maxspeed: bool,

    /// Is this a one-way street forward?
    pub oneway_forward: bool,

    /// Is this a one-way street backward (reversed oneway)?
    pub oneway_backward: bool,

    /// Can automobiles traverse forward?
    pub auto_forward: bool,

    /// Can automobiles traverse backward?
    pub auto_backward: bool,

    /// Can buses traverse forward?
    pub bus_forward: bool,

    /// Can buses traverse backward?
    pub bus_backward: bool,

    /// Can pedestrians traverse forward?
    pub pedestrian_forward: bool,

    /// Can pedestrians traverse backward?
    pub pedestrian_backward: bool,

    /// Can bicycles traverse forward?
    pub bike_forward: bool,

    /// Can bicycles traverse backward?
    pub bike_backward: bool,

    /// Can trucks traverse forward?
    pub truck_forward: bool,

    /// Can trucks traverse backward?
    pub truck_backward: bool,

    /// Can taxis traverse forward?
    pub taxi_forward: bool,

    /// Can taxis traverse backward?
    pub taxi_backward: bool,

    /// Can motorcycles traverse forward?
    pub motorcycle_forward: bool,

    /// Can motorcycles traverse backward?
    pub motorcycle_backward: bool,

    /// Can mopeds traverse forward?
    pub moped_forward: bool,

    /// Can mopeds traverse backward?
    pub moped_backward: bool,

    /// Can horse-drawn vehicles traverse forward?
    pub horse_forward: bool,

    /// Can horse-drawn vehicles traverse backward?
    pub horse_backward: bool,

    /// Can emergency vehicles traverse forward?
    pub emergency_forward: bool,

    /// Can emergency vehicles traverse backward?
    pub emergency_backward: bool,

    /// Can wheelchair users traverse forward?
    pub wheelchair_forward: bool,

    /// Can wheelchair users traverse backward?
    pub wheelchair_backward: bool,

    /// Is this a ferry?
    pub ferry: bool,

    /// Is this a rail ferry?
    pub rail_ferry: bool,

    /// Is this a dragway?
    pub dragway: bool,

    /// Is this a conveyway?
    pub conveyway: bool,

    /// Is this a sidewalk?
    pub sidewalk: bool,

    /// Is this a steps?
    pub steps: bool,

    /// Is this a construction?
    pub construction: bool,

    /// Has conditional speed limits?
    pub has_conditional_speeds: bool,

    /// Has conditional access?
    pub has_conditional_access: bool,

    /// Has a turn lane?
    pub has_turn_lanes: bool,

    /// Is this a link road?
    pub link: bool,

    /// Is this a shared use path?
    pub shared_use: bool,

    /// Is this a livable street?
    pub livable_street: bool,

    /// Is this a sidewalk?
    pub is_sidewalk: bool,

    /// Node count (number of shape points).
    pub nodecount: u16,

    /// Spare bits.
    pub spare: u16,

    /// Speed field (8 bits).
    pub speed_field: u8,

    /// Speed limit field (8 bits).
    pub speed_limit_field: u8,

    /// Forward speed field (8 bits).
    pub forward_speed_field: u8,

    /// Backward speed field (8 bits).
    pub backward_speed_field: u8,

    /// Truck speed field (8 bits).
    pub truck_speed_field: u8,

    /// Truck forward speed field (8 bits).
    pub truck_speed_forward_field: u8,

    /// Truck backward speed field (8 bits).
    pub truck_speed_backward_field: u8,
}

impl OSMWay {
    /// Create a new empty OSMWay with the given OSM ID.
    pub fn new(osmid: u64) -> Self {
        Self {
            osmid,
            ..Default::default()
        }
    }

    /// Get the shape point at index i.
    pub fn shape_point(&self, i: usize) -> Option<(f64, f64)> {
        if i < self.shape.len() {
            let (lng7, lat7) = self.shape[i];
            Some((lng7 as f64 * 1e-7 - 180.0, lat7 as f64 * 1e-7 - 90.0))
        } else {
            None
        }
    }

    /// Number of shape points.
    pub fn shape_size(&self) -> usize {
        self.shape.len()
    }

    /// Get the street name from UniqueNames.
    pub fn name<'a>(&'a self, unique_names: &'a UniqueNames) -> &'a str {
        if self.name_index > 0 {
            unique_names.name(self.name_index)
        } else {
            ""
        }
    }

    /// Get the reference from UniqueNames.
    pub fn ref_val<'a>(&'a self, unique_names: &'a UniqueNames) -> &'a str {
        if self.ref_index > 0 {
            unique_names.name(self.ref_index)
        } else {
            ""
        }
    }

    /// Check if the way can be traversed forward by the given vehicle type.
    pub fn can_traverse_forward(&self, vehicle: VehicleType) -> bool {
        match vehicle {
            VehicleType::Automobile => self.auto_forward,
            VehicleType::Bus => self.bus_forward,
            VehicleType::Pedestrian => self.pedestrian_forward,
            VehicleType::Bicycle => self.bike_forward,
            VehicleType::Truck => self.truck_forward,
            VehicleType::Taxi => self.taxi_forward,
            VehicleType::Motorcycle => self.motorcycle_forward,
            VehicleType::Moped => self.moped_forward,
            VehicleType::Horse => self.horse_forward,
            VehicleType::Emergency => self.emergency_forward,
            VehicleType::Wheelchair => self.wheelchair_forward,
        }
    }

    /// Check if the way can be traversed backward.
    pub fn can_traverse_backward(&self, vehicle: VehicleType) -> bool {
        match vehicle {
            VehicleType::Automobile => self.auto_backward,
            VehicleType::Bus => self.bus_backward,
            VehicleType::Pedestrian => self.pedestrian_backward,
            VehicleType::Bicycle => self.bike_backward,
            VehicleType::Truck => self.truck_backward,
            VehicleType::Taxi => self.taxi_backward,
            VehicleType::Motorcycle => self.motorcycle_backward,
            VehicleType::Moped => self.moped_backward,
            VehicleType::Horse => self.horse_backward,
            VehicleType::Emergency => self.emergency_backward,
            VehicleType::Wheelchair => self.wheelchair_backward,
        }
    }
}

/// Vehicle types for access checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum VehicleType {
    Automobile = 0,
    Bus,
    Pedestrian,
    Bicycle,
    Truck,
    Taxi,
    Motorcycle,
    Moped,
    Horse,
    Emergency,
    Wheelchair,
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMLinguistic — pronunciation / language data
// ─────────────────────────────────────────────────────────────────────────────

/// Linguistic type — which name field the pronunciation applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LinguisticType {
    Name = 0,
    NameLeft,
    NameRight,
    NameForward,
    NameBackward,
    NodeName,
    AltName,
    AltNameLeft,
    AltNameRight,
    OfficialName,
    OfficialNameLeft,
    OfficialNameRight,
    TunnelName,
    TunnelNameLeft,
    TunnelNameRight,
    Ref,
    RefLeft,
    RefRight,
    NodeRef,
    IntRef,
    IntRefLeft,
    IntRefRight,
    Destination,
    DestinationForward,
    DestinationBackward,
    DestinationRef,
    DestinationRefTo,
    DestinationStreet,
    DestinationStreetTo,
    JunctionRef,
    JunctionName,
}

/// Directional difference type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LinguisticDiffType {
    Left = 0,
    Right,
    Forward,
    Backward,
}

/// Pronunciation alphabet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PronunciationAlphabet {
    Ipa = 0,
    Katakana,
    Jeita,
    NtSampa,
    None_,
}

/// Linguistic info for pronunciations and languages.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct OSMLinguistic {
    /// OSM way ID.
    pub name_offset: u32,

    /// Key: type (8 bits) + alphabet (8 bits).
    pub key_type: u8,
    pub key_alpha: u8,

    /// Spare.
    pub spare: u16,
}

impl OSMLinguistic {
    /// Create a new OSMLinguistic with the given way ID and key.
    pub fn new(name_offset: u32, type_: u8, alpha: u8) -> Self {
        Self {
            name_offset,
            key_type: type_,
            key_alpha: alpha,
            ..Default::default()
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMAccessRestriction — time-based access restrictions
// ─────────────────────────────────────────────────────────────────────────────

/// Direction an access restriction applies to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AccessRestrictionDirection {
    #[default]
    Both = 0,
    Forward,
    Backward,
}

/// Access restriction for a way (e.g., "hgv=no @ (Mo-Fr 07:00-19:00)").
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct OSMAccessRestriction {
    /// Restriction attributes: type (4 bits) + modes (12 bits).
    pub type_: u8,
    pub modes: u16,

    /// Time/value field.
    pub value: u64,

    /// Except destination flag.
    pub except_destination: bool,
    pub spare: u16,

    /// Direction.
    pub direction: AccessRestrictionDirection,
    pub spare1: u8,
    pub spare2: u16,
}

impl OSMAccessRestriction {
    /// Get the restriction type.
    pub fn type_(&self) -> u8 {
        self.type_ & 0x0F
    }

    /// Get the modes.
    pub fn modes(&self) -> u16 {
        self.modes
    }

    /// Except destination?
    pub fn except_destination(&self) -> bool {
        self.except_destination
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMRestriction — turn restrictions
// ─────────────────────────────────────────────────────────────────────────────

/// Via node — stored as OSM node ID during parsing, later converted to GraphId.
///
/// In C++ this is a union (GraphId or uint64_t osmid). In Rust we use an enum
/// since unions require unsafe to read/write non-Copy types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViaNode {
    OsmId(u64),
    GraphId(u64), // Serialized GraphId as raw u64
}

impl Default for ViaNode {
    fn default() -> Self {
        Self::OsmId(0)
    }
}

impl ViaNode {
    /// Create a new ViaNode with an OSM ID.
    pub fn osm_id(id: u64) -> Self {
        Self::OsmId(id)
    }

    /// Create a new ViaNode with a GraphId (as raw u64).
    pub fn graph_id(id: u64) -> Self {
        Self::GraphId(id)
    }
}

/// Turn restriction attributes.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct RestrictionAttributes {
    /// Restriction type (4 bits).
    pub type_: u8,

    /// Affected modes (12 bits).
    pub modes: u16,

    /// Probability (7 bits).
    pub probability: u8,

    /// Spare (9 bits).
    pub spare: u16,
}

/// OSM restriction — parsed from OSM turn restriction relations.
///
/// Stored in a multimap keyed by the "from" way OSM ID.
#[derive(Clone, Debug, Default)]
pub struct OSMRestriction {
    /// From way OSM ID.
    pub from: u64,

    /// To way OSM ID.
    pub to: u64,

    /// Via node (OSM ID during parsing, GraphId later).
    pub via: ViaNode,

    /// Vias for complex restrictions (up to 8).
    pub vias: [u64; K_MAX_VIAS_PER_RESTRICTION],

    /// Time domain (for timed restrictions).
    pub time_domain: u64,

    /// Type, modes, probability.
    pub attributes: RestrictionAttributes,
}

impl OSMRestriction {
    /// Get the restriction type.
    pub fn type_(&self) -> u8 {
        self.attributes.type_
    }

    /// Get the modes.
    pub fn modes(&self) -> u16 {
        self.attributes.modes
    }

    /// Get the probability.
    pub fn probability(&self) -> u8 {
        self.attributes.probability
    }

    /// Get the via OSM ID.
    pub fn via_osmid(&self) -> u64 {
        match self.via {
            ViaNode::OsmId(id) => id,
            ViaNode::GraphId(_) => 0,
        }
    }

    /// Set the via OSM ID.
    pub fn set_via_osmid(&mut self, osmid: u64) {
        self.via = ViaNode::OsmId(osmid);
    }

    /// Set the via GraphId.
    pub fn set_via_graphid(&mut self, graphid: u64) {
        self.via = ViaNode::GraphId(graphid);
    }

    /// Get the vias slice.
    pub fn vias(&self) -> &[u64; K_MAX_VIAS_PER_RESTRICTION] {
        &self.vias
    }

    /// Set the vias.
    pub fn set_vias(&mut self, vias: &[u64]) {
        let len = vias.len().min(K_MAX_VIAS_PER_RESTRICTION);
        self.vias[..len].copy_from_slice(&vias[..len]);
        if len < K_MAX_VIAS_PER_RESTRICTION {
            self.vias[len..].fill(0);
        }
    }

    /// Sort key for ordering restrictions.
    pub fn sort_key(&self) -> (u64, u64, &[u64; K_MAX_VIAS_PER_RESTRICTION], u16, u8, u64) {
        (
            self.from,
            self.to,
            &self.vias,
            self.attributes.modes,
            self.attributes.probability,
            self.time_domain,
        )
    }
}

impl PartialEq for OSMRestriction {
    fn eq(&self, other: &Self) -> bool {
        self.from == other.from
            && self.to == other.to
            && self.vias == other.vias
            && self.attributes.modes == other.attributes.modes
            && self.attributes.probability == other.attributes.probability
            && self.time_domain == other.time_domain
    }
}

impl Eq for OSMRestriction {}

impl PartialOrd for OSMRestriction {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OSMRestriction {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// UniqueNames — string deduplication
// ─────────────────────────────────────────────────────────────────────────────

/// Deduplicates strings and assigns each a unique index starting from 1.
/// Index 0 is reserved for an empty string (the "dummy" entry).
///
/// Mirrors the C++ design: two structures — a HashMap for lookups and a
/// Vec of references for O(1) index→string retrieval.
#[derive(Clone, Debug, Default)]
pub struct UniqueNames {
    /// Map from string to its index.
    names: HashMap<String, u32>,

    /// Index→string lookup (index 0 is empty string).
    indexes: Vec<String>,
}

impl UniqueNames {
    /// Create a new UniqueNames with a dummy empty string at index 0.
    pub fn new() -> Self {
        let mut names = HashMap::new();
        let mut indexes = Vec::new();
        // Insert dummy so index 0 is never used
        indexes.push(String::new());
        names.insert(String::new(), 0);
        Self { names, indexes }
    }

    /// Get an index for the specified name. If the name is not already used,
    /// it is added to the name map.
    pub fn index(&mut self, name: &str) -> u32 {
        if let Some(&idx) = self.names.get(name) {
            return idx;
        }

        // Not in the map — add it
        let idx = self.indexes.len() as u32;
        self.names.insert(name.to_string(), idx);
        self.indexes.push(name.to_string());
        idx
    }

    /// Get a name by index. Returns empty string if index is out of range.
    pub fn name(&self, index: u32) -> &str {
        self.indexes
            .get(index as usize)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    /// Clear all names.
    pub fn clear(&mut self) {
        self.names.clear();
        self.indexes.clear();
        self.indexes.push(String::new());
        self.names.insert(String::new(), 0);
    }

    /// Number of unique names (excluding the dummy empty string).
    pub fn size(&self) -> usize {
        self.names.len().saturating_sub(1)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// ConditionalSpeedLimit (stub — full port pending)
// ─────────────────────────────────────────────────────────────────────────────

/// Conditional speed limit ("maxspeed:conditional" OSM key).
///
/// Full port pending — this is a minimal placeholder matching the C++ layout.
#[derive(Clone, Debug, Default)]
pub struct ConditionalSpeedLimit {
    pub speed: f32,
    pub condition: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMBike — bicycle network data from relations
// ─────────────────────────────────────────────────────────────────────────────

/// OSM bicycle data (from bicycle network relations).
#[derive(Clone, Copy, Debug, Default)]
pub struct OSMBike {
    pub bike_network: u8,
    pub name_index: u32,
    pub ref_index: u32,
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMAreaMember — area relation member
// ─────────────────────────────────────────────────────────────────────────────

/// OSM area data (outer/inner member of a building/polygon relation).
#[derive(Clone, Debug)]
pub struct OSMAreaMember {
    pub way_id: u64,
    pub is_outer: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMLaneConnectivity — lane-to-lane connectivity
// ─────────────────────────────────────────────────────────────────────────────

/// Lane connectivity between two ways.
#[derive(Clone, Debug, Default)]
pub struct OSMLaneConnectivity {
    pub to_way_id: u32,
    pub from_way_id: u32,
    pub to_lanes_index: u32,   // Index to string in UniqueNames
    pub from_lanes_index: u32, // Index to string in UniqueNames
}

// ─────────────────────────────────────────────────────────────────────────────
// OSMData — container for all parsed OSM data
// ─────────────────────────────────────────────────────────────────────────────

/// Container for OSM data parsed from PBF files.
///
/// Populated by PBFGraphParser and consumed by GraphBuilder. Data is written
/// to temporary files between pipeline stages to manage memory usage during
/// planet-scale tile builds.
#[derive(Clone, Debug, Default)]
pub struct OSMData {
    /// Largest/newest OSM changeset ID encountered.
    pub max_changeset_id: u64,

    /// Highest way ID seen (synthetic IDs are assigned above it).
    pub max_way_id: u64,

    /// Highest node ID seen.
    pub max_node_id: u64,

    /// Count of OSM nodes.
    pub osm_node_count: u64,

    /// Count of OSM ways.
    pub osm_way_count: u64,

    /// Count of OSM nodes on OSM ways.
    pub osm_way_node_count: u64,

    /// Count of all nodes in the graph.
    pub node_count: u64,

    /// Estimated count of edges in the graph.
    pub edge_count: u64,

    /// Number of nodes with ref.
    pub node_ref_count: u64,

    /// Number of nodes with names.
    pub node_name_count: u64,

    /// Number of nodes with exit_to.
    pub node_exit_to_count: u64,

    /// Number of nodes with linguistic info.
    pub node_linguistic_count: u64,

    /// Simple turn restrictions, indexed by the "from" way OSM ID.
    pub restrictions: Vec<(u64, OSMRestriction)>,

    /// Set of way IDs included in any via for complex restrictions.
    pub via_set: HashSet<u64>,

    /// Access restrictions, indexed by the "from" way OSM ID.
    pub access_restrictions: Vec<(u64, OSMAccessRestriction)>,

    /// Bicycle network relations, indexed by way OSM ID.
    pub bike_relations: Vec<(u64, OSMBike)>,

    /// Area relations, indexed by relation OSM ID.
    pub area_relations: Vec<(u64, OSMAreaMember)>,

    /// Updated ref for a way (from relations).
    pub way_ref: HashMap<u64, u32>,

    /// Updated reverse ref for a way.
    pub way_ref_rev: HashMap<u64, u32>,

    /// Unique names for nodes.
    pub node_names: UniqueNames,

    /// Unique names for ways (road names, refs, turn lanes, etc.).
    pub name_offset_map: UniqueNames,

    /// Lane connectivity, indexed by the "to" way OSM ID.
    pub lane_connectivity_map: Vec<(u64, OSMLaneConnectivity)>,

    /// Pronunciations, indexed by way OSM ID.
    pub pronunciations: Vec<(u64, OSMLinguistic)>,

    /// Pronunciation languages, indexed by way OSM ID.
    pub langs: Vec<(u64, OSMLinguistic)>,

    /// Conditional speed limits, indexed by way OSM ID.
    pub conditional_speeds: Vec<(u64, ConditionalSpeedLimit)>,

    /// Parsed OSM ways (stored between kParseWays and kConstructEdges).
    pub ways: Vec<OSMWay>,

    /// Parsed OSM way nodes.
    pub way_nodes: Vec<OSMWayNode>,

    /// Parsed OSM BSS nodes.
    pub bss_nodes: Vec<OSMBSSNode>,

    /// Initialized state.
    pub initialized: bool,
}

impl OSMData {
    /// Add a direction entry to the name map (for relation members).
    pub fn add_to_name_map(
        &mut self,
        _member_id: u64,
        _direction: &str,
        _reference: &str,
        _forward: bool,
    ) {
        // Placeholder — full implementation updates way_ref / way_ref_rev
        let _ = _member_id;
        let _ = _direction;
        let _ = _reference;
        let _ = _forward;
    }

    /// Write data to temporary files.
    pub fn write_to_temp_files(&self, _tile_dir: &str) -> bool {
        // Placeholder — full implementation serializes ways, way_nodes, etc.
        let _ = _tile_dir;
        true
    }

    /// Read data from temporary files.
    pub fn read_from_temp_files(&mut self, _tile_dir: &str) -> bool {
        // Placeholder — full implementation deserializes from temp files
        let _ = _tile_dir;
        true
    }

    /// Read unique names from a temporary file.
    pub fn read_from_unique_names_file(&mut self, _tile_dir: &str) -> bool {
        // Placeholder
        let _ = _tile_dir;
        true
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// PBFGraphParser — stub for OSM PBF parsing
// ─────────────────────────────────────────────────────────────────────────────

/// Parser for OSM Protocol Buffer extracts.
///
/// In the C++ implementation this is a large class (~5400 lines) that reads
/// PBF files and populates OSMData. The full port is a significant undertaking
/// requiring PBF decoding, Lua tag transformation integration, and incremental
/// writing to intermediate files. This is a stub that declares the interface.
pub struct PBFGraphParser;

// Note: We can't implement the full ParseWays/etc. methods without
// boost::property_tree. Instead we provide a simplified interface.

impl PBFGraphParser {
    /// Parse OSM ways from PBF files.
    ///
    /// In C++: reads PBF, applies Lua tag transforms via graph.lua,
    /// populates OSMData.ways, way_nodes, restrictions, etc.
    pub fn parse_ways(_input_files: &[String]) -> OSMData {
        // Stub — full implementation reads PBF, applies Lua transforms,
        // and populates OSMData
        let _ = _input_files;
        OSMData::default()
    }

    /// Parse OSM relations from PBF files.
    pub fn parse_relations(_input_files: &[String], osmdata: &mut OSMData) {
        // Stub — full implementation parses turn restriction relations,
        // bicycle network relations, area relations, etc.
        let _ = _input_files;
        let _ = osmdata;
    }

    /// Parse area ways (buildings, polygons) from PBF files.
    pub fn parse_area_ways(_input_files: &[String], osmdata: &mut OSMData) {
        // Stub
        let _ = _input_files;
        let _ = osmdata;
    }

    /// Parse OSM nodes from PBF files.
    pub fn parse_nodes(_input_files: &[String], osmdata: &mut OSMData) {
        // Stub — full implementation parses node data with coordinates,
        /// linguistic info, etc.
        let _ = _input_files;
        let _ = osmdata;
    }
}
