//! Port of `valhalla/odin/enhancedtrippath.h` / `src/odin/enhancedtrippath.cc`.
//!
//! The C++ `EnhancedTripLeg*` classes wrap a pointer to the protobuf message and add helpers. Here
//! the helpers are extension traits implemented directly on the prost messages, so a caller holds
//! `&TripLeg` / `&trip_leg::Edge` (or `&mut` where the C++ mutates) and calls the same methods.
//! Plain scalar fields (`fork`, `admin_index`, `begin_heading`, ...) are read from the prost fields;
//! message-typed fields get accessors returning the protobuf default instance when unset.

use std::fmt::Write as _;
use std::sync::LazyLock;

use baldr::edge_info::decode_levels;
use baldr::turn::TurnType;
use baldr::turn_lanes::{
    K_TURN_LANE_EMPTY, K_TURN_LANE_LEFT, K_TURN_LANE_MERGE_TO_LEFT, K_TURN_LANE_MERGE_TO_RIGHT,
    K_TURN_LANE_NONE, K_TURN_LANE_REVERSE, K_TURN_LANE_RIGHT, K_TURN_LANE_SHARP_LEFT,
    K_TURN_LANE_SHARP_RIGHT, K_TURN_LANE_SLIGHT_LEFT, K_TURN_LANE_SLIGHT_RIGHT,
    K_TURN_LANE_THROUGH, turn_lane_name,
};
use errors::ValhallaError;
use midgard::constants::K_MILE_PER_KM;
use midgard::util::get_turn_degree;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Units;
use proto::trip_leg::{
    Admin, Edge, IntersectingEdge, Node, PathCost, Traversability, Use, node::Type as NodeType,
};
use proto::turn_lane::State as TurnLaneState;
use proto::{
    BicycleType, BikeShareStationInfo, Location, PedestrianType, RoadClass, StreetName,
    TransitPlatformInfo, TransitRouteInfo, TransitType, TravelMode, TripLeg, TripSign,
    TripSignElement, VehicleType, pronunciation, tagged_value,
};

/// Kilometers (~quarter mile)
const K_SHORT_REMAINING_DISTANCE_THRESHOLD: f32 = 0.402;
/// Max lower road class delta
const K_SIGNIFICANT_ROAD_CLASS_THRESHOLD: i32 = 2;
/// Max similar straight turn degree delta
const K_SIMILAR_STRAIGHT_THRESHOLD: i32 = 30;
/// Buffer between straight delta values
const K_IS_STRAIGHTEST_BUFFER: i32 = 10;

const K_BACKWARD_TURN_DEGREE_LOWER_BOUND: u32 = 124;
const K_BACKWARD_TURN_DEGREE_UPPER_BOUND: u32 = 236;

static DEFAULT_BBOX: LazyLock<proto::BoundingBox> = LazyLock::new(proto::BoundingBox::default);
static DEFAULT_SUMMARY: LazyLock<proto::Summary> = LazyLock::new(proto::Summary::default);
static DEFAULT_EDGE: LazyLock<Edge> = LazyLock::new(Edge::default);
static DEFAULT_TRIP_SIGN: LazyLock<TripSign> = LazyLock::new(TripSign::default);
static DEFAULT_TRANSIT_ROUTE_INFO: LazyLock<TransitRouteInfo> =
    LazyLock::new(TransitRouteInfo::default);
static DEFAULT_TRANSIT_PLATFORM_INFO: LazyLock<TransitPlatformInfo> =
    LazyLock::new(TransitPlatformInfo::default);
static DEFAULT_BSS_INFO: LazyLock<BikeShareStationInfo> =
    LazyLock::new(BikeShareStationInfo::default);

fn is_fork_forward(turn_degree: u32) -> bool {
    (turn_degree > 339) || (turn_degree < 21)
}

fn is_relative_straight(turn_degree: u32) -> bool {
    (turn_degree > 329) || (turn_degree < 31)
}

fn is_forward(turn_degree: u32) -> bool {
    (turn_degree > 314) || (turn_degree < 46)
}

fn is_wider_forward(turn_degree: u32) -> bool {
    (turn_degree > 304) || (turn_degree < 56)
}

fn get_turn_degree_delta(path_turn_degree: u32, xedge_turn_degree: u32) -> i32 {
    let mut delta = (path_turn_degree as i32 - xedge_turn_degree as i32).abs();
    if delta > 180 {
        delta = 360 - delta;
    }
    delta
}

// odin::IsSimilarTurnDegree (util.cc) with its default threshold of 40.
fn is_similar_turn_degree(
    path_turn_degree: u32,
    intersecting_turn_degree: u32,
    is_right: bool,
) -> bool {
    let turn_degree_delta = if is_right {
        intersecting_turn_degree
            .wrapping_sub(path_turn_degree)
            .wrapping_add(360)
            % 360
    } else {
        path_turn_degree
            .wrapping_sub(intersecting_turn_degree)
            .wrapping_add(360)
            % 360
    };
    turn_degree_delta <= 40
}

/// `std::to_string(float/double)`: `%f`.
fn fstr(v: impl Into<f64>) -> String {
    format!("{:.6}", v.into())
}

fn bstr(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

fn travel_mode_name(v: i32) -> &'static str {
    TravelMode::try_from(v)
        .expect("Missing value in protobuf enum to string")
        .as_str_name()
}

fn vehicle_type_name(v: i32) -> &'static str {
    VehicleType::try_from(v)
        .expect("Missing value in protobuf enum to string")
        .as_str_name()
}

fn pedestrian_type_name(v: i32) -> &'static str {
    PedestrianType::try_from(v)
        .expect("Missing value in protobuf enum to string")
        .as_str_name()
}

fn bicycle_type_name(v: i32) -> &'static str {
    BicycleType::try_from(v)
        .expect("Missing value in protobuf enum to string")
        .as_str_name()
}

fn transit_type_name(v: i32) -> &'static str {
    TransitType::try_from(v)
        .expect("Missing value in protobuf enum to string")
        .as_str_name()
}

fn pronunciation_alphabet_name(v: i32) -> &'static str {
    pronunciation::Alphabet::try_from(v).map_or("", |a| a.as_str_name())
}

