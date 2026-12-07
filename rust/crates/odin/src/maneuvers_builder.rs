//! Port of `valhalla/odin/maneuversbuilder.h` / `src/odin/maneuversbuilder.cc`.
//!
//! The C++ `std::list<Maneuver>` is a `Vec<Maneuver>` here and its iterators are indices. Every
//! C++ erase removes the element at an iterator and continues with the following one, which in a
//! `Vec` keeps the same index; the loops below rely on that.

// Branches keep the C++ condition chains.
#![allow(clippy::if_same_then_else, clippy::needless_bool)]

use baldr::graphconstants::{K_MAX_INTERNAL_LENGTH, K_MAX_TURN_CHANNEL_LENGTH};
use baldr::street_name::{Pronunciation, StreetNames, StreetNamesFactory};
use baldr::turn::TurnType;
use baldr::turn_lanes::{
    K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_REVERSE, K_TURN_LANE_RIGHT,
    K_TURN_LANE_SHARP_LEFT, K_TURN_LANE_SHARP_RIGHT, K_TURN_LANE_SLIGHT_LEFT,
    K_TURN_LANE_SLIGHT_RIGHT, K_TURN_LANE_THROUGH,
};
use baldr::verbal_text_formatter::VerbalTextFormatterFactory;
use errors::ValhallaError;
use midgard::constants::{K_KM_PER_METER, K_METERS_PER_KM};
use midgard::util::{get_time, get_turn_degree};
use proto::directions_leg::GuidanceView;
use proto::directions_leg::guidance_view::Type as GuidanceViewType;
use proto::directions_leg::maneuver::{BssManeuverType, CardinalDirection, Type as ManeuverType};
use proto::location::SideOfStreet;
use proto::options::{HasRoundaboutExits, Units};
use proto::transit_platform_info::Type as TransitPlatformType;
use proto::trip_leg::edge::Level;
use proto::trip_leg::node::Type as NodeType;
use proto::trip_leg::{Edge, Node, Use};
use proto::{Options, PedestrianType, RoadClass, TravelMode, TripLeg, TripSignElement};

use crate::enhanced_trip_path::{
    EnhancedTripLeg, EnhancedTripLegEdge, EnhancedTripLegIntersectingEdge, EnhancedTripLegNode,
    IntersectingEdgeCounts,
};
use crate::maneuver::{Maneuver, RelativeDirection, TrailType};
use crate::sign::Sign;
use crate::signs::Signs;
use crate::util::{K_VERBAL_PRE_ELEMENT_MAX_COUNT, get_word_count, strlen_utf8};

const K_RELATIVE_STRAIGHT_TURN_DEGREE_LOWER_BOUND: u32 = 330;
const K_RELATIVE_STRAIGHT_TURN_DEGREE_UPPER_BOUND: u32 = 30;

const K_TURN_CHANNEL_TURN_DEGREE_LOWER_BOUND: u32 = 290;
const K_TURN_CHANNEL_TURN_DEGREE_UPPER_BOUND: u32 = 70;

/// Kilometers
const K_SHORT_TURN_CHANNEL_THRESHOLD: f32 = 0.036;

/// Kilometers
const K_SHORT_FORK_THRESHOLD: f32 = 0.05;

/// Kilometers - picked since the next rounded maneuver announcement will happen
/// in a quarter mile or 400 meters
const K_SHORT_CONTINUE_THRESHOLD: f32 = 0.6;

/// Maximum number of edges to look for matching overlay
const K_OVERLAY_SIGN_BOARD_EDGE_MAX: u32 = 5;

/// Kilometers
const K_UPCOMING_LANES_THRESHOLD: f32 = 3.0;

/// Small end ramp fork threshold in kilometers
const K_SMALL_END_RAMP_FORK_THRESHOLD: f32 = 0.125;

// Thresholds for succinct phrase usage
const K_MAX_WORD_COUNT: usize = 5;
const K_MAX_STREET_NAME_LENGTH: usize = 25;

const KM: Units = Units::Kilometers;

/// `std::getline` tokens: a trailing empty token (and the only token of an empty string) is not
/// produced.
fn split(source: &str, delimiter: char) -> Vec<String> {
    let mut tokens: Vec<String> = source.split(delimiter).map(str::to_string).collect();
    if tokens.last().is_some_and(String::is_empty) {
        tokens.pop();
    }
    tokens
}

fn is_pair(tokens: &[String]) -> bool {
    tokens.len() == 2
}

fn has_level_changes(levels: &[Level]) -> bool {
    if levels.len() == 1 {
        levels[0].start != levels[0].end
    } else {
        !levels.is_empty()
    }
}

fn to_pronunciation(pronunciation: Option<&proto::Pronunciation>) -> Option<Pronunciation> {
    pronunciation.map(|p| Pronunciation {
        alphabet: p.alphabet,
        value: p.value.clone(),
    })
}

/// `StreetNamesFactory::Create(country_code, RepeatedPtrField<StreetName>)`
fn create_street_names(country_code: &str, names: &[proto::StreetName]) -> StreetNames {
    StreetNamesFactory::create_with_pronunciations(
        country_code,
        names.iter().map(|n| {
            (
                n.value.clone(),
                n.is_route_number,
                to_pronunciation(n.pronunciation.as_ref()),
            )
        }),
    )
}

fn push_signs(list: &mut Vec<Sign>, elements: &[TripSignElement]) {
    for element in elements {
        list.push(Sign::new(
            element.text.clone(),
            element.is_route_number,
            to_pronunciation(element.pronunciation.as_ref()),
        ));
    }
}

fn elapsed_seconds(trip_path: &TripLeg, node_index: u32) -> f64 {
    trip_path.node[node_index as usize].elapsed_time()
}

fn roundabout_exits(options: &Options) -> bool {
    matches!(
        options.has_roundabout_exits,
        Some(HasRoundaboutExits::RoundaboutExits(true))
    )
}

/// The (min, max) length in km of a deceleration lane as a function of the road's speed: a linear
/// regression over real world deceleration lanes, with a 35% tolerance.
fn get_deceleration_lane_length(speed_kph: f32) -> (f32, f32) {
    // Below 80 kph decel lanes are all roughly this length
    const PCT_TOL: f32 = 0.35;

    let length: f32 = if speed_kph < 80.0 {
        0.1
    } else {
        (0.001_419_94 * f64::from(speed_kph) + 0.035_093_88) as f32
    };

    // Empirically derived to catch all but the most extreme outliers.
    let tol = length * PCT_TOL;

    (length - tol, length + tol)
}

fn edge_travel_mode(edge: &Edge) -> TravelMode {
    edge.travel_mode()
}

/// Builds the maneuver list based on the specified directions options and enhanced trip path.
pub struct ManeuversBuilder<'a> {
    options: &'a Options,
    trip_path: Option<&'a mut TripLeg>,
}

// Methods keep the C++ member-function shape even where they do not read the builder.
#[allow(clippy::unused_self)]
impl<'a> ManeuversBuilder<'a> {
    pub fn new(options: &'a Options, trip_path: &'a mut TripLeg) -> Self {
        Self {
            options,
            trip_path: Some(trip_path),
        }
    }

    /// A builder with no trip path (C++ `ManeuversBuilder(options, nullptr)`); only the methods
    /// that never touch the trip path may be called.
    pub fn without_trip_path(options: &'a Options) -> Self {
        Self {
            options,
            trip_path: None,
        }
    }

    pub fn trip_path(&self) -> &TripLeg {
        self.trip_path
            .as_deref()
            .expect("ManeuversBuilder has no trip path")
    }

    fn trip_path_mut(&mut self) -> &mut TripLeg {
        self.trip_path
            .as_deref_mut()
            .expect("ManeuversBuilder has no trip path")
    }

    fn prev_edge(&self, node_index: i32) -> Option<&Edge> {
        self.trip_path().get_prev_edge(node_index)
    }

    fn curr_edge(&self, node_index: i32) -> Option<&Edge> {
        self.trip_path().get_curr_edge(node_index)
    }

    fn node(&self, node_index: i32) -> &Node {
        self.trip_path().get_enhanced_node(node_index)
    }

    pub fn build(&mut self) -> Result<Vec<Maneuver>, ValhallaError> {
        // Create the maneuvers
        let mut maneuvers = self.produce()?;

        // Combine maneuvers
        self.combine(&mut maneuvers);

        // Calculate the consecutive exit sign count and then sort
        self.count_and_sort_signs(&mut maneuvers);

        // Confirm maneuver type assignment
        self.confirm_maneuver_type_assignment(&mut maneuvers);

        // Mark the maneuvers that have traversable outbound intersecting edges
        self.set_traversable_outbound_intersecting_edge_flags(&mut maneuvers);

        // Process roundabouts
        self.process_roundabouts(&mut maneuvers);

        // Process the 'to stay on' attribute
        self.set_to_stay_on_attribute(&mut maneuvers);

        // Enhance signless interchanges
        self.enhance_signless_interchnages(&mut maneuvers);

        // Process the guidance view junctions and signboards
        self.process_guidance_views(&mut maneuvers);

        // Update the maneuver placement for internal intersection turns
        self.update_maneuver_placement_for_internal_intersection_turns(&mut maneuvers);

        // Collapse small end ramp fork maneuvers to reduce verbose instructions
        // Must happen after updating maneuver placement for internal edges
        self.collapse_small_end_ramp_fork(&mut maneuvers);

        // Collapse merge maneuvers to reduce obvious instructions
        self.collapse_merge_maneuvers(&mut maneuvers);

        // Process the turn lanes. Must happen after updating maneuver placement for internal edges
        // so we activate the correct lanes.
        self.process_turn_lanes(&maneuvers);

        // Add landmarks to maneuvers as direction guidance support
        // Each maneuver should get the landmarks associated with edges in the previous maneuver
        self.add_landmarks_from_trip_leg_to_maneuvers(&mut maneuvers);

        self.process_verbal_succinct_transition_instruction(&mut maneuvers);

        Ok(maneuvers)
    }

