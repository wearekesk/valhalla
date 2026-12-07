//! Port of `valhalla/odin/maneuver.h` / `src/odin/maneuver.cc`.

use std::collections::VecDeque;
use std::fmt;

use baldr::street_name::StreetNames;
use baldr::verbal_text_formatter::VerbalTextFormatter;
use midgard::constants::K_MILE_PER_KM;
use proto::directions_leg::GuidanceView;
use proto::directions_leg::maneuver::{BssManeuverType, CardinalDirection, Type as ManeuverType};
use proto::options::Units;
use proto::trip_leg::node::Type as NodeType;
use proto::{
    BicycleType, BikeShareStationInfo, PedestrianType, RouteLandmark, TransitEgressInfo,
    TransitPlatformInfo, TransitStationInfo, TransitType, TravelMode, VehicleType,
};

use crate::signs::Signs;
use crate::transit_route_info::TransitRouteInfo;

/// Trail type - for cycleways, walkways, mountain bike trails
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrailType {
    #[default]
    None,
    NamedCycleway,
    UnnamedCycleway,
    NamedWalkway,
    UnnamedWalkway,
    NamedMtbTrail,
    UnnamedMtbTrail,
}

impl TrailType {
    fn name(self) -> &'static str {
        match self {
            Self::None => "kNone",
            Self::NamedCycleway => "kNamedCycleway",
            Self::UnnamedCycleway => "kUnnamedCycleway",
            Self::NamedWalkway => "kNamedWalkway",
            Self::UnnamedWalkway => "kUnnamedWalkway",
            Self::NamedMtbTrail => "kNamedMtbTrail",
            Self::UnnamedMtbTrail => "kUnnamedMtbTrail",
        }
    }
}

/// `Maneuver::RelativeDirection`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RelativeDirection {
    #[default]
    None,
    KeepStraight,
    KeepRight,
    Right,
    Reverse,
    Left,
    KeepLeft,
}

impl RelativeDirection {
    fn name(self) -> &'static str {
        match self {
            Self::None => "Maneuver::RelativeDirection::kNone",
            Self::KeepStraight => "Maneuver::RelativeDirection::kKeepStraight",
            Self::KeepRight => "Maneuver::RelativeDirection::kKeepRight",
            Self::Right => "Maneuver::RelativeDirection::kRight",
            Self::Reverse => "Maneuver::RelativeDirection::KReverse",
            Self::Left => "Maneuver::RelativeDirection::kLeft",
            Self::KeepLeft => "Maneuver::RelativeDirection::kKeepLeft",
        }
    }
}

/// Used while building the maneuver list that populates the trip directions.
#[derive(Debug, Clone)]
pub struct Maneuver {
    type_: ManeuverType,
    node_type: NodeType,
    has_node_type: bool,
    traffic_signal: bool,
    is_steps: bool,
    is_bridge: bool,
    is_tunnel: bool,
    street_names: StreetNames,
    begin_street_names: StreetNames,
    cross_street_names: StreetNames,
    instruction: String,
    /// Kilometers
    length: f32,
    /// Seconds
    time: f64,
    /// len/speed on each edge with no stop impact in seconds
    basic_time: f64,
    turn_degree: u32,
    begin_relative_direction: RelativeDirection,
    begin_cardinal_direction: CardinalDirection,
    begin_heading: u32,
    end_heading: u32,
    begin_node_index: u32,
    end_node_index: u32,
    begin_shape_index: u32,
    end_shape_index: u32,
    ramp: bool,
    turn_channel: bool,
    ferry: bool,
    rail_ferry: bool,
    roundabout: bool,
    portions_toll: bool,
    portions_unpaved: bool,
    portions_highway: bool,
    internal_intersection: bool,
    signs: Signs,
    internal_right_turn_count: u32,
    internal_left_turn_count: u32,
    fork: bool,
    begin_intersecting_edge_name_consistency: bool,
    intersecting_forward_edge: bool,
    verbal_succinct_transition_instruction: String,
    verbal_transition_alert_instruction: String,
    verbal_pre_transition_instruction: String,
    verbal_post_transition_instruction: String,
    tee: bool,
    trail_type: TrailType,
    imminent_verbal_multi_cue: bool,
    distant_verbal_multi_cue: bool,
    to_stay_on: bool,
    pedestrian_crossing: bool,
    merge_to_relative_direction: RelativeDirection,
    drive_on_right: bool,
    has_time_restrictions: bool,
    has_right_traversable_outbound_intersecting_edge: bool,
    has_left_traversable_outbound_intersecting_edge: bool,
    include_verbal_pre_transition_length: bool,
    contains_obvious_maneuver: bool,
    roundabout_exit_count: u32,
    has_combined_enter_exit_roundabout: bool,
    /// Kilometers
    roundabout_length: f32,
    /// Kilometers
    roundabout_exit_length: f32,
    roundabout_exit_street_names: StreetNames,
    roundabout_exit_begin_street_names: StreetNames,
    roundabout_exit_signs: Signs,
    roundabout_exit_begin_heading: u32,
    roundabout_exit_turn_degree: u32,
    roundabout_exit_shape_index: u32,
    has_collapsed_small_end_ramp_fork: bool,
    has_collapsed_merge_maneuver: bool,
    has_long_street_name: bool,
    bss_info: BikeShareStationInfo,
    elevator: bool,
    indoor_steps: bool,
    escalator: bool,
    building_enter: bool,
    building_exit: bool,
    has_level_changes: bool,
    end_level_ref: String,
    landmarks: Vec<RouteLandmark>,
    transit_connection: bool,
    transit_connection_egress_info: TransitEgressInfo,
    transit_connection_station_info: TransitStationInfo,
    transit_connection_platform_info: TransitPlatformInfo,
    transit_info: TransitRouteInfo,
    depart_instruction: String,
    verbal_depart_instruction: String,
    arrive_instruction: String,
    verbal_arrive_instruction: String,
    travel_mode: TravelMode,
    rail: bool,
    bus: bool,
    vehicle_type: VehicleType,
    pedestrian_type: PedestrianType,
    bicycle_type: BicycleType,
    transit_type: TransitType,
    bss_maneuver_type: BssManeuverType,
    verbal_formatter: Option<VerbalTextFormatter>,
    guidance_views: Vec<GuidanceView>,
}