fn enum_name<E: TryFrom<i32>>(v: i32, f: impl Fn(&E) -> &'static str) -> &'static str {
    E::try_from(v).map_or("", |e| f(&e))
}

///////////////////////////////////////////////////////////////////////////////
// EnhancedTripLeg

/// `EnhancedTripLeg`: path helpers over a `TripLeg`. Node indexes are `i32` like the C++ `int`.
pub trait EnhancedTripLeg {
    fn node_size(&self) -> i32;

    fn location_size(&self) -> i32;

    fn admin_size(&self) -> i32;

    /// The bounding box, or the default instance when unset.
    fn bbox(&self) -> &proto::BoundingBox;

    /// The summary, or the default instance when unset.
    fn summary(&self) -> &proto::Summary;

    /// `GetEnhancedNode`; panics on an invalid index like the C++ protobuf accessor asserts.
    fn get_enhanced_node(&self, node_index: i32) -> &Node;

    fn get_enhanced_node_mut(&mut self, node_index: i32) -> &mut Node;

    /// `GetPrevEdge(node_index)` (delta 1).
    fn get_prev_edge(&self, node_index: i32) -> Option<&Edge> {
        self.get_prev_edge_delta(node_index, 1)
    }

    fn get_prev_edge_delta(&self, node_index: i32, delta: i32) -> Option<&Edge>;

    fn get_prev_edge_mut(&mut self, node_index: i32) -> Option<&mut Edge> {
        self.get_prev_edge_delta_mut(node_index, 1)
    }

    fn get_prev_edge_delta_mut(&mut self, node_index: i32, delta: i32) -> Option<&mut Edge>;

    /// `GetCurrEdge`: the edge leaving `node_index`; `None` for the last node.
    fn get_curr_edge(&self, node_index: i32) -> Option<&Edge> {
        self.get_next_edge_delta(node_index, 0)
    }

    fn get_curr_edge_mut(&mut self, node_index: i32) -> Option<&mut Edge> {
        self.get_next_edge_delta_mut(node_index, 0)
    }

    /// `GetNextEdge(node_index)` (delta 1).
    fn get_next_edge(&self, node_index: i32) -> Option<&Edge> {
        self.get_next_edge_delta(node_index, 1)
    }

    fn get_next_edge_delta(&self, node_index: i32, delta: i32) -> Option<&Edge>;

    fn get_next_edge_mut(&mut self, node_index: i32) -> Option<&mut Edge> {
        self.get_next_edge_delta_mut(node_index, 1)
    }

    fn get_next_edge_delta_mut(&mut self, node_index: i32, delta: i32) -> Option<&mut Edge>;

    fn is_valid_node_index(&self, node_index: i32) -> bool {
        (node_index >= 0) && (node_index < self.node_size())
    }

    fn is_first_node_index(&self, node_index: i32) -> bool {
        node_index == 0
    }

    fn is_last_node_index(&self, node_index: i32) -> bool {
        self.is_valid_node_index(node_index) && (node_index == (self.node_size() - 1))
    }

    fn get_last_node_index(&self) -> i32 {
        self.node_size() - 1
    }

    /// `GetAdmin`; panics on an invalid index like the C++ protobuf accessor asserts.
    fn get_admin(&self, index: usize) -> &Admin;

    fn get_country_code(&self, node_index: i32) -> String {
        let admin_index = self.get_enhanced_node(node_index).admin_index;
        self.get_admin(admin_index as usize).country_code.clone()
    }

    fn get_state_code(&self, node_index: i32) -> String {
        let admin_index = self.get_enhanced_node(node_index).admin_index;
        self.get_admin(admin_index as usize).state_code.clone()
    }

    /// Error 212 when the leg has fewer than two locations.
    fn get_origin(&self) -> Result<&Location, ValhallaError>;

    /// Error 212 when the leg has fewer than two locations.
    fn get_destination(&self) -> Result<&Location, ValhallaError>;

    fn get_length(&self, units: Units) -> f32;
}

impl EnhancedTripLeg for TripLeg {
    fn node_size(&self) -> i32 {
        self.node.len() as i32
    }

    fn location_size(&self) -> i32 {
        self.location.len() as i32
    }

    fn admin_size(&self) -> i32 {
        self.admin.len() as i32
    }

    fn bbox(&self) -> &proto::BoundingBox {
        self.bbox.as_ref().unwrap_or(&DEFAULT_BBOX)
    }

    fn summary(&self) -> &proto::Summary {
        self.summary.as_ref().unwrap_or(&DEFAULT_SUMMARY)
    }

    fn get_enhanced_node(&self, node_index: i32) -> &Node {
        &self.node[node_index as usize]
    }

    fn get_enhanced_node_mut(&mut self, node_index: i32) -> &mut Node {
        &mut self.node[node_index as usize]
    }

    fn get_prev_edge_delta(&self, node_index: i32, delta: i32) -> Option<&Edge> {
        let index = node_index - delta;
        if self.is_valid_node_index(index) {
            Some(self.node[index as usize].edge())
        } else {
            None
        }
    }

    fn get_prev_edge_delta_mut(&mut self, node_index: i32, delta: i32) -> Option<&mut Edge> {
        let index = node_index - delta;
        if self.is_valid_node_index(index) {
            Some(
                self.node[index as usize]
                    .edge
                    .get_or_insert_with(Edge::default),
            )
        } else {
            None
        }
    }

    fn get_next_edge_delta(&self, node_index: i32, delta: i32) -> Option<&Edge> {
        let index = node_index + delta;
        if self.is_valid_node_index(index) && !self.is_last_node_index(index) {
            Some(self.node[index as usize].edge())
        } else {
            None
        }
    }

    fn get_next_edge_delta_mut(&mut self, node_index: i32, delta: i32) -> Option<&mut Edge> {
        let index = node_index + delta;
        if self.is_valid_node_index(index) && !self.is_last_node_index(index) {
            Some(
                self.node[index as usize]
                    .edge
                    .get_or_insert_with(Edge::default),
            )
        } else {
            None
        }
    }

    fn get_admin(&self, index: usize) -> &Admin {
        &self.admin[index]
    }

    fn get_origin(&self) -> Result<&Location, ValhallaError> {
        if self.location.len() < 2 {
            return Err(ValhallaError::from_code(212));
        }
        Ok(&self.location[0])
    }

    fn get_destination(&self) -> Result<&Location, ValhallaError> {
        if self.location.len() < 2 {
            return Err(ValhallaError::from_code(212));
        }
        Ok(&self.location[self.location.len() - 1])
    }

    fn get_length(&self, units: Units) -> f32 {
        let mut length = 0.0f32;
        for n in &self.node {
            if let Some(edge) = &n.edge {
                length += edge.length_km;
            }
        }
        if units == Units::Miles {
            return length * K_MILE_PER_KM;
        }
        length
    }
}

///////////////////////////////////////////////////////////////////////////////
// EnhancedTripLeg_Edge

fn street_names_to_string(street_names: &[StreetName]) -> String {
    let mut s = String::new();
    for street_name in street_names {
        if !s.is_empty() {
            s.push('/');
        }
        s.push_str(&street_name.value);
        if let Some(p) = &street_name.pronunciation {
            s.push('(');
            s.push_str(&p.value);
            s.push(')');
        }
    }
    s
}

fn sign_elements_to_string(sign_elements: &[TripSignElement]) -> String {
    let mut s = String::new();
    for sign_element in sign_elements {
        if !s.is_empty() {
            s.push('/');
        }
        s.push_str(&sign_element.text);
        if let Some(p) = &sign_element.pronunciation {
            s.push('(');
            s.push_str(&p.value);
            s.push(')');
        }
    }
    s
}

fn street_names_to_parameter_string(street_names: &[StreetName]) -> String {
    // FORMAT: { {"I 83 South",1}, {"Jones Expressway",0} }
    let mut param_list = String::new();
    for street_name in street_names {
        if !param_list.is_empty() {
            param_list.push_str(", ");
        }
        param_list.push_str("{ \"");
        param_list.push_str(&street_name.value);
        param_list.push_str("\", ");
        param_list.push_str(bstr(street_name.is_route_number));
        if let Some(p) = &street_name.pronunciation {
            param_list.push_str(", Pronunciation_Alphabet_");
            param_list.push_str(pronunciation_alphabet_name(p.alphabet));
            param_list.push_str(", \"");
            param_list.push_str(&p.value);
            param_list.push('"');
        }
        param_list.push_str(" }");
    }
    format!("{{ {param_list} }}")
}

fn sign_elements_to_parameter_string(sign_elements: &[TripSignElement]) -> String {
    let mut param_list = String::new();
    for sign_element in sign_elements {
        if !param_list.is_empty() {
            param_list.push_str(", ");
        }
        param_list.push_str("{ \"");
        param_list.push_str(&sign_element.text);
        param_list.push_str("\", ");
        param_list.push_str(bstr(sign_element.is_route_number));
        if let Some(p) = &sign_element.pronunciation {
            param_list.push_str(", Pronunciation_Alphabet_");
            param_list.push_str(pronunciation_alphabet_name(p.alphabet));
            param_list.push_str(", \"");
            param_list.push_str(&p.value);
            param_list.push('"');
        }
        param_list.push_str(" }");
    }
    format!("{{ {param_list} }}")
}

/// `EnhancedTripLeg_Edge`: helpers on a path edge.
pub trait EnhancedTripLegEdge {
    fn name_size(&self) -> i32;
    fn has_vehicle_type(&self) -> bool;
    fn has_pedestrian_type(&self) -> bool;
    fn has_bicycle_type(&self) -> bool;
    fn has_transit_type(&self) -> bool;
    fn drive_on_right(&self) -> bool;
    fn has_sign(&self) -> bool;
    /// The sign, or the default instance when unset.
    fn sign(&self) -> &TripSign;
    fn has_transit_route_info(&self) -> bool;
    /// The transit route info, or the default instance when unset.
    fn transit_route_info(&self) -> &TransitRouteInfo;
    fn has_restriction(&self) -> bool;
    fn turn_lanes_size(&self) -> i32;
    fn traverses_levels(&self) -> bool;

    fn is_unnamed(&self) -> bool;

    fn is_road_use(&self) -> bool;
    fn is_ramp_use(&self) -> bool;
    fn is_turn_channel_use(&self) -> bool;
    fn is_track_use(&self) -> bool;
    fn is_driveway_use(&self) -> bool;
    fn is_alley_use(&self) -> bool;
    fn is_parking_aisle_use(&self) -> bool;
    fn is_emergency_access_use(&self) -> bool;
    fn is_drive_thru_use(&self) -> bool;
    fn is_culdesac_use(&self) -> bool;
    fn is_cycleway_use(&self) -> bool;
    fn is_mountain_bike_use(&self) -> bool;
    fn is_sidewalk_use(&self) -> bool;
    fn is_footway_use(&self) -> bool;
    fn is_elevator_use(&self) -> bool;
    fn is_steps_use(&self) -> bool;
    fn is_escalator_use(&self) -> bool;
    fn is_path_use(&self) -> bool;
    fn is_pedestrian_use(&self) -> bool;
    fn is_bridleway_use(&self) -> bool;
    fn is_pedestrian_crossing_use(&self) -> bool;
    fn is_rest_area_use(&self) -> bool;
    fn is_service_area_use(&self) -> bool;
    fn is_other_use(&self) -> bool;
    fn is_ferry_use(&self) -> bool;
    fn is_rail_ferry_use(&self) -> bool;
    fn is_rail_use(&self) -> bool;
    fn is_bus_use(&self) -> bool;
    fn is_egress_connection_use(&self) -> bool;
    fn is_platform_connection_use(&self) -> bool;
    fn is_transit_connection_use(&self) -> bool;
    fn is_construction_use(&self) -> bool;

    fn is_transit_connection(&self) -> bool;
    fn is_unnamed_walkway(&self) -> bool;
    fn is_unnamed_cycleway(&self) -> bool;
    fn is_unnamed_mountain_bike_trail(&self) -> bool;
    fn is_highway(&self) -> bool;
    fn is_oneway(&self) -> bool;
    fn is_forward(&self, prev2curr_turn_degree: u32) -> bool;
    fn is_fork_forward(&self, prev2curr_turn_degree: u32) -> bool;
    fn is_wider_forward(&self, prev2curr_turn_degree: u32) -> bool;
    fn is_straightest(
        &self,
        prev2curr_turn_degree: u32,
        straightest_xedge_turn_degree: u32,
    ) -> bool;

    fn get_name_list(&self) -> Vec<(String, bool)>;
    fn get_level_ref(&self) -> Vec<String>;
    fn get_length(&self, units: Units) -> f32;

    fn has_active_turn_lane(&self) -> bool;
    fn has_non_directional_turn_lane(&self) -> bool;
    fn has_turn_lane(&self, turn_lane_direction: u16) -> bool;
    fn activate_turn_lanes(
        &mut self,
        turn_lane_direction: u16,
        remaining_step_distance: f32,
        curr_maneuver_type: ManeuverType,
        next_maneuver_type: ManeuverType,
    ) -> u16;
    /// `ActivateTurnLanesFromLeft`; C++ defaults `activated_max` to `u16::MAX`.
    fn activate_turn_lanes_from_left(
        &mut self,
        turn_lane_direction: u16,
        curr_maneuver_type: ManeuverType,
        activated_max: u16,
    ) -> u16;
    /// `ActivateTurnLanesFromRight`; C++ defaults `activated_max` to `u16::MAX`.
    fn activate_turn_lanes_from_right(
        &mut self,
        turn_lane_direction: u16,
        curr_maneuver_type: ManeuverType,
        activated_max: u16,
    ) -> u16;

    fn to_string(&self) -> String;
    fn turn_lanes_to_string(&self) -> String;
    fn to_parameter_string(&self) -> String;
}

macro_rules! use_is {
    ($($name:ident => $use:ident),* $(,)?) => {
        $(fn $name(&self) -> bool {
            self.r#use == Use::$use as i32
        })*
    };
}

impl EnhancedTripLegEdge for Edge {
    fn name_size(&self) -> i32 {
        self.name.len() as i32
    }

    fn has_vehicle_type(&self) -> bool {
        self.travel_mode == TravelMode::KDrive as i32
    }

    fn has_pedestrian_type(&self) -> bool {
        self.travel_mode == TravelMode::KPedestrian as i32
    }

    fn has_bicycle_type(&self) -> bool {
        self.travel_mode == TravelMode::KBicycle as i32
    }

    fn has_transit_type(&self) -> bool {
        self.travel_mode == TravelMode::KTransit as i32
    }

    fn drive_on_right(&self) -> bool {
        !self.drive_on_left
    }

    fn has_sign(&self) -> bool {
        self.sign.is_some()
    }

    fn sign(&self) -> &TripSign {
        self.sign.as_ref().unwrap_or(&DEFAULT_TRIP_SIGN)
    }

    fn has_transit_route_info(&self) -> bool {
        self.transit_route_info.is_some()
    }

    fn transit_route_info(&self) -> &TransitRouteInfo {
        self.transit_route_info
            .as_ref()
            .unwrap_or(&DEFAULT_TRANSIT_ROUTE_INFO)
    }

    fn has_restriction(&self) -> bool {
        self.restriction.is_some()
    }

    fn turn_lanes_size(&self) -> i32 {
        self.turn_lanes.len() as i32
    }

    fn traverses_levels(&self) -> bool {
        !self.levels.is_empty()
            && (self.levels.len() > 1 || self.levels[0].start != self.levels[0].end)
    }

    fn is_unnamed(&self) -> bool {
        self.name.is_empty()
    }

    fn is_road_use(&self) -> bool {
        self.r#use == Use::KRoadUse as i32 || self.r#use == Use::KServiceRoadUse as i32
    }

    fn is_footway_use(&self) -> bool {
        self.r#use == Use::KFootwayUse as i32 || self.r#use == Use::KPedestrianCrossingUse as i32
    }

    use_is! {
        is_ramp_use => KRampUse,
        is_turn_channel_use => KTurnChannelUse,
        is_track_use => KTrackUse,
        is_driveway_use => KDrivewayUse,
        is_alley_use => KAlleyUse,
        is_parking_aisle_use => KParkingAisleUse,
        is_emergency_access_use => KEmergencyAccessUse,
        is_drive_thru_use => KDriveThruUse,
        is_culdesac_use => KCuldesacUse,
        is_cycleway_use => KCyclewayUse,
        is_mountain_bike_use => KMountainBikeUse,
        is_sidewalk_use => KSidewalkUse,
        is_pedestrian_crossing_use => KPedestrianCrossingUse,
        is_elevator_use => KElevatorUse,
        is_steps_use => KStepsUse,
        is_escalator_use => KEscalatorUse,
        is_path_use => KPathUse,
        is_pedestrian_use => KPedestrianUse,
        is_bridleway_use => KBridlewayUse,
        is_rest_area_use => KRestAreaUse,
        is_service_area_use => KServiceAreaUse,
        is_other_use => KOtherUse,
        is_ferry_use => KFerryUse,
        is_rail_ferry_use => KRailFerryUse,
        is_rail_use => KRailUse,
        is_bus_use => KBusUse,
        is_egress_connection_use => KEgressConnectionUse,
        is_platform_connection_use => KPlatformConnectionUse,
        is_transit_connection_use => KTransitConnectionUse,
        is_construction_use => KConstructionUse,
    }

    fn is_transit_connection(&self) -> bool {
        self.is_transit_connection_use()
            || self.is_egress_connection_use()
            || self.is_platform_connection_use()
    }

    fn is_unnamed_walkway(&self) -> bool {
        self.is_unnamed() && self.is_footway_use()
    }

    fn is_unnamed_cycleway(&self) -> bool {
        self.is_unnamed() && self.is_cycleway_use()
    }

    fn is_unnamed_mountain_bike_trail(&self) -> bool {
        self.is_unnamed() && self.is_mountain_bike_use()
    }

    fn is_highway(&self) -> bool {
        (self.road_class == RoadClass::KMotorway as i32)
            && (!self.is_ramp_use() && !self.is_turn_channel_use())
    }

    fn is_oneway(&self) -> bool {
        (self.traversability == Traversability::KForward as i32)
            || (self.traversability == Traversability::KBackward as i32)
    }

    fn is_forward(&self, prev2curr_turn_degree: u32) -> bool {
        is_forward(prev2curr_turn_degree)
    }

    fn is_fork_forward(&self, prev2curr_turn_degree: u32) -> bool {
        is_fork_forward(prev2curr_turn_degree)
    }

    fn is_wider_forward(&self, prev2curr_turn_degree: u32) -> bool {
        is_wider_forward(prev2curr_turn_degree)
    }

    fn is_straightest(
        &self,
        prev2curr_turn_degree: u32,
        straightest_xedge_turn_degree: u32,
    ) -> bool {
        if self.is_wider_forward(prev2curr_turn_degree) {
            let path_straight_delta = if prev2curr_turn_degree > 180 {
                360 - prev2curr_turn_degree
            } else {
                prev2curr_turn_degree
            };
            let xedge_straight_delta = if straightest_xedge_turn_degree > 180 {
                360 - straightest_xedge_turn_degree
            } else {
                straightest_xedge_turn_degree
            };
            let path_straight_xedge_straight_delta =
                get_turn_degree_delta(path_straight_delta, xedge_straight_delta);

            return if path_straight_xedge_straight_delta > K_IS_STRAIGHTEST_BUFFER {
                path_straight_delta <= xedge_straight_delta
            } else {
                true
            };
        }
        false
    }

    fn get_name_list(&self) -> Vec<(String, bool)> {
        self.name
            .iter()
            .map(|name| (name.value.clone(), name.is_route_number))
            .collect()
    }

    fn get_level_ref(&self) -> Vec<String> {
        let mut level_refs = Vec::new();
        let mut levels = Vec::new();

        // try to get level_refs, else create some from levels as fallback
        for tv in &self.tagged_value {
            if tv.r#type == tagged_value::Type::KLevelRef as i32 {
                level_refs.push(String::from_utf8_lossy(&tv.value).into_owned());
            } else if tv.r#type == tagged_value::Type::KLevels as i32 {
                // only single level values are of interest
                let (decoded, precision) = decode_levels(&tv.value);
                if decoded.len() == 1 && decoded[0].0 == decoded[0].1 {
                    levels.push(format!(
                        "Level {:.*}",
                        precision as usize,
                        f64::from(decoded[0].0)
                    ));
                }
            }
        }
        if level_refs.is_empty() {
            levels
        } else {
            level_refs
        }
    }

    fn get_length(&self, units: Units) -> f32 {
        if units == Units::Miles {
            return self.length_km * K_MILE_PER_KM;
        }
        self.length_km
    }

    fn has_active_turn_lane(&self) -> bool {
        self.turn_lanes
            .iter()
            .any(|turn_lane| turn_lane.state == TurnLaneState::KActive as i32)
    }

    fn has_non_directional_turn_lane(&self) -> bool {
        self.turn_lanes.iter().any(|turn_lane| {
            (turn_lane.directions_mask == u32::from(K_TURN_LANE_EMPTY))
                || (turn_lane.directions_mask & u32::from(K_TURN_LANE_NONE)) != 0
        })
    }

    fn has_turn_lane(&self, turn_lane_direction: u16) -> bool {
        self.turn_lanes
            .iter()
            .any(|turn_lane| (turn_lane.directions_mask & u32::from(turn_lane_direction)) != 0)
    }

    fn activate_turn_lanes_from_left(
        &mut self,
        turn_lane_direction: u16,
        curr_maneuver_type: ManeuverType,
        activated_max: u16,
    ) -> u16 {
        let mut activated_count: u16 = 0;

        // Make sure turn lane has a direction
        if self.has_non_directional_turn_lane() {
            return activated_count;
        }

        for turn_lane in &mut self.turn_lanes {
            if (turn_lane.directions_mask & u32::from(turn_lane_direction)) != 0 {
                if activated_count < activated_max {
                    turn_lane.state = TurnLaneState::KActive as i32;
                    activated_count += 1;
                } else if curr_maneuver_type != ManeuverType::KUturnLeft {
                    // For a left uturn only the left-most left lane is active
                    turn_lane.state = TurnLaneState::KValid as i32;
                }
                turn_lane.active_direction = u32::from(turn_lane_direction);
            }
        }
        activated_count
    }

    fn activate_turn_lanes_from_right(
        &mut self,
        turn_lane_direction: u16,
        curr_maneuver_type: ManeuverType,
        activated_max: u16,
    ) -> u16 {
        let mut activated_count: u16 = 0;

        // Make sure turn lane has a direction
        if self.has_non_directional_turn_lane() {
            return activated_count;
        }

        for turn_lane in self.turn_lanes.iter_mut().rev() {
            if (turn_lane.directions_mask & u32::from(turn_lane_direction)) != 0 {
                if activated_count < activated_max {
                    turn_lane.state = TurnLaneState::KActive as i32;
                    activated_count += 1;
                } else if curr_maneuver_type != ManeuverType::KUturnRight {
                    // For a right uturn only the right-most right lane is active
                    turn_lane.state = TurnLaneState::KValid as i32;
                }
                turn_lane.active_direction = u32::from(turn_lane_direction);
            }
        }
        activated_count
    }

    fn activate_turn_lanes(
        &mut self,
        turn_lane_direction: u16,
        remaining_step_distance: f32,
        curr_maneuver_type: ManeuverType,
        next_maneuver_type: ManeuverType,
    ) -> u16 {
        use ManeuverType as T;
        if (curr_maneuver_type == T::KUturnLeft) && (turn_lane_direction != K_TURN_LANE_REVERSE) {
            // Activate the left most turn lane
            self.activate_turn_lanes_from_left(turn_lane_direction, curr_maneuver_type, 1)
        } else if (curr_maneuver_type == T::KUturnRight)
            && (turn_lane_direction != K_TURN_LANE_REVERSE)
        {
            // Activate the right most turn lane
            self.activate_turn_lanes_from_right(turn_lane_direction, curr_maneuver_type, 1)
        } else if (remaining_step_distance < K_SHORT_REMAINING_DISTANCE_THRESHOLD)
            && !matches!(
                next_maneuver_type,
                T::KBecomes | T::KContinue | T::KRampStraight | T::KStayStraight
            )
        {
            // Short remaining step and the next maneuver is not straight: activate only the
            // lanes matching the next maneuver
            match next_maneuver_type {
                T::KSlightLeft
                | T::KLeft
                | T::KSharpLeft
                | T::KUturnLeft
                | T::KRampLeft
                | T::KExitLeft
                | T::KStayLeft
                | T::KDestinationLeft
                | T::KMergeLeft => {
                    self.activate_turn_lanes_from_left(turn_lane_direction, curr_maneuver_type, 1)
                }
                T::KSlightRight
                | T::KRight
                | T::KSharpRight
                | T::KUturnRight
                | T::KRampRight
                | T::KExitRight
                | T::KStayRight
                | T::KDestinationRight
                | T::KMergeRight => {
                    self.activate_turn_lanes_from_right(turn_lane_direction, curr_maneuver_type, 1)
                }
                T::KMerge => {
                    if self.drive_on_right() {
                        self.activate_turn_lanes_from_left(
                            turn_lane_direction,
                            curr_maneuver_type,
                            1,
                        )
                    } else {
                        self.activate_turn_lanes_from_right(
                            turn_lane_direction,
                            curr_maneuver_type,
                            1,
                        )
                    }
                }
                T::KDestination => {
                    if self.drive_on_right() {
                        self.activate_turn_lanes_from_right(
                            turn_lane_direction,
                            curr_maneuver_type,
                            1,
                        )
                    } else {
                        self.activate_turn_lanes_from_left(
                            turn_lane_direction,
                            curr_maneuver_type,
                            1,
                        )
                    }
                }
                _ => self.activate_turn_lanes_from_left(
                    turn_lane_direction,
                    curr_maneuver_type,
                    u16::MAX,
                ),
            }
        } else {
            // Activate all matching turn lanes
            self.activate_turn_lanes_from_left(turn_lane_direction, curr_maneuver_type, u16::MAX)
        }
    }

    fn to_string(&self) -> String {
        let mut s = String::with_capacity(256);

        s.push_str("name=");
        if self.name.is_empty() {
            s.push_str("unnamed");
        } else {
            s.push_str(&street_names_to_string(&self.name));
        }
        let _ = write!(
            s,
            " | length={} | speed={} | road_class={} | begin_heading={} | end_heading={} \
             | begin_shape_index={} | end_shape_index={} | traversability={} | use={} | toll={} \
             | unpaved={} | tunnel={} | bridge={} | roundabout={} | internal_intersection={}",
            fstr(self.length_km),
            fstr(self.speed),
            self.road_class,
            self.begin_heading,
            self.end_heading,
            self.begin_shape_index,
            self.end_shape_index,
            self.traversability,
            self.r#use,
            bstr(self.toll),
            bstr(self.unpaved),
            bstr(self.tunnel),
            bstr(self.bridge),
            bstr(self.roundabout),
            bstr(self.internal_intersection),
        );

        // Process exits, if needed
        if let Some(sign) = &self.sign {
            let _ = write!(
                s,
                " | exit_numbers={} | exit_onto_streets={} | exit_toward_locations={} \
                 | exit_names={} | guide_onto_streets={} | guide_toward_locations={} \
                 | junction_names={} | guidance_view_junctions={} | guidance_view_signboards={}",
                sign_elements_to_string(&sign.exit_numbers),
                sign_elements_to_string(&sign.exit_onto_streets),
                sign_elements_to_string(&sign.exit_toward_locations),
                sign_elements_to_string(&sign.exit_names),
                sign_elements_to_string(&sign.guide_onto_streets),
                sign_elements_to_string(&sign.guide_toward_locations),
                sign_elements_to_string(&sign.junction_names),
                sign_elements_to_string(&sign.guidance_view_junctions),
                sign_elements_to_string(&sign.guidance_view_signboards),
            );
        }

        let _ = write!(
            s,
            " | travel_mode={} | vehicle_type={} | pedestrian_type={} | bicycle_type={} \
             | transit_type={} | drive_on_right={} | surface={}",
            self.travel_mode,
            self.vehicle_type,
            self.pedestrian_type,
            self.bicycle_type,
            self.transit_type,
            bstr(self.drive_on_right()),
            self.surface,
        );

        // Process transit route info, if needed
        if let Some(tri) = &self.transit_route_info {
            let _ = write!(
                s,
                " | transit_route_info.onestop_id={} | transit_route_info.block_id={} \
                 | transit_route_info.trip_id={} | transit_route_info.short_name={} \
                 | transit_route_info.long_name={} | transit_route_info.headsign={} \
                 | transit_route_info.color={} | transit_route_info.text_color={} \
                 | transit_route_info.description={} \
                 | transit_route_info.operator_onestop_id={} \
                 | transit_route_info.operator_name={} | transit_route_info.operator_url={}",
                tri.onestop_id,
                tri.block_id,
                tri.trip_id,
                tri.short_name,
                tri.long_name,
                tri.headsign,
                tri.color,
                tri.text_color,
                tri.description,
                tri.operator_onestop_id,
                tri.operator_name,
                tri.operator_url,
            );
        }

        let _ = write!(
            s,
            " | id={} | way_id={} | weighted_grade={} | max_upward_grade={} \
             | max_downward_grade={} | lane_count={} | cycle_lane={} | bicycle_network={} \
             | sidewalk={} | density={} | speed_limit={} | truck_speed={} | truck_route={}",
            self.id,
            self.way_id,
            fstr(self.weighted_grade),
            self.max_upward_grade,
            self.max_downward_grade,
            self.lane_count,
            self.cycle_lane,
            u32::from(self.bicycle_network),
            self.sidewalk,
            self.density,
            self.speed_limit,
            fstr(self.truck_speed),
            bstr(self.truck_route),
        );

        if !self.turn_lanes.is_empty() {
            s.push_str(" | turn_lanes=");
            s.push_str(&self.turn_lanes_to_string());
        }

        s
    }

    fn turn_lanes_to_string(&self) -> String {
        let mut s = String::new();

        if self.turn_lanes.is_empty() {
            return s;
        }

        let drive_on_right = self.drive_on_right();
        for turn_lane in &self.turn_lanes {
            if s.is_empty() {
                s.push_str("[ ");
            } else {
                s.push_str(" | ");
            }

            let mask = turn_lane.directions_mask as u16;
            let indication_to_str = |ind: u16| -> String {
                let name = turn_lane_name(ind).expect("kTurnLaneNames entry");
                if turn_lane.state == TurnLaneState::KInvalid as i32
                    || turn_lane.active_direction != u32::from(ind)
                {
                    return name.to_string();
                }
                // Surround valid/active lanes with a '*'
                format!("*{name}*")
            };

            // Process the turn lanes - from left to right
            if mask == K_TURN_LANE_EMPTY {
                s.push_str("empty");
            } else if mask == K_TURN_LANE_NONE {
                s.push_str(turn_lane_name(K_TURN_LANE_NONE).unwrap_or_default());
            } else {
                let mut prior_item = false;
                let mut add = |s: &mut String, ind: u16| {
                    if prior_item {
                        s.push(';');
                    }
                    s.push_str(&indication_to_str(ind));
                    prior_item = true;
                };
                // reverse (left u-turn)
                if (mask & K_TURN_LANE_REVERSE) != 0 && drive_on_right {
                    add(&mut s, K_TURN_LANE_REVERSE);
                }
                for ind in [
                    K_TURN_LANE_SHARP_LEFT,
                    K_TURN_LANE_LEFT,
                    K_TURN_LANE_SLIGHT_LEFT,
                    K_TURN_LANE_MERGE_TO_LEFT,
                    K_TURN_LANE_THROUGH,
                    K_TURN_LANE_MERGE_TO_RIGHT,
                    K_TURN_LANE_SLIGHT_RIGHT,
                    K_TURN_LANE_RIGHT,
                    K_TURN_LANE_SHARP_RIGHT,
                ] {
                    if (mask & ind) != 0 {
                        add(&mut s, ind);
                    }
                }
                // reverse (right u-turn)
                if (mask & K_TURN_LANE_REVERSE) != 0 && !drive_on_right {
                    add(&mut s, K_TURN_LANE_REVERSE);
                }
            }

            // Output if marked as active
            if turn_lane.state == TurnLaneState::KActive as i32 {
                s.push_str(" ACTIVE");
            } else if turn_lane.state == TurnLaneState::KValid as i32 {
                s.push_str(" VALID");
            }
        }
        s.push_str(" ]");
        s
    }

    fn to_parameter_string(&self) -> String {
        let delim = ", ";
        let quoted = |v: &str| -> String {
            if v.is_empty() {
                String::new()
            } else {
                format!("\"{v}\"")
            }
        };
        let sign = self.sign();
        let tri = self.transit_route_info();
        let mut parts: Vec<String> = vec![
            street_names_to_parameter_string(&self.name),
            fstr(self.length_km),
            fstr(self.speed),
            format!(
                "RoadClass_{}",
                enum_name::<RoadClass>(self.road_class, RoadClass::as_str_name)
            ),
            self.begin_heading.to_string(),
            self.end_heading.to_string(),
            self.begin_shape_index.to_string(),
            self.end_shape_index.to_string(),
            format!(
                "TripLeg_Traversability_{}",
                enum_name::<Traversability>(self.traversability, Traversability::as_str_name)
            ),
            format!(
                "TripLeg_Use_{}",
                enum_name::<Use>(self.r#use, Use::as_str_name)
            ),
            bstr(self.toll).to_string(),
            bstr(self.unpaved).to_string(),
            bstr(self.tunnel).to_string(),
            bstr(self.bridge).to_string(),
            bstr(self.roundabout).to_string(),
            bstr(self.internal_intersection).to_string(),
            sign_elements_to_parameter_string(&sign.exit_numbers),
            sign_elements_to_parameter_string(&sign.exit_onto_streets),
            sign_elements_to_parameter_string(&sign.exit_toward_locations),
            sign_elements_to_parameter_string(&sign.exit_names),
            sign_elements_to_parameter_string(&sign.guide_onto_streets),
            sign_elements_to_parameter_string(&sign.guide_toward_locations),
            sign_elements_to_parameter_string(&sign.junction_names),
            sign_elements_to_parameter_string(&sign.guidance_view_junctions),
            sign_elements_to_parameter_string(&sign.guidance_view_signboards),
            format!("TripLeg_TravelMode_{}", travel_mode_name(self.travel_mode)),
        ];
        parts.push(if self.travel_mode == TravelMode::KDrive as i32 {
            format!(
                "TripLeg_VehicleType_{}",
                vehicle_type_name(self.vehicle_type)
            )
        } else {
            String::new()
        });
        parts.push(if self.travel_mode == TravelMode::KPedestrian as i32 {
            format!(
                "TripLeg_PedestrianType_{}",
                pedestrian_type_name(self.pedestrian_type)
            )
        } else {
            String::new()
        });
        parts.push(if self.travel_mode == TravelMode::KBicycle as i32 {
            format!(
                "TripLeg_BicycleType_{}",
                bicycle_type_name(self.bicycle_type)
            )
        } else {
            String::new()
        });
        parts.push(if self.travel_mode == TravelMode::KTransit as i32 {
            format!(
                "TripLeg_TransitType_{}",
                transit_type_name(self.transit_type)
            )
        } else {
            String::new()
        });
        parts.extend([
            bstr(self.drive_on_right()).to_string(),
            self.surface.to_string(),
            quoted(&tri.onestop_id),
            tri.block_id.to_string(),
            tri.trip_id.to_string(),
            quoted(&tri.short_name),
            quoted(&tri.long_name),
            quoted(&tri.headsign),
            tri.color.to_string(),
            tri.text_color.to_string(),
            quoted(&tri.operator_onestop_id),
            self.id.to_string(),
            self.way_id.to_string(),
            fstr(self.weighted_grade),
            self.max_upward_grade.to_string(),
            self.max_downward_grade.to_string(),
            self.lane_count.to_string(),
            format!(
                "TripLeg_CycleLane_{}",
                enum_name::<proto::trip_leg::CycleLane>(
                    self.cycle_lane,
                    proto::trip_leg::CycleLane::as_str_name
                )
            ),
            u32::from(self.bicycle_network).to_string(),
            format!(
                "TripLeg_Sidewalk_{}",
                enum_name::<proto::trip_leg::Sidewalk>(
                    self.sidewalk,
                    proto::trip_leg::Sidewalk::as_str_name
                )
            ),
            self.density.to_string(),
            self.speed_limit.to_string(),
            fstr(self.truck_speed),
            bstr(self.truck_route).to_string(),
        ]);
        parts.join(delim)
    }
}