    pub fn produce(&self) -> Result<Vec<Maneuver>, ValhallaError> {
        let tp = self.trip_path();

        // Validate trip path node list
        if tp.node_size() < 1 {
            return Err(ValhallaError::from_code(210));
        }

        // Check for a single node
        if tp.node_size() == 1 {
            return Err(ValhallaError::from_code(211));
        }

        // Validate location count
        if tp.location_size() < 2 {
            return Err(ValhallaError::from_code(212));
        }

        // Maneuvers are produced back to front; `front` is the last element of this vec.
        let mut reversed: Vec<Maneuver> = Vec::new();

        // Process the Destination maneuver
        let mut destination = Maneuver::new();
        self.create_destination_maneuver(&mut destination)?;
        reversed.push(destination);

        // Initialize maneuver prior to loop
        let mut first = Maneuver::new();
        self.initialize_maneuver(&mut first, self.trip_path().get_last_node_index());
        reversed.push(first);

        // Step through nodes in reverse order to produce maneuvers
        // excluding the last and first nodes
        let mut i = self.trip_path().get_last_node_index() - 1;
        while i > 0 {
            let front = reversed.last_mut().expect("maneuver list is never empty");
            let node = self.node(i);
            if self
                .curr_edge(i)
                .expect("edge leaving node")
                .pedestrian_type()
                == PedestrianType::KBlind
            {
                match node.r#type() {
                    NodeType::KStreetIntersection => {
                        let mut name_list: Vec<(String, bool)> = Vec::new();
                        for intersecting_edge in &node.intersecting_edge {
                            for name in &intersecting_edge.name {
                                let cur_street = (name.value.clone(), name.is_route_number);
                                if !name_list.contains(&cur_street) {
                                    name_list.push(cur_street);
                                }
                            }
                        }
                        if !name_list.is_empty() {
                            front.set_cross_street_names_from_pairs(name_list);
                            front.set_node_type(node.r#type());
                            if node.traffic_signal {
                                front.set_traffic_signal(true);
                            }
                        }
                    }
                    NodeType::KGate | NodeType::KBollard => {
                        front.set_node_type(node.r#type());
                    }
                    _ => {}
                }
            }
            if self.can_maneuver_include_prev_edge(front, i) {
                self.update_maneuver(front, i);
            } else {
                // Finalize current maneuver
                self.finalize_maneuver(front, i);

                // Initialize new maneuver
                let mut maneuver = Maneuver::new();
                self.initialize_maneuver(&mut maneuver, i);
                reversed.push(maneuver);
            }
            i -= 1;
        }

        // Process the Start maneuver
        let front = reversed.last_mut().expect("maneuver list is never empty");
        self.create_start_maneuver(front)?;

        reversed.reverse();
        Ok(reversed)
    }

    pub fn combine(&self, maneuvers: &mut Vec<Maneuver>) {
        let mut maneuvers_have_been_combined = true;

        // Continue trying to combine maneuvers until no maneuvers have been combined
        while maneuvers_have_been_combined {
            maneuvers_have_been_combined = false;

            let mut prev_man = 0usize;
            let mut curr_man = 0usize;
            let mut next_man = 0usize;

            if next_man < maneuvers.len() {
                next_man += 1;
            }

            // The combining branches below keep both indices: an erased `curr_man` is replaced by
            // the maneuver it merged into, and `next_man` again names the one after `curr_man`.
            while next_man < maneuvers.len() {
                let m = &maneuvers[..];
                let curr = &m[curr_man];
                let next = &m[next_man];

                // Process common base names
                let common_base_names = curr
                    .street_names()
                    .find_common_base_names(next.street_names());

                // Get the begin edge of the next maneuver
                let next_man_begin_edge = self.curr_edge(next.begin_node_index() as i32);
                let next_man_begin_edge_is_not_turn_channel =
                    next_man_begin_edge.is_some_and(|e| !e.is_turn_channel_use());

                let is_first_man = curr_man == 0;

                // Collapse the TransitConnectionStart Maneuver
                // if the transit connection stop is a simple stop (not a station)
                if (curr.r#type() == ManeuverType::KTransitConnectionStart)
                    && next.is_transit()
                    && curr.transit_connection_platform_info().r#type
                        == TransitPlatformType::KStop as i32
                {
                    curr_man = Self::collapse_transit_connection_start_maneuver(
                        maneuvers, curr_man, next_man,
                    );
                    maneuvers_have_been_combined = true;
                }
                // Collapse the TransitConnectionDestination Maneuver
                // if the transit connection stop is a simple stop (not a station)
                else if (next.r#type() == ManeuverType::KTransitConnectionDestination)
                    && curr.is_transit()
                    && next.transit_connection_platform_info().r#type
                        == TransitPlatformType::KStop as i32
                {
                    next_man = Self::collapse_transit_connection_destination_maneuver(
                        maneuvers, curr_man, next_man,
                    );
                    maneuvers_have_been_combined = true;
                }
                // Do not combine
                // if current or next maneuver is an elevator
                // or indoor steps
                // or an escalator
                // or only one maneuver has level changes
                // or a building entrance
                // or any transit connection maneuvers
                // or driving side is different
                // or travel mode is different OR next maneuver is destination
                else if (curr.elevator() || next.elevator())
                    || (curr.indoor_steps() || next.indoor_steps())
                    || (curr.escalator() || next.escalator())
                    || (curr.has_level_changes() != next.has_level_changes())
                    || (curr.building_enter()
                        || next.building_enter()
                        || curr.building_exit()
                        || next.building_exit())
                    || (curr.transit_connection() || next.transit_connection())
                    || (curr.drive_on_right() != next.drive_on_right())
                    || ((curr.travel_mode() != next.travel_mode())
                        || (next.r#type() == ManeuverType::KDestination))
                {
                    // Update with no combine
                    prev_man = curr_man;
                    curr_man = next_man;
                    next_man += 1;
                }
                // Combine current left unspecified internal maneuver with next left maneuver
                else if self
                    .possible_unspecified_internal_maneuver(m, prev_man, curr_man, next_man)
                    && m[prev_man].has_similar_names(Some(next), true)
                    && (Self::determine_relative_direction(curr.turn_degree())
                        == RelativeDirection::Left)
                    && (Self::determine_relative_direction(next.turn_degree())
                        == RelativeDirection::Left)
                    && (Self::determine_relative_direction(get_turn_degree(
                        m[prev_man].end_heading(),
                        next.begin_heading(),
                    )) == RelativeDirection::Reverse)
                {
                    curr_man = Self::combine_unspecified_internal_maneuver(
                        maneuvers,
                        prev_man,
                        curr_man,
                        next_man,
                        ManeuverType::KUturnLeft,
                    );
                    maneuvers_have_been_combined = true;
                }
                // Combine current right unspecified internal maneuver with next right maneuver
                else if self
                    .possible_unspecified_internal_maneuver(m, prev_man, curr_man, next_man)
                    && m[prev_man].has_similar_names(Some(next), true)
                    && (Self::determine_relative_direction(curr.turn_degree())
                        == RelativeDirection::Right)
                    && (Self::determine_relative_direction(next.turn_degree())
                        == RelativeDirection::Right)
                    && (Self::determine_relative_direction(get_turn_degree(
                        m[prev_man].end_heading(),
                        next.begin_heading(),
                    )) == RelativeDirection::Reverse)
                {
                    curr_man = Self::combine_unspecified_internal_maneuver(
                        maneuvers,
                        prev_man,
                        curr_man,
                        next_man,
                        ManeuverType::KUturnRight,
                    );
                    maneuvers_have_been_combined = true;
                }
                // Do not combine
                // if next maneuver is a fork or a tee
                // or current or next maneuver is a ferry
                else if (next.fork() || next.tee()) || (curr.ferry() || next.ferry()) {
                    // Update with no combine
                    prev_man = curr_man;
                    curr_man = next_man;
                    next_man += 1;
                }
                // Combine current internal maneuver with next maneuver
                else if curr.internal_intersection()
                    && (curr_man != next_man)
                    && !next.is_destination_type()
                {
                    curr_man = self.combine_internal_maneuver(
                        maneuvers,
                        prev_man,
                        curr_man,
                        next_man,
                        is_first_man,
                    );
                    if is_first_man {
                        prev_man = curr_man;
                    }
                    maneuvers_have_been_combined = true;
                }
                // Combine current turn channel maneuver with next maneuver
                else if self.is_turn_channel_maneuver_combinable(
                    m,
                    prev_man,
                    curr_man,
                    next_man,
                    is_first_man,
                ) {
                    curr_man = self.combine_turn_channel_maneuver(
                        maneuvers,
                        prev_man,
                        curr_man,
                        next_man,
                        is_first_man,
                    );
                    if is_first_man {
                        prev_man = curr_man;
                    }
                    maneuvers_have_been_combined = true;
                }
                // Do not combine
                // if next maneuver has an intersecting forward link
                // or has node_type
                // or trail type is different (unnamed/named pedestrian/bike/mtb)
                else if next.intersecting_forward_edge()
                    || ((curr.pedestrian_type() == PedestrianType::KBlind
                        && next.pedestrian_type() == PedestrianType::KBlind)
                        && (curr.has_node_type()
                            || next.has_node_type()
                            || curr.is_steps()
                            || next.is_steps()
                            || curr.is_bridge()
                            || next.is_bridge()
                            || curr.is_tunnel()
                            || next.is_tunnel()))
                    || (curr.trail_type() != next.trail_type())
                {
                    // Update with no combine
                    prev_man = curr_man;
                    curr_man = next_man;
                    next_man += 1;
                }
                // Combine the 'same name straight' next maneuver with the current maneuver
                // if begin edge of next maneuver is not a turn channel
                // and the next maneuver is not an internal intersection maneuver
                // and the current maneuver is not a ramp
                // and the next maneuver is not a ramp
                // and current and next maneuvers have a common base name
                else if (next.begin_relative_direction() == RelativeDirection::KeepStraight)
                    && next_man_begin_edge_is_not_turn_channel
                    && !next.internal_intersection()
                    && !curr.ramp()
                    && !next.ramp()
                    && !curr.roundabout()
                    && !next.roundabout()
                    && !common_base_names.is_empty()
                {
                    let curr = &mut maneuvers[curr_man];
                    // If needed, set the begin street names
                    if !curr.has_begin_street_names()
                        && !curr.portions_highway()
                        && (curr.street_names().len() > common_base_names.len())
                    {
                        let begin_street_names = curr.street_names().clone_names();
                        curr.set_begin_street_names(begin_street_names);
                    }

                    // Update current maneuver street names
                    curr.set_street_names(common_base_names);

                    next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                    maneuvers_have_been_combined = true;
                }
                // Combine unnamed straight maneuvers
                else if (next.begin_relative_direction() == RelativeDirection::KeepStraight)
                    && !curr.has_street_names()
                    && !next.has_street_names()
                    && !curr.is_transit()
                    && !next.is_transit()
                    && next_man_begin_edge_is_not_turn_channel
                    && !next.internal_intersection()
                    && !curr.ramp()
                    && !next.ramp()
                    && !curr.roundabout()
                    && !next.roundabout()
                {
                    next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                    maneuvers_have_been_combined = true;
                }
                // Combine ramp maneuvers
                else if self.are_ramp_maneuvers_combinable(m, curr_man, next_man) {
                    next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                    maneuvers_have_been_combined = true;
                }
                // Combine obvious maneuver
                else if self.is_next_maneuver_obvious(m, curr_man, next_man) {
                    let next_street_names = (!curr.has_street_names() && next.has_street_names())
                        .then(|| next.street_names().clone_names());
                    let curr = &mut maneuvers[curr_man];
                    // If current maneuver does not have street names then use the next maneuver
                    // street names
                    if let Some(names) = next_street_names {
                        curr.set_street_names(names);
                    }

                    // Mark that the current maneuver contains an obvious maneuver
                    curr.set_contains_obvious_maneuver(true);

                    // Disable turn channel
                    curr.set_turn_channel(false);

                    next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                    maneuvers_have_been_combined = true;
                }
                // Combine current short length non-internal edges (left or right) with next
                // maneuver that is a kRampStraight NOTE: This should already be marked internal
                // for OSM data so shouldn't happen for OSM
                else if self
                    .possible_unspecified_internal_maneuver(m, prev_man, curr_man, next_man)
                    && ((Self::determine_relative_direction(curr.turn_degree())
                        == RelativeDirection::Left)
                        || (Self::determine_relative_direction(curr.turn_degree())
                            == RelativeDirection::Right))
                    && next.r#type() == ManeuverType::KRampStraight
                {
                    curr_man = Self::combine_unspecified_internal_maneuver(
                        maneuvers,
                        prev_man,
                        curr_man,
                        next_man,
                        ManeuverType::KNone,
                    );
                    maneuvers_have_been_combined = true;
                } else {
                    // Update with no combine
                    prev_man = curr_man;
                    curr_man = next_man;
                    next_man += 1;
                }
            }
        }
    }

    pub fn collapse_transit_connection_start_maneuver(
        maneuvers: &mut Vec<Maneuver>,
        curr_man: usize,
        next_man: usize,
    ) -> usize {
        let begin_node_index = maneuvers[curr_man].begin_node_index();
        let begin_shape_index = maneuvers[curr_man].begin_shape_index();
        let next = &mut maneuvers[next_man];

        // Set begin node index
        next.set_begin_node_index(begin_node_index);

        // Set begin shape index
        next.set_begin_shape_index(begin_shape_index);

        maneuvers.remove(curr_man);
        curr_man
    }

    pub fn collapse_transit_connection_destination_maneuver(
        maneuvers: &mut Vec<Maneuver>,
        curr_man: usize,
        next_man: usize,
    ) -> usize {
        let end_node_index = maneuvers[next_man].end_node_index();
        let end_shape_index = maneuvers[next_man].end_shape_index();
        let curr = &mut maneuvers[curr_man];

        // Set end node index
        curr.set_end_node_index(end_node_index);

        // Set end shape index
        curr.set_end_shape_index(end_shape_index);

        maneuvers.remove(next_man);
        next_man
    }

    pub fn possible_unspecified_internal_maneuver(
        &self,
        maneuvers: &[Maneuver],
        prev_man: usize,
        curr_man: usize,
        next_man: usize,
    ) -> bool {
        let prev = &maneuvers[prev_man];
        let curr = &maneuvers[curr_man];
        let next = &maneuvers[next_man];
        !curr.internal_intersection()
            && curr.travel_mode() == TravelMode::KDrive
            && !prev.roundabout()
            && !curr.roundabout()
            && !next.roundabout()
            && (curr.length(KM) <= (K_MAX_INTERNAL_LENGTH * K_KM_PER_METER))
            && curr_man != next_man
            && !curr.is_start_type()
            && !next.is_destination_type()
    }

    /// Collapses unspecified internal edge maneuvers.
    pub fn combine_unspecified_internal_maneuver(
        maneuvers: &mut Vec<Maneuver>,
        prev_man: usize,
        curr_man: usize,
        next_man: usize,
        maneuver_type: ManeuverType,
    ) -> usize {
        let prev_end_heading = maneuvers[prev_man].end_heading();
        let (left, right) = maneuvers.split_at_mut(next_man);
        let curr = &left[curr_man];
        let next = &mut right[0];

        // Determine turn degree based on previous maneuver and next maneuver
        next.set_turn_degree(get_turn_degree(prev_end_heading, next.begin_heading()));

        // Set the cross street names
        if curr.has_street_names() {
            next.set_cross_street_names(curr.street_names().clone_names());
        }

        // Set relative direction
        next.set_begin_relative_direction(Self::determine_relative_direction(next.turn_degree()));

        // Add distance
        next.set_length(next.length(KM) + curr.length(KM));

        // Add time
        next.set_time(next.time() + curr.time());

        // Add basic time
        next.set_basic_time(next.basic_time() + curr.basic_time());

        // Set begin node index
        next.set_begin_node_index(curr.begin_node_index());

        // Set begin shape index
        next.set_begin_shape_index(curr.begin_shape_index());

        // Set maneuver type to specified argument
        next.set_type(maneuver_type);

        maneuvers.remove(curr_man);
        curr_man
    }

    pub fn combine_internal_maneuver(
        &self,
        maneuvers: &mut Vec<Maneuver>,
        prev_man: usize,
        curr_man: usize,
        next_man: usize,
        start_man: bool,
    ) -> usize {
        let prev_end_heading = maneuvers[prev_man].end_heading();
        let (left, right) = maneuvers.split_at_mut(next_man);
        let curr = &left[curr_man];
        let next = &mut right[0];

        if start_man {
            // Determine turn degree current maneuver and next maneuver
            next.set_turn_degree(get_turn_degree(curr.end_heading(), next.begin_heading()));
        } else {
            // Determine turn degree based on previous maneuver and next maneuver
            next.set_turn_degree(get_turn_degree(prev_end_heading, next.begin_heading()));
        }

        // Set the cross street names
        if curr.has_usable_internal_intersection_name() {
            next.set_cross_street_names(curr.street_names().clone_names());
        }

        // Set the right and left internal turn counts
        next.set_internal_right_turn_count(curr.internal_right_turn_count());
        next.set_internal_left_turn_count(curr.internal_left_turn_count());

        // Set relative direction
        next.set_begin_relative_direction(Self::determine_relative_direction(next.turn_degree()));

        // If the relative direction is straight
        // and both internal left and right turns exist
        // then update the relative direction
        if (next.begin_relative_direction() == RelativeDirection::KeepStraight)
            && (curr.internal_left_turn_count() > 0)
            && (curr.internal_right_turn_count() > 0)
        {
            next.set_begin_relative_direction(Self::determine_relative_direction(get_turn_degree(
                prev_end_heading,
                curr.end_heading(),
            )));
        }

        // Add distance
        next.set_length(next.length(KM) + curr.length(KM));

        // Add time
        next.set_time(next.time() + curr.time());

        // Add basic time
        next.set_basic_time(next.basic_time() + curr.basic_time());

        // Set begin node index
        next.set_begin_node_index(curr.begin_node_index());

        // Set begin shape index
        next.set_begin_shape_index(curr.begin_shape_index());

        // NOTE: Do not copy signs from internal maneuver
        //       It would produce invalid results

        if start_man {
            next.set_type(ManeuverType::KStart);
        } else {
            // Set maneuver type to 'none' so the type will be processed again
            next.set_type(ManeuverType::KNone);
            self.set_maneuver_type(next, true);
        }

        maneuvers.remove(curr_man);
        curr_man
    }

    pub fn combine_turn_channel_maneuver(
        &self,
        maneuvers: &mut Vec<Maneuver>,
        prev_man: usize,
        curr_man: usize,
        next_man: usize,
        start_man: bool,
    ) -> usize {
        let prev_end_heading = maneuvers[prev_man].end_heading();
        let (left, right) = maneuvers.split_at_mut(next_man);
        let curr = &left[curr_man];
        let next = &mut right[0];

        if start_man {
            // Determine turn degree current maneuver and next maneuver
            next.set_turn_degree(get_turn_degree(curr.end_heading(), next.begin_heading()));
        } else {
            // Determine turn degree based on previous maneuver and next maneuver
            next.set_turn_degree(get_turn_degree(prev_end_heading, next.begin_heading()));
        }

        // Set relative direction
        next.set_begin_relative_direction(curr.begin_relative_direction());

        // Add distance
        next.set_length(next.length(KM) + curr.length(KM));

        // Add time
        next.set_time(next.time() + curr.time());

        // Add basic time
        next.set_basic_time(next.basic_time() + curr.basic_time());

        // Set begin node index
        next.set_begin_node_index(curr.begin_node_index());

        // Set begin shape index
        next.set_begin_shape_index(curr.begin_shape_index());

        // Set signs, if needed
        if curr.has_signs() && !next.has_signs() {
            *next.mutable_signs() = curr.signs().clone();
        }

        if start_man {
            next.set_type(ManeuverType::KStart);
        } else {
            // Set maneuver type to 'none' so the type will be processed again
            next.set_type(ManeuverType::KNone);
            self.set_maneuver_type(next, true);
        }

        maneuvers.remove(curr_man);
        curr_man
    }

    pub fn combine_maneuvers(
        maneuvers: &mut Vec<Maneuver>,
        curr_man: usize,
        next_man: usize,
    ) -> usize {
        let (left, right) = maneuvers.split_at_mut(next_man);
        let curr = &mut left[curr_man];
        let next = &right[0];

        // Add distance
        curr.set_length(curr.length(KM) + next.length(KM));

        // Add time
        curr.set_time(curr.time() + next.time());

        // Add basic time
        curr.set_basic_time(curr.basic_time() + next.basic_time());

        // Update end heading
        curr.set_end_heading(next.end_heading());

        // Update end node index
        curr.set_end_node_index(next.end_node_index());

        // Update end shape index
        curr.set_end_shape_index(next.end_shape_index());

        // Update end level
        curr.set_end_level_ref(next.end_level_ref());

        // If needed, set elevator
        if next.elevator() {
            curr.set_elevator(true);
        }

        // If needed, set indoor steps
        if next.indoor_steps() {
            curr.set_indoor_steps(true);
        }

        // If needed, set steps
        if next.is_steps() {
            curr.set_steps(true);
        }

        // If needed, set escalator
        if next.escalator() {
            curr.set_escalator(true);
        }

        if next.has_level_changes() {
            curr.set_has_level_changes(true);
        }

        // If needed, set ramp
        if next.ramp() {
            curr.set_ramp(true);
        }

        // If needed, set ferry
        if next.ferry() {
            curr.set_ferry(true);
        }

        // If needed, set rail_ferry
        if next.rail_ferry() {
            curr.set_rail_ferry(true);
        }

        // If needed, set roundabout
        if next.roundabout() {
            curr.set_roundabout(true);
        }

        // If needed, set portions_toll
        if next.portions_toll() {
            curr.set_portions_toll(true);
        }

        if next.has_time_restrictions() {
            curr.set_has_time_restrictions(true);
        }

        // If needed, set portions_unpaved
        if next.portions_unpaved() {
            curr.set_portions_unpaved(true);
        }

        // If needed, set portions_highway
        if next.portions_highway() {
            curr.set_portions_highway(true);
        }

        // If needed, set contains_obvious_maneuver
        if next.contains_obvious_maneuver() {
            curr.set_contains_obvious_maneuver(true);
        }

        maneuvers.remove(next_man);
        next_man
    }

    pub fn count_and_sort_signs(&self, maneuvers: &mut [Maneuver]) {
        // Walk from the back: `curr` is the maneuver after `prev`
        let mut curr_man = maneuvers.len();
        while curr_man > 1 {
            let prev_man = curr_man - 2;
            curr_man -= 1;
            let (left, right) = maneuvers.split_at_mut(curr_man);
            let prev = &mut left[prev_man];
            let curr = &mut right[0];

            // Increase the branch exit sign consecutive count
            // if it matches the succeeding named maneuver
            if prev.has_exit_branch_sign() && !curr.has_exit_sign() && curr.has_street_names() {
                for sign in prev.mutable_signs().mutable_exit_branch_list().iter_mut() {
                    for street_name in curr.street_names() {
                        if sign.text() == street_name.value() {
                            sign.set_consecutive_count(sign.consecutive_count() + 1);
                        }
                    }
                }
                Signs::sort(prev.mutable_signs().mutable_exit_branch_list());
            }
            // Increase the branch guide sign consecutive count
            // if it matches the succeeding named maneuver
            else if prev.has_guide_branch_sign()
                && !curr.has_guide_sign()
                && curr.has_street_names()
            {
                for sign in prev.mutable_signs().mutable_guide_branch_list().iter_mut() {
                    for street_name in curr.street_names() {
                        if sign.text() == street_name.value() {
                            sign.set_consecutive_count(sign.consecutive_count() + 1);
                        }
                    }
                }
                Signs::sort(prev.mutable_signs().mutable_guide_branch_list());
            }
            // Increase the consecutive count of signs that match their neighbor
            else if prev.has_signs() && curr.has_signs() {
                let prev_signs = prev.mutable_signs();
                let curr_signs = curr.mutable_signs();

                // Process the exit number signs
                Signs::count_and_sort(
                    prev_signs.mutable_exit_number_list(),
                    curr_signs.mutable_exit_number_list(),
                );

                // Process the exit branch signs
                Signs::count_and_sort(
                    prev_signs.mutable_exit_branch_list(),
                    curr_signs.mutable_exit_branch_list(),
                );

                // Process the exit toward signs
                Signs::count_and_sort(
                    prev_signs.mutable_exit_toward_list(),
                    curr_signs.mutable_exit_toward_list(),
                );

                // Process the exit name signs
                Signs::count_and_sort(
                    prev_signs.mutable_exit_name_list(),
                    curr_signs.mutable_exit_name_list(),
                );

                // Process the guide branch signs
                Signs::count_and_sort(
                    prev_signs.mutable_guide_branch_list(),
                    curr_signs.mutable_guide_branch_list(),
                );

                // Process the guide toward signs
                Signs::count_and_sort(
                    prev_signs.mutable_guide_toward_list(),
                    curr_signs.mutable_guide_toward_list(),
                );

                // Process the named junction signs
                Signs::count_and_sort(
                    prev_signs.mutable_junction_name_list(),
                    curr_signs.mutable_junction_name_list(),
                );
            }
        }
    }

    pub fn process_verbal_succinct_transition_instruction(&self, maneuvers: &mut [Maneuver]) {
        let is_long = |value: &str| {
            get_word_count(value) > K_MAX_WORD_COUNT
                || strlen_utf8(value) > K_MAX_STREET_NAME_LENGTH
        };
        for maneuver in maneuvers.iter_mut() {
            let mut long_street_name = false;
            for (street_name_count, street_name) in maneuver.street_names().iter().enumerate() {
                if street_name_count as u32 == K_VERBAL_PRE_ELEMENT_MAX_COUNT {
                    break;
                }
                if is_long(street_name.value()) {
                    long_street_name = true;
                    break;
                }
            }
            if long_street_name {
                maneuver.set_long_street_name(true);
            }
            if (maneuver.r#type() == ManeuverType::KRoundaboutEnter)
                && !maneuver.has_long_street_name()
            {
                let mut long_exit_street_name = false;
                for (count, roundabout_exit_street_name) in
                    maneuver.roundabout_exit_street_names().iter().enumerate()
                {
                    if count as u32 == K_VERBAL_PRE_ELEMENT_MAX_COUNT {
                        break;
                    }
                    if is_long(roundabout_exit_street_name.value()) {
                        long_exit_street_name = true;
                        break;
                    }
                }
                if long_exit_street_name {
                    maneuver.set_long_street_name(true);
                }
            }
        }
    }

    pub fn confirm_maneuver_type_assignment(&self, maneuvers: &mut [Maneuver]) {
        for maneuver in maneuvers.iter_mut() {
            self.set_maneuver_type(maneuver, false);
        }
    }

    pub fn create_destination_maneuver(
        &self,
        maneuver: &mut Maneuver,
    ) -> Result<(), ValhallaError> {
        let tp = self.trip_path();
        let node_index = tp.get_last_node_index();

        // Determine if the destination has a side of street
        // and set the appropriate destination maneuver type
        match tp.get_destination()?.side_of_street() {
            SideOfStreet::KLeft => maneuver.set_type(ManeuverType::KDestinationLeft),
            SideOfStreet::KRight => maneuver.set_type(ManeuverType::KDestinationRight),
            SideOfStreet::KNone => maneuver.set_type(ManeuverType::KDestination),
        }

        // Set the begin and end node index
        maneuver.set_begin_node_index(node_index as u32);
        maneuver.set_end_node_index(node_index as u32);

        // Set the begin and end shape index
        let prev_edge = tp
            .get_prev_edge(node_index)
            .expect("edge entering the last node");
        maneuver.set_begin_shape_index(prev_edge.end_shape_index);
        maneuver.set_end_shape_index(prev_edge.end_shape_index);

        // Travel mode
        maneuver.set_travel_mode(prev_edge.travel_mode());

        // Vehicle type
        if prev_edge.has_vehicle_type() {
            maneuver.set_vehicle_type(prev_edge.vehicle_type());
        }

        // Pedestrian type
        if prev_edge.has_pedestrian_type() {
            maneuver.set_pedestrian_type(prev_edge.pedestrian_type());
        }

        // Bicycle type
        if prev_edge.has_bicycle_type() {
            maneuver.set_bicycle_type(prev_edge.bicycle_type());
        }

        // Transit type
        if prev_edge.has_transit_type() {
            maneuver.set_transit_type(prev_edge.transit_type());
        }

        // Set the verbal text formatter
        maneuver.set_verbal_formatter(VerbalTextFormatterFactory::create(
            &tp.get_country_code(node_index),
            &tp.get_state_code(node_index),
        ));
        Ok(())
    }

    pub fn create_start_maneuver(&self, maneuver: &mut Maneuver) -> Result<(), ValhallaError> {
        let node_index = 0;
        // Determine if the origin has a side of street
        // and set the appropriate start maneuver type
        match self.trip_path().get_origin()?.side_of_street() {
            SideOfStreet::KLeft => maneuver.set_type(ManeuverType::KStartLeft),
            SideOfStreet::KRight => maneuver.set_type(ManeuverType::KStartRight),
            SideOfStreet::KNone => maneuver.set_type(ManeuverType::KStart),
        }

        let curr_edge = self
            .curr_edge(node_index)
            .expect("edge leaving the first node");

        // exception: start maneuvers are not helpful for routes starting on stairs or escalators
        if curr_edge.is_steps_use()
            || curr_edge.is_escalator_use()
            || has_level_changes(&curr_edge.levels)
        {
            maneuver.set_type(ManeuverType::KNone);
        }

        self.finalize_maneuver(maneuver, node_index);
        Ok(())
    }

    pub fn initialize_maneuver(&self, maneuver: &mut Maneuver, node_index: i32) {
        let prev_edge = self.prev_edge(node_index).expect("edge entering node");
        let curr_edge = self.curr_edge(node_index);

        // Set the end heading
        maneuver.set_end_heading(prev_edge.end_heading);

        // Set the end node index
        maneuver.set_end_node_index(node_index as u32);

        // Set the end shape index
        maneuver.set_end_shape_index(prev_edge.end_shape_index);

        // Set the end level ref
        if let Some(curr_edge) = curr_edge {
            let level_ref = curr_edge.get_level_ref();
            if !level_ref.is_empty() {
                if level_ref.len() > 1 {
                    maneuver.set_end_level_ref("");
                } else {
                    maneuver.set_end_level_ref(level_ref[0].clone());
                }
            }
        }

        // Elevator
        if prev_edge.is_elevator_use() {
            maneuver.set_elevator(true);
        }

        // Indoor Steps
        if prev_edge.is_steps_use() && prev_edge.indoor {
            maneuver.set_indoor_steps(true);
        }

        // Escalator
        if prev_edge.is_escalator_use() {
            maneuver.set_escalator(true);
        }

        if has_level_changes(&prev_edge.levels) {
            maneuver.set_has_level_changes(true);
        }

        // Ramp
        if prev_edge.is_ramp_use() {
            maneuver.set_ramp(true);
        }

        // Turn Channel
        if prev_edge.is_turn_channel_use() {
            maneuver.set_turn_channel(true);
        }

        // Ferry
        if prev_edge.is_ferry_use() {
            maneuver.set_ferry(true);
        }

        // Rail Ferry
        if prev_edge.is_rail_ferry_use() {
            maneuver.set_rail_ferry(true);
        }

        // Roundabout
        if Self::are_roundabouts_processable(prev_edge.travel_mode()) && prev_edge.roundabout {
            maneuver.set_roundabout(true);
            maneuver.set_roundabout_exit_count(1);
        }

        // Internal Intersection - excluding the first and last edges
        if prev_edge.internal_intersection
            && !self.trip_path().is_last_node_index(node_index)
            && !self.trip_path().is_first_node_index(node_index - 1)
        {
            maneuver.set_internal_intersection(true);
        }

        // Travel mode
        maneuver.set_travel_mode(prev_edge.travel_mode());

        // Driving side
        maneuver.set_drive_on_right(prev_edge.drive_on_right());

        // Vehicle type
        if prev_edge.has_vehicle_type() {
            maneuver.set_vehicle_type(prev_edge.vehicle_type());
        }

        // Pedestrian type
        if prev_edge.has_pedestrian_type() {
            maneuver.set_pedestrian_type(prev_edge.pedestrian_type());
        }

        // Bicycle type
        if prev_edge.has_bicycle_type() {
            maneuver.set_bicycle_type(prev_edge.bicycle_type());
        }

        // Transit type
        if prev_edge.has_transit_type() {
            maneuver.set_transit_type(prev_edge.transit_type());
        }

        // Set trail type
        if prev_edge.is_footway_use() {
            maneuver.set_trail_type(if prev_edge.is_unnamed() {
                TrailType::UnnamedWalkway
            } else {
                TrailType::NamedWalkway
            });
        } else if prev_edge.is_mountain_bike_use() {
            maneuver.set_trail_type(if prev_edge.is_unnamed() {
                TrailType::UnnamedMtbTrail
            } else {
                TrailType::NamedMtbTrail
            });
        } else if prev_edge.is_cycleway_use() {
            maneuver.set_trail_type(if prev_edge.is_unnamed() {
                TrailType::UnnamedCycleway
            } else {
                TrailType::NamedCycleway
            });
        } else {
            maneuver.set_trail_type(TrailType::None);
        }

        // Transit info
        if prev_edge.travel_mode() == TravelMode::KTransit {
            maneuver.set_rail(prev_edge.is_rail_use());
            maneuver.set_bus(prev_edge.is_bus_use());
            let pe_transit_info = prev_edge.transit_route_info();
            let transit_info = maneuver.mutable_transit_info();
            transit_info
                .onestop_id
                .clone_from(&pe_transit_info.onestop_id);
            transit_info.block_id = pe_transit_info.block_id;
            transit_info.trip_id = pe_transit_info.trip_id;
            transit_info
                .short_name
                .clone_from(&pe_transit_info.short_name);
            transit_info
                .long_name
                .clone_from(&pe_transit_info.long_name);
            transit_info.headsign.clone_from(&pe_transit_info.headsign);
            transit_info.color = pe_transit_info.color;
            transit_info.text_color = pe_transit_info.text_color;
            transit_info
                .description
                .clone_from(&pe_transit_info.description);
            transit_info
                .operator_onestop_id
                .clone_from(&pe_transit_info.operator_onestop_id);
            transit_info
                .operator_name
                .clone_from(&pe_transit_info.operator_name);
            transit_info
                .operator_url
                .clone_from(&pe_transit_info.operator_url);
        }

        // Transit connection
        if prev_edge.is_transit_connection() {
            maneuver.set_transit_connection(true);

            // If previous edge is transit connection platform
            // and current edge is transit then mark maneuver as transit connection start
            if prev_edge.is_platform_connection_use()
                && curr_edge.is_some_and(|e| e.travel_mode() == TravelMode::KTransit)
            {
                maneuver.set_type(ManeuverType::KTransitConnectionStart);
                let node = self.node(node_index);
                maneuver.set_transit_connection_platform_info(node.transit_platform_info());
            }
            // else mark it as transit connection destination
            else {
                maneuver.set_type(ManeuverType::KTransitConnectionDestination);
            }
        }

        // only set steps to true if it involves a level change or the steps are long enough to
        // not be considered trivial
        maneuver.set_steps(
            prev_edge.r#use == Use::KStepsUse as i32
                && (prev_edge.traverses_levels() || f64::from(prev_edge.length_km) >= 0.003),
        );

        if maneuver.pedestrian_type() == PedestrianType::KBlind {
            if prev_edge.r#use == Use::KStepsUse as i32 {
                maneuver.set_steps(true);
            }
            if prev_edge.bridge {
                maneuver.set_bridge(true);
            }
            if prev_edge.tunnel {
                maneuver.set_tunnel(true);
            }
        }
        self.update_maneuver(maneuver, node_index);
    }

    pub fn update_maneuver(&self, maneuver: &mut Maneuver, node_index: i32) {
        let tp = self.trip_path();
        let prev_edge = tp.get_prev_edge(node_index).expect("edge entering node");

        // Street names
        // Set if street names are empty and maneuver is not internal intersection
        // or usable internal intersection name exists
        if (maneuver.street_names().is_empty() && !maneuver.internal_intersection())
            || self.usable_internal_intersection_name(maneuver, node_index)
        {
            maneuver.set_street_names(create_street_names(
                &tp.get_country_code(node_index),
                &prev_edge.name,
            ));
        }

        // Update the internal turn count
        self.update_internal_turn_count(maneuver, node_index);

        // Distance in kilometers
        maneuver.set_length(maneuver.length(KM) + prev_edge.length_km);

        // Basic time (len/speed on each edge with no stop impact) in seconds
        maneuver.set_basic_time(
            maneuver.basic_time()
                + f64::from(get_time(
                    prev_edge.length_km,
                    Self::get_speed(maneuver.travel_mode(), prev_edge.default_speed),
                )),
        );

        // Portions Toll
        if prev_edge.toll {
            maneuver.set_portions_toll(true);
        }
        if prev_edge.has_time_restrictions {
            maneuver.set_has_time_restrictions(true);
        }

        // Portions unpaved
        if prev_edge.unpaved {
            maneuver.set_portions_unpaved(true);
        }

        // Portions highway
        if prev_edge.is_highway() {
            maneuver.set_portions_highway(true);
        }

        // Roundabouts
        if Self::are_roundabouts_processable(prev_edge.travel_mode()) && prev_edge.roundabout {
            let mut mode = prev_edge.travel_mode();

            // Adjust bicycle travel mode if roundabout is a road
            if (mode == TravelMode::KBicycle) && prev_edge.is_road_use() {
                mode = TravelMode::KDrive;
            }

            let mut xedge_counts = IntersectingEdgeCounts::default();
            tp.get_enhanced_node(node_index)
                .calculate_right_left_intersecting_edge_counts(
                    prev_edge.end_heading,
                    mode,
                    &mut xedge_counts,
                );
            if prev_edge.drive_on_right() {
                maneuver.set_roundabout_exit_count(
                    maneuver.roundabout_exit_count() + xedge_counts.right_traversable_outbound,
                );
            } else {
                maneuver.set_roundabout_exit_count(
                    maneuver.roundabout_exit_count() + xedge_counts.left_traversable_outbound,
                );
            }
        }

        // Signs
        if prev_edge.has_sign() {
            let sign = prev_edge.sign();
            let signs = maneuver.mutable_signs();
            // Exit number
            push_signs(signs.mutable_exit_number_list(), &sign.exit_numbers);

            // Exit branch
            push_signs(signs.mutable_exit_branch_list(), &sign.exit_onto_streets);

            // Exit toward
            push_signs(
                signs.mutable_exit_toward_list(),
                &sign.exit_toward_locations,
            );

            // Exit name
            push_signs(signs.mutable_exit_name_list(), &sign.exit_names);
        }

        // Insert transit stop into the transit maneuver
        if prev_edge.travel_mode() == TravelMode::KTransit {
            let node = tp.get_enhanced_node(node_index);
            maneuver.insert_transit_stop(node.transit_platform_info());
        }
    }

    pub fn finalize_maneuver(&self, maneuver: &mut Maneuver, node_index: i32) {
        let tp = self.trip_path();
        let prev_edge = tp.get_prev_edge(node_index);
        let curr_edge = tp.get_curr_edge(node_index).expect("edge leaving node");
        let node = tp.get_enhanced_node(node_index);

        // Set begin cardinal direction
        maneuver.set_begin_cardinal_direction(Self::determine_cardinal_direction(
            curr_edge.begin_heading,
        ));

        // Set the begin heading
        maneuver.set_begin_heading(curr_edge.begin_heading);

        // Set the begin node index
        maneuver.set_begin_node_index(node_index as u32);

        // Set the begin shape index
        maneuver.set_begin_shape_index(curr_edge.begin_shape_index);

        // Set the time based on the delta of the elapsed time between the begin
        // and end nodes
        maneuver.set_time(
            elapsed_seconds(tp, maneuver.end_node_index())
                - elapsed_seconds(tp, maneuver.begin_node_index()),
        );

        // Set elevator
        if node.is_elevator() {
            maneuver.set_elevator(true);
            maneuver.set_node_type(node.r#type());
            // Set the end level ref
            let level_ref = curr_edge.get_level_ref();
            if !level_ref.is_empty() {
                if level_ref.len() > 1 {
                    maneuver.set_end_level_ref("");
                } else {
                    maneuver.set_end_level_ref(level_ref[0].clone());
                }
            }
        }

        // Set enter/exit building
        if node.is_building_entrance() {
            if curr_edge.indoor && prev_edge.is_some_and(|e| !e.indoor) {
                maneuver.set_building_enter(true);
            } else if !curr_edge.indoor && prev_edge.is_some_and(|e| e.indoor) {
                maneuver.set_building_exit(true);
            }
        }

        // if possible, set the turn degree and relative direction
        if let Some(prev_edge) = prev_edge {
            maneuver.set_turn_degree(get_turn_degree(
                prev_edge.end_heading,
                curr_edge.begin_heading,
            ));

            // Calculate and set the relative direction for the specified maneuver
            self.determine_relative_direction_maneuver(maneuver);
        }

        let prev_travel_mode = prev_edge.map(edge_travel_mode);

        // Mark transit connection transfer
        if (maneuver.r#type() == ManeuverType::KTransitConnectionStart)
            && (prev_travel_mode == Some(TravelMode::KTransit))
        {
            maneuver.set_type(ManeuverType::KTransitConnectionTransfer);
        }

        // Add transit connection stop to a transit connection destination
        if (maneuver.r#type() == ManeuverType::KTransitConnectionDestination)
            && (prev_travel_mode == Some(TravelMode::KTransit))
        {
            maneuver.set_transit_connection_platform_info(node.transit_platform_info());
        }

        // Insert first transit stop
        if maneuver.travel_mode() == TravelMode::KTransit {
            maneuver.insert_transit_stop(node.transit_platform_info());
        }

        // Set the begin intersecting edge name consistency
        maneuver.set_begin_intersecting_edge_name_consistency(
            node.has_intersecting_edge_name_consistency(),
        );

        // Set begin street names
        if !curr_edge.is_highway()
            && !curr_edge.internal_intersection
            && (curr_edge.name_size() > 1)
        {
            let curr_edge_names =
                create_street_names(&tp.get_country_code(node_index), &curr_edge.name);
            let common_base_names = curr_edge_names.find_common_base_names(maneuver.street_names());
            if curr_edge_names.len() > common_base_names.len() {
                maneuver.set_begin_street_names(curr_edge_names);
            }
        }
        if node.r#type() == NodeType::KBikeShare
            && (prev_travel_mode == Some(TravelMode::KBicycle))
            && maneuver.travel_mode() == TravelMode::KPedestrian
        {
            maneuver.set_bss_maneuver_type(BssManeuverType::KReturnBikeAtBikeShare);
            if node.has_bss_info() {
                maneuver.set_bss_info(node.get_bss_info());
            }
        }
        if node.r#type() == NodeType::KBikeShare
            && (prev_travel_mode == Some(TravelMode::KPedestrian))
            && maneuver.travel_mode() == TravelMode::KBicycle
        {
            maneuver.set_bss_maneuver_type(BssManeuverType::KRentBikeAtBikeShare);
            if node.has_bss_info() {
                maneuver.set_bss_info(node.get_bss_info());
            }
        }

        // Set the verbal text formatter
        maneuver.set_verbal_formatter(VerbalTextFormatterFactory::create(
            &tp.get_country_code(node_index),
            &tp.get_state_code(node_index),
        ));

        // Guide signs
        if curr_edge.has_sign() {
            let sign = curr_edge.sign();
            let signs = maneuver.mutable_signs();
            // Guide branch
            push_signs(signs.mutable_guide_branch_list(), &sign.guide_onto_streets);

            // Guide toward
            push_signs(
                signs.mutable_guide_toward_list(),
                &sign.guide_toward_locations,
            );

            // Junction name
            push_signs(signs.mutable_junction_name_list(), &sign.junction_names);
        }

        if curr_edge.is_pedestrian_crossing_use()
            && prev_edge.is_some_and(EnhancedTripLegEdge::is_footway_use)
        {
            maneuver.set_pedestrian_crossing(true);
        }

        // Set the maneuver type
        self.set_maneuver_type(maneuver, true);
    }

    pub fn set_maneuver_type(&self, maneuver: &mut Maneuver, none_type_allowed: bool) {
        // If the type is already set then just return
        if maneuver.r#type() != ManeuverType::KNone {
            return;
        }

        let begin_node_index = maneuver.begin_node_index() as i32;
        let prev_edge = self.prev_edge(begin_node_index);
        let curr_edge = self.curr_edge(begin_node_index);
        let prev_travel_mode = prev_edge.map(edge_travel_mode);

        // Process the different transit types
        if maneuver.travel_mode() == TravelMode::KTransit {
            if let Some(prev_edge) = prev_edge.filter(|e| e.travel_mode() == TravelMode::KTransit) {
                let prev_transit_info = prev_edge.transit_route_info();
                // Process transit remain on
                if (maneuver.transit_info().block_id != 0)
                    && (maneuver.transit_info().block_id == prev_transit_info.block_id)
                    && (maneuver.transit_info().trip_id != prev_transit_info.trip_id)
                {
                    maneuver.set_type(ManeuverType::KTransitRemainOn);
                }
                // Process transit transfer at same platform
                else {
                    maneuver.set_type(ManeuverType::KTransitTransfer);
                }
            }
            // Process simple transit
            else {
                maneuver.set_type(ManeuverType::KTransit);
            }
        }
        // Process post transit connection destination
        else if prev_edge.is_some_and(EnhancedTripLegEdge::is_transit_connection_use)
            && (maneuver.travel_mode() != TravelMode::KTransit)
        {
            maneuver.set_type(ManeuverType::KPostTransitConnectionDestination);
        }
        // Process enter roundabout
        else if maneuver.roundabout() {
            maneuver.set_type(ManeuverType::KRoundaboutEnter);
        }
        // Process exit roundabout
        else if prev_edge
            .is_some_and(|e| Self::are_roundabouts_processable(e.travel_mode()) && e.roundabout)
        {
            maneuver.set_type(ManeuverType::KRoundaboutExit);
        }
        // Process fork
        else if maneuver.fork() {
            match maneuver.begin_relative_direction() {
                RelativeDirection::KeepRight | RelativeDirection::Right => {
                    maneuver.set_type(ManeuverType::KStayRight);
                }
                RelativeDirection::KeepLeft | RelativeDirection::Left => {
                    maneuver.set_type(ManeuverType::KStayLeft);
                }
                _ => {
                    maneuver.set_type(ManeuverType::KStayStraight);
                }
            }
        }
        // Process Internal Intersection
        else if none_type_allowed && maneuver.internal_intersection() {
            maneuver.set_type(ManeuverType::KNone);
        }
        // Process Turn Channel
        else if none_type_allowed && maneuver.turn_channel() {
            maneuver.set_type(ManeuverType::KNone);
        }
        // Process exit
        // if maneuver is ramp
        // and previous edge is a highway or maneuver has an exit number
        // or previous edge is not a ramp and ramp does not lead to a highway
        //    and the maneuver relative direction is a keep left or keep right
        else if maneuver.ramp()
            && prev_edge.is_some_and(|e| {
                e.is_highway()
                    || maneuver.has_exit_number_sign()
                    || (!e.is_ramp_use()
                        && !self.ramp_leads_to_highway(maneuver)
                        && ((maneuver.begin_relative_direction() == RelativeDirection::KeepRight)
                            || (maneuver.begin_relative_direction()
                                == RelativeDirection::KeepLeft)))
            })
        {
            match maneuver.begin_relative_direction() {
                RelativeDirection::KeepRight | RelativeDirection::Right => {
                    maneuver.set_type(ManeuverType::KExitRight);
                }
                RelativeDirection::KeepLeft | RelativeDirection::Left => {
                    maneuver.set_type(ManeuverType::KExitLeft);
                }
                _ => {
                    // TODO: determine how to handle, for now set to right
                    if maneuver.drive_on_right() {
                        maneuver.set_type(ManeuverType::KExitRight);
                    } else {
                        maneuver.set_type(ManeuverType::KExitLeft);
                    }
                }
            }
        }
        // Process on ramp
        else if maneuver.ramp() && prev_edge.is_some_and(|e| !e.is_highway()) {
            match maneuver.begin_relative_direction() {
                RelativeDirection::KeepRight | RelativeDirection::Right => {
                    maneuver.set_type(ManeuverType::KRampRight);
                }
                RelativeDirection::KeepLeft | RelativeDirection::Left => {
                    maneuver.set_type(ManeuverType::KRampLeft);
                }
                RelativeDirection::KeepStraight => {
                    maneuver.set_type(ManeuverType::KRampStraight);
                }
                RelativeDirection::Reverse => {
                    if maneuver.drive_on_right() {
                        if maneuver.turn_degree() < 180 {
                            maneuver.set_type(ManeuverType::KRampRight);
                        } else {
                            maneuver.set_type(ManeuverType::KRampLeft);
                        }
                    } else if maneuver.turn_degree() > 180 {
                        maneuver.set_type(ManeuverType::KRampLeft);
                    } else {
                        maneuver.set_type(ManeuverType::KRampRight);
                    }
                }
                RelativeDirection::None => {
                    // TODO: determine how to handle, for now set to right
                    maneuver.set_type(ManeuverType::KRampRight);
                }
            }
        }
        // Process merge
        else if self.is_merge_maneuver_type(maneuver, prev_edge, curr_edge) {
            match maneuver.merge_to_relative_direction() {
                RelativeDirection::KeepRight => {
                    maneuver.set_type(ManeuverType::KMergeRight);
                }
                RelativeDirection::KeepLeft => {
                    maneuver.set_type(ManeuverType::KMergeLeft);
                }
                _ => {
                    maneuver.set_type(ManeuverType::KMerge);
                }
            }
        }
        // Process enter ferry
        else if maneuver.ferry() || maneuver.rail_ferry() {
            maneuver.set_type(ManeuverType::KFerryEnter);
        }
        // Process exit ferry
        else if prev_edge.is_some_and(|e| e.is_ferry_use() || e.is_rail_ferry_use()) {
            maneuver.set_type(ManeuverType::KFerryExit);
        }
        // Process elevator
        else if maneuver.elevator() {
            maneuver.set_type(ManeuverType::KElevatorEnter);
        }
        // Process steps
        else if maneuver.indoor_steps() || maneuver.is_steps() {
            maneuver.set_type(ManeuverType::KStepsEnter);
        }
        // Process escalator
        else if maneuver.escalator() {
            maneuver.set_type(ManeuverType::KEscalatorEnter);
        }
        // Process enter building
        else if maneuver.building_enter() {
            maneuver.set_type(ManeuverType::KBuildingEnter);
        }
        // Process exit building
        else if maneuver.building_exit() {
            maneuver.set_type(ManeuverType::KBuildingExit);
        } else if maneuver.has_level_changes() && !maneuver.end_level_ref().is_empty() {
            maneuver.set_type(ManeuverType::KLevelChange);
        } else if curr_edge
            .expect("edge leaving maneuver begin node")
            .travel_mode()
            == TravelMode::KPedestrian
            && (prev_travel_mode == Some(TravelMode::KDrive))
        {
            maneuver.set_type(ManeuverType::KParkVehicle);
        }
        // Process simple direction
        else {
            self.set_simple_directional_maneuver_type(maneuver, prev_edge, curr_edge);
        }
    }

    pub fn set_simple_directional_maneuver_type(
        &self,
        maneuver: &mut Maneuver,
        prev_edge: Option<&Edge>,
        curr_edge: Option<&Edge>,
    ) {
        let begin_node_index = maneuver.begin_node_index() as i32;
        match TurnType::from_degree(maneuver.turn_degree()) {
            TurnType::Straight => {
                maneuver.set_type(ManeuverType::KContinue);

                let Some(tp) = self.trip_path.as_deref() else {
                    return;
                };
                let man_begin_edge = tp.get_curr_edge(begin_node_index);
                let node = tp.get_enhanced_node(begin_node_index);
                let (Some(prev_edge), Some(curr_edge)) = (prev_edge, curr_edge) else {
                    return;
                };

                ////////////////////////////////////////////////////////////////////
                // If the maneuver begin edge is a turn channel
                // and the relative direction is not a keep straight
                // then set as slight right based on a relative keep right direction
                //  OR  set as slight left based on a relative keep left direction
                if man_begin_edge.is_some_and(EnhancedTripLegEdge::is_turn_channel_use)
                    && (maneuver.begin_relative_direction() != RelativeDirection::KeepStraight)
                {
                    if maneuver.begin_relative_direction() == RelativeDirection::KeepRight {
                        maneuver.set_type(ManeuverType::KSlightRight);
                    } else if maneuver.begin_relative_direction() == RelativeDirection::KeepLeft {
                        maneuver.set_type(ManeuverType::KSlightLeft);
                    }
                }
                ////////////////////////////////////////////////////////////////////
                // If internal intersection at beginning of maneuver
                else if curr_edge.internal_intersection {
                    ////////////////////////////////////////////////////////////////////
                    // Straight turn type but left relative direction
                    if (maneuver.begin_relative_direction() == RelativeDirection::Left)
                        || (maneuver.begin_relative_direction() == RelativeDirection::KeepLeft)
                    {
                        maneuver.set_type(ManeuverType::KSlightLeft);
                    }
                    ////////////////////////////////////////////////////////////////////
                    // Straight turn type but right relative direction
                    else if (maneuver.begin_relative_direction() == RelativeDirection::Right)
                        || (maneuver.begin_relative_direction() == RelativeDirection::KeepRight)
                    {
                        maneuver.set_type(ManeuverType::KSlightRight);
                    }
                } else if curr_edge.is_highway()
                    && (maneuver.length(KM) < K_SHORT_CONTINUE_THRESHOLD)
                {
                    // Keep as short continue - no adjustment needed
                } else if (maneuver.begin_relative_direction() == RelativeDirection::KeepRight)
                    && node.has_similar_straight_significant_road_class_x_edge(
                        maneuver.turn_degree(),
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        prev_edge.road_class(),
                    )
                {
                    // Handle highways
                    if curr_edge.is_highway()
                        || node.has_forward_traversable_use_x_edge(
                            prev_edge.end_heading,
                            prev_edge.travel_mode(),
                            Use::KRampUse,
                        )
                    {
                        // Only certain highways should change from continue
                        if node.has_similar_straight_non_ramp_or_same_name_ramp_x_edge(
                            maneuver.turn_degree(),
                            prev_edge.end_heading,
                            prev_edge.travel_mode(),
                        ) {
                            maneuver.set_type(ManeuverType::KStayRight);
                        }
                    } else {
                        maneuver.set_type(ManeuverType::KSlightRight);
                    }
                } else if (maneuver.begin_relative_direction() == RelativeDirection::KeepLeft)
                    && node.has_similar_straight_significant_road_class_x_edge(
                        maneuver.turn_degree(),
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        prev_edge.road_class(),
                    )
                {
                    // Handle highways
                    if curr_edge.is_highway()
                        || node.has_forward_traversable_use_x_edge(
                            prev_edge.end_heading,
                            prev_edge.travel_mode(),
                            Use::KRampUse,
                        )
                    {
                        // Only certain highways should change from continue
                        if node.has_similar_straight_non_ramp_or_same_name_ramp_x_edge(
                            maneuver.turn_degree(),
                            prev_edge.end_heading,
                            prev_edge.travel_mode(),
                        ) {
                            maneuver.set_type(ManeuverType::KStayLeft);
                        }
                    } else {
                        maneuver.set_type(ManeuverType::KSlightLeft);
                    }
                }
            }
            TurnType::SlightRight => {
                maneuver.set_type(ManeuverType::KSlightRight);

                let mut xedge_counts = IntersectingEdgeCounts::default();
                let node = self.node(begin_node_index);
                let (Some(prev_edge), Some(_)) = (prev_edge, curr_edge) else {
                    return;
                };
                node.calculate_right_left_intersecting_edge_counts(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    &mut xedge_counts,
                );
                if (maneuver.begin_relative_direction() == RelativeDirection::KeepStraight)
                    && !node.has_forward_traversable_significant_road_class_x_edge(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        prev_edge.road_class(),
                    )
                    && ((xedge_counts.right > 0)
                        || ((xedge_counts.right == 0) && (xedge_counts.left == 0)))
                {
                    // Even though there is a slight right along the path - a continue maneuver is
                    // appropriate
                    maneuver.set_type(ManeuverType::KContinue);
                }
            }
            TurnType::Right => {
                maneuver.set_type(ManeuverType::KRight);

                let node = self.node(begin_node_index);
                let (Some(prev_edge), Some(_)) = (prev_edge, curr_edge) else {
                    return;
                };
                if node.has_traversable_outbound_intersecting_edge(maneuver.travel_mode()) {
                    let right_most_turn_degree = node.get_right_most_turn_degree(
                        maneuver.turn_degree(),
                        prev_edge.end_heading,
                        maneuver.travel_mode(),
                    );
                    if maneuver.turn_degree() == right_most_turn_degree {
                        maneuver.set_type(ManeuverType::KRight);
                    } else if (maneuver.turn_degree() < right_most_turn_degree)
                        && !node.has_specified_turn_x_edge(
                            TurnType::SlightRight,
                            prev_edge.end_heading,
                            maneuver.travel_mode(),
                        )
                    {
                        maneuver.set_type(ManeuverType::KSlightRight);
                    } else if (maneuver.turn_degree() > right_most_turn_degree)
                        && !node.has_specified_turn_x_edge(
                            TurnType::SharpRight,
                            prev_edge.end_heading,
                            maneuver.travel_mode(),
                        )
                    {
                        maneuver.set_type(ManeuverType::KSharpRight);
                    }
                }
            }
            TurnType::SharpRight => {
                maneuver.set_type(ManeuverType::KSharpRight);
            }
            TurnType::Reverse => {
                if maneuver.internal_left_turn_count() > maneuver.internal_right_turn_count() {
                    maneuver.set_type(ManeuverType::KUturnLeft);
                } else if maneuver.internal_right_turn_count() > maneuver.internal_left_turn_count()
                {
                    maneuver.set_type(ManeuverType::KUturnRight);
                } else if maneuver.begin_relative_direction() == RelativeDirection::KeepLeft {
                    maneuver.set_type(ManeuverType::KUturnLeft);
                } else if maneuver.begin_relative_direction() == RelativeDirection::KeepRight {
                    maneuver.set_type(ManeuverType::KUturnRight);
                } else if self
                    .curr_edge(begin_node_index)
                    .expect("edge leaving maneuver begin node")
                    .drive_on_right()
                {
                    if maneuver.turn_degree() < 180 {
                        maneuver.set_type(ManeuverType::KUturnRight);
                    } else {
                        maneuver.set_type(ManeuverType::KUturnLeft);
                    }
                } else if maneuver.turn_degree() > 180 {
                    maneuver.set_type(ManeuverType::KUturnLeft);
                } else {
                    maneuver.set_type(ManeuverType::KUturnRight);
                }
            }
            TurnType::SharpLeft => {
                maneuver.set_type(ManeuverType::KSharpLeft);
            }
            TurnType::Left => {
                maneuver.set_type(ManeuverType::KLeft);

                let node = self.node(begin_node_index);
                let (Some(prev_edge), Some(_)) = (prev_edge, curr_edge) else {
                    return;
                };

                if node.has_traversable_outbound_intersecting_edge(maneuver.travel_mode()) {
                    let left_most_turn_degree = node.get_left_most_turn_degree(
                        maneuver.turn_degree(),
                        prev_edge.end_heading,
                        maneuver.travel_mode(),
                    );
                    if maneuver.turn_degree() == left_most_turn_degree {
                        maneuver.set_type(ManeuverType::KLeft);
                    } else if (maneuver.turn_degree() > left_most_turn_degree)
                        && !node.has_specified_turn_x_edge(
                            TurnType::SlightLeft,
                            prev_edge.end_heading,
                            maneuver.travel_mode(),
                        )
                    {
                        maneuver.set_type(ManeuverType::KSlightLeft);
                    } else if (maneuver.turn_degree() < left_most_turn_degree)
                        && !node.has_specified_turn_x_edge(
                            TurnType::SharpLeft,
                            prev_edge.end_heading,
                            maneuver.travel_mode(),
                        )
                    {
                        maneuver.set_type(ManeuverType::KSharpLeft);
                    }
                }
            }
            _ => {
                // Turn::Type::kSlightLeft
                maneuver.set_type(ManeuverType::KSlightLeft);

                let mut xedge_counts = IntersectingEdgeCounts::default();
                let node = self.node(begin_node_index);
                let (Some(prev_edge), Some(_)) = (prev_edge, curr_edge) else {
                    return;
                };

                node.calculate_right_left_intersecting_edge_counts(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    &mut xedge_counts,
                );
                if (maneuver.begin_relative_direction() == RelativeDirection::KeepStraight)
                    && !node.has_forward_traversable_significant_road_class_x_edge(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        prev_edge.road_class(),
                    )
                    && ((xedge_counts.left > 0)
                        || ((xedge_counts.right == 0) && (xedge_counts.left == 0)))
                {
                    // Even though there is a slight left along the path - a continue maneuver is
                    // appropriate
                    maneuver.set_type(ManeuverType::KContinue);
                }
            }
        }
    }

    /// Every heading falls in one of the ranges, so C++'s error 220 is unreachable.
    pub fn determine_cardinal_direction(heading: u32) -> CardinalDirection {
        if (heading > 336) || (heading < 24) {
            CardinalDirection::KNorth
        } else if (heading > 23) && (heading < 67) {
            CardinalDirection::KNorthEast
        } else if (heading > 66) && (heading < 114) {
            CardinalDirection::KEast
        } else if (heading > 113) && (heading < 157) {
            CardinalDirection::KSouthEast
        } else if (heading > 156) && (heading < 204) {
            CardinalDirection::KSouth
        } else if (heading > 203) && (heading < 247) {
            CardinalDirection::KSouthWest
        } else if (heading > 246) && (heading < 294) {
            CardinalDirection::KWest
        } else {
            CardinalDirection::KNorthWest
        }
    }

    pub fn can_maneuver_include_prev_edge(&self, maneuver: &mut Maneuver, node_index: i32) -> bool {
        let tp = self.trip_path();
        let prev_edge = tp.get_prev_edge(node_index).expect("edge entering node");
        let curr_edge = tp.get_curr_edge(node_index).expect("edge leaving node");
        let node = tp.get_enhanced_node(node_index);
        let turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

        if curr_edge.pedestrian_type() == PedestrianType::KBlind && maneuver.has_node_type() {
            return false;
        }
        if node.r#type() == NodeType::KBikeShare {
            return false;
        }
        if node.r#type() == NodeType::KParking {
            return false;
        }
        /////////////////////////////////////////////////////////////////////////////
        // Process transit
        if (maneuver.travel_mode() == TravelMode::KTransit)
            && (prev_edge.travel_mode() != TravelMode::KTransit)
        {
            return false;
        }
        if (prev_edge.travel_mode() == TravelMode::KTransit)
            && (maneuver.travel_mode() != TravelMode::KTransit)
        {
            return false;
        }
        if (maneuver.travel_mode() == TravelMode::KTransit)
            && (prev_edge.travel_mode() == TravelMode::KTransit)
        {
            // Both block id and trip id must be the same so we can combine...
            // ...otherwise, it is a transfer or remain on
            // therefore, we can not combine
            return (maneuver.transit_info().block_id == prev_edge.transit_route_info().block_id)
                && (maneuver.transit_info().trip_id == prev_edge.transit_route_info().trip_id);
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process transit connection
        // If maneuver and prev edge are transit connections
        if maneuver.transit_connection() && prev_edge.is_transit_connection() {
            // Logic for a transit entrance in reverse
            if prev_edge.is_egress_connection_use() && curr_edge.is_platform_connection_use() {
                return true;
            } else if prev_edge.is_transit_connection_use() && curr_edge.is_egress_connection_use()
            {
                return true;
            }

            // Logic for a transit exit in reverse
            if prev_edge.is_egress_connection_use() && curr_edge.is_transit_connection_use() {
                return true;
            } else if prev_edge.is_platform_connection_use() && curr_edge.is_egress_connection_use()
            {
                return true;
            }

            // Combine for station transfer
            if prev_edge.is_platform_connection_use() && curr_edge.is_platform_connection_use() {
                return true;
            }

            // If the expected order of transit connection types was not found
            // then do not combine
            return false;
        } else if maneuver.transit_connection() || prev_edge.is_transit_connection() {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process driving side
        if maneuver.drive_on_right() != prev_edge.drive_on_right() {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process elevator
        if maneuver.elevator() && !prev_edge.is_elevator_use() {
            return false;
        }
        if prev_edge.is_elevator_use() && !maneuver.elevator() {
            return false;
        }
        if maneuver.elevator() && prev_edge.is_elevator_use() {
            return true;
        }
        if node.is_elevator() {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process indoor steps
        if maneuver.indoor_steps() && (!prev_edge.is_steps_use() || !prev_edge.indoor) {
            return false;
        }
        if prev_edge.is_steps_use() && prev_edge.indoor && !maneuver.indoor_steps() {
            return false;
        }
        if maneuver.indoor_steps() && prev_edge.is_steps_use() && prev_edge.indoor {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process steps
        if maneuver.is_steps() && !prev_edge.is_steps_use() {
            return false;
        }
        if prev_edge.is_steps_use() && !maneuver.is_steps() {
            return false;
        }
        if maneuver.is_steps() && prev_edge.is_steps_use() {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process escalator
        if maneuver.escalator() && !prev_edge.is_escalator_use() {
            return false;
        }
        if prev_edge.is_escalator_use() && !maneuver.escalator() {
            return false;
        }
        if maneuver.escalator() && prev_edge.is_escalator_use() {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process building entrance
        if node.is_building_entrance() {
            return false;
        }

        if maneuver.has_level_changes() != has_level_changes(&prev_edge.levels) {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process travel mode and travel types (unnamed pedestrian and bike)
        if maneuver.travel_mode() != prev_edge.travel_mode() {
            return false;
        }
        if maneuver.unnamed_walkway() != prev_edge.is_unnamed_walkway() {
            return false;
        }
        if maneuver.unnamed_cycleway() != prev_edge.is_unnamed_cycleway() {
            return false;
        }
        if maneuver.unnamed_mountain_bike_trail() != prev_edge.is_unnamed_mountain_bike_trail() {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process roundabouts
        if Self::are_roundabouts_processable(prev_edge.travel_mode()) {
            if maneuver.roundabout() && !prev_edge.roundabout {
                return false;
            }
            if prev_edge.roundabout && !maneuver.roundabout() {
                return false;
            }
            if maneuver.roundabout() && prev_edge.roundabout {
                return true;
            }
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process fork
        if self.is_fork(node_index, prev_edge, curr_edge)
            || self.is_pedestrian_fork(node_index, prev_edge, curr_edge)
        {
            maneuver.set_fork(true);
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process internal intersection
        // Cannot be the first edge in the trip
        if prev_edge.internal_intersection && !maneuver.internal_intersection() {
            return false;
        } else if !prev_edge.internal_intersection && maneuver.internal_intersection() {
            return false;
        } else if prev_edge.internal_intersection
            && !tp.is_first_node_index(node_index - 1)
            && maneuver.internal_intersection()
        {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process simple turn channel
        if prev_edge.is_turn_channel_use() && !maneuver.turn_channel() {
            return false;
        } else if !prev_edge.is_turn_channel_use() && maneuver.turn_channel() {
            return false;
        } else if prev_edge.is_turn_channel_use() && maneuver.turn_channel() {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process exit signs
        if maneuver.has_exit_sign() {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process ramps
        if maneuver.ramp() && !prev_edge.is_ramp_use() {
            return false;
        }
        if prev_edge.is_ramp_use() && !maneuver.ramp() {
            return false;
        }
        if maneuver.ramp() && prev_edge.is_ramp_use() {
            // Do not combine if ramp to ramp is not forward
            return curr_edge.is_forward(turn_degree);
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process ferries
        if maneuver.ferry() && !prev_edge.is_ferry_use() {
            return false;
        }
        if prev_edge.is_ferry_use() && !maneuver.ferry() {
            return false;
        }
        if maneuver.ferry() && prev_edge.is_ferry_use() {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process rail ferries
        if maneuver.rail_ferry() && !prev_edge.is_rail_ferry_use() {
            return false;
        }
        if prev_edge.is_rail_ferry_use() && !maneuver.rail_ferry() {
            return false;
        }
        if maneuver.rail_ferry() && prev_edge.is_rail_ferry_use() {
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process simple u-turns
        if turn_degree == 180 {
            // If drive on right then left u-turn
            if prev_edge.drive_on_right() {
                maneuver.set_type(ManeuverType::KUturnLeft);
            } else {
                maneuver.set_type(ManeuverType::KUturnRight);
            }
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process pencil point u-turns
        if self.is_left_pencil_point_uturn(node_index, prev_edge, curr_edge) {
            maneuver.set_type(ManeuverType::KUturnLeft);
            return false;
        }
        if self.is_right_pencil_point_uturn(node_index, prev_edge, curr_edge) {
            maneuver.set_type(ManeuverType::KUturnRight);
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Intersecting forward edge
        if self.is_intersecting_forward_edge(node_index, prev_edge, curr_edge) {
            maneuver.set_intersecting_forward_edge(true);
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Determine previous edge names and common base names
        let prev_edge_names =
            create_street_names(&tp.get_country_code(node_index), &prev_edge.name);
        let common_base_names = prev_edge_names.find_common_base_names(maneuver.street_names());

        /////////////////////////////////////////////////////////////////////////////
        // Process 'T' intersection
        if self.is_tee(
            node_index,
            prev_edge,
            curr_edge,
            !common_base_names.is_empty(),
        ) {
            maneuver.set_tee(true);
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process non-forward transition with intersecting traversable edge
        if !curr_edge.is_straightest(
            turn_degree,
            node.get_straightest_traversable_intersecting_edge_turn_degree(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                None,
            ),
        ) && !node.has_forward_traversable_intersecting_edge(
            prev_edge.end_heading,
            prev_edge.travel_mode(),
        ) && node.has_traversable_exclude_use_x_edge(prev_edge.travel_mode(), Use::KTrackUse)
        {
            return false;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process common base names
        if !common_base_names.is_empty() {
            maneuver.set_street_names(common_base_names);
            return true;
        }

        /////////////////////////////////////////////////////////////////////////////
        // Process unnamed edge
        if !maneuver.has_street_names()
            && prev_edge.is_unnamed()
            && self.include_unnamed_prev_edge(node_index, prev_edge, curr_edge)
        {
            return true;
        }

        false
    }

    pub fn include_unnamed_prev_edge(
        &self,
        node_index: i32,
        prev_edge: &Edge,
        curr_edge: &Edge,
    ) -> bool {
        let node = self.node(node_index);

        if !node.has_intersecting_edges() {
            return true;
        } else if curr_edge.is_straightest(
            get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading),
            node.get_straightest_intersecting_edge_turn_degree(prev_edge.end_heading),
        ) {
            return true;
        }

        false
    }

    pub fn determine_merge_to_relative_direction(
        node: &Node,
        prev_edge: &Edge,
    ) -> RelativeDirection {
        let mut xedge_counts = IntersectingEdgeCounts::default();
        node.calculate_right_left_intersecting_edge_counts(
            prev_edge.end_heading,
            prev_edge.travel_mode(),
            &mut xedge_counts,
        );
        if (xedge_counts.left > 0) && (xedge_counts.left_similar == 0) && (xedge_counts.right == 0)
        {
            // If intersecting edge to the left and not the right then merge to the left
            return RelativeDirection::KeepLeft;
        } else if (xedge_counts.right > 0)
            && (xedge_counts.right_similar == 0)
            && (xedge_counts.left == 0)
        {
            // If intersecting edge to the right and not the left then merge to the right
            return RelativeDirection::KeepRight;
        }
        // default to none
        RelativeDirection::None
    }

    pub fn is_merge_maneuver_type(
        &self,
        maneuver: &mut Maneuver,
        prev_edge: Option<&Edge>,
        curr_edge: Option<&Edge>,
    ) -> bool {
        let node = self.node(maneuver.begin_node_index() as i32);
        // Previous edge is ramp and current edge is not a ramp
        // Current edge is a highway OR
        // Current edge is a trunk or primary, oneway, forward turn degree, and
        // consistent name with intersecting edge
        if let Some(prev_edge) = prev_edge
            && prev_edge.is_ramp_use()
        {
            let curr_edge = curr_edge.expect("edge leaving maneuver begin node");
            if !curr_edge.is_ramp_use()
                && (curr_edge.is_highway()
                    || (((curr_edge.road_class == RoadClass::KTrunk as i32)
                        || (curr_edge.road_class == RoadClass::KPrimary as i32))
                        && curr_edge.is_oneway()
                        && curr_edge.is_forward(maneuver.turn_degree())
                        && node.has_intersecting_edge_curr_name_consistency()))
            {
                maneuver.set_merge_to_relative_direction(
                    Self::determine_merge_to_relative_direction(node, prev_edge),
                );
                return true;
            }
        }

        false
    }

    pub fn is_fork(&self, node_index: i32, prev_edge: &Edge, curr_edge: &Edge) -> bool {
        let node = self.node(node_index);
        let prev2curr_turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

        // Must have 1 or 2 intersecting edges
        if (node.intersecting_edge_size() < 1) || (node.intersecting_edge_size() > 2) {
            return false;
        }

        // If node is fork
        // and prev to curr edge is relative straight
        // and there is a relative straight intersecting edge
        if node.fork
            && curr_edge.is_wider_forward(prev2curr_turn_degree)
            && node.has_wider_forward_traversable_intersecting_edge(
                prev_edge.end_heading,
                curr_edge.travel_mode(),
            )
        {
            // If the above criteria is met then check the following criteria...

            // If node is a motorway junction
            // and current edge is not a service road class
            // and an intersecting edge is a service road class
            // then not a fork
            if node.is_motorway_junction()
                && (curr_edge.road_class != RoadClass::KServiceOther as i32)
                && node.has_specified_road_class_x_edge(RoadClass::KServiceOther)
            {
                return false;
            }

            let mut xedge_counts = IntersectingEdgeCounts::default();
            node.calculate_right_left_intersecting_edge_counts(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                &mut xedge_counts,
            );

            // if there is a similar traversable intersecting edge
            //   or there is a traversable intersecting edge and curr edge is link(ramp)
            //      and the straightest intersecting edge is not in the reversed direction
            //   or curr_edge is fork forward and xedge only has forward edge
            if ((xedge_counts.left_similar_traversable_outbound > 0)
                || (xedge_counts.right_similar_traversable_outbound > 0))
                || (((xedge_counts.left_traversable_outbound > 0)
                    || (xedge_counts.right_traversable_outbound > 0))
                    && curr_edge.is_ramp_use()
                    && !node.is_straightest_traversable_intersecting_edge_reversed(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                    ))
                || (curr_edge.is_fork_forward(prev2curr_turn_degree)
                    && node.has_only_forward_traversable_road_class_x_edges(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        prev_edge.road_class(),
                    ))
            {
                return true;
            }
        }
        // Possibly move some logic to data processing in the future
        // Verify that both previous and current edges are highways
        // and the path is in the forward direction
        // and there is an intersecting highway edge in the forward direction
        else if prev_edge.is_highway()
            && curr_edge.is_highway()
            && curr_edge.is_wider_forward(prev2curr_turn_degree)
            && node.has_wider_forward_traversable_highway_x_edge(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
            )
        {
            return true;
        }
        // Verify road class
        // and not turn channel, not ramp, not ferry, not rail ferry
        // and path is in forward direction
        // and only intersecting forward traversable edge
        else if (prev_edge.road_class >= curr_edge.road_class)
            && !prev_edge.is_ramp_use()
            && !prev_edge.is_turn_channel_use()
            && !prev_edge.is_ferry_use()
            && !prev_edge.is_rail_ferry_use()
            && !curr_edge.is_ramp_use()
            && !curr_edge.is_turn_channel_use()
            && !curr_edge.is_ferry_use()
            && !curr_edge.is_rail_ferry_use()
            && curr_edge.is_fork_forward(prev2curr_turn_degree)
            && node.has_only_forward_traversable_road_class_x_edges(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                prev_edge.road_class(),
            )
        {
            return true;
        }
        // Determine if road split is a fork
        else if curr_edge.is_fork_forward(prev2curr_turn_degree)
            && !prev_edge.is_ramp_use()
            && !prev_edge.is_turn_channel_use()
            && !prev_edge.is_ferry_use()
            && !prev_edge.is_rail_ferry_use()
            && !curr_edge.is_ramp_use()
            && !curr_edge.is_turn_channel_use()
            && !curr_edge.is_ferry_use()
            && !curr_edge.is_rail_ferry_use()
            && node.has_road_fork_traversable_intersecting_edge(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                (prev_edge.road_class == RoadClass::KServiceOther as i32)
                    || (curr_edge.road_class == RoadClass::KServiceOther as i32),
            )
        {
            return true;
        }
        // Determine if highway/ramp lane bifurcation
        else if node.intersecting_edge_size() == 1 {
            let xedge = node.get_intersecting_edge(0);

            // For now, includes lane bifurcation patterns like:
            // 2 lanes split into 1 lane left and 1 lane right
            // 3 lanes split into 2 lanes left and 2 lanes right
            // 4 lanes split into 2 lanes left and 2 lanes right
            // 5 lanes split into 3 lanes left and 3 lanes right
            // 6 lanes split into 3 lanes left and 3 lanes right
            // ...
            let has_lane_bifurcation = || -> bool {
                let trip_path = self.trip_path();
                let prev_lane_count = prev_edge.lane_count;
                let curr_lane_count = curr_edge.lane_count;

                // Going from N+1 lanes to N lanes. Is this really a highway bifurcation or
                // just a deceleration lane for an exit?
                if (curr_lane_count > 1)
                    && (prev_lane_count == curr_lane_count + 1)
                    && (xedge.r#use == Use::KRampUse as i32)
                {
                    // Determine if this lane split is a deceleration lane forking onto an exit.
                    let mut delta = 1;
                    let mut prev_at_delta = trip_path
                        .get_prev_edge_delta(node_index, delta)
                        .expect("edge entering node");
                    let orig_prev_at_delta_lane_count = prev_at_delta.lane_count;
                    let (min_deceleration_lane_length_km, max_deceleration_lane_length_km) =
                        get_deceleration_lane_length(prev_at_delta.default_speed);
                    let mut agg_lane_length_km = prev_at_delta.length_km;

                    // iterate backwards until:
                    // 1) the extra lane goes away, or
                    // 2) we've exceeded a reasonable length for a deceleration lane
                    loop {
                        delta += 1;
                        // None when we cannot walk backwards any further (e.g., we've hit the
                        // beginning of the route); then this is not a deceleration lane.
                        let Some(edge) = trip_path.get_prev_edge_delta(node_index, delta) else {
                            agg_lane_length_km = 0.0;
                            break;
                        };
                        prev_at_delta = edge;

                        // See if the extra lane goes away.
                        let prev_at_delta_lane_count = prev_at_delta.lane_count;
                        let extra_lane_goes_away =
                            prev_at_delta_lane_count < orig_prev_at_delta_lane_count;
                        if extra_lane_goes_away {
                            break;
                        }

                        // aggregate (possible deceleration lane) length.
                        agg_lane_length_km += prev_at_delta.length_km;

                        // if we've exceeded the standard length for a deceleration lane, we're
                        // done.
                        if agg_lane_length_km > max_deceleration_lane_length_km {
                            break;
                        }
                    }

                    // see if we're within tolerance of a standard deceleration lane length.
                    // if so, we consider this fork as preceded by a deceleration lane leading to
                    // a fork/exit and we do not consider this a lane bifurcation.
                    if (agg_lane_length_km < max_deceleration_lane_length_km)
                        && (agg_lane_length_km > min_deceleration_lane_length_km)
                    {
                        return false;
                    }
                }

                let post_split_min_count = prev_lane_count.div_ceil(2);
                let xedge_lane_count = xedge.lane_count;
                if (prev_lane_count == 2) && (curr_lane_count == 1) && (xedge_lane_count == 1) {
                    return true;
                } else if (prev_lane_count > 2)
                    && (curr_lane_count == post_split_min_count)
                    && (xedge_lane_count == post_split_min_count)
                {
                    return true;
                }

                false
            };

            if prev_edge.is_highway()
                && ((curr_edge.is_highway() && (xedge.r#use == Use::KRampUse as i32))
                    || (xedge.is_highway() && curr_edge.is_ramp_use()))
                && has_lane_bifurcation()
                && prev_edge.is_fork_forward(prev2curr_turn_degree)
                && prev_edge
                    .is_fork_forward(get_turn_degree(prev_edge.end_heading, xedge.begin_heading))
            {
                return true;
            }
        }

        false
    }

    pub fn is_pedestrian_fork(&self, node_index: i32, prev_edge: &Edge, curr_edge: &Edge) -> bool {
        let is_relative_straight =
            |turn_degree: u32| -> bool { (turn_degree > 315) || (turn_degree < 45) };
        let node = self.node(node_index);
        let path_turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);
        let is_pedestrian_travel_mode = (prev_edge.travel_mode() == TravelMode::KPedestrian)
            && (curr_edge.travel_mode() == TravelMode::KPedestrian);

        // Must be pedestrian travel mode
        // and the path turn degree is relative straight
        // and less than 3 intersecting edges
        if is_pedestrian_travel_mode
            && is_relative_straight(path_turn_degree)
            && (node.intersecting_edge_size() < 3)
        {
            // If the above criteria is met then check the following criteria...
            let mut xedge_counts = IntersectingEdgeCounts::default();
            node.calculate_right_left_intersecting_edge_counts(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                &mut xedge_counts,
            );

            let mut xedge_use: Option<i32> = None;
            let straightest_traversable_xedge_turn_degree = node
                .get_straightest_traversable_intersecting_edge_turn_degree(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    Some(&mut xedge_use),
                );

            // This is needed to ensure we don't consider footways and crosswalks as
            // different uses for determining pedestrian forks
            let is_current_and_intersecting_edge_of_similar_use = xedge_use.is_some_and(|u| {
                curr_edge.r#use == u
                    || (curr_edge.is_footway_use()
                        && (u == Use::KPedestrianCrossingUse as i32
                            || u == Use::KFootwayUse as i32))
            });

            // if there is a similar traversable intersecting edge
            //    or there is a relative straight traversable intersecting edge
            //    and the current edge use has to be the same as the intersecting edge use
            // or the previous edge is a roundabout and the current edge is not a roundabout
            // then we have a pedestrian fork
            if ((((xedge_counts.left_similar_traversable_outbound > 0)
                || (xedge_counts.right_similar_traversable_outbound > 0))
                || is_relative_straight(straightest_traversable_xedge_turn_degree))
                && is_current_and_intersecting_edge_of_similar_use)
                || (prev_edge.roundabout && !curr_edge.roundabout)
            {
                return true;
            }
        }

        false
    }

    pub fn is_tee(
        &self,
        node_index: i32,
        prev_edge: &Edge,
        curr_edge: &Edge,
        prev_edge_has_common_base_name: bool,
    ) -> bool {
        let node = self.node(node_index);
        // Verify only one intersecting edge
        if node.intersecting_edge_size() == 1 {
            // Assign turn type
            let turn_type = TurnType::from_degree(get_turn_degree(
                prev_edge.end_heading,
                curr_edge.begin_heading,
            ));
            // Assign intersecting turn type
            let xturn_type = TurnType::from_degree(get_turn_degree(
                prev_edge.end_heading,
                node.intersecting_edge[0].begin_heading,
            ));

            // Intersecting edge must be traversable
            if !node
                .get_intersecting_edge(0)
                .is_traversable(prev_edge.travel_mode())
            {
                return false;
            }

            if prev_edge_has_common_base_name
                && !node.has_traversable_exclude_use_x_edge(prev_edge.travel_mode(), Use::KTrackUse)
            {
                return false;
            }

            // Determine if 'T' intersection
            if (turn_type == TurnType::Right) && (xturn_type == TurnType::Left) {
                return true;
            } else if (turn_type == TurnType::Left) && (xturn_type == TurnType::Right) {
                return true;
            }
        }
        false
    }

    pub fn is_left_pencil_point_uturn(
        &self,
        node_index: i32,
        prev_edge: &Edge,
        curr_edge: &Edge,
    ) -> bool {
        let turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

        // If drive on right
        // and the the turn is a sharp left (179 < turn < 226)
        // and oneway edges
        if curr_edge.drive_on_right()
            && (turn_degree > 179)
            && (turn_degree < 226)
            && prev_edge.is_oneway()
            && curr_edge.is_oneway()
        {
            // If the above criteria is met then check the following criteria...
            let mut xedge_counts = IntersectingEdgeCounts::default();
            let node = self.node(node_index);
            node.calculate_right_left_intersecting_edge_counts(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                &mut xedge_counts,
            );

            let country_code = self.trip_path().get_country_code(node_index);
            let prev_edge_names = create_street_names(&country_code, &prev_edge.name);
            let curr_edge_names = create_street_names(&country_code, &curr_edge.name);

            // Process common base names
            let common_base_names = prev_edge_names.find_common_base_names(&curr_edge_names);

            // If no intersecting traversable left road exists
            // and the from and to edges have a common base name
            // then it is a left pencil point u-turn
            if (xedge_counts.left_traversable_outbound == 0) && !common_base_names.is_empty() {
                return true;
            }
        }

        false
    }

    pub fn is_right_pencil_point_uturn(
        &self,
        node_index: i32,
        prev_edge: &Edge,
        curr_edge: &Edge,
    ) -> bool {
        let turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

        // If drive on left
        // and the turn is a sharp right (134 < turn < 181)
        // and oneway edges
        if curr_edge.drive_on_right()
            && (turn_degree > 134)
            && (turn_degree < 181)
            && prev_edge.is_oneway()
            && curr_edge.is_oneway()
        {
            // If the above criteria is met then check the following criteria...
            let mut xedge_counts = IntersectingEdgeCounts::default();
            let node = self.node(node_index);
            node.calculate_right_left_intersecting_edge_counts(
                prev_edge.end_heading,
                prev_edge.travel_mode(),
                &mut xedge_counts,
            );

            let country_code = self.trip_path().get_country_code(node_index);
            let prev_edge_names = create_street_names(&country_code, &prev_edge.name);
            let curr_edge_names = create_street_names(&country_code, &curr_edge.name);

            // Process common base names
            let common_base_names = prev_edge_names.find_common_base_names(&curr_edge_names);

            // If no intersecting traversable right road exists
            // and the from and to edges have a common base name
            // then it is a right pencil point u-turn
            if (xedge_counts.right_traversable_outbound == 0) && !common_base_names.is_empty() {
                return true;
            }
        }

        false
    }

    pub fn is_intersecting_forward_edge(
        &self,
        node_index: i32,
        prev_edge: &Edge,
        curr_edge: &Edge,
    ) -> bool {
        let node = self.node(node_index);
        let turn_degree = get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

        if node.has_intersecting_edges()
            && !node.is_motorway_junction()
            && !node.fork
            && !(curr_edge.is_highway() && prev_edge.is_highway())
        {
            // if path edge is not forward
            // and forward intersecting edge exists
            // then return true
            if !curr_edge.is_forward(turn_degree)
                && node.has_forward_traversable_exclude_use_x_edge(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    Use::KTrackUse,
                )
            {
                return true;
            }
            // if path edge is forward
            // and forward traversable significant road class intersecting edge exists
            // and path edge is not the straightest
            // then return true
            else if curr_edge.is_forward(turn_degree)
                && node.has_forward_traversable_significant_road_class_x_edge(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    prev_edge.road_class(),
                )
                && !curr_edge.is_straightest(
                    turn_degree,
                    node.get_straightest_traversable_intersecting_edge_turn_degree(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        None,
                    ),
                )
            {
                return true;
            }
        }

        false
    }

    /// `DetermineRelativeDirection(Maneuver&)`
    pub fn determine_relative_direction_maneuver(&self, maneuver: &mut Maneuver) {
        let begin_node_index = maneuver.begin_node_index() as i32;
        let prev_edge = self
            .prev_edge(begin_node_index)
            .expect("edge entering node");
        let curr_edge = self.curr_edge(begin_node_index);

        let mut xedge_counts = IntersectingEdgeCounts::default();
        let node = self.node(begin_node_index);
        node.calculate_right_left_intersecting_edge_counts(
            prev_edge.end_heading,
            prev_edge.travel_mode(),
            &mut xedge_counts,
        );

        let relative_direction = Self::determine_relative_direction(maneuver.turn_degree());
        maneuver.set_begin_relative_direction(relative_direction);

        let curr_is_straightest = || {
            curr_edge.expect("edge leaving node").is_straightest(
                maneuver.turn_degree(),
                node.get_straightest_traversable_intersecting_edge_turn_degree(
                    prev_edge.end_heading,
                    prev_edge.travel_mode(),
                    None,
                ),
            )
        };

        // Adjust keep straight, if needed
        if relative_direction == RelativeDirection::KeepStraight {
            if (xedge_counts.right_similar_traversable_outbound == 0)
                && (xedge_counts.left_similar_traversable_outbound > 0)
            {
                maneuver.set_begin_relative_direction(RelativeDirection::KeepRight);
            } else if (xedge_counts.right_similar_traversable_outbound > 0)
                && (xedge_counts.left_similar_traversable_outbound == 0)
            {
                maneuver.set_begin_relative_direction(RelativeDirection::KeepLeft);
            } else if (xedge_counts.left_similar_traversable_outbound == 0)
                && (xedge_counts.left_traversable_outbound > 0)
                && (xedge_counts.right_traversable_outbound == 0)
            {
                if !curr_is_straightest()
                    || (maneuver.turn_channel()
                        && (TurnType::from_degree(maneuver.turn_degree()) != TurnType::Straight))
                    || maneuver.fork()
                {
                    maneuver.set_begin_relative_direction(RelativeDirection::KeepRight);
                }
            } else if (xedge_counts.right_similar_traversable_outbound == 0)
                && (xedge_counts.right_traversable_outbound > 0)
                && (xedge_counts.left_traversable_outbound == 0)
                && (!curr_is_straightest()
                    || (maneuver.turn_channel()
                        && (TurnType::from_degree(maneuver.turn_degree()) != TurnType::Straight))
                    || maneuver.fork())
            {
                maneuver.set_begin_relative_direction(RelativeDirection::KeepLeft);
            }
        } else if (relative_direction == RelativeDirection::Left)
            && (TurnType::from_degree(maneuver.turn_degree()) == TurnType::SlightLeft)
            && node.has_specified_turn_x_edge(
                TurnType::Left,
                prev_edge.end_heading,
                maneuver.travel_mode(),
            )
        {
            maneuver.set_begin_relative_direction(RelativeDirection::KeepLeft);
        } else if (relative_direction == RelativeDirection::Right)
            && (TurnType::from_degree(maneuver.turn_degree()) == TurnType::SlightRight)
            && node.has_specified_turn_x_edge(
                TurnType::Right,
                prev_edge.end_heading,
                maneuver.travel_mode(),
            )
        {
            maneuver.set_begin_relative_direction(RelativeDirection::KeepRight);
        }
    }

    /// `DetermineRelativeDirection(uint32_t turn_degree)`
    pub fn determine_relative_direction(turn_degree: u32) -> RelativeDirection {
        if (turn_degree > 329) || (turn_degree < 31) {
            RelativeDirection::KeepStraight
        } else if (turn_degree > 30) && (turn_degree < 160) {
            RelativeDirection::Right
        } else if (turn_degree > 159) && (turn_degree < 201) {
            RelativeDirection::Reverse
        } else if (turn_degree > 200) && (turn_degree < 330) {
            RelativeDirection::Left
        } else {
            RelativeDirection::None
        }
    }

    fn prev_prev_2prev_relative_direction(&self, node_index: i32) -> (RelativeDirection, &Edge) {
        let tp = self.trip_path();
        let prev_edge = tp.get_prev_edge(node_index).expect("edge entering node");
        let prev_prev_edge = tp.get_prev_edge_delta(node_index, 2);
        let prev_prev_2prev_turn_degree = prev_prev_edge.map_or(0, |e| {
            get_turn_degree(e.end_heading, prev_edge.begin_heading)
        });
        (
            Self::determine_relative_direction(prev_prev_2prev_turn_degree),
            prev_edge,
        )
    }

    pub fn usable_internal_intersection_name(&self, maneuver: &Maneuver, node_index: i32) -> bool {
        let (relative_direction, prev_edge) = self.prev_prev_2prev_relative_direction(node_index);

        // Criteria for usable internal intersection name:
        // The maneuver is an internal intersection
        // Left turn for right side of the street driving
        // Right turn for left side of the street driving
        maneuver.internal_intersection()
            && ((prev_edge.drive_on_right() && (relative_direction == RelativeDirection::Left))
                || (!prev_edge.drive_on_right()
                    && (relative_direction == RelativeDirection::Right)))
    }

    pub fn update_internal_turn_count(&self, maneuver: &mut Maneuver, node_index: i32) {
        let (relative_direction, _) = self.prev_prev_2prev_relative_direction(node_index);

        if relative_direction == RelativeDirection::Right {
            maneuver.set_internal_right_turn_count(maneuver.internal_right_turn_count() + 1);
        }
        if relative_direction == RelativeDirection::Left {
            maneuver.set_internal_left_turn_count(maneuver.internal_left_turn_count() + 1);
        }
    }

    /// The speed for the specified travel mode; `edge_speed` is used for driving.
    pub fn get_speed(travel_mode: TravelMode, edge_speed: f32) -> f32 {
        if travel_mode == TravelMode::KPedestrian {
            5.1
        } else if travel_mode == TravelMode::KBicycle {
            20.0
        } else {
            edge_speed
        }
    }

    /// True if the current turn channel maneuver is able to be combined with the next maneuver.
    pub fn is_turn_channel_maneuver_combinable(
        &self,
        maneuvers: &[Maneuver],
        prev_man: usize,
        curr_man: usize,
        next_man: usize,
        start_man: bool,
    ) -> bool {
        let prev = &maneuvers[prev_man];
        let curr = &maneuvers[curr_man];
        let next = &maneuvers[next_man];

        // Current maneuver must be a turn channel and not equal to the next maneuver
        if curr.turn_channel() && (curr_man != next_man) && !next.is_destination_type() {
            let new_turn_degree = if start_man {
                // Determine turn degree current maneuver and next maneuver
                get_turn_degree(curr.end_heading(), next.begin_heading())
            } else {
                // Determine turn degree based on previous maneuver and next maneuver
                get_turn_degree(prev.end_heading(), next.begin_heading())
            };

            let new_turn_type = TurnType::from_degree(new_turn_degree);

            let turn_channel_end_node_index = curr.end_node_index() as i32;
            let node = self.node(turn_channel_end_node_index);
            let prev_edge = self.prev_edge(turn_channel_end_node_index);
            let curr_edge = self.curr_edge(turn_channel_end_node_index);

            // Validate node and edges
            let (Some(prev_edge), Some(curr_edge)) = (prev_edge, curr_edge) else {
                return false;
            };
            // Calculate this value in case next maneuver turn degree is modified
            // because of internal intersection collapsing
            let post_turn_channel_turn_degree =
                get_turn_degree(prev_edge.end_heading, curr_edge.begin_heading);

            let is_within_turn_channel_range = |turn_degree: u32| -> bool {
                (turn_degree >= K_TURN_CHANNEL_TURN_DEGREE_LOWER_BOUND)
                    || (turn_degree <= K_TURN_CHANNEL_TURN_DEGREE_UPPER_BOUND)
            };

            // Turn channel cannot exceed kMaxTurnChannelLength (200m)
            // and turn channel cannot have forward traversable intersecting edge
            // and (the post turn channel degree is somewhat straight or the turn channel is short)
            let common_turn_channel_criteria = (curr.length(KM)
                <= (K_MAX_TURN_CHANNEL_LENGTH * K_KM_PER_METER))
                && !node.has_forward_traversable_intersecting_edge(
                    curr.end_heading(),
                    curr.travel_mode(),
                )
                && (is_within_turn_channel_range(post_turn_channel_turn_degree)
                    || (curr.length(KM) < K_SHORT_TURN_CHANNEL_THRESHOLD));

            // Verify common turn channel criteria
            if !common_turn_channel_criteria {
                return false;
            }

            // Process simple right turn channel
            // Combineable if begin of turn channel is relative right
            // and next maneuver is not relative left direction
            // and final turn type is right or straight (not left)
            if ((curr.begin_relative_direction() == RelativeDirection::KeepRight)
                || (curr.begin_relative_direction() == RelativeDirection::Right))
                && (next.begin_relative_direction() != RelativeDirection::Left)
                && ((new_turn_type == TurnType::SlightRight)
                    || (new_turn_type == TurnType::Right)
                    || (new_turn_type == TurnType::SharpRight)
                    || (new_turn_type == TurnType::Reverse)
                    || (new_turn_type == TurnType::Straight))
            {
                return true;
            }

            // Process simple left turn channel
            // Combineable if begin of turn channel is relative left
            // and next maneuver is not relative right direction
            // and final turn type is left or straight (not right)
            if ((curr.begin_relative_direction() == RelativeDirection::KeepLeft)
                || (curr.begin_relative_direction() == RelativeDirection::Left))
                && (next.begin_relative_direction() != RelativeDirection::Right)
                && ((new_turn_type == TurnType::SlightLeft)
                    || (new_turn_type == TurnType::Left)
                    || (new_turn_type == TurnType::SharpLeft)
                    || (new_turn_type == TurnType::Reverse)
                    || (new_turn_type == TurnType::Straight))
            {
                return true;
            }

            // Process simple straight "turn channel"
            if (curr.begin_relative_direction() == RelativeDirection::KeepStraight)
                && (new_turn_type == TurnType::Straight)
            {
                return true;
            }
        }
        false
    }

    /// True if the current and next ramp maneuvers are able to be combined.
    pub fn are_ramp_maneuvers_combinable(
        &self,
        maneuvers: &[Maneuver],
        curr_man: usize,
        next_man: usize,
    ) -> bool {
        let curr = &maneuvers[curr_man];
        let next = &maneuvers[next_man];
        if curr.ramp()
            && next.ramp()
            && !next.fork()
            && !curr.internal_intersection()
            && !next.internal_intersection()
        {
            let node = self.node(next.begin_node_index() as i32);
            if !node.has_traversable_outbound_intersecting_edge(next.travel_mode())
                || node.is_straightest_traversable_intersecting_edge_reversed(
                    curr.end_heading(),
                    next.travel_mode(),
                )
                || (next.r#type() == ManeuverType::KRampStraight)
            {
                return true;
            }
        }
        false
    }

    /// True if the next maneuver is obvious and can be combined with the current maneuver.
    pub fn is_next_maneuver_obvious(
        &self,
        maneuvers: &[Maneuver],
        curr_man: usize,
        next_man: usize,
    ) -> bool {
        let curr = &maneuvers[curr_man];
        let next = &maneuvers[next_man];
        // The next maneuver must be a continue maneuver
        if next.r#type() == ManeuverType::KContinue {
            // Get the node between the the current and next maneuver
            let node = self.node(next.begin_node_index() as i32);

            // Return true if there are no traversable intersecting edges
            if !node.has_traversable_intersecting_edge(next.travel_mode()) {
                return true;
            }

            // Return false if the maneuver has an exit number
            if next.has_exit_number_sign() {
                return false;
            }

            // Process ramp forks
            if curr.ramp() && curr.fork() && !curr.contains_obvious_maneuver() {
                // Obvious if Keep straight and continue
                if curr.r#type() == ManeuverType::KStayStraight {
                    return true;
                }
                let mut xedge_counts = IntersectingEdgeCounts::default();
                node.calculate_right_left_intersecting_edge_counts(
                    curr.end_heading(),
                    curr.travel_mode(),
                    &mut xedge_counts,
                );

                // Obvious if left fork and no left edges at intersection
                if (curr.r#type() == ManeuverType::KStayLeft) && (xedge_counts.left == 0) {
                    return true;
                }

                // Obvious if right fork and no right edges at intersection
                if (curr.r#type() == ManeuverType::KStayRight) && (xedge_counts.right == 0) {
                    return true;
                }
                return false;
            }

            // Return true if a short continue maneuver
            // and the following maneuver is not a continue
            if next.length(KM) < K_SHORT_CONTINUE_THRESHOLD
                && maneuvers
                    .get(next_man + 1)
                    .is_some_and(|m| m.r#type() != ManeuverType::KContinue)
            {
                return true;
            }

            // Return false at motorway junction
            if node.r#type() == NodeType::KMotorwayJunction {
                return false;
            }

            // Return true if not a non-backward traversable same name intersecting edge
            if !node.has_non_backward_traversable_same_name_ramp_intersecting_edge(
                curr.end_heading(),
                next.travel_mode(),
            ) {
                return true;
            }
        }
        false
    }

    /// True if roundabouts are processable for the specified travel mode.
    pub fn are_roundabouts_processable(travel_mode: TravelMode) -> bool {
        (travel_mode == TravelMode::KDrive) || (travel_mode == TravelMode::KBicycle)
    }

    /// Review each roundabout and if appropriate - set the roundabout name and roundabout exit
    /// name. The roundabout name shall be a non-route number street name that does not exist on
    /// the incoming and outgoing steps.
    pub fn process_roundabouts(&self, maneuvers: &mut Vec<Maneuver>) {
        // Set previous maneuver
        let mut prev_man = 0usize;

        // Set current maneuver
        let mut curr_man = 0usize;
        let mut next_man = 0usize;
        if next_man < maneuvers.len() {
            next_man += 1;
            curr_man = next_man;
        }

        // Set next maneuver
        if next_man < maneuvers.len() {
            next_man += 1;
        }

        // Walk the maneuvers to find roundabout maneuvers
        while next_man < maneuvers.len() {
            // Process roundabout maneuvers
            if maneuvers[curr_man].roundabout() {
                let (left, right) = maneuvers.split_at_mut(curr_man);
                let prev = &left[prev_man];
                let (middle, rest) = right.split_at_mut(1);
                let curr = &mut middle[0];
                let next = &rest[next_man - curr_man - 1];

                // Get the non route numbers for the roundabout
                let non_route_numbers = curr.street_names().get_non_route_numbers();

                // Clear out the current street name values
                curr.clear_street_names();
                curr.clear_begin_street_names();

                if !non_route_numbers.is_empty() {
                    // Determine if there are street name matches between incoming and outgoing
                    // names
                    let prev_common_base_names =
                        non_route_numbers.find_common_base_names(prev.street_names());
                    let next_common_base_names =
                        non_route_numbers.find_common_base_names(next.street_names());
                    // Use roundabout name if did not match incoming and outgoing names
                    if prev_common_base_names.is_empty() && next_common_base_names.is_empty() {
                        // Set roundabout name
                        curr.set_street_names(non_route_numbers);
                    }
                }

                // Process roundabout exit names and signs
                if next.r#type() == ManeuverType::KRoundaboutExit {
                    if next.has_begin_street_names() {
                        if next.contains_obvious_maneuver() {
                            // If the next_man contains an obvious maneuver
                            // then use the begin street names as the street names
                            curr.set_roundabout_exit_street_names(
                                next.begin_street_names().clone_names(),
                            );
                        } else {
                            curr.set_roundabout_exit_begin_street_names(
                                next.begin_street_names().clone_names(),
                            );
                            curr.set_roundabout_exit_street_names(
                                next.street_names().clone_names(),
                            );
                        }
                    } else {
                        curr.set_roundabout_exit_street_names(next.street_names().clone_names());
                    }
                    if next.has_signs() {
                        *curr.mutable_roundabout_exit_signs() = next.signs().clone();
                    }

                    // Suppress roundabout exit maneuver if user requested
                    if !roundabout_exits(self.options) {
                        // Mark that the maneuver has a combined enter and exit roundabout
                        // instruction
                        curr.set_has_combined_enter_exit_roundabout(true);

                        // Set the roundabout length
                        curr.set_roundabout_length(curr.length(KM));

                        // Set the roundabout exit length
                        curr.set_roundabout_exit_length(next.length(KM));

                        // Store the next maneuver's begin heading. This can be used to
                        // calculate correct turn angles when exit roundabout maneuver is
                        // suppressed
                        curr.set_roundabout_exit_begin_heading(next.begin_heading());

                        // Store the next maneuver's turn degree and exit shape index. This is
                        // where we store the turn angles when exit roundabout maneuver is
                        // suppressed
                        curr.set_roundabout_exit_turn_degree(next.turn_degree());
                        curr.set_roundabout_exit_shape_index(curr.end_shape_index());

                        // Set the traversable_outbound_intersecting_edge booleans
                        curr.set_has_left_traversable_outbound_intersecting_edge(
                            next.has_left_traversable_outbound_intersecting_edge(),
                        );
                        curr.set_has_right_traversable_outbound_intersecting_edge(
                            next.has_right_traversable_outbound_intersecting_edge(),
                        );

                        next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                    }
                }
            }

            // on to the next maneuver...
            prev_man = curr_man;
            curr_man = next_man;
            next_man += 1;
        }
    }

    /// Iterate through the maneuvers and set the 'to stay on' attribute as needed.
    pub fn set_to_stay_on_attribute(&self, maneuvers: &mut [Maneuver]) {
        // Set previous maneuver
        let mut prev_man = 0usize;

        // Set current maneuver
        let mut curr_man = 0usize;
        let mut next_man = 0usize;
        if next_man < maneuvers.len() {
            next_man += 1;
            curr_man = next_man;
        }

        // Set next maneuver
        if next_man < maneuvers.len() {
            next_man += 1;
        }

        // Walk the maneuvers to find 'to stay on' maneuvers
        while next_man < maneuvers.len() {
            let prev = &maneuvers[prev_man];
            let curr = &maneuvers[curr_man];
            let next = &maneuvers[next_man];
            let to_stay_on = match curr.r#type() {
                ManeuverType::KSlightRight
                | ManeuverType::KSlightLeft
                | ManeuverType::KRight
                | ManeuverType::KSharpRight
                | ManeuverType::KSharpLeft
                | ManeuverType::KLeft => {
                    !curr.has_begin_street_names() && curr.has_similar_names(Some(prev), true)
                }
                ManeuverType::KStayStraight
                | ManeuverType::KStayRight
                | ManeuverType::KStayLeft => {
                    curr.has_similar_names(Some(prev), true)
                        && (!curr.ramp() || curr.has_similar_names(Some(next), true))
                }
                ManeuverType::KUturnRight | ManeuverType::KUturnLeft => {
                    curr.has_same_names(Some(prev), true)
                }
                _ => false,
            };
            if to_stay_on {
                maneuvers[curr_man].set_to_stay_on(true);
            }
            // on to the next maneuver...
            prev_man = curr_man;
            curr_man = next_man;
            next_man += 1;
        }
    }

    /// Enhance a signless interchange maneuver by adding the subsequent street name as a branch
    /// name.
    pub fn enhance_signless_interchnages(&self, maneuvers: &mut [Maneuver]) {
        let mut prev_man = 0usize;
        let mut curr_man = 0usize;
        let mut next_man = 0usize;

        if next_man < maneuvers.len() {
            next_man += 1;
        }

        // Walk the maneuvers to find signless interchange maneuvers to enhance
        while next_man < maneuvers.len() {
            let prev = &maneuvers[prev_man];
            let curr = &maneuvers[curr_man];
            let next = &maneuvers[next_man];

            // If the current maneuver is a ramp OR nameless fork and does not have any signage
            // and the previous maneuver is not a ramp or fork
            // and the next maneuver is a 'Merge maneuver'
            // then add the first street name from the next maneuver
            // to the current maneuver branch sign list
            if (curr.ramp() || (curr.fork() && !curr.has_street_names()))
                && !curr.has_exit_sign()
                && !(prev.ramp() || prev.fork())
                && next.is_merge_type()
                && next.has_street_names()
            {
                let front = next
                    .street_names()
                    .front()
                    .expect("next maneuver has street names");
                let sign = Sign::new(
                    front.value(),
                    front.is_route_number(),
                    front.pronunciation().cloned(),
                );
                maneuvers[curr_man]
                    .mutable_signs()
                    .mutable_exit_branch_list()
                    .push(sign);
            }

            // on to the next maneuver...
            prev_man = curr_man;
            curr_man = next_man;
            next_man += 1;
        }
    }

    /// The expected turn lane direction for the maneuver and the turn lanes available at the
    /// intersection.
    pub fn get_expected_turn_lane_direction(
        turn_lane_edge: Option<&Edge>,
        maneuver: &Maneuver,
    ) -> u16 {
        let Some(edge) = turn_lane_edge else {
            return K_TURN_LANE_NONE;
        };
        match maneuver.r#type() {
            ManeuverType::KUturnLeft => {
                if edge.has_turn_lane(K_TURN_LANE_REVERSE) {
                    return K_TURN_LANE_REVERSE;
                } else if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                }
            }
            ManeuverType::KSharpLeft => {
                if edge.has_turn_lane(K_TURN_LANE_SHARP_LEFT) {
                    return K_TURN_LANE_SHARP_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                }
            }
            ManeuverType::KLeft => {
                if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_SLIGHT_LEFT)
                    && (maneuver.turn_degree() > 270)
                {
                    return K_TURN_LANE_SLIGHT_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_SHARP_LEFT)
                    && (maneuver.turn_degree() < 270)
                {
                    return K_TURN_LANE_SHARP_LEFT;
                }
            }
            ManeuverType::KSlightLeft | ManeuverType::KExitLeft => {
                if edge.has_turn_lane(K_TURN_LANE_SLIGHT_LEFT) {
                    return K_TURN_LANE_SLIGHT_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                }
            }
            ManeuverType::KRampLeft => {
                if (maneuver.begin_relative_direction() == RelativeDirection::Left)
                    && edge.has_turn_lane(K_TURN_LANE_LEFT)
                {
                    return K_TURN_LANE_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_SLIGHT_LEFT) {
                    return K_TURN_LANE_SLIGHT_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                }
            }
            ManeuverType::KStayLeft => {
                if edge.has_turn_lane(K_TURN_LANE_SLIGHT_LEFT) {
                    return K_TURN_LANE_SLIGHT_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_LEFT) {
                    return K_TURN_LANE_LEFT;
                } else if edge.has_turn_lane(K_TURN_LANE_THROUGH)
                    && (edge.has_turn_lane(K_TURN_LANE_RIGHT)
                        || edge.has_turn_lane(K_TURN_LANE_SLIGHT_RIGHT))
                {
                    return K_TURN_LANE_THROUGH;
                }
            }
            ManeuverType::KBecomes
            | ManeuverType::KContinue
            | ManeuverType::KRampStraight
            | ManeuverType::KStayStraight => return K_TURN_LANE_THROUGH,
            ManeuverType::KStayRight => {
                if edge.has_turn_lane(K_TURN_LANE_SLIGHT_RIGHT) {
                    return K_TURN_LANE_SLIGHT_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_THROUGH)
                    && (edge.has_turn_lane(K_TURN_LANE_LEFT)
                        || edge.has_turn_lane(K_TURN_LANE_SLIGHT_LEFT))
                {
                    return K_TURN_LANE_THROUGH;
                }
            }
            ManeuverType::KSlightRight | ManeuverType::KExitRight => {
                if edge.has_turn_lane(K_TURN_LANE_SLIGHT_RIGHT) {
                    return K_TURN_LANE_SLIGHT_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                }
            }
            ManeuverType::KRampRight => {
                if (maneuver.begin_relative_direction() == RelativeDirection::Right)
                    && edge.has_turn_lane(K_TURN_LANE_RIGHT)
                {
                    return K_TURN_LANE_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_SLIGHT_RIGHT) {
                    return K_TURN_LANE_SLIGHT_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                }
            }
            ManeuverType::KRight => {
                if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_SLIGHT_RIGHT)
                    && (maneuver.turn_degree() < 90)
                {
                    return K_TURN_LANE_SLIGHT_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_SHARP_RIGHT)
                    && (maneuver.turn_degree() > 90)
                {
                    return K_TURN_LANE_SHARP_RIGHT;
                }
            }
            ManeuverType::KSharpRight => {
                if edge.has_turn_lane(K_TURN_LANE_SHARP_RIGHT) {
                    return K_TURN_LANE_SHARP_RIGHT;
                } else if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                }
            }
            ManeuverType::KUturnRight => {
                if edge.has_turn_lane(K_TURN_LANE_REVERSE) {
                    return K_TURN_LANE_REVERSE;
                } else if edge.has_turn_lane(K_TURN_LANE_RIGHT) {
                    return K_TURN_LANE_RIGHT;
                }
            }
            _ => return K_TURN_LANE_NONE,
        }
        K_TURN_LANE_NONE
    }

    /// Process the turn lanes at the maneuver point as well as within the maneuver. Activate the
    /// turn lane that matches the path traversal.
    pub fn process_turn_lanes(&mut self, maneuvers: &[Maneuver]) {
        let len = maneuvers.len();
        let mut prev_man = 0usize;
        let mut curr_man = 0usize;
        let mut next_man = 0usize;

        // Set current maneuver
        if next_man < len {
            next_man += 1;
            curr_man = next_man;
        }

        // Set next maneuver
        if next_man < len {
            next_man += 1;
        }

        // Walk the maneuvers to activate turn lanes
        while curr_man < len {
            let prev = &maneuvers[prev_man];
            let curr = &maneuvers[curr_man];
            // Past the last maneuver C++ reads the list's end sentinel here. Only the destination
            // maneuver is last; it expects no turn lane direction, so no lane is activated and
            // the value is never used.
            let next_type = maneuvers
                .get(next_man)
                .map_or(ManeuverType::KNone, Maneuver::r#type);

            // Only process driving maneuvers
            if curr.travel_mode() == TravelMode::KDrive {
                let tp = self.trip_path_mut();

                // Walk maneuvers by node (prev_edge of node has the turn lane info)
                // Assign turn lane at transition point
                let prev_edge = tp.get_prev_edge_mut(curr.begin_node_index() as i32);

                // Keep track of the remaining step distance in kilometers
                let mut remaining_step_distance = 0.0f32;

                if let Some(prev_edge) = prev_edge {
                    if prev_edge.turn_lanes_size() > 0 {
                        // If not a short fork then process for turn lanes
                        if !((curr.length(KM) < K_SHORT_FORK_THRESHOLD)
                            && matches!(
                                curr.r#type(),
                                ManeuverType::KStayLeft
                                    | ManeuverType::KStayRight
                                    | ManeuverType::KStayStraight
                            ))
                        {
                            let direction =
                                Self::get_expected_turn_lane_direction(Some(&*prev_edge), curr);
                            prev_edge.activate_turn_lanes(
                                direction,
                                curr.length(KM),
                                curr.r#type(),
                                next_type,
                            );
                        }
                    }
                    // Add the prev_edge length as we skip it in the loop below
                    remaining_step_distance += prev_edge.length_km;
                }

                // Track whether there is an intermediate traversable intersecting edge in the
                // same direction as the next maneuver
                let mut has_directional_intersecting_edge = false;

                // Assign turn lanes within step, walking backwards from end to begin node
                let mut index = prev.end_node_index().wrapping_sub(1);
                while index > prev.begin_node_index() {
                    let node_index = index as i32;
                    let tp = self.trip_path_mut();
                    if tp.get_prev_edge(node_index).is_some() {
                        // If we haven't found an intersecting edge yet, check if any exist
                        if !has_directional_intersecting_edge {
                            let prev_edge = tp.get_prev_edge(node_index).expect("checked above");
                            let mut xedge_counts = IntersectingEdgeCounts::default();
                            tp.get_enhanced_node(node_index)
                                .calculate_right_left_intersecting_edge_counts(
                                    prev_edge.end_heading,
                                    prev_edge.travel_mode(),
                                    &mut xedge_counts,
                                );
                            if xedge_counts.right_traversable_outbound > 0 && curr.is_right_type() {
                                has_directional_intersecting_edge = true;
                            } else if xedge_counts.left_traversable_outbound > 0
                                && curr.is_left_type()
                            {
                                has_directional_intersecting_edge = true;
                            }
                        }

                        let prev_edge = tp.get_prev_edge_mut(node_index).expect("checked above");

                        // Activate lanes on intermediate edges:
                        // - if remaining step distance is short
                        // - and there are no intermediate traversable intersecting edges
                        // - and there are lanes matching the next maneuver direction
                        // - then activate the lanes matching maneuver direction
                        // - else activate one or all through lanes
                        if prev_edge.turn_lanes_size() > 0 {
                            let turn_lane_direction =
                                Self::get_expected_turn_lane_direction(Some(&*prev_edge), curr);
                            if remaining_step_distance < K_UPCOMING_LANES_THRESHOLD
                                && !has_directional_intersecting_edge
                                && turn_lane_direction != K_TURN_LANE_NONE
                            {
                                // Activate lanes matching upcoming turn direction
                                prev_edge.activate_turn_lanes(
                                    turn_lane_direction,
                                    curr.length(KM),
                                    curr.r#type(),
                                    next_type,
                                );
                            } else {
                                // Activate through lanes
                                prev_edge.activate_turn_lanes(
                                    K_TURN_LANE_THROUGH,
                                    remaining_step_distance,
                                    prev.r#type(),
                                    curr.r#type(),
                                );
                            }
                        }

                        // Update the remaining step distance
                        remaining_step_distance += prev_edge.length_km;
                    }
                    index -= 1;
                }
            }
            // on to the next maneuver...
            prev_man = curr_man;
            curr_man = next_man;
            if next_man < len {
                next_man += 1;
            }
        }
    }

    /// Process the guidance views at the maneuver point. Match the base to the overlay to form
    /// the "<prefix>_<base_suffix>_<overlay_suffix>".
    pub fn process_guidance_views(&self, maneuvers: &mut [Maneuver]) {
        // Walk the maneuvers to match find guidance view junctions
        for maneuver in maneuvers.iter_mut() {
            // Only process driving maneuvers
            if maneuver.travel_mode() == TravelMode::KDrive {
                let prev_edge = self.prev_edge(maneuver.begin_node_index() as i32);
                if let Some(prev_edge) = prev_edge.filter(|e| e.has_sign()) {
                    // Process base guidance view junctions
                    for base_guidance_view_junction in &prev_edge.sign().guidance_view_junctions {
                        let base_tokens = split(&base_guidance_view_junction.text, ';');
                        // If base(is_route_number) guidance view junction and a pair...
                        if base_guidance_view_junction.is_route_number && is_pair(&base_tokens) {
                            // ...find matching overlay
                            self.match_guidance_view_junctions(
                                maneuver,
                                &base_tokens[0],
                                &base_tokens[1],
                            );
                        }
                    }
                }

                // Signboards only have base images so we need to check the current edge and not
                // the previous
                self.process_guidance_view_signboards(maneuver);
            }
        }
    }

    /// Match the guidance view junctions for the specified base prefix and suffix.
    pub fn match_guidance_view_junctions(
        &self,
        maneuver: &mut Maneuver,
        base_prefix: &str,
        base_suffix: &str,
    ) {
        let tp = self.trip_path();
        // Loop over edges
        let mut edge_count = 0u32;
        let mut node_index = maneuver.begin_node_index();
        while (node_index < maneuver.end_node_index())
            && (edge_count < K_OVERLAY_SIGN_BOARD_EDGE_MAX)
        {
            // Loop over guidance view junctions
            if let Some(curr_edge) = tp.get_curr_edge(node_index as i32).filter(|e| e.has_sign()) {
                // Process overlay guidance view junctions
                for overlay_guidance_view_junction in &curr_edge.sign().guidance_view_junctions {
                    let overlay_tokens = split(&overlay_guidance_view_junction.text, ';');
                    // If overlay(!is_route_number) guidance view junction and a pair...
                    if !overlay_guidance_view_junction.is_route_number
                        && is_pair(&overlay_tokens)
                        && (base_prefix == overlay_tokens[0])
                    {
                        let guidance_view = GuidanceView {
                            data_id: tp.osm_changeset.to_string(),
                            r#type: GuidanceViewType::KJunction as i32,
                            base_id: format!("{base_prefix}{base_suffix}"),
                            overlay_ids: vec![format!(
                                "{}{}",
                                overlay_tokens[0], overlay_tokens[1]
                            )],
                        };
                        maneuver.mutable_guidance_views().push(guidance_view);
                        return;
                    }
                }
            }
            node_index += 1;
            edge_count += 1;
        }
    }

    /// Process the guidance view signboards.
    pub fn process_guidance_view_signboards(&self, maneuver: &mut Maneuver) {
        let tp = self.trip_path();
        // Loop over edges
        let mut edge_count = 0u32;
        let mut node_index = maneuver.begin_node_index();
        while (node_index < maneuver.end_node_index())
            && (edge_count < K_OVERLAY_SIGN_BOARD_EDGE_MAX)
        {
            // Loop over guidance view signboards
            if let Some(curr_edge) = tp.get_curr_edge(node_index as i32).filter(|e| e.has_sign()) {
                // Process overlay guidance view signboards
                for base_guidance_view_signboard in &curr_edge.sign().guidance_view_signboards {
                    let base_tokens = split(&base_guidance_view_signboard.text, ';');
                    // If base(is_route_number) guidance view board and a pair...
                    if base_guidance_view_signboard.is_route_number && is_pair(&base_tokens) {
                        let guidance_view = GuidanceView {
                            data_id: tp.osm_changeset.to_string(),
                            r#type: GuidanceViewType::KSignboard as i32,
                            base_id: format!("{}{}", base_tokens[0], base_tokens[1]),
                            overlay_ids: Vec::new(),
                        };
                        maneuver.mutable_guidance_views().push(guidance_view);
                    }
                }
            }
            node_index += 1;
            edge_count += 1;
        }
    }

    /// True if the specified maneuver is a ramp and leads to a highway.
    pub fn ramp_leads_to_highway(&self, maneuver: &Maneuver) -> bool {
        // Verify that the specified maneuver is a ramp
        if maneuver.ramp() {
            let tp = self.trip_path();
            // Loop over edges
            for node_index in (maneuver.end_node_index() as i32)..tp.get_last_node_index() {
                let curr_edge = tp.get_curr_edge(node_index);
                if curr_edge.is_some_and(|e| {
                    e.is_ramp_use() || e.is_turn_channel_use() || e.internal_intersection
                }) {
                    // Skip ramp, turn channel, and internal edges
                    continue;
                }
                // Ramp leads to highway (or not)
                return curr_edge.is_some_and(EnhancedTripLegEdge::is_highway);
            }
        }
        // Not a ramp
        false
    }

    /// Mark maneuvers that have traversable outbound intersecting edges.
    pub fn set_traversable_outbound_intersecting_edge_flags(&self, maneuvers: &mut [Maneuver]) {
        let tp = self.trip_path();
        // Process each maneuver for traversable outbound intersecting edges
        for maneuver in maneuvers.iter_mut() {
            let mut found_first_edge_to_process = false;
            for node_index in
                (maneuver.begin_node_index() as i32)..(maneuver.end_node_index() as i32)
            {
                if !found_first_edge_to_process {
                    let curr_edge = tp.get_curr_edge(node_index).expect("edge leaving node");
                    // Skip the initial internal and turn channel edges
                    if curr_edge.internal_intersection || curr_edge.is_turn_channel_use() {
                        continue;
                    }
                    // we can process the next edge - set flag and continue
                    found_first_edge_to_process = true;
                    continue;
                }
                let node = tp.get_enhanced_node(node_index);
                if let Some(prev_edge) = tp.get_prev_edge(node_index) {
                    let mut xedge_counts = IntersectingEdgeCounts::default();
                    node.calculate_right_left_intersecting_edge_counts(
                        prev_edge.end_heading,
                        prev_edge.travel_mode(),
                        &mut xedge_counts,
                    );
                    if xedge_counts.right_traversable_outbound > 0 {
                        maneuver.set_has_right_traversable_outbound_intersecting_edge(true);
                    }
                    if xedge_counts.left_traversable_outbound > 0 {
                        maneuver.set_has_left_traversable_outbound_intersecting_edge(true);
                    }
                    // If both are already marks then we can stop processing
                    if maneuver.has_right_traversable_outbound_intersecting_edge()
                        && maneuver.has_left_traversable_outbound_intersecting_edge()
                    {
                        break;
                    }
                }
            }
        }
    }

    /// Update the transition point for internal intersection turns.
    pub fn update_maneuver_placement_for_internal_intersection_turns(
        &mut self,
        maneuvers: &mut [Maneuver],
    ) {
        let is_turn_maneuver = |maneuver_type: ManeuverType| -> bool {
            matches!(
                maneuver_type,
                ManeuverType::KSlightRight
                    | ManeuverType::KRight
                    | ManeuverType::KSharpRight
                    | ManeuverType::KUturnRight
                    | ManeuverType::KUturnLeft
                    | ManeuverType::KSharpLeft
                    | ManeuverType::KLeft
                    | ManeuverType::KSlightLeft
                    | ManeuverType::KRampRight
                    | ManeuverType::KRampLeft
                    | ManeuverType::KStayRight
                    | ManeuverType::KStayLeft
            )
        };

        let is_relative_straight = |turn_degree: u32| -> bool {
            (turn_degree >= K_RELATIVE_STRAIGHT_TURN_DEGREE_LOWER_BOUND)
                || (turn_degree <= K_RELATIVE_STRAIGHT_TURN_DEGREE_UPPER_BOUND)
        };

        for i in 1..maneuvers.len() {
            let (left, right) = maneuvers.split_at_mut(i);
            let prev_maneuver = &mut left[i - 1];
            let maneuver = &mut right[0];

            // Skip destination maneuver
            if maneuver.is_destination_type() {
                break;
            }

            // Maneuver must be a turn
            if is_turn_maneuver(maneuver.r#type()) {
                let original_maneuver_end_node_index = maneuver.end_node_index();

                // Iterate over edges
                let mut node_index = maneuver.begin_node_index();
                while node_index < original_maneuver_end_node_index {
                    let new_node_index = node_index + 1;
                    let tp = self.trip_path();
                    let prev_edge = tp
                        .get_prev_edge(node_index as i32)
                        .expect("edge entering node");
                    let edge = tp
                        .get_curr_edge(node_index as i32)
                        .expect("edge leaving node");

                    // New node index must less than original maneuver end node index (cannot move
                    // all edges)
                    // maneuvers must be the same travel mode and
                    // edge must be internal and straight from previous maneuver
                    if (new_node_index < original_maneuver_end_node_index)
                        && (prev_maneuver.travel_mode() == maneuver.travel_mode())
                        && edge.internal_intersection
                        && is_relative_straight(get_turn_degree(
                            prev_edge.end_heading,
                            edge.begin_heading,
                        ))
                    {
                        // Add straight internal edge to previous maneuver
                        self.move_internal_edge_to_previous_maneuver(
                            prev_maneuver,
                            maneuver,
                            new_node_index,
                        );
                    } else {
                        // Exit form the edge loop
                        break;
                    }
                    node_index += 1;
                }
            }
        }
    }

    /// Move the straight internal edge entering `new_node_index` from the turn `maneuver` to
    /// `prev_maneuver`.
    pub fn move_internal_edge_to_previous_maneuver(
        &mut self,
        prev_maneuver: &mut Maneuver,
        maneuver: &mut Maneuver,
        new_node_index: u32,
    ) {
        let node_index = new_node_index as i32 - 1;
        let tp = self.trip_path_mut();
        let edge = tp.get_curr_edge(node_index).expect("edge leaving node");
        let edge_length_km = edge.length_km;
        let edge_default_speed = edge.default_speed;
        let edge_end_shape_index = edge.end_shape_index;

        /////////////////////////////////////////////////////////////////////////////
        // Update the previous maneuver

        // Increase distance in kilometers
        prev_maneuver.set_length(prev_maneuver.length(KM) + edge_length_km);

        // Increase basic time (len/speed on each edge with no stop impact) in seconds
        prev_maneuver.set_basic_time(
            prev_maneuver.basic_time()
                + f64::from(get_time(
                    edge_length_km,
                    Self::get_speed(prev_maneuver.travel_mode(), edge_default_speed),
                )),
        );

        // Set the end node index
        prev_maneuver.set_end_node_index(new_node_index);

        // Set the end shape index
        prev_maneuver.set_end_shape_index(edge_end_shape_index);

        // Update the time based on the delta of the elapsed time between the begin
        // and end nodes
        prev_maneuver.set_time(
            elapsed_seconds(tp, prev_maneuver.end_node_index())
                - elapsed_seconds(tp, prev_maneuver.begin_node_index()),
        );

        /////////////////////////////////////////////////////////////////////////////
        // Update the maneuver

        // Decrease distance in kilometers
        maneuver.set_length(maneuver.length(KM) - edge_length_km);

        // Decrease basic time (len/speed on each edge with no stop impact) in seconds
        maneuver.set_basic_time(
            maneuver.basic_time()
                - f64::from(get_time(
                    edge_length_km,
                    Self::get_speed(maneuver.travel_mode(), edge_default_speed),
                )),
        );

        // Set the begin node index
        maneuver.set_begin_node_index(new_node_index);

        // Set the begin shape index
        maneuver.set_begin_shape_index(edge_end_shape_index);

        // Update the time based on the delta of the elapsed time between the begin
        // and end nodes
        maneuver.set_time(
            elapsed_seconds(tp, maneuver.end_node_index())
                - elapsed_seconds(tp, maneuver.begin_node_index()),
        );

        /////////////////////////////////////////////////////////////////////////////
        // If the internal edge does not have turn lanes
        // then copy the turn lanes from the previous edge
        if edge.turn_lanes_size() == 0 {
            let prev_turn_lanes = tp
                .get_prev_edge(node_index)
                .expect("edge entering node")
                .turn_lanes
                .clone();
            tp.get_curr_edge_mut(node_index)
                .expect("edge leaving node")
                .turn_lanes = prev_turn_lanes;
        }
    }

    /// Collapse a small end ramp fork maneuver if the fork and the next turn is in the same
    /// direction.
    pub fn collapse_small_end_ramp_fork(&self, maneuvers: &mut Vec<Maneuver>) {
        // Set previous maneuver
        let mut prev_man = 0usize;

        // Set current maneuver
        let mut curr_man = 0usize;
        let mut next_man = 0usize;
        if next_man < maneuvers.len() {
            next_man += 1;
            curr_man = next_man;
        }

        // Set next maneuver
        if next_man < maneuvers.len() {
            next_man += 1;
        }

        let is_fork_then_turn_same_direction =
            |curr_maneuver_type: ManeuverType, next_maneuver_type: ManeuverType| -> bool {
                if (curr_maneuver_type == ManeuverType::KStayRight)
                    && ((next_maneuver_type == ManeuverType::KSlightRight)
                        || (next_maneuver_type == ManeuverType::KRight)
                        || (next_maneuver_type == ManeuverType::KSharpRight))
                {
                    return true;
                } else if (curr_maneuver_type == ManeuverType::KStayLeft)
                    && ((next_maneuver_type == ManeuverType::KSlightLeft)
                        || (next_maneuver_type == ManeuverType::KLeft)
                        || (next_maneuver_type == ManeuverType::KSharpLeft))
                {
                    return true;
                }
                false
            };

        // Walk the maneuvers to find small end ramp fork maneuvers
        while next_man < maneuvers.len() {
            let prev = &maneuvers[prev_man];
            let curr = &maneuvers[curr_man];
            let next = &maneuvers[next_man];

            // If found, collapse the small end ramp fork maneuver
            if (prev_man != curr_man)
                && !prev.has_collapsed_small_end_ramp_fork()
                && prev.ramp()
                && curr.ramp()
                && !next.ramp()
                && (curr.length(KM) <= K_SMALL_END_RAMP_FORK_THRESHOLD)
                && is_fork_then_turn_same_direction(curr.r#type(), next.r#type())
            {
                // `curr_man` now names the old next maneuver and `next_man` the one after it
                curr_man = Self::combine_maneuvers(maneuvers, prev_man, curr_man);
                maneuvers[prev_man].set_has_collapsed_small_end_ramp_fork(true);
            } else {
                // on to the next maneuver...
                prev_man = curr_man;
                curr_man = next_man;
                next_man += 1;
            }
        }
    }

    /// Collapse merge maneuver with previous maneuver.
    pub fn collapse_merge_maneuvers(&self, maneuvers: &mut Vec<Maneuver>) {
        // Set current maneuver
        let mut curr_man = 0usize;

        // Set next maneuver
        let mut next_man = 0usize;
        if next_man < maneuvers.len() {
            next_man += 1;
        }

        // Walk the maneuvers to find merge maneuvers
        while next_man < maneuvers.len() {
            let curr = &maneuvers[curr_man];
            let next = &maneuvers[next_man];

            // If found, collapse the merge maneuver
            if curr.ramp() && next.is_merge_type() && !curr.has_collapsed_merge_maneuver() {
                let disable_to_stay_on =
                    curr.to_stay_on() && !next.has_same_names(Some(curr), true);
                let next_street_names = next
                    .has_street_names()
                    .then(|| next.street_names().clone_names());
                let use_next_signs = !curr.has_signs();
                let next_guide_branch = next
                    .has_guide_branch_sign()
                    .then(|| next.signs().guide_branch_list().clone());
                let next_guide_toward = next
                    .has_guide_toward_sign()
                    .then(|| next.signs().guide_toward_list().clone());

                let curr = &mut maneuvers[curr_man];
                // Disable the "to stay on" flag if not the same street names
                if disable_to_stay_on {
                    curr.set_to_stay_on(false);
                }

                // Use the merge maneuver street names
                if let Some(names) = next_street_names {
                    curr.set_street_names(names);
                }

                // Use merge maneuver guide signs
                if use_next_signs {
                    // Assign guide branch signs - if they exist
                    if let Some(list) = next_guide_branch {
                        *curr.mutable_signs().mutable_guide_branch_list() = list;
                    }

                    // Assign guide branch signs - if they exist
                    if let Some(list) = next_guide_toward {
                        *curr.mutable_signs().mutable_guide_toward_list() = list;
                    }
                }

                // Combine the maneuvers and set the "has_collapsed_merge_maneuver" attribute
                next_man = Self::combine_maneuvers(maneuvers, curr_man, next_man);
                maneuvers[curr_man].set_has_collapsed_merge_maneuver(true);
            }
            // on to the next maneuver...
            curr_man = next_man;
            next_man += 1;
        }
    }

    /// Add relevant landmarks to maneuvers as direction support. Each maneuver gets the
    /// landmarks associated with edges that make up the previous maneuver.
    pub fn add_landmarks_from_trip_leg_to_maneuvers(&self, maneuvers: &mut [Maneuver]) {
        let tp = self.trip_path();
        let mut landmarks: Vec<proto::RouteLandmark> = Vec::new();
        for man in maneuvers.iter_mut() {
            // set landmarks correlated with edges in the previous maneuver to the current maneuver
            if !landmarks.is_empty() {
                man.set_landmarks(&landmarks);
            }
            landmarks.clear();

            // distance from the begin point of the whole maneuver to the begin point of the
            // current edge
            let mut distance_from_begin_to_curr_edge = 0.0f64;
            // total distance of the maneuver in meters
            let maneuver_total_distance = f64::from(man.length(KM) * K_METERS_PER_KM);

            // C++ skips an edge equal to the next one (consecutive copies from `through`/`via`
            // locations) by comparing two freshly created wrappers, which never compare equal, so
            // every edge is collected.
            for node in man.begin_node_index()..man.end_node_index() {
                let curr_edge = tp.get_curr_edge(node as i32).expect("edge leaving node");
                // every time we are about to leave an edge, collect all landmarks in it
                // and reset distance of each landmark to the distance from the landmark to the
                // maneuver point
                for l in &curr_edge.landmarks {
                    let mut landmark = l.clone();
                    landmark.distance =
                        maneuver_total_distance - l.distance - distance_from_begin_to_curr_edge;
                    landmarks.push(landmark);
                }
                // accumulate the distance from maneuver to the curr edge we are working on
                distance_from_begin_to_curr_edge +=
                    f64::from(curr_edge.length_km * K_METERS_PER_KM);
            }
        }
    }
}