impl Default for Maneuver {
    fn default() -> Self {
        Self::new()
    }
}

macro_rules! copy_accessors {
    ($($field:ident : $ty:ty => $get:ident, $set:ident;)*) => {
        $(
            pub fn $get(&self) -> $ty {
                self.$field
            }

            pub fn $set(&mut self, value: $ty) {
                self.$field = value;
            }
        )*
    };
}

macro_rules! string_accessors {
    ($($field:ident => $set:ident;)*) => {
        $(
            pub fn $field(&self) -> &str {
                &self.$field
            }

            pub fn $set(&mut self, value: impl Into<String>) {
                self.$field = value.into();
            }
        )*
    };
}

macro_rules! ref_accessors {
    ($($field:ident : $ty:ty => $set:ident;)*) => {
        $(
            pub fn $field(&self) -> &$ty {
                &self.$field
            }

            pub fn $set(&mut self, value: &$ty) {
                self.$field = value.clone();
            }
        )*
    };
}

fn empty_like(names: &StreetNames) -> StreetNames {
    StreetNames::from_pairs_with_locale(Vec::<(String, bool)>::new(), names.locale())
}

fn street_names_to_parameter_string(names: &StreetNames) -> String {
    let param_list = names
        .iter()
        .map(|n| format!("{{ \"{}\", {} }}", n.value(), u8::from(n.is_route_number())))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{{ {param_list} }}")
}