///////////////////////////////////////////////////////////////////////////////
// EnhancedTripLeg_IntersectingEdge

/// `EnhancedTripLeg_IntersectingEdge`: helpers on an intersecting edge at a path node.
pub trait EnhancedTripLegIntersectingEdge {
    fn name_size(&self) -> i32;
    fn has_sign(&self) -> bool;
    /// The sign, or the default instance when unset.
    fn sign(&self) -> &TripSign;
    fn is_traversable(&self, travel_mode: TravelMode) -> bool;
    fn is_traversable_outbound(&self, travel_mode: TravelMode) -> bool;
    fn is_highway(&self) -> bool;
    fn to_string(&self) -> String;
    /// Raw `TripLeg_Traversability` value for the travel mode.
    fn get_travel_mode_traversability(&self, travel_mode: TravelMode) -> i32;
}

impl EnhancedTripLegIntersectingEdge for IntersectingEdge {
    fn name_size(&self) -> i32 {
        self.name.len() as i32
    }

    fn has_sign(&self) -> bool {
        self.sign.is_some()
    }

    fn sign(&self) -> &TripSign {
        self.sign.as_ref().unwrap_or(&DEFAULT_TRIP_SIGN)
    }

    fn is_traversable(&self, travel_mode: TravelMode) -> bool {
        self.get_travel_mode_traversability(travel_mode) != Traversability::KNone as i32
    }

    fn is_traversable_outbound(&self, travel_mode: TravelMode) -> bool {
        let traversability = self.get_travel_mode_traversability(travel_mode);
        (traversability == Traversability::KForward as i32)
            || (traversability == Traversability::KBoth as i32)
    }

    fn is_highway(&self) -> bool {
        (self.road_class == RoadClass::KMotorway as i32)
            && !(self.r#use == Use::KRampUse as i32 || self.r#use == Use::KTurnChannelUse as i32)
    }

    fn to_string(&self) -> String {
        format!(
            "begin_heading={} | prev_name_consistency={} | curr_name_consistency={} \
             | driveability={} | cyclability={} | walkability={} | use={} | road_class={} \
             | lane_count={}",
            self.begin_heading,
            bstr(self.prev_name_consistency),
            bstr(self.curr_name_consistency),
            self.driveability,
            self.cyclability,
            self.walkability,
            self.r#use,
            self.road_class,
            self.lane_count
        )
    }

    fn get_travel_mode_traversability(&self, travel_mode: TravelMode) -> i32 {
        if travel_mode == TravelMode::KDrive {
            self.driveability
        } else if travel_mode == TravelMode::KBicycle {
            self.cyclability
        } else {
            self.walkability
        }
    }
}

/// `IntersectingEdgeCounts`
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IntersectingEdgeCounts {
    pub right: u32,
    pub right_similar: u32,
    pub right_traversable_outbound: u32,
    pub right_similar_traversable_outbound: u32,
    pub left: u32,
    pub left_similar: u32,
    pub left_traversable_outbound: u32,
    pub left_similar_traversable_outbound: u32,
}

impl IntersectingEdgeCounts {
    #[allow(clippy::many_single_char_names)]
    pub fn new(r: u32, rs: u32, rdo: u32, rsdo: u32, l: u32, ls: u32, ldo: u32, lsdo: u32) -> Self {
        Self {
            right: r,
            right_similar: rs,
            right_traversable_outbound: rdo,
            right_similar_traversable_outbound: rsdo,
            left: l,
            left_similar: ls,
            left_traversable_outbound: ldo,
            left_similar_traversable_outbound: lsdo,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

///////////////////////////////////////////////////////////////////////////////
// EnhancedTripLeg_Node

/// `EnhancedTripLeg_Node`: helpers on a path node.
pub trait EnhancedTripLegNode {
    fn intersecting_edge_size(&self) -> i32;
    /// The transit platform info, or the default instance when unset.
    fn transit_platform_info(&self) -> &TransitPlatformInfo;
    fn has_transit_platform_info(&self) -> bool;
    /// The edge leaving this node, or the default instance when unset.
    fn edge(&self) -> &Edge;
    fn elapsed_time(&self) -> f64;
    fn cost(&self) -> PathCost;
    fn has_bss_info(&self) -> bool;
    fn get_bss_info(&self) -> &BikeShareStationInfo;

    fn has_intersecting_edges(&self) -> bool;
    fn has_intersecting_edge_name_consistency(&self) -> bool;
    fn has_intersecting_edge_curr_name_consistency(&self) -> bool;

    /// True if there is a non-backward traversable intersecting ramp with the same name as the
    /// previous and/or current path edges.
    fn has_non_backward_traversable_same_name_ramp_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;

    /// `GetIntersectingEdge`; panics on an invalid index like the C++ protobuf accessor asserts.
    fn get_intersecting_edge(&self, index: usize) -> &IntersectingEdge;

    fn calculate_right_left_intersecting_edge_counts(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        xedge_counts: &mut IntersectingEdgeCounts,
    );

    fn has_forward_intersecting_edge(&self, from_heading: u32) -> bool;
    fn has_forward_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn has_road_fork_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        allow_service_road: bool,
    ) -> bool;
    fn has_forward_traversable_significant_road_class_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool;
    fn has_forward_traversable_use_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        r#use: Use,
    ) -> bool;
    fn has_similar_straight_significant_road_class_x_edge(
        &self,
        path_turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool;
    fn has_similar_straight_non_ramp_or_same_name_ramp_x_edge(
        &self,
        path_turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn has_only_forward_traversable_road_class_x_edges(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool;
    fn has_wider_forward_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn has_wider_forward_traversable_highway_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn has_traversable_intersecting_edge(&self, travel_mode: TravelMode) -> bool;
    fn has_traversable_outbound_intersecting_edge(&self, travel_mode: TravelMode) -> bool;
    fn has_traversable_exclude_use_x_edge(&self, travel_mode: TravelMode, exclude_use: Use)
    -> bool;
    fn has_forward_traversable_exclude_use_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        exclude_use: Use,
    ) -> bool;
    fn has_specified_turn_x_edge(
        &self,
        turn_type: TurnType,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn has_specified_road_class_x_edge(&self, road_class: RoadClass) -> bool;
    fn get_straightest_intersecting_edge_turn_degree(&self, from_heading: u32) -> u32;
    /// When `use_out` is given it receives the raw use of the straightest traversable edge.
    fn get_straightest_traversable_intersecting_edge_turn_degree(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        use_out: Option<&mut Option<i32>>,
    ) -> u32;
    fn is_straightest_traversable_intersecting_edge_reversed(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool;
    fn get_right_most_turn_degree(
        &self,
        turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> u32;
    fn get_left_most_turn_degree(
        &self,
        turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> u32;

    fn is_street_intersection(&self) -> bool;
    fn is_gate(&self) -> bool;
    fn is_bollard(&self) -> bool;
    fn is_toll_booth(&self) -> bool;
    fn is_transit_egress(&self) -> bool;
    fn is_transit_station(&self) -> bool;
    fn is_transit_platform(&self) -> bool;
    fn is_bike_share(&self) -> bool;
    fn is_parking(&self) -> bool;
    fn is_motorway_junction(&self) -> bool;
    fn is_border_control(&self) -> bool;
    fn is_toll_gantry(&self) -> bool;
    fn is_sump_buster(&self) -> bool;
    fn is_building_entrance(&self) -> bool;
    fn is_elevator(&self) -> bool;

    fn to_string(&self) -> String;
}

macro_rules! node_is {
    ($($name:ident => $t:ident),* $(,)?) => {
        $(fn $name(&self) -> bool {
            self.r#type == NodeType::$t as i32
        })*
    };
}

impl EnhancedTripLegNode for Node {
    fn intersecting_edge_size(&self) -> i32 {
        self.intersecting_edge.len() as i32
    }

    fn transit_platform_info(&self) -> &TransitPlatformInfo {
        self.transit_platform_info
            .as_ref()
            .unwrap_or(&DEFAULT_TRANSIT_PLATFORM_INFO)
    }

    fn has_transit_platform_info(&self) -> bool {
        self.transit_platform_info.is_some()
    }

    fn edge(&self) -> &Edge {
        self.edge.as_ref().unwrap_or(&DEFAULT_EDGE)
    }

    fn elapsed_time(&self) -> f64 {
        self.cost
            .and_then(|c| c.elapsed_cost)
            .map_or(0.0, |e| e.seconds)
    }

    fn cost(&self) -> PathCost {
        self.cost.unwrap_or_default()
    }

    fn has_bss_info(&self) -> bool {
        self.bss_info.is_some()
    }

    fn get_bss_info(&self) -> &BikeShareStationInfo {
        self.bss_info.as_ref().unwrap_or(&DEFAULT_BSS_INFO)
    }

    fn has_intersecting_edges(&self) -> bool {
        !self.intersecting_edge.is_empty()
    }

    fn has_intersecting_edge_name_consistency(&self) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.curr_name_consistency || x.prev_name_consistency)
    }

    fn has_intersecting_edge_curr_name_consistency(&self) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.curr_name_consistency)
    }

    fn has_non_backward_traversable_same_name_ramp_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        for xedge in &self.intersecting_edge {
            if (xedge.prev_name_consistency || xedge.curr_name_consistency)
                && xedge.is_traversable(travel_mode)
                && (xedge.r#use == Use::KRampUse as i32)
            {
                // Make sure it is not in the opposing direction
                let intersecting_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
                let non_backward = !((intersecting_turn_degree
                    > K_BACKWARD_TURN_DEGREE_LOWER_BOUND)
                    && (intersecting_turn_degree < K_BACKWARD_TURN_DEGREE_UPPER_BOUND));
                if non_backward {
                    return true;
                }
            }
        }
        false
    }

    fn get_intersecting_edge(&self, index: usize) -> &IntersectingEdge {
        &self.intersecting_edge[index]
    }

    fn calculate_right_left_intersecting_edge_counts(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        xedge_counts: &mut IntersectingEdgeCounts,
    ) {
        xedge_counts.clear();

        // No turn - just return
        if self.intersecting_edge.is_empty() {
            return;
        }

        let path_turn_degree = get_turn_degree(from_heading, self.edge().begin_heading);
        for xedge in &self.intersecting_edge {
            let intersecting_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
            let xedge_traversable_outbound = xedge.is_traversable_outbound(travel_mode);

            let (is_right, is_left) = if path_turn_degree > 180 {
                let right = (intersecting_turn_degree > path_turn_degree)
                    || (intersecting_turn_degree < 180);
                let left = !right
                    && (intersecting_turn_degree < path_turn_degree)
                    && (intersecting_turn_degree > 180);
                (right, left)
            } else {
                let right = (intersecting_turn_degree > path_turn_degree)
                    && (intersecting_turn_degree < 180);
                let left = !right
                    && ((intersecting_turn_degree < path_turn_degree)
                        || (intersecting_turn_degree > 180));
                (right, left)
            };

            if is_right {
                xedge_counts.right += 1;
                if is_similar_turn_degree(path_turn_degree, intersecting_turn_degree, true) {
                    xedge_counts.right_similar += 1;
                    if xedge_traversable_outbound {
                        xedge_counts.right_similar_traversable_outbound += 1;
                    }
                }
                if xedge_traversable_outbound {
                    xedge_counts.right_traversable_outbound += 1;
                }
            } else if is_left {
                xedge_counts.left += 1;
                if is_similar_turn_degree(path_turn_degree, intersecting_turn_degree, false) {
                    xedge_counts.left_similar += 1;
                    if xedge_traversable_outbound {
                        xedge_counts.left_similar_traversable_outbound += 1;
                    }
                }
                if xedge_traversable_outbound {
                    xedge_counts.left_traversable_outbound += 1;
                }
            }
        }
    }

    fn has_forward_intersecting_edge(&self, from_heading: u32) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| is_forward(get_turn_degree(from_heading, x.begin_heading)))
    }

    fn has_forward_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        self.intersecting_edge.iter().any(|x| {
            is_forward(get_turn_degree(from_heading, x.begin_heading))
                && x.is_traversable_outbound(travel_mode)
        })
    }