impl Maneuver {
    pub fn new() -> Self {
        Self {
            type_: ManeuverType::KNone,
            node_type: NodeType::KStreetIntersection,
            has_node_type: false,
            traffic_signal: false,
            is_steps: false,
            is_bridge: false,
            is_tunnel: false,
            street_names: StreetNames::new(),
            begin_street_names: StreetNames::new(),
            cross_street_names: StreetNames::new(),
            instruction: String::new(),
            length: 0.0,
            time: 0.0,
            basic_time: 0.0,
            turn_degree: 0,
            begin_relative_direction: RelativeDirection::None,
            begin_cardinal_direction: CardinalDirection::KNorth,
            begin_heading: 0,
            end_heading: 0,
            begin_node_index: 0,
            end_node_index: 0,
            begin_shape_index: 0,
            end_shape_index: 0,
            ramp: false,
            turn_channel: false,
            ferry: false,
            rail_ferry: false,
            roundabout: false,
            portions_toll: false,
            portions_unpaved: false,
            portions_highway: false,
            internal_intersection: false,
            signs: Signs::new(),
            internal_right_turn_count: 0,
            internal_left_turn_count: 0,
            fork: false,
            begin_intersecting_edge_name_consistency: false,
            intersecting_forward_edge: false,
            verbal_succinct_transition_instruction: String::new(),
            verbal_transition_alert_instruction: String::new(),
            verbal_pre_transition_instruction: String::new(),
            verbal_post_transition_instruction: String::new(),
            tee: false,
            trail_type: TrailType::None,
            imminent_verbal_multi_cue: false,
            distant_verbal_multi_cue: false,
            to_stay_on: false,
            pedestrian_crossing: false,
            merge_to_relative_direction: RelativeDirection::None,
            drive_on_right: true,
            has_time_restrictions: false,
            has_right_traversable_outbound_intersecting_edge: false,
            has_left_traversable_outbound_intersecting_edge: false,
            include_verbal_pre_transition_length: false,
            contains_obvious_maneuver: false,
            roundabout_exit_count: 0,
            has_combined_enter_exit_roundabout: false,
            roundabout_length: 0.0,
            roundabout_exit_length: 0.0,
            roundabout_exit_street_names: StreetNames::new(),
            roundabout_exit_begin_street_names: StreetNames::new(),
            roundabout_exit_signs: Signs::new(),
            roundabout_exit_begin_heading: 0,
            roundabout_exit_turn_degree: 0,
            roundabout_exit_shape_index: 0,
            has_collapsed_small_end_ramp_fork: false,
            has_collapsed_merge_maneuver: false,
            has_long_street_name: false,
            bss_info: BikeShareStationInfo::default(),
            elevator: false,
            indoor_steps: false,
            escalator: false,
            building_enter: false,
            building_exit: false,
            has_level_changes: false,
            end_level_ref: String::new(),
            landmarks: Vec::new(),
            transit_connection: false,
            transit_connection_egress_info: TransitEgressInfo::default(),
            transit_connection_station_info: TransitStationInfo::default(),
            transit_connection_platform_info: TransitPlatformInfo::default(),
            transit_info: TransitRouteInfo::default(),
            depart_instruction: String::new(),
            verbal_depart_instruction: String::new(),
            arrive_instruction: String::new(),
            verbal_arrive_instruction: String::new(),
            travel_mode: TravelMode::KDrive,
            rail: false,
            bus: false,
            vehicle_type: VehicleType::KCar,
            pedestrian_type: PedestrianType::KFoot,
            bicycle_type: BicycleType::KRoad,
            transit_type: TransitType::KRail,
            bss_maneuver_type: BssManeuverType::KNoneAction,
            verbal_formatter: None,
            guidance_views: Vec::new(),
        }
    }

    pub fn r#type(&self) -> ManeuverType {
        self.type_
    }

    pub fn set_type(&mut self, value: ManeuverType) {
        self.type_ = value;
    }

    pub fn is_start_type(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KStart | ManeuverType::KStartLeft | ManeuverType::KStartRight
        )
    }

    pub fn is_destination_type(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KDestination
                | ManeuverType::KDestinationLeft
                | ManeuverType::KDestinationRight
        )
    }

    pub fn is_merge_type(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KMerge | ManeuverType::KMergeLeft | ManeuverType::KMergeRight
        )
    }

    pub fn is_left_type(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KSlightLeft
                | ManeuverType::KLeft
                | ManeuverType::KSharpLeft
                | ManeuverType::KUturnLeft
                | ManeuverType::KRampLeft
                | ManeuverType::KExitLeft
                | ManeuverType::KStayLeft
                | ManeuverType::KDestinationLeft
                | ManeuverType::KMergeLeft
        )
    }

    pub fn is_right_type(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KSlightRight
                | ManeuverType::KRight
                | ManeuverType::KSharpRight
                | ManeuverType::KUturnRight
                | ManeuverType::KRampRight
                | ManeuverType::KExitRight
                | ManeuverType::KStayRight
                | ManeuverType::KDestinationRight
                | ManeuverType::KMergeRight
        )
    }

    pub fn set_node_type(&mut self, value: NodeType) {
        self.node_type = value;
        self.has_node_type = true;
    }

    pub fn node_type(&self) -> NodeType {
        self.node_type
    }

    pub fn has_node_type(&self) -> bool {
        self.has_node_type
    }

    copy_accessors! {
        traffic_signal: bool => traffic_signal, set_traffic_signal;
        is_steps: bool => is_steps, set_steps;
        is_bridge: bool => is_bridge, set_bridge;
        is_tunnel: bool => is_tunnel, set_tunnel;
        time: f64 => time, set_time;
        basic_time: f64 => basic_time, set_basic_time;
        turn_degree: u32 => turn_degree, set_turn_degree;
        begin_relative_direction: RelativeDirection => begin_relative_direction, set_begin_relative_direction;
        begin_cardinal_direction: CardinalDirection => begin_cardinal_direction, set_begin_cardinal_direction;
        begin_heading: u32 => begin_heading, set_begin_heading;
        end_heading: u32 => end_heading, set_end_heading;
        begin_node_index: u32 => begin_node_index, set_begin_node_index;
        end_node_index: u32 => end_node_index, set_end_node_index;
        begin_shape_index: u32 => begin_shape_index, set_begin_shape_index;
        end_shape_index: u32 => end_shape_index, set_end_shape_index;
        ramp: bool => ramp, set_ramp;
        turn_channel: bool => turn_channel, set_turn_channel;
        ferry: bool => ferry, set_ferry;
        rail_ferry: bool => rail_ferry, set_rail_ferry;
        roundabout: bool => roundabout, set_roundabout;
        portions_toll: bool => portions_toll, set_portions_toll;
        portions_unpaved: bool => portions_unpaved, set_portions_unpaved;
        portions_highway: bool => portions_highway, set_portions_highway;
        internal_intersection: bool => internal_intersection, set_internal_intersection;
        internal_right_turn_count: u32 => internal_right_turn_count, set_internal_right_turn_count;
        internal_left_turn_count: u32 => internal_left_turn_count, set_internal_left_turn_count;
        fork: bool => fork, set_fork;
        begin_intersecting_edge_name_consistency: bool => begin_intersecting_edge_name_consistency, set_begin_intersecting_edge_name_consistency;
        intersecting_forward_edge: bool => intersecting_forward_edge, set_intersecting_forward_edge;
        tee: bool => tee, set_tee;
        trail_type: TrailType => trail_type, set_trail_type;
        pedestrian_crossing: bool => pedestrian_crossing, set_pedestrian_crossing;
        imminent_verbal_multi_cue: bool => imminent_verbal_multi_cue, set_imminent_verbal_multi_cue;
        distant_verbal_multi_cue: bool => distant_verbal_multi_cue, set_distant_verbal_multi_cue;
        to_stay_on: bool => to_stay_on, set_to_stay_on;
        merge_to_relative_direction: RelativeDirection => merge_to_relative_direction, set_merge_to_relative_direction;
        drive_on_right: bool => drive_on_right, set_drive_on_right;
        has_time_restrictions: bool => has_time_restrictions, set_has_time_restrictions;
        has_right_traversable_outbound_intersecting_edge: bool => has_right_traversable_outbound_intersecting_edge, set_has_right_traversable_outbound_intersecting_edge;
        has_left_traversable_outbound_intersecting_edge: bool => has_left_traversable_outbound_intersecting_edge, set_has_left_traversable_outbound_intersecting_edge;
        include_verbal_pre_transition_length: bool => include_verbal_pre_transition_length, set_include_verbal_pre_transition_length;
        contains_obvious_maneuver: bool => contains_obvious_maneuver, set_contains_obvious_maneuver;
        roundabout_exit_count: u32 => roundabout_exit_count, set_roundabout_exit_count;
        has_combined_enter_exit_roundabout: bool => has_combined_enter_exit_roundabout, set_has_combined_enter_exit_roundabout;
        roundabout_exit_begin_heading: u32 => roundabout_exit_begin_heading, set_roundabout_exit_begin_heading;
        roundabout_exit_turn_degree: u32 => roundabout_exit_turn_degree, set_roundabout_exit_turn_degree;
        roundabout_exit_shape_index: u32 => roundabout_exit_shape_index, set_roundabout_exit_shape_index;
        has_collapsed_small_end_ramp_fork: bool => has_collapsed_small_end_ramp_fork, set_has_collapsed_small_end_ramp_fork;
        has_collapsed_merge_maneuver: bool => has_collapsed_merge_maneuver, set_has_collapsed_merge_maneuver;
        travel_mode: TravelMode => travel_mode, set_travel_mode;
        rail: bool => rail, set_rail;
        bus: bool => bus, set_bus;
        vehicle_type: VehicleType => vehicle_type, set_vehicle_type;
        pedestrian_type: PedestrianType => pedestrian_type, set_pedestrian_type;
        bicycle_type: BicycleType => bicycle_type, set_bicycle_type;
        transit_type: TransitType => transit_type, set_transit_type;
        transit_connection: bool => transit_connection, set_transit_connection;
        bss_maneuver_type: BssManeuverType => bss_maneuver_type, set_bss_maneuver_type;
        has_long_street_name: bool => has_long_street_name, set_long_street_name;
        elevator: bool => elevator, set_elevator;
        indoor_steps: bool => indoor_steps, set_indoor_steps;
        escalator: bool => escalator, set_escalator;
        building_enter: bool => building_enter, set_building_enter;
        building_exit: bool => building_exit, set_building_exit;
        has_level_changes: bool => has_level_changes, set_has_level_changes;
    }

    string_accessors! {
        instruction => set_instruction;
        verbal_succinct_transition_instruction => set_verbal_succinct_transition_instruction;
        verbal_transition_alert_instruction => set_verbal_transition_alert_instruction;
        verbal_pre_transition_instruction => set_verbal_pre_transition_instruction;
        verbal_post_transition_instruction => set_verbal_post_transition_instruction;
        depart_instruction => set_depart_instruction;
        verbal_depart_instruction => set_verbal_depart_instruction;
        arrive_instruction => set_arrive_instruction;
        verbal_arrive_instruction => set_verbal_arrive_instruction;
        end_level_ref => set_end_level_ref;
    }

    ref_accessors! {
        transit_connection_egress_info: TransitEgressInfo => set_transit_connection_egress_info;
        transit_connection_station_info: TransitStationInfo => set_transit_connection_station_info;
        transit_connection_platform_info: TransitPlatformInfo => set_transit_connection_platform_info;
        bss_info: BikeShareStationInfo => set_bss_info;
    }

    // Street names

    pub fn street_names(&self) -> &StreetNames {
        &self.street_names
    }

    /// `set_street_names(const std::vector<std::pair<std::string, bool>>&)`: US street names.
    pub fn set_street_names_from_pairs<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = (S, bool)>,
    ) {
        self.street_names = StreetNames::from_pairs_us(names);
    }

    pub fn set_street_names(&mut self, street_names: StreetNames) {
        self.street_names = street_names;
    }

    pub fn has_street_names(&self) -> bool {
        !self.street_names.is_empty()
    }

    pub fn clear_street_names(&mut self) {
        self.street_names = empty_like(&self.street_names);
    }

    pub fn has_same_names(
        &self,
        other_maneuver: Option<&Maneuver>,
        allow_begin_intersecting_edge_name_consistency: bool,
    ) -> bool {
        // Allow similar intersecting edge names OR verify there are none
        if allow_begin_intersecting_edge_name_consistency
            || !self.begin_intersecting_edge_name_consistency
        {
            if let Some(other) = other_maneuver
                && self.has_street_names()
            {
                let same_street_names = other
                    .street_names()
                    .find_common_street_names(self.street_names());
                if !same_street_names.is_empty()
                    && (self.street_names.len() == same_street_names.len())
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn has_similar_names(
        &self,
        other_maneuver: Option<&Maneuver>,
        allow_begin_intersecting_edge_name_consistency: bool,
    ) -> bool {
        // Allow similar intersecting edge names OR verify there are none
        if allow_begin_intersecting_edge_name_consistency
            || !self.begin_intersecting_edge_name_consistency
        {
            if let Some(other) = other_maneuver
                && self.has_street_names()
            {
                let similar_street_names = other
                    .street_names()
                    .find_common_base_names(self.street_names());
                if !similar_street_names.is_empty()
                    && (self.street_names.len() == similar_street_names.len())
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn begin_street_names(&self) -> &StreetNames {
        &self.begin_street_names
    }

    pub fn set_begin_street_names_from_pairs<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = (S, bool)>,
    ) {
        self.begin_street_names = StreetNames::from_pairs_us(names);
    }

    pub fn set_begin_street_names(&mut self, begin_street_names: StreetNames) {
        self.begin_street_names = begin_street_names;
    }

    pub fn has_begin_street_names(&self) -> bool {
        !self.begin_street_names.is_empty()
    }

    pub fn clear_begin_street_names(&mut self) {
        self.begin_street_names = empty_like(&self.begin_street_names);
    }

    pub fn cross_street_names(&self) -> &StreetNames {
        &self.cross_street_names
    }

    pub fn set_cross_street_names_from_pairs<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = (S, bool)>,
    ) {
        self.cross_street_names = StreetNames::from_pairs_us(names);
    }

    pub fn set_cross_street_names(&mut self, cross_street_names: StreetNames) {
        self.cross_street_names = cross_street_names;
    }

    pub fn has_cross_street_names(&self) -> bool {
        !self.cross_street_names.is_empty()
    }

    pub fn clear_cross_street_names(&mut self) {
        self.cross_street_names = empty_like(&self.cross_street_names);
    }

    // Length

    pub fn length(&self, units: Units) -> f32 {
        if units == Units::Miles {
            return self.length * K_MILE_PER_KM;
        }
        self.length
    }

    /// Kilometers
    pub fn set_length(&mut self, km_length: f32) {
        self.length = km_length;
    }

    pub fn has_usable_internal_intersection_name(&self) -> bool {
        let link_count = self.end_node_index.wrapping_sub(self.begin_node_index);
        self.internal_intersection
            && !self.street_names.is_empty()
            && ((link_count == 1) || (link_count == 3))
    }

    // Signs

    pub fn signs(&self) -> &Signs {
        &self.signs
    }

    pub fn mutable_signs(&mut self) -> &mut Signs {
        &mut self.signs
    }

    pub fn has_signs(&self) -> bool {
        self.has_exit_sign() || self.has_guide_sign() || self.has_junction_name_sign()
    }

    pub fn has_exit_sign(&self) -> bool {
        self.signs.has_exit()
    }

    pub fn has_exit_number_sign(&self) -> bool {
        self.signs.has_exit_number()
    }

    pub fn has_exit_branch_sign(&self) -> bool {
        self.signs.has_exit_branch()
    }

    pub fn has_exit_toward_sign(&self) -> bool {
        self.signs.has_exit_toward()
    }

    pub fn has_exit_name_sign(&self) -> bool {
        self.signs.has_exit_name()
    }

    pub fn has_guide_sign(&self) -> bool {
        self.signs.has_guide()
    }

    pub fn has_guide_branch_sign(&self) -> bool {
        self.signs.has_guide_branch()
    }

    pub fn has_guide_toward_sign(&self) -> bool {
        self.signs.has_guide_toward()
    }

    pub fn has_junction_name_sign(&self) -> bool {
        self.signs.has_junction_name()
    }

    // Verbal instructions

    pub fn has_verbal_succinct_transition_instruction(&self) -> bool {
        !self.verbal_succinct_transition_instruction.is_empty()
    }

    pub fn has_verbal_transition_alert_instruction(&self) -> bool {
        !self.verbal_transition_alert_instruction.is_empty()
    }

    pub fn has_verbal_pre_transition_instruction(&self) -> bool {
        !self.verbal_pre_transition_instruction.is_empty()
    }

    pub fn has_verbal_post_transition_instruction(&self) -> bool {
        !self.verbal_post_transition_instruction.is_empty()
    }

    // Trails

    pub fn is_walkway(&self) -> bool {
        matches!(
            self.trail_type,
            TrailType::NamedWalkway | TrailType::UnnamedWalkway
        )
    }

    pub fn unnamed_walkway(&self) -> bool {
        self.trail_type == TrailType::UnnamedWalkway
    }

    pub fn is_cycleway(&self) -> bool {
        matches!(
            self.trail_type,
            TrailType::NamedCycleway | TrailType::UnnamedCycleway
        )
    }

    pub fn unnamed_cycleway(&self) -> bool {
        self.trail_type == TrailType::UnnamedCycleway
    }

    pub fn is_mountain_bike_trail(&self) -> bool {
        matches!(
            self.trail_type,
            TrailType::NamedMtbTrail | TrailType::UnnamedMtbTrail
        )
    }

    pub fn unnamed_mountain_bike_trail(&self) -> bool {
        self.trail_type == TrailType::UnnamedMtbTrail
    }

    pub fn has_verbal_multi_cue(&self) -> bool {
        self.imminent_verbal_multi_cue || self.distant_verbal_multi_cue
    }

    // Roundabouts

    pub fn roundabout_length(&self, units: Units) -> f32 {
        if units == Units::Miles {
            return self.roundabout_length * K_MILE_PER_KM;
        }
        self.roundabout_length
    }

    /// Kilometers
    pub fn set_roundabout_length(&mut self, roundabout_km_length: f32) {
        self.roundabout_length = roundabout_km_length;
    }

    pub fn roundabout_exit_length(&self, units: Units) -> f32 {
        if units == Units::Miles {
            return self.roundabout_exit_length * K_MILE_PER_KM;
        }
        self.roundabout_exit_length
    }

    /// Kilometers
    pub fn set_roundabout_exit_length(&mut self, roundabout_exit_km_length: f32) {
        self.roundabout_exit_length = roundabout_exit_km_length;
    }

    pub fn roundabout_exit_street_names(&self) -> &StreetNames {
        &self.roundabout_exit_street_names
    }

    pub fn set_roundabout_exit_street_names_from_pairs<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = (S, bool)>,
    ) {
        self.roundabout_exit_street_names = StreetNames::from_pairs_us(names);
    }

    pub fn set_roundabout_exit_street_names(&mut self, names: StreetNames) {
        self.roundabout_exit_street_names = names;
    }

    pub fn has_roundabout_exit_street_names(&self) -> bool {
        !self.roundabout_exit_street_names.is_empty()
    }

    pub fn clear_roundabout_exit_street_names(&mut self) {
        self.roundabout_exit_street_names = empty_like(&self.roundabout_exit_street_names);
    }

    pub fn roundabout_exit_begin_street_names(&self) -> &StreetNames {
        &self.roundabout_exit_begin_street_names
    }

    pub fn set_roundabout_exit_begin_street_names_from_pairs<S: Into<String>>(
        &mut self,
        names: impl IntoIterator<Item = (S, bool)>,
    ) {
        self.roundabout_exit_begin_street_names = StreetNames::from_pairs_us(names);
    }

    pub fn set_roundabout_exit_begin_street_names(&mut self, names: StreetNames) {
        self.roundabout_exit_begin_street_names = names;
    }

    pub fn has_roundabout_exit_begin_street_names(&self) -> bool {
        !self.roundabout_exit_begin_street_names.is_empty()
    }

    pub fn clear_roundabout_exit_begin_street_names(&mut self) {
        self.roundabout_exit_begin_street_names =
            empty_like(&self.roundabout_exit_begin_street_names);
    }

    pub fn roundabout_exit_signs(&self) -> &Signs {
        &self.roundabout_exit_signs
    }

    pub fn mutable_roundabout_exit_signs(&mut self) -> &mut Signs {
        &mut self.roundabout_exit_signs
    }

    // Transit

    pub fn is_transit(&self) -> bool {
        matches!(
            self.type_,
            ManeuverType::KTransit
                | ManeuverType::KTransitTransfer
                | ManeuverType::KTransitRemainOn
        )
    }

    pub fn transit_info(&self) -> &TransitRouteInfo {
        &self.transit_info
    }

    pub fn mutable_transit_info(&mut self) -> &mut TransitRouteInfo {
        &mut self.transit_info
    }

    /// Arrival time of the last stop; empty when there are no stops (undefined in C++).
    pub fn get_transit_arrival_time(&self) -> String {
        self.transit_info
            .transit_stops
            .back()
            .map(|s| s.arrival_date_time.clone())
            .unwrap_or_default()
    }

    /// Departure time of the first stop; empty when there are no stops (undefined in C++).
    pub fn get_transit_departure_time(&self) -> String {
        self.transit_info
            .transit_stops
            .front()
            .map(|s| s.departure_date_time.clone())
            .unwrap_or_default()
    }

    pub fn get_transit_stops(&self) -> &VecDeque<TransitPlatformInfo> {
        &self.transit_info.transit_stops
    }

    pub fn get_transit_stop_count(&self) -> usize {
        self.transit_info.transit_stops.len().saturating_sub(1)
    }

    pub fn insert_transit_stop(&mut self, transit_stop: &TransitPlatformInfo) {
        self.transit_info
            .transit_stops
            .push_front(transit_stop.clone());
    }

    // Formatter, guidance views, landmarks

    pub fn verbal_formatter(&self) -> Option<&VerbalTextFormatter> {
        self.verbal_formatter.as_ref()
    }

    pub fn set_verbal_formatter(&mut self, verbal_formatter: VerbalTextFormatter) {
        self.verbal_formatter = Some(verbal_formatter);
    }

    pub fn guidance_views(&self) -> &Vec<GuidanceView> {
        &self.guidance_views
    }

    pub fn mutable_guidance_views(&mut self) -> &mut Vec<GuidanceView> {
        &mut self.guidance_views
    }

    pub fn landmarks(&self) -> &Vec<RouteLandmark> {
        &self.landmarks
    }

    pub fn set_landmarks(&mut self, landmarks: &[RouteLandmark]) {
        self.landmarks = landmarks.to_vec();
    }

    /// Used by the maneuvers builder unit tests - the order is important.
    pub fn to_parameter_string(&self) -> String {
        let q = |s: &str| format!("\"{s}\"");
        let b = |v: bool| u8::from(v).to_string();
        let parts: Vec<String> = vec![
            format!("DirectionsLeg_Maneuver_Type_{}", self.type_.as_str_name()),
            street_names_to_parameter_string(&self.street_names),
            street_names_to_parameter_string(&self.begin_street_names),
            street_names_to_parameter_string(&self.cross_street_names),
            q(&self.instruction),
            format!("{:.6}", self.length),
            format!("{:.6}", self.time),
            self.turn_degree.to_string(),
            self.begin_relative_direction.name().to_string(),
            format!(
                "DirectionsLeg_Maneuver_CardinalDirection_{}",
                self.begin_cardinal_direction.as_str_name()
            ),
            self.begin_heading.to_string(),
            self.end_heading.to_string(),
            self.begin_node_index.to_string(),
            self.end_node_index.to_string(),
            self.begin_shape_index.to_string(),
            self.end_shape_index.to_string(),
            b(self.ramp),
            b(self.turn_channel),
            b(self.ferry),
            b(self.rail_ferry),
            b(self.roundabout),
            b(self.portions_toll),
            b(self.portions_unpaved),
            b(self.portions_highway),
            b(self.internal_intersection),
            self.signs.to_parameter_string(),
            self.internal_right_turn_count.to_string(),
            self.internal_left_turn_count.to_string(),
            b(self.fork),
            b(self.begin_intersecting_edge_name_consistency),
            b(self.intersecting_forward_edge),
            self.roundabout_exit_count.to_string(),
            b(self.has_combined_enter_exit_roundabout),
            format!("{:.6}", self.roundabout_length),
            format!("{:.6}", self.roundabout_exit_length),
            self.roundabout_exit_begin_heading.to_string(),
            self.roundabout_exit_turn_degree.to_string(),
            self.roundabout_exit_shape_index.to_string(),
            q(&self.verbal_succinct_transition_instruction),
            q(&self.verbal_transition_alert_instruction),
            q(&self.verbal_pre_transition_instruction),
            q(&self.verbal_post_transition_instruction),
            b(self.tee),
            self.trail_type.name().to_string(),
            b(self.unnamed_walkway()),
            b(self.unnamed_cycleway()),
            b(self.unnamed_mountain_bike_trail()),
            format!("{:.6}", self.basic_time),
            b(self.imminent_verbal_multi_cue),
        ];
        parts.join(", ")
    }
}

impl fmt::Display for Maneuver {
    /// `Maneuver::ToString`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = |v: bool| u8::from(v);
        write!(
            f,
            "type_={} | street_names_={} | begin_street_names={} | cross_street_names={} \
             | instruction={} | distance_={:.6} | time={:.6} | turn_degree={} \
             | begin_relative_direction={} | begin_cardinal_direction={} | begin_heading={} \
             | end_heading={} | begin_node_index={} | end_node_index={} | begin_shape_index={} \
             | end_shape_index={} | ramp={} | turn_channel={} | ferry={} | rail_ferry={} \
             | roundabout={} | portions_toll={} | portions_unpaved={} | portions_highway={} \
             | internal_intersection={} | {}",
            self.type_ as i32,
            self.street_names.to_string_default(),
            self.begin_street_names.to_string_default(),
            self.cross_street_names.to_string_default(),
            self.instruction,
            self.length,
            self.time,
            self.turn_degree,
            self.begin_relative_direction as i32,
            self.begin_cardinal_direction as i32,
            self.begin_heading,
            self.end_heading,
            self.begin_node_index,
            self.end_node_index,
            self.begin_shape_index,
            self.end_shape_index,
            b(self.ramp),
            b(self.turn_channel),
            b(self.ferry),
            b(self.rail_ferry),
            b(self.roundabout),
            b(self.portions_toll),
            b(self.portions_unpaved),
            b(self.portions_highway),
            b(self.internal_intersection),
            self.signs,
        )?;
        write!(
            f,
            " | internal_right_turn_count={} | internal_left_turn_count={} | fork={} \
             | begin_intersecting_edge_name_consistency={} | intersecting_forward_edge={} \
             | verbal_succinct_transition_instruction={} \
             | verbal_transition_alert_instruction={} | verbal_pre_transition_instruction={} \
             | verbal_post_transition_instruction={} | tee={} | trail_type={} \
             | unnamed_walkway={} | unnamed_cycleway={} | unnamed_mountain_bike_trail={} \
             | basic_time={:.6} | imminent_verbal_multi_cue={} | distant_verbal_multi_cue={} \
             | contains_obvious_maneuver={} | roundabout_exit_count={} \
             | has_combined_enter_exit_roundabout={} | roundabout_length={:.6} \
             | roundabout_exit_length={:.6} | roundabout_exit_begin_heading={} \
             | roundabout_exit_turn_degree={} | roundabout_exit_shape_index={} \
             | has_collapsed_small_end_ramp_fork={} | has_collapsed_merge_maneuver={} \
             | travel_mode={} | rail={} | bus={} | has_long_street_name={} \
             | transit_connection={} | guidance_views=",
            self.internal_right_turn_count,
            self.internal_left_turn_count,
            b(self.fork),
            b(self.begin_intersecting_edge_name_consistency),
            b(self.intersecting_forward_edge),
            self.verbal_succinct_transition_instruction,
            self.verbal_transition_alert_instruction,
            self.verbal_pre_transition_instruction,
            self.verbal_post_transition_instruction,
            b(self.tee),
            self.trail_type.name(),
            b(self.unnamed_walkway()),
            b(self.unnamed_cycleway()),
            b(self.unnamed_mountain_bike_trail()),
            self.basic_time,
            b(self.imminent_verbal_multi_cue),
            b(self.distant_verbal_multi_cue),
            b(self.contains_obvious_maneuver),
            self.roundabout_exit_count,
            b(self.has_combined_enter_exit_roundabout),
            self.roundabout_length,
            self.roundabout_exit_length,
            self.roundabout_exit_begin_heading,
            self.roundabout_exit_turn_degree,
            self.roundabout_exit_shape_index,
            b(self.has_collapsed_small_end_ramp_fork),
            b(self.has_collapsed_merge_maneuver),
            self.travel_mode as i32,
            b(self.rail),
            b(self.bus),
            b(self.has_long_street_name),
            b(self.transit_connection),
        )?;
        for guidance_view in &self.guidance_views {
            write!(
                f,
                "[ data_id={} type={} base_id={} overlay_ids=",
                guidance_view.data_id, guidance_view.r#type, guidance_view.base_id
            )?;
            for overlay_id in &guidance_view.overlay_ids {
                write!(f, "{overlay_id} ")?;
            }
            f.write_str("]")?;
        }
        Ok(())
    }
}