    fn has_road_fork_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        allow_service_road: bool,
    ) -> bool {
        for xedge in &self.intersecting_edge {
            if is_fork_forward(get_turn_degree(from_heading, xedge.begin_heading))
                && xedge.is_traversable_outbound(travel_mode)
                && xedge.prev_name_consistency
                && (xedge.r#use != Use::KRampUse as i32)
                && (xedge.r#use != Use::KTurnChannelUse as i32)
                && (xedge.r#use != Use::KFerryUse as i32)
                && (xedge.r#use != Use::KRailFerryUse as i32)
            {
                // If service roads are not allowed then skip intersecting service roads
                if !allow_service_road && (xedge.road_class == RoadClass::KServiceOther as i32) {
                    continue;
                }
                return true;
            }
        }
        false
    }

    fn has_forward_traversable_significant_road_class_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool {
        self.intersecting_edge.iter().any(|xedge| {
            is_forward(get_turn_degree(from_heading, xedge.begin_heading))
                && xedge.is_traversable_outbound(travel_mode)
                && ((xedge.road_class - path_road_class as i32)
                    <= K_SIGNIFICANT_ROAD_CLASS_THRESHOLD)
        })
    }

    fn has_forward_traversable_use_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        r#use: Use,
    ) -> bool {
        self.intersecting_edge.iter().any(|xedge| {
            is_forward(get_turn_degree(from_heading, xedge.begin_heading))
                && xedge.is_traversable_outbound(travel_mode)
                && (xedge.r#use == r#use as i32)
        })
    }

    fn has_similar_straight_significant_road_class_x_edge(
        &self,
        path_turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool {
        self.intersecting_edge.iter().any(|xedge| {
            let xedge_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
            let delta = get_turn_degree_delta(path_turn_degree, xedge_turn_degree);
            is_relative_straight(path_turn_degree)
                && is_relative_straight(xedge_turn_degree)
                && xedge.is_traversable_outbound(travel_mode)
                && (delta <= K_SIMILAR_STRAIGHT_THRESHOLD)
                && ((xedge.road_class - path_road_class as i32)
                    <= K_SIGNIFICANT_ROAD_CLASS_THRESHOLD)
        })
    }

    fn has_similar_straight_non_ramp_or_same_name_ramp_x_edge(
        &self,
        path_turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        self.intersecting_edge.iter().any(|xedge| {
            let xedge_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
            let delta = get_turn_degree_delta(path_turn_degree, xedge_turn_degree);
            is_relative_straight(path_turn_degree)
                && is_relative_straight(xedge_turn_degree)
                && xedge.is_traversable_outbound(travel_mode)
                && (delta <= K_SIMILAR_STRAIGHT_THRESHOLD)
                && ((xedge.r#use != Use::KRampUse as i32)
                    || ((xedge.r#use == Use::KRampUse as i32) && xedge.prev_name_consistency))
        })
    }

    fn has_only_forward_traversable_road_class_x_edges(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        path_road_class: RoadClass,
    ) -> bool {
        // Must have intersecting edges
        if self.intersecting_edge.is_empty() {
            return false;
        }

        for xedge in &self.intersecting_edge {
            // Can not be a ramp, turn channel or ferry
            if (xedge.r#use == Use::KRampUse as i32)
                || (xedge.r#use == Use::KTurnChannelUse as i32)
                || (xedge.r#use == Use::KFerryUse as i32)
                || (xedge.r#use == Use::KRailFerryUse as i32)
            {
                return false;
            }

            if !((path_road_class as i32 >= xedge.road_class)
                && is_fork_forward(get_turn_degree(from_heading, xedge.begin_heading))
                && xedge.is_traversable_outbound(travel_mode))
            {
                return false;
            }
        }
        true
    }

    fn has_wider_forward_traversable_intersecting_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        self.intersecting_edge.iter().any(|x| {
            is_wider_forward(get_turn_degree(from_heading, x.begin_heading))
                && x.is_traversable_outbound(travel_mode)
        })
    }

    fn has_wider_forward_traversable_highway_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        self.intersecting_edge.iter().any(|x| {
            is_wider_forward(get_turn_degree(from_heading, x.begin_heading))
                && x.is_traversable_outbound(travel_mode)
                && x.is_highway()
        })
    }

    fn has_traversable_intersecting_edge(&self, travel_mode: TravelMode) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.is_traversable(travel_mode))
    }

    fn has_traversable_outbound_intersecting_edge(&self, travel_mode: TravelMode) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.is_traversable_outbound(travel_mode))
    }

    fn has_traversable_exclude_use_x_edge(
        &self,
        travel_mode: TravelMode,
        exclude_use: Use,
    ) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.is_traversable_outbound(travel_mode) && (x.r#use != exclude_use as i32))
    }

    fn has_forward_traversable_exclude_use_x_edge(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        exclude_use: Use,
    ) -> bool {
        self.intersecting_edge.iter().any(|x| {
            is_forward(get_turn_degree(from_heading, x.begin_heading))
                && x.is_traversable_outbound(travel_mode)
                && (x.r#use != exclude_use as i32)
        })
    }

    fn has_specified_turn_x_edge(
        &self,
        turn_type: TurnType,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        self.intersecting_edge.iter().any(|x| {
            x.is_traversable_outbound(travel_mode)
                && (TurnType::from_degree(get_turn_degree(from_heading, x.begin_heading))
                    == turn_type)
        })
    }

    fn has_specified_road_class_x_edge(&self, road_class: RoadClass) -> bool {
        self.intersecting_edge
            .iter()
            .any(|x| x.road_class == road_class as i32)
    }

    fn get_straightest_intersecting_edge_turn_degree(&self, from_heading: u32) -> u32 {
        let mut staightest_turn_degree = 180; // Initialize to reverse turn degree
        let mut staightest_delta = 180; // Initialize to reverse delta

        for xedge in &self.intersecting_edge {
            let intersecting_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
            let straight_delta = if intersecting_turn_degree > 180 {
                360 - intersecting_turn_degree
            } else {
                intersecting_turn_degree
            };
            if straight_delta < staightest_delta {
                staightest_delta = straight_delta;
                staightest_turn_degree = intersecting_turn_degree;
            }
        }
        staightest_turn_degree
    }

    fn get_straightest_traversable_intersecting_edge_turn_degree(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
        mut use_out: Option<&mut Option<i32>>,
    ) -> u32 {
        let mut staightest_turn_degree = 180; // Initialize to reverse turn degree
        let mut staightest_delta = 180; // Initialize to reverse delta

        for xedge in &self.intersecting_edge {
            let intersecting_turn_degree = get_turn_degree(from_heading, xedge.begin_heading);
            let xedge_traversable_outbound = xedge.is_traversable_outbound(travel_mode);
            let straight_delta = if intersecting_turn_degree > 180 {
                360 - intersecting_turn_degree
            } else {
                intersecting_turn_degree
            };
            if xedge_traversable_outbound && (straight_delta < staightest_delta) {
                staightest_delta = straight_delta;
                staightest_turn_degree = intersecting_turn_degree;
                if let Some(u) = use_out.as_deref_mut() {
                    *u = Some(xedge.r#use);
                }
            }
        }
        staightest_turn_degree
    }

    fn is_straightest_traversable_intersecting_edge_reversed(
        &self,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> bool {
        let degree = self.get_straightest_traversable_intersecting_edge_turn_degree(
            from_heading,
            travel_mode,
            None,
        );
        (degree > 124) && (degree < 236)
    }

    fn get_right_most_turn_degree(
        &self,
        turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> u32 {
        let get_right_delta = |turn_degree: u32| -> u32 {
            if turn_degree < 90 {
                90 - turn_degree
            } else if turn_degree > 270 {
                360 - turn_degree + 90
            } else {
                turn_degree - 90
            }
        };

        let mut right_most_turn_degree = turn_degree;
        let mut right_most_delta = get_right_delta(turn_degree);

        for xedge in &self.intersecting_edge {
            if xedge.is_traversable_outbound(travel_mode) {
                let xturn_degree = get_turn_degree(from_heading, xedge.begin_heading);
                let right_delta = get_right_delta(xturn_degree);
                // Closer to true right (90)
                if right_delta < right_most_delta {
                    right_most_delta = right_delta;
                    right_most_turn_degree = xturn_degree;
                }
            }
        }
        right_most_turn_degree
    }

    fn get_left_most_turn_degree(
        &self,
        turn_degree: u32,
        from_heading: u32,
        travel_mode: TravelMode,
    ) -> u32 {
        let get_left_delta = |turn_degree: u32| -> u32 {
            if turn_degree < 90 {
                90 + turn_degree
            } else if turn_degree < 270 {
                270 - turn_degree
            } else {
                turn_degree - 270
            }
        };

        let mut left_most_turn_degree = turn_degree;
        let mut left_most_delta = get_left_delta(turn_degree);

        for xedge in &self.intersecting_edge {
            if xedge.is_traversable_outbound(travel_mode) {
                let xturn_degree = get_turn_degree(from_heading, xedge.begin_heading);
                let left_delta = get_left_delta(xturn_degree);
                // Closer to true left (270)
                if left_delta < left_most_delta {
                    left_most_delta = left_delta;
                    left_most_turn_degree = xturn_degree;
                }
            }
        }
        left_most_turn_degree
    }

    node_is! {
        is_street_intersection => KStreetIntersection,
        is_gate => KGate,
        is_bollard => KBollard,
        is_toll_booth => KTollBooth,
        is_transit_egress => KTransitEgress,
        is_transit_station => KTransitStation,
        is_transit_platform => KTransitPlatform,
        is_bike_share => KBikeShare,
        is_parking => KParking,
        is_motorway_junction => KMotorwayJunction,
        is_border_control => KBorderControl,
        is_toll_gantry => KTollGantry,
        is_sump_buster => KSumpBuster,
        is_building_entrance => KBuildingEntrance,
        is_elevator => KElevator,
    }

    fn to_string(&self) -> String {
        let mut s = String::with_capacity(256);
        let _ = write!(
            s,
            "elapsed_time={} | admin_index={} | type={} | fork={}",
            fstr(self.elapsed_time()),
            self.admin_index,
            self.r#type,
            bstr(self.fork)
        );

        if let Some(tpi) = &self.transit_platform_info {
            let _ = write!(
                s,
                " | transit_platform_info.type={} | transit_platform_info.onestop_id={} \
                 | transit_platform_info.name={} | transit_platform_info.arrival_date_time={} \
                 | transit_platform_info.departure_date_time={} \
                 | transit_platform_info.assumed_schedule()={} \
                 | transit_platform_info.station_onestop_id={} \
                 | transit_platform_info.station_name={}",
                tpi.r#type,
                tpi.onestop_id,
                tpi.name,
                tpi.arrival_date_time,
                tpi.departure_date_time,
                bstr(tpi.assumed_schedule),
                tpi.station_onestop_id,
                tpi.station_name
            );
        }

        s.push_str(" | time_zone=");
        s.push_str(&self.time_zone);
        s
    }
}

///////////////////////////////////////////////////////////////////////////////
// EnhancedTripLeg_Admin

/// `EnhancedTripLeg_Admin`
pub trait EnhancedTripLegAdmin {
    fn to_string(&self) -> String;
}

impl EnhancedTripLegAdmin for Admin {
    fn to_string(&self) -> String {
        format!(
            "country_code={} | country_text={} | state_code={} | state_text={}",
            self.country_code, self.country_text, self.state_code, self.state_text
        )
    }
}

/// `to_string(TravelMode)`
pub fn travel_mode_to_string(travel_mode: i32) -> &'static str {
    match travel_mode {
        0 => "drive",
        1 => "pedestrian",
        2 => "bicycle",
        3 => "transit",
        _ => "null",
    }
}

/// `to_string(VehicleType)`
pub fn vehicle_type_to_string(vehicle_type: i32) -> &'static str {
    match vehicle_type {
        0 => "car",
        1 => "motorcycle",
        2 => "bus",
        3 => "truck",
        _ => "null",
    }
}

/// `to_string(PedestrianType)`
pub fn pedestrian_type_to_string(pedestrian_type: i32) -> &'static str {
    match pedestrian_type {
        0 => "foot",
        1 => "wheelchair",
        _ => "null",
    }
}

/// `to_string(BicycleType)`
pub fn bicycle_type_to_string(bicycle_type: i32) -> &'static str {
    match bicycle_type {
        0 => "road",
        1 => "cross",
        2 => "hybrid",
        3 => "mountain",
        _ => "null",
    }
}

/// `to_string(TripLeg_Sidewalk)`
pub fn sidewalk_to_string(sidewalk: i32) -> &'static str {
    match sidewalk {
        0 => "none",
        1 => "left",
        2 => "right",
        3 => "both",
        _ => "null",
    }
}

/// `to_string(TripLeg_Traversability)`
pub fn traversability_to_string(traversability: i32) -> &'static str {
    match traversability {
        0 => "none",
        1 => "forward",
        2 => "backward",
        3 => "both",
        _ => "null",
    }
}
