//! Port of `test/maneuversbuilder.cc`.

#![allow(
    clippy::too_many_arguments,
    clippy::unreadable_literal,
    clippy::too_many_lines,
    clippy::excessive_precision
)]

use odin::enhanced_trip_path::EnhancedTripLeg;
use odin::maneuver::{Maneuver, RelativeDirection};
use odin::maneuvers_builder::ManeuversBuilder;
use odin::sign::Sign;
use proto::directions_leg::maneuver::{CardinalDirection, Type as ManeuverType};
use proto::options::HasRoundaboutExits;
use proto::trip_leg::{Edge, IntersectingEdge, Node, Traversability, Use};
use proto::{Options, RoadClass, StreetName, TravelMode, TripLeg, TripSign, TripSignElement};

/// The edge of the last node, created if needed (`node->mutable_edge()`).
fn last_edge(path: &mut TripLeg) -> &mut Edge {
    path.node
        .last_mut()
        .unwrap()
        .edge
        .get_or_insert_with(Edge::default)
}

/// `node->add_intersecting_edge()` on the last node.
fn add_intersecting_edge(path: &mut TripLeg) -> &mut IntersectingEdge {
    let node = path.node.last_mut().unwrap();
    node.intersecting_edge.push(IntersectingEdge::default());
    node.intersecting_edge.last_mut().unwrap()
}

fn try_set_simple_directional_maneuver_type(turn_degree: u32, expected: ManeuverType) {
    let options = Options::default();
    let mut path = TripLeg::default();

    // node:0
    path.node.push(Node::default());

    // node:1
    path.node.push(Node::default());
    last_edge(&mut path).drive_on_left = false;

    // node:2 dummy last node
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);
    let mut maneuver = Maneuver::new();
    maneuver.set_begin_node_index(1);
    maneuver.set_turn_degree(turn_degree);
    mb_test.set_simple_directional_maneuver_type(&mut maneuver, None, None);
    assert_eq!(
        maneuver.r#type(),
        expected,
        "Incorrect maneuver type for turn degree={turn_degree}"
    );
}

fn try_determine_cardinal_direction(heading: u32, expected: CardinalDirection) {
    let options = Options::default();
    let _mb_test = ManeuversBuilder::without_trip_path(&options);
    assert_eq!(
        ManeuversBuilder::determine_cardinal_direction(heading),
        expected,
        "Incorrect cardinal direction"
    );
}

fn try_determine_relative_direction_maneuver(
    prev_heading: u32,
    curr_heading: u32,
    intersecting_headings: &[u32],
    expected: RelativeDirection,
) {
    let options = Options::default();
    let mut path = TripLeg::default();

    // node:0
    path.node.push(Node::default());
    last_edge(&mut path).end_heading = prev_heading;

    // node:1
    path.node.push(Node::default());
    last_edge(&mut path).begin_heading = curr_heading;
    for &intersecting_heading in intersecting_headings {
        let xedge = add_intersecting_edge(&mut path);
        xedge.begin_heading = intersecting_heading;
        xedge.driveability = Traversability::KBoth as i32;
    }

    // node:2 dummy last node
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);
    let mut maneuver = Maneuver::new();
    maneuver.set_begin_node_index(1);
    maneuver.set_turn_degree(midgard::util::get_turn_degree(prev_heading, curr_heading));
    mb_test.determine_relative_direction_maneuver(&mut maneuver);
    assert_eq!(
        maneuver.begin_relative_direction(),
        expected,
        "Incorrect relative direction: {:?} | expected: {:?}",
        maneuver.begin_relative_direction(),
        expected
    );
}

fn try_determine_relative_direction(turn_degree: u32, expected: RelativeDirection) {
    assert_eq!(
        ManeuversBuilder::determine_relative_direction(turn_degree),
        expected,
        "Incorrect relative direction"
    );
}

fn try_combine(
    mb_test: &ManeuversBuilder,
    maneuvers: &mut Vec<Maneuver>,
    expected_maneuvers: &[Maneuver],
) {
    mb_test.combine(maneuvers);

    assert_eq!(maneuvers.len(), expected_maneuvers.len());

    for (man, expected_man) in maneuvers.iter().zip(expected_maneuvers) {
        assert_eq!(man.r#type(), expected_man.r#type());
        assert!(
            (man.length(proto::options::Units::Kilometers)
                - expected_man.length(proto::options::Units::Kilometers))
            .abs()
                <= 0.00001
        );
        assert_eq!(man.time(), expected_man.time(), "Incorrect maneuver time");
    }
}

// Deprecated
fn populate_edge(
    edge: &mut Edge,
    names: &[(&str, bool)],
    length: f32,
    speed: f32,
    road_class: RoadClass,
    begin_heading: u32,
    end_heading: u32,
    begin_shape_index: u32,
    end_shape_index: u32,
    traversability: Traversability,
    ramp: i32,
    turn_channel: i32,
    ferry: i32,
    rail_ferry: i32,
    toll: i32,
    unpaved: i32,
    tunnel: i32,
    bridge: i32,
    roundabout: i32,
    internal_intersection: i32,
    exit_numbers: &[(&str, bool)],
    exit_onto_streets: &[(&str, bool)],
    exit_toward_locations: &[(&str, bool)],
    exit_names: &[(&str, bool)],
    travel_mode: TravelMode,
) {
    for name in names {
        edge.name.push(StreetName {
            value: name.0.to_string(),
            is_route_number: name.1,
            ..Default::default()
        });
    }
    edge.length_km = length;
    edge.speed = speed;
    edge.road_class = road_class as i32;
    edge.begin_heading = begin_heading;
    edge.end_heading = end_heading;
    edge.begin_shape_index = begin_shape_index;
    edge.end_shape_index = end_shape_index;
    edge.traversability = traversability as i32;
    if ramp != 0 {
        edge.r#use = Use::KRampUse as i32;
    } else if turn_channel != 0 {
        edge.r#use = Use::KTurnChannelUse as i32;
    } else if ferry != 0 {
        edge.r#use = Use::KFerryUse as i32;
    } else if rail_ferry != 0 {
        edge.r#use = Use::KRailFerryUse as i32;
    }
    edge.toll = toll != 0;
    edge.unpaved = unpaved != 0;
    edge.tunnel = tunnel != 0;
    edge.bridge = bridge != 0;
    edge.roundabout = roundabout != 0;
    edge.internal_intersection = internal_intersection != 0;
    let sign = edge.sign.get_or_insert_with(TripSign::default);
    let to_elements = |list: &[(&str, bool)]| -> Vec<TripSignElement> {
        list.iter()
            .map(|e| TripSignElement {
                text: e.0.to_string(),
                is_route_number: e.1,
                ..Default::default()
            })
            .collect()
    };
    sign.exit_numbers.extend(to_elements(exit_numbers));
    sign.exit_onto_streets
        .extend(to_elements(exit_onto_streets));
    sign.exit_toward_locations
        .extend(to_elements(exit_toward_locations));
    sign.exit_names.extend(to_elements(exit_names));
    edge.travel_mode = travel_mode as i32;
}

fn populate_intersecting_edge(
    xedge: &mut IntersectingEdge,
    begin_heading: u32,
    prev_name_consistency: bool,
    curr_name_consistency: bool,
    driveability: Traversability,
) {
    xedge.begin_heading = begin_heading;
    xedge.driveability = driveability as i32;
    xedge.prev_name_consistency = prev_name_consistency;
    xedge.curr_name_consistency = curr_name_consistency;
}

/// Each item is `(text, is_route_number, consecutive_count)`.
fn push_signs(list: &mut Vec<Sign>, items: &[(&str, bool, u32)]) {
    for &(text, is_route_number, consecutive_count) in items {
        list.push(Sign::new(text, is_route_number, None));
        list.last_mut()
            .unwrap()
            .set_consecutive_count(consecutive_count);
    }
}

fn populate_maneuver(
    maneuver: &mut Maneuver,
    r#type: ManeuverType,
    street_names: &[(&str, bool)],
    begin_street_names: &[(&str, bool)],
    cross_street_names: &[(&str, bool)],
    instruction: &str,
    distance: f32,
    time: u32,
    turn_degree: u32,
    begin_relative_direction: RelativeDirection,
    begin_cardinal_direction: CardinalDirection,
    begin_heading: u32,
    end_heading: u32,
    begin_node_index: u32,
    end_node_index: u32,
    begin_shape_index: u32,
    end_shape_index: u32,
    ramp: i32,
    turn_channel: i32,
    ferry: i32,
    rail_ferry: i32,
    roundabout: i32,
    portions_toll: i32,
    portions_unpaved: i32,
    portions_highway: i32,
    internal_intersection: i32,
    exit_numbers: &[(&str, bool, u32)],
    exit_branches: &[(&str, bool, u32)],
    exit_towards: &[(&str, bool, u32)],
    exit_names: &[(&str, bool, u32)],
    internal_right_turn_count: u32,
    internal_left_turn_count: u32,
    roundabout_exit_count: u32,
    fork: i32,
) {
    maneuver.set_type(r#type);

    // street_names
    maneuver.set_street_names_from_pairs(street_names.iter().copied());

    // begin_street_names
    maneuver.set_begin_street_names_from_pairs(begin_street_names.iter().copied());

    // cross_street_names
    maneuver.set_cross_street_names_from_pairs(cross_street_names.iter().copied());

    maneuver.set_instruction(instruction);
    maneuver.set_length(distance);
    maneuver.set_time(f64::from(time));
    maneuver.set_turn_degree(turn_degree);
    maneuver.set_begin_relative_direction(begin_relative_direction);
    maneuver.set_begin_cardinal_direction(begin_cardinal_direction);
    maneuver.set_begin_heading(begin_heading);
    maneuver.set_end_heading(end_heading);
    maneuver.set_begin_node_index(begin_node_index);
    maneuver.set_end_node_index(end_node_index);
    maneuver.set_begin_shape_index(begin_shape_index);
    maneuver.set_end_shape_index(end_shape_index);
    maneuver.set_ramp(ramp != 0);
    maneuver.set_turn_channel(turn_channel != 0);
    maneuver.set_ferry(ferry != 0);
    maneuver.set_rail_ferry(rail_ferry != 0);
    maneuver.set_roundabout(roundabout != 0);
    maneuver.set_portions_toll(portions_toll != 0);
    maneuver.set_portions_unpaved(portions_unpaved != 0);
    maneuver.set_portions_highway(portions_highway != 0);
    maneuver.set_internal_intersection(internal_intersection != 0);

    let signs = maneuver.mutable_signs();
    // exit_numbers
    push_signs(signs.mutable_exit_number_list(), exit_numbers);

    // exit_branches
    push_signs(signs.mutable_exit_branch_list(), exit_branches);

    // exit_towards
    push_signs(signs.mutable_exit_toward_list(), exit_towards);

    // exit_names
    push_signs(signs.mutable_exit_name_list(), exit_names);

    maneuver.set_internal_right_turn_count(internal_right_turn_count);
    maneuver.set_internal_left_turn_count(internal_left_turn_count);
    maneuver.set_roundabout_exit_count(roundabout_exit_count);
    maneuver.set_fork(fork != 0);
    maneuver.set_begin_intersecting_edge_name_consistency(false);
    maneuver.set_intersecting_forward_edge(false);
    maneuver.set_verbal_succinct_transition_instruction("");
    maneuver.set_verbal_transition_alert_instruction("");
    maneuver.set_verbal_pre_transition_instruction("");
    maneuver.set_verbal_post_transition_instruction("");
    maneuver.set_tee(false);
    maneuver.set_basic_time(0.0);
    maneuver.set_imminent_verbal_multi_cue(false);
}

fn try_count_and_sort_exit_signs(maneuvers: &mut [Maneuver], expected_maneuvers: &[Maneuver]) {
    let options = Options::default();
    let mb_test = ManeuversBuilder::without_trip_path(&options);
    mb_test.count_and_sort_signs(maneuvers);

    assert_eq!(
        maneuvers.len(),
        expected_maneuvers.len(),
        "Incorrect maneuver count"
    );

    for (man, expected_man) in maneuvers.iter().zip(expected_maneuvers) {
        assert_eq!(
            man.signs(),
            expected_man.signs(),
            "Maneuver signs do not match expected"
        );
    }
}

fn try_is_intersecting_forward_edge(mb_test: &ManeuversBuilder, node_index: i32, expected: bool) {
    let prev_edge = mb_test.trip_path().get_prev_edge(node_index).unwrap();
    let curr_edge = mb_test.trip_path().get_curr_edge(node_index).unwrap();

    let intersecting_forward_link =
        mb_test.is_intersecting_forward_edge(node_index, prev_edge, curr_edge);

    assert_eq!(intersecting_forward_link, expected);
}

fn roundabout_options(roundabout_exits: bool) -> Options {
    Options {
        has_roundabout_exits: Some(HasRoundaboutExits::RoundaboutExits(roundabout_exits)),
        ..Default::default()
    }
}

fn assert_roundabout_fields(man: &Maneuver, expected_man: &Maneuver) {
    use proto::options::Units;
    // Test specific properties that get combined for roundabouts when
    // roundabout_exit=false
    assert_eq!(man.r#type(), expected_man.r#type());
    assert_eq!(
        man.has_combined_enter_exit_roundabout(),
        expected_man.has_combined_enter_exit_roundabout()
    );
    assert!(
        (man.roundabout_length(Units::Kilometers)
            - expected_man.roundabout_length(Units::Kilometers))
        .abs()
            <= 0.00001
    );
    assert!(
        (man.roundabout_exit_length(Units::Kilometers)
            - expected_man.roundabout_exit_length(Units::Kilometers))
        .abs()
            <= 0.00001
    );
    assert_eq!(
        man.roundabout_exit_begin_heading(),
        expected_man.roundabout_exit_begin_heading()
    );
    assert_eq!(
        man.roundabout_exit_turn_degree(),
        expected_man.roundabout_exit_turn_degree()
    );
}

fn try_combine_roundabout_maneuvers(
    maneuvers: &mut Vec<Maneuver>,
    expected_maneuvers: &[Maneuver],
) {
    let options = roundabout_options(false);
    let mb_test = ManeuversBuilder::without_trip_path(&options);

    mb_test.process_roundabouts(maneuvers);

    assert_eq!(maneuvers.len(), expected_maneuvers.len());

    for (man, expected_man) in maneuvers.iter().zip(expected_maneuvers) {
        assert_roundabout_fields(man, expected_man);
        assert_eq!(
            man.roundabout_exit_shape_index(),
            expected_man.roundabout_exit_shape_index()
        );
    }
}

fn try_un_collapsed_roundabout_maneuvers(
    maneuvers: &mut Vec<Maneuver>,
    expected_maneuvers: &[Maneuver],
) {
    let options = roundabout_options(true);
    let mb_test = ManeuversBuilder::without_trip_path(&options);

    mb_test.process_roundabouts(maneuvers);

    assert_eq!(maneuvers.len(), expected_maneuvers.len());

    for (man, expected_man) in maneuvers.iter().zip(expected_maneuvers) {
        assert_roundabout_fields(man, expected_man);
    }
}

#[test]
fn maneuversbuilder_test_set_simple_directional_maneuver_type() {
    // Continue lower bound
    try_set_simple_directional_maneuver_type(350, ManeuverType::KContinue);
    // Continue middle
    try_set_simple_directional_maneuver_type(0, ManeuverType::KContinue);
    // Continue upper bound
    try_set_simple_directional_maneuver_type(10, ManeuverType::KContinue);

    // Slight right lower bound
    try_set_simple_directional_maneuver_type(11, ManeuverType::KSlightRight);
    // Slight right middle
    try_set_simple_directional_maneuver_type(28, ManeuverType::KSlightRight);
    // Slight right upper bound
    try_set_simple_directional_maneuver_type(44, ManeuverType::KSlightRight);

    // Right lower bound
    try_set_simple_directional_maneuver_type(45, ManeuverType::KRight);
    // Right middle
    try_set_simple_directional_maneuver_type(90, ManeuverType::KRight);
    // Right upper bound
    try_set_simple_directional_maneuver_type(135, ManeuverType::KRight);

    // Sharp right lower bound
    try_set_simple_directional_maneuver_type(136, ManeuverType::KSharpRight);
    // Sharp right middle
    try_set_simple_directional_maneuver_type(148, ManeuverType::KSharpRight);
    // Sharp right upper bound
    try_set_simple_directional_maneuver_type(159, ManeuverType::KSharpRight);

    // Right side of street driving
    // Reverse lower bound
    try_set_simple_directional_maneuver_type(160, ManeuverType::KUturnRight);
    // Reverse middle
    try_set_simple_directional_maneuver_type(179, ManeuverType::KUturnRight);
    // Reverse middle
    try_set_simple_directional_maneuver_type(180, ManeuverType::KUturnLeft);
    // Reverse upper bound
    try_set_simple_directional_maneuver_type(200, ManeuverType::KUturnLeft);

    // Sharp left lower bound
    try_set_simple_directional_maneuver_type(201, ManeuverType::KSharpLeft);
    // Sharp left middle
    try_set_simple_directional_maneuver_type(213, ManeuverType::KSharpLeft);
    // Sharp left upper bound
    try_set_simple_directional_maneuver_type(224, ManeuverType::KSharpLeft);

    // Left lower bound
    try_set_simple_directional_maneuver_type(225, ManeuverType::KLeft);
    // Left middle
    try_set_simple_directional_maneuver_type(270, ManeuverType::KLeft);
    // Left upper bound
    try_set_simple_directional_maneuver_type(315, ManeuverType::KLeft);

    // Slight left lower bound
    try_set_simple_directional_maneuver_type(316, ManeuverType::KSlightLeft);
    // Slight left middle
    try_set_simple_directional_maneuver_type(333, ManeuverType::KSlightLeft);
    // Slight left upper bound
    try_set_simple_directional_maneuver_type(349, ManeuverType::KSlightLeft);
}

#[test]
fn maneuversbuilder_test_determine_cardinal_direction() {
    // North lower bound
    try_determine_cardinal_direction(337, CardinalDirection::KNorth);
    // North middle
    try_determine_cardinal_direction(0, CardinalDirection::KNorth);
    // North upper bound
    try_determine_cardinal_direction(23, CardinalDirection::KNorth);

    // Northeast lower bound
    try_determine_cardinal_direction(24, CardinalDirection::KNorthEast);
    // Northeast middle
    try_determine_cardinal_direction(45, CardinalDirection::KNorthEast);
    // Northeast upper bound
    try_determine_cardinal_direction(66, CardinalDirection::KNorthEast);

    // East lower bound
    try_determine_cardinal_direction(67, CardinalDirection::KEast);
    // East middle
    try_determine_cardinal_direction(90, CardinalDirection::KEast);
    // East upper bound
    try_determine_cardinal_direction(113, CardinalDirection::KEast);

    // Southeast lower bound
    try_determine_cardinal_direction(114, CardinalDirection::KSouthEast);
    // Southeast middle
    try_determine_cardinal_direction(135, CardinalDirection::KSouthEast);
    // Southeast upper bound
    try_determine_cardinal_direction(156, CardinalDirection::KSouthEast);

    // South lower bound
    try_determine_cardinal_direction(157, CardinalDirection::KSouth);
    // South middle
    try_determine_cardinal_direction(180, CardinalDirection::KSouth);
    // South upper bound
    try_determine_cardinal_direction(203, CardinalDirection::KSouth);

    // Southwest lower bound
    try_determine_cardinal_direction(204, CardinalDirection::KSouthWest);
    // Southwest middle
    try_determine_cardinal_direction(225, CardinalDirection::KSouthWest);
    // Southwest upper bound
    try_determine_cardinal_direction(246, CardinalDirection::KSouthWest);

    // West lower bound
    try_determine_cardinal_direction(247, CardinalDirection::KWest);
    // West middle
    try_determine_cardinal_direction(270, CardinalDirection::KWest);
    // West upper bound
    try_determine_cardinal_direction(293, CardinalDirection::KWest);

    // Northwest lower bound
    try_determine_cardinal_direction(294, CardinalDirection::KNorthWest);
    // Northwest middle
    try_determine_cardinal_direction(315, CardinalDirection::KNorthWest);
    // Northwest upper bound
    try_determine_cardinal_direction(336, CardinalDirection::KNorthWest);
}

#[test]
fn maneuversbuilder_test_determine_relative_direction_maneuver() {
    // Path straight, intersecting straight on the left - thus keep right
    try_determine_relative_direction_maneuver(0, 5, &[355], RelativeDirection::KeepRight);

    // Path straight, intersecting straight on the right - thus keep left
    try_determine_relative_direction_maneuver(0, 355, &[5], RelativeDirection::KeepLeft);

    // Path slight right, intersecting straight on the left - thus keep right
    try_determine_relative_direction_maneuver(0, 11, &[0], RelativeDirection::KeepRight);

    // Path slight right, intersecting straight on the left - thus keep right
    try_determine_relative_direction_maneuver(90, 105, &[85], RelativeDirection::KeepRight);

    // Path slight left, intersecting straight on the right - thus keep left
    try_determine_relative_direction_maneuver(0, 345, &[355], RelativeDirection::KeepLeft);

    // Path slight left, intersecting straight on the right - thus keep left
    try_determine_relative_direction_maneuver(270, 255, &[275], RelativeDirection::KeepLeft);

    // Path slight left, intersecting right and left - thus keep straight
    try_determine_relative_direction_maneuver(80, 60, &[157, 337], RelativeDirection::KeepStraight);

    // Path sharp right, intersecting right and left - thus right
    try_determine_relative_direction_maneuver(
        180,
        339,
        &[355, 270, 180, 90, 10],
        RelativeDirection::Right,
    );

    // Path sharp left, intersecting right and left - thus left
    try_determine_relative_direction_maneuver(
        180,
        21,
        &[90, 180, 270, 352, 355, 5],
        RelativeDirection::Left,
    );

    // Path reverse right, intersecting right and left - thus reverse
    try_determine_relative_direction_maneuver(
        180,
        352,
        &[355, 270, 180, 90, 10],
        RelativeDirection::Reverse,
    );

    // Path reverse left, intersecting right and left - thus reverse
    try_determine_relative_direction_maneuver(
        180,
        15,
        &[355, 270, 180, 90, 10],
        RelativeDirection::Reverse,
    );
}

#[test]
fn maneuversbuilder_test_determine_relative_direction() {
    // kKeepStraight lower bound
    try_determine_relative_direction(330, RelativeDirection::KeepStraight);
    // kKeepStraight middle
    try_determine_relative_direction(0, RelativeDirection::KeepStraight);
    // kKeepStraight upper bound
    try_determine_relative_direction(30, RelativeDirection::KeepStraight);

    // kRight lower bound
    try_determine_relative_direction(31, RelativeDirection::Right);
    // kRight middle
    try_determine_relative_direction(90, RelativeDirection::Right);
    // kRight upper bound
    try_determine_relative_direction(159, RelativeDirection::Right);

    // KReverse lower bound
    try_determine_relative_direction(160, RelativeDirection::Reverse);
    // KReverse middle
    try_determine_relative_direction(180, RelativeDirection::Reverse);
    // KReverse upper bound
    try_determine_relative_direction(200, RelativeDirection::Reverse);

    // kLeft lower bound
    try_determine_relative_direction(201, RelativeDirection::Left);
    // kLeft middle
    try_determine_relative_direction(270, RelativeDirection::Left);
    // kLeft upper bound
    try_determine_relative_direction(329, RelativeDirection::Left);
}

#[test]
fn maneuversbuilder_test_left_internal_straight_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[
            ("Hershey Road", false),
            ("PA 743", true),
            ("PA 341 Truck", true),
        ],
        0.033835,
        60.000000,
        RoadClass::KSecondary,
        158,
        180,
        0,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.181000,
        60.000000,
        RoadClass::KSecondary,
        187,
        192,
        3,
        8,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.079000,
        60.000000,
        RoadClass::KSecondary,
        196,
        196,
        8,
        10,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.160000,
        60.000000,
        RoadClass::KSecondary,
        198,
        198,
        10,
        13,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:4 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.013000,
        50.000000,
        RoadClass::KSecondary,
        118,
        118,
        13,
        14,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:5
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.073000,
        50.000000,
        RoadClass::KSecondary,
        127,
        127,
        14,
        15,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 283 East", true)],
        &[("Lancaster", false)],
        &[],
        TravelMode::KDrive,
    );

    // node:6
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.432000,
        50.000000,
        RoadClass::KSecondary,
        127,
        130,
        15,
        20,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:7
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("PA 283 East", true)],
        0.176467,
        105.000000,
        RoadClass::KMotorway,
        134,
        134,
        20,
        22,
        Traversability::KForward,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Hershey Road", false), ("PA 743 South", true)],
        &[],
        &[],
        "",
        0.453835,
        28,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        158,
        198,
        0,
        4,
        0,
        13,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.013000,
        1,
        280,
        RelativeDirection::Left,
        CardinalDirection::KSouthEast,
        118,
        118,
        4,
        5,
        13,
        14,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        0.505000,
        36,
        9,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        127,
        130,
        5,
        7,
        14,
        20,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 283 East", true, 0)],
        &[("Lancaster", false, 0)],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KMergeLeft,
        &[("PA 283 East", true)],
        &[],
        &[],
        "",
        0.176467,
        6,
        4,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        134,
        134,
        7,
        8,
        20,
        22,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        8,
        8,
        22,
        22,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Hershey Road", false), ("PA 743 South", true)],
        &[],
        &[],
        "",
        0.453835,
        28,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        158,
        198,
        0,
        4,
        0,
        13,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KRampLeft,
        &[],
        &[],
        &[],
        "",
        0.518000,
        37,
        289,
        RelativeDirection::Left,
        CardinalDirection::KSouthEast,
        127,
        130,
        4,
        7,
        13,
        20,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 283 East", true, 0)],
        &[("Lancaster", false, 0)],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KMergeLeft,
        &[("PA 283 East", true)],
        &[],
        &[],
        "",
        0.176467,
        6,
        4,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        134,
        134,
        7,
        8,
        20,
        22,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        8,
        8,
        22,
        22,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_straight_internal_left_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("PA 283 West", true)],
        0.511447,
        105.000000,
        RoadClass::KMotorway,
        315,
        316,
        0,
        3,
        Traversability::KForward,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.397000,
        50.000000,
        RoadClass::KSecondary,
        322,
        330,
        3,
        12,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743", true)],
        &[("Hershey", false), ("Elizabethtown", false)],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.050000,
        50.000000,
        RoadClass::KSecondary,
        308,
        292,
        12,
        17,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743 South", true)],
        &[("Elizabethtown", false)],
        &[],
        TravelMode::KDrive,
    );

    // node:3 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.012000,
        50.000000,
        RoadClass::KSecondary,
        289,
        289,
        17,
        18,
        Traversability::KForward,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:4
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.160000,
        60.000000,
        RoadClass::KSecondary,
        198,
        198,
        18,
        21,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:5
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.084000,
        60.000000,
        RoadClass::KSecondary,
        199,
        198,
        21,
        23,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:6
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.113000,
        60.000000,
        RoadClass::KSecondary,
        198,
        198,
        23,
        24,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:7
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 South", true)],
        0.129000,
        60.000000,
        RoadClass::KSecondary,
        196,
        196,
        24,
        25,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:8
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Hershey Road", false), ("PA 743 North", true)],
        0.000000,
        60.000000,
        RoadClass::KSecondary,
        22,
        19,
        25,
        25,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("PA 283 West", true)],
        &[],
        &[],
        "",
        0.511447,
        18,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthWest,
        315,
        316,
        0,
        1,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[],
        &[],
        &[],
        "",
        0.397000,
        29,
        6,
        RelativeDirection::KeepRight,
        CardinalDirection::KNorthWest,
        322,
        330,
        1,
        2,
        3,
        12,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743", true, 0)],
        &[("Hershey", false, 0), ("Elizabethtown", false, 0)],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStayLeft,
        &[],
        &[],
        &[],
        "",
        0.050000,
        4,
        338,
        RelativeDirection::KeepLeft,
        CardinalDirection::KNorthWest,
        308,
        292,
        2,
        3,
        12,
        17,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743 South", true, 0)],
        &[("Elizabethtown", false, 0)],
        &[],
        0,
        0,
        0,
        1,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.012000,
        1,
        357,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        289,
        289,
        3,
        4,
        17,
        18,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KLeft,
        &[("Hershey Road", false), ("PA 743 South", true)],
        &[],
        &[],
        "",
        0.486000,
        30,
        269,
        RelativeDirection::Left,
        CardinalDirection::KSouth,
        198,
        19,
        4,
        9,
        18,
        25,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        9,
        9,
        25,
        25,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("PA 283 West", true)],
        &[],
        &[],
        "",
        0.511447,
        18,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthWest,
        315,
        316,
        0,
        1,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[],
        &[],
        &[],
        "",
        0.397000,
        29,
        6,
        RelativeDirection::KeepRight,
        CardinalDirection::KNorthWest,
        322,
        330,
        1,
        2,
        3,
        12,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743", true, 0)],
        &[("Hershey", false, 0), ("Elizabethtown", false, 0)],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStayLeft,
        &[],
        &[],
        &[],
        "",
        0.050000,
        4,
        338,
        RelativeDirection::KeepLeft,
        CardinalDirection::KNorthWest,
        308,
        292,
        2,
        3,
        12,
        17,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[("PA 743 South", true, 0)],
        &[("Elizabethtown", false, 0)],
        &[],
        0,
        0,
        0,
        1,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KLeft,
        &[("Hershey Road", false), ("PA 743 South", true)],
        &[],
        &[],
        "",
        0.498000,
        31,
        266,
        RelativeDirection::Left,
        CardinalDirection::KSouth,
        198,
        19,
        3,
        9,
        17,
        25,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        9,
        9,
        25,
        25,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_straight_internal_left_internal_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Broken Land Parkway", false)],
        0.056148,
        72.000000,
        RoadClass::KSecondary,
        26,
        24,
        0,
        2,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Broken Land Parkway", false)],
        0.081000,
        72.000000,
        RoadClass::KSecondary,
        24,
        24,
        2,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Broken Land Parkway", false)],
        0.017000,
        72.000000,
        RoadClass::KSecondary,
        25,
        25,
        3,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Snowden River Parkway", false)],
        0.030000,
        60.000000,
        RoadClass::KSecondary,
        291,
        291,
        4,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:4
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Patuxent Woods Drive", false)],
        0.059840,
        40.000000,
        RoadClass::KTertiary,
        292,
        270,
        5,
        8,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Broken Land Parkway", false)],
        &[],
        &[],
        "",
        0.137148,
        7,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        26,
        24,
        0,
        2,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.047000,
        3,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        25,
        291,
        2,
        4,
        3,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KContinue,
        &[("Patuxent Woods Drive", false)],
        &[],
        &[],
        "",
        0.059840,
        5,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        292,
        270,
        4,
        5,
        5,
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        5,
        5,
        8,
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Broken Land Parkway", false)],
        &[],
        &[],
        "",
        0.137148,
        7,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        26,
        24,
        0,
        2,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KLeft,
        &[("Patuxent Woods Drive", false)],
        &[],
        &[],
        "",
        0.106840,
        8,
        268,
        RelativeDirection::Left,
        CardinalDirection::KWest,
        292,
        270,
        2,
        5,
        3,
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        5,
        5,
        8,
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_straight_internal_straight_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.120902,
        80.000000,
        RoadClass::KTrunk,
        59,
        94,
        0,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.086000,
        80.000000,
        RoadClass::KTrunk,
        94,
        94,
        5,
        8,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.018000,
        90.000000,
        RoadClass::KTrunk,
        96,
        96,
        8,
        9,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.099000,
        80.000000,
        RoadClass::KTrunk,
        94,
        95,
        9,
        12,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:4
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.774000,
        80.000000,
        RoadClass::KTrunk,
        96,
        88,
        12,
        28,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:5
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.123000,
        80.000000,
        RoadClass::KTrunk,
        90,
        90,
        28,
        32,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:6
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.009000,
        80.000000,
        RoadClass::KTrunk,
        86,
        86,
        32,
        33,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:7 INTERNAL_INTERSECTION
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.015000,
        72.000000,
        RoadClass::KTrunk,
        93,
        93,
        33,
        34,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:8
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.077000,
        72.000000,
        RoadClass::KTrunk,
        90,
        90,
        34,
        35,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:9
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.217965,
        72.000000,
        RoadClass::KTrunk,
        90,
        89,
        35,
        40,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        0.206902,
        9,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        59,
        94,
        0,
        2,
        0,
        8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.018000,
        1,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KEast,
        96,
        96,
        2,
        3,
        8,
        9,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KContinue,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        1.005000,
        45,
        358,
        RelativeDirection::KeepStraight,
        CardinalDirection::KEast,
        94,
        86,
        3,
        7,
        9,
        33,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.015000,
        1,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KEast,
        93,
        93,
        7,
        8,
        33,
        34,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KContinue,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        0.294965,
        15,
        357,
        RelativeDirection::KeepStraight,
        CardinalDirection::KEast,
        90,
        89,
        8,
        10,
        34,
        40,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        10,
        10,
        40,
        40,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        1.539867,
        71,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        59,
        10,
        0,
        10,
        0,
        40,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        10,
        10,
        40,
        40,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_left_internal_uturn_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Jonestown Road", false), ("US 22", true)],
        0.062923,
        75.000000,
        RoadClass::KPrimary,
        36,
        32,
        0,
        2,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 TURN_CHANNEL
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Devonshire Road", false)],
        0.013000,
        50.000000,
        RoadClass::KTertiary,
        299,
        299,
        2,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Jonestown Road", false), ("US 22", true)],
        0.059697,
        75.000000,
        RoadClass::KPrimary,
        212,
        221,
        3,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[],
        "",
        0.062923,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        36,
        32,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[("Devonshire Road", false)],
        &[],
        &[],
        "",
        0.013000,
        1,
        267,
        RelativeDirection::Left,
        CardinalDirection::KNorthWest,
        299,
        299,
        1,
        2,
        2,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KLeft,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[],
        "",
        0.059697,
        3,
        273,
        RelativeDirection::Left,
        CardinalDirection::KSouthWest,
        212,
        221,
        2,
        3,
        3,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        3,
        3,
        5,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[],
        "",
        0.062923,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        36,
        32,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KUturnLeft,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[("Devonshire Road", false)],
        "",
        0.072697,
        4,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthWest,
        212,
        221,
        1,
        3,
        2,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        3,
        3,
        5,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_left_internal_uturn_proper_direction_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Pulaski Highway", false), ("US 40 East", true)],
        0.067483,
        75.000000,
        RoadClass::KPrimary,
        48,
        52,
        0,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 TURN_CHANNEL
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Moravia Park Drive", false)],
        0.019000,
        60.000000,
        RoadClass::KSecondary,
        317,
        317,
        3,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("US 40 West", true), ("Pulaski Highway", false)],
        0.045000,
        90.000000,
        RoadClass::KTrunk,
        229,
        229,
        4,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Pulaski Highway", false), ("US 40 West", true)],
        0.000000,
        75.000000,
        RoadClass::KPrimary,
        229,
        229,
        5,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Pulaski Highway", false), ("US 40 East", true)],
        &[],
        &[],
        "",
        0.067483,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        48,
        52,
        0,
        1,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[("Moravia Park Drive", false)],
        &[],
        &[],
        "",
        0.019000,
        1,
        265,
        RelativeDirection::Left,
        CardinalDirection::KNorthWest,
        317,
        317,
        1,
        2,
        3,
        4,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KLeft,
        &[("US 40 West", true), ("Pulaski Highway", false)],
        &[],
        &[],
        "",
        0.045000,
        2,
        272,
        RelativeDirection::Left,
        CardinalDirection::KSouthWest,
        229,
        229,
        2,
        4,
        4,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        4,
        4,
        5,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Pulaski Highway", false), ("US 40 East", true)],
        &[],
        &[],
        "",
        0.067483,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        48,
        52,
        0,
        1,
        0,
        3,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KUturnLeft,
        &[("US 40 West", true), ("Pulaski Highway", false)],
        &[],
        &[("Moravia Park Drive", false)],
        "",
        0.064000,
        3,
        177,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthWest,
        229,
        229,
        1,
        4,
        3,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        4,
        4,
        5,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_straight_internal_left_internal_straight_internal_uturn_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        0.071404,
        89.000000,
        RoadClass::KTrunk,
        335,
        334,
        0,
        2,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 TURN_CHANNEL
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        0.012000,
        89.000000,
        RoadClass::KTrunk,
        334,
        334,
        2,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Bel Air South Parkway", false)],
        0.025000,
        48.000000,
        RoadClass::KSecondary,
        245,
        245,
        3,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        0.012000,
        89.000000,
        RoadClass::KTrunk,
        153,
        153,
        4,
        5,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:4
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        0.070695,
        89.000000,
        RoadClass::KTrunk,
        155,
        156,
        5,
        9,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        0.071404,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthWest,
        335,
        334,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[("Bel Air South Parkway", false)],
        &[],
        &[],
        "",
        0.049000,
        2,
        0,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthWest,
        334,
        153,
        1,
        4,
        2,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KContinue,
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        0.070695,
        3,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        155,
        156,
        4,
        5,
        5,
        9,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        5,
        5,
        9,
        9,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        0.071404,
        3,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthWest,
        335,
        334,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KUturnLeft,
        &[
            ("MD 24", true),
            ("Vietnam Veterans Memorial Highway", false),
        ],
        &[],
        &[("Bel Air South Parkway", false)],
        "",
        0.119695,
        5,
        181,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthEast,
        155,
        156,
        1,
        5,
        2,
        9,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        5,
        5,
        9,
        9,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_internal_pencil_point_uturn_proper_direction_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Stonewall Shops Square", false)],
        0.027386,
        40.000000,
        RoadClass::KUnclassified,
        352,
        343,
        0,
        2,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 TURN_CHANNEL
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Old Carolina Road", false)],
        0.019000,
        50.000000,
        RoadClass::KTertiary,
        331,
        331,
        2,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Stonewall Shops Square", false)],
        0.021000,
        50.000000,
        RoadClass::KTertiary,
        187,
        187,
        3,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Stonewall Shops Square", false)],
        0.025240,
        40.000000,
        RoadClass::KUnclassified,
        162,
        149,
        4,
        6,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Stonewall Shops Square", false)],
        &[],
        &[],
        "",
        0.027386,
        2,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        352,
        343,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[("Stonewall Shops Square", false)],
        &[],
        &[],
        "",
        0.040000,
        3,
        348,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthWest,
        331,
        187,
        1,
        3,
        2,
        4,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KSlightLeft,
        &[("Stonewall Shops Square", false)],
        &[],
        &[],
        "",
        0.025240,
        2,
        335,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouth,
        162,
        149,
        3,
        4,
        4,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        4,
        4,
        6,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("Stonewall Shops Square", false)],
        &[],
        &[],
        "",
        0.027386,
        2,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        352,
        343,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KUturnLeft,
        &[("Stonewall Shops Square", false)],
        &[],
        &[],
        "",
        0.065240,
        5,
        179,
        RelativeDirection::Reverse,
        CardinalDirection::KSouth,
        162,
        149,
        1,
        4,
        2,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        4,
        4,
        6,
        6,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_simple_right_turn_channel_combine() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        0.091237,
        80.000000,
        RoadClass::KTrunk,
        59,
        94,
        0,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 TURN_CHANNEL
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[],
        0.142000,
        113.000000,
        RoadClass::KSecondary,
        105,
        179,
        4,
        11,
        Traversability::KBoth,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Perry Hall Boulevard", false)],
        0.065867,
        64.000000,
        RoadClass::KSecondary,
        188,
        188,
        11,
        14,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:3 end node
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        0.091237,
        4,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        59,
        94,
        0,
        1,
        0,
        4,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KNone,
        &[],
        &[],
        &[],
        "",
        0.142000,
        5,
        11,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        105,
        179,
        1,
        2,
        4,
        11,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KContinue,
        &[("Perry Hall Boulevard", false)],
        &[],
        &[],
        "",
        0.065867,
        4,
        9,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouth,
        188,
        188,
        2,
        3,
        11,
        14,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        3,
        3,
        14,
        14,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("MD 43 East", true), ("White Marsh Boulevard", false)],
        &[],
        &[],
        "",
        0.091237,
        4,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        59,
        94,
        0,
        1,
        0,
        4,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KRight,
        &[("Perry Hall Boulevard", false)],
        &[],
        &[],
        "",
        0.207867,
        9,
        94,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouth,
        188,
        188,
        1,
        3,
        4,
        14,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        3,
        3,
        14,
        14,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine(&mb_test, &mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_count_and_sort_exit_signs() {
    ///////////////////////////////////////////////////////////////////////////
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[
            ("I 81 South", true),
            ("US 322 West", true),
            ("American Legion Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        0.158406,
        10,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        262,
        270,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.348589,
        21,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        1,
        2,
        2,
        6,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[("67A-B", false, 0)],
        &[
            ("US 22 East", true, 0),
            ("PA 230 East", true, 0),
            ("US 22 West", true, 0),
            ("US 322 West", true, 0),
            ("Cameron Street", false, 0),
        ],
        &[
            ("Harrisburg", false, 0),
            ("Lewistown", false, 0),
            ("State College", false, 0),
        ],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.633177,
        39,
        8,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        286,
        353,
        2,
        4,
        6,
        31,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[("67B", false, 0)],
        &[("US 22 West", true, 0), ("US 322 West", true, 0)],
        &[("Lewistown", false, 0), ("State College", false, 0)],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KMergeLeft,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        55.286610,
        3319,
        358,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorth,
        351,
        348,
        4,
        57,
        31,
        1303,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        57,
        57,
        1303,
        1303,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[
            ("I 81 South", true),
            ("US 322 West", true),
            ("American Legion Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        0.158406,
        10,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        262,
        270,
        0,
        1,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.348589,
        21,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        1,
        2,
        2,
        6,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[("67A-B", false, 0)],
        &[
            ("US 322 West", true, 2),
            ("US 22 West", true, 1),
            ("US 22 East", true, 0),
            ("PA 230 East", true, 0),
            ("Cameron Street", false, 0),
        ],
        &[
            ("Lewistown", false, 1),
            ("State College", false, 1),
            ("Harrisburg", false, 0),
        ],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.633177,
        39,
        8,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        286,
        353,
        2,
        4,
        6,
        31,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[("67B", false, 0)],
        &[("US 322 West", true, 2), ("US 22 West", true, 1)],
        &[("Lewistown", false, 1), ("State College", false, 1)],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KMergeLeft,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        55.286610,
        3319,
        358,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorth,
        351,
        348,
        4,
        57,
        31,
        1303,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        57,
        57,
        1303,
        1303,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_count_and_sort_exit_signs(&mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_path_right_x_straight_is_intersecting_forward_edge() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Raleigh Road", false)],
        0.027827,
        30.000000,
        RoadClass::KResidential,
        250,
        291,
        0,
        1,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 Intersecting forward link
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Raleigh Road", false)],
        0.054344,
        30.000000,
        RoadClass::KResidential,
        20,
        337,
        1,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );
    populate_intersecting_edge(
        add_intersecting_edge(&mut path),
        289,
        true,
        true,
        Traversability::KBoth,
    );

    // node:2
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    try_is_intersecting_forward_edge(&mb_test, 1, true);
}

#[test]
fn maneuversbuilder_test_path_left_x_straight_is_intersecting_forward_edge() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Raleigh Road", false)],
        0.047007,
        30.000000,
        RoadClass::KResidential,
        108,
        108,
        0,
        1,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 Intersecting forward link
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Raleigh Road", false)],
        0.046636,
        30.000000,
        RoadClass::KResidential,
        20,
        337,
        1,
        3,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );
    populate_intersecting_edge(
        add_intersecting_edge(&mut path),
        111,
        true,
        true,
        Traversability::KBoth,
    );

    // node:2
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    try_is_intersecting_forward_edge(&mb_test, 1, true);
}

#[test]
fn maneuversbuilder_test_path_slight_right_x_slight_left_is_intersecting_forward_edge() {
    let options = Options::default();
    let mut path = TripLeg::default();

    ///////////////////////////////////////////////////////////////////////////
    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Horace Greeley Road", false)],
        0.102593,
        30.000000,
        RoadClass::KResidential,
        23,
        13,
        0,
        6,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1 Intersecting forward link
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Horace Greeley Road", false)],
        0.205258,
        30.000000,
        RoadClass::KResidential,
        45,
        19,
        6,
        12,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );
    populate_intersecting_edge(
        add_intersecting_edge(&mut path),
        3,
        false,
        false,
        Traversability::KBoth,
    );

    // node:2
    path.node.push(Node::default());

    let mb_test = ManeuversBuilder::new(&options, &mut path);

    try_is_intersecting_forward_edge(&mb_test, 1, true);
}

#[test]
fn maneuversbuilder_test_combine_roundabout_maneuvers() {
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("first st", false)],
        &[],
        &[],
        "",
        1.0,
        1,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        0,
        100,
        0,
        0,
        0,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        1.0,
        1,
        32,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        150,
        250,
        0,
        0,
        5,
        10,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutExit,
        &[],
        &[],
        &[],
        "",
        2.0,
        1,
        90,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        280,
        310,
        0,
        0,
        10,
        15,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.0,
        1,
        0,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        0,
        0,
        0,
        0,
        15,
        15,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected combined maneuver list
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("first st", false)],
        &[],
        &[],
        "",
        1.0,
        1,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        0,
        100,
        0,
        0,
        0,
        5,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        1.0,
        2,
        32,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        150,
        310,
        0,
        0,
        5,
        15,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );
    // Manually update remaining maneuver attributes
    expected_maneuvers[1].set_has_combined_enter_exit_roundabout(true);
    expected_maneuvers[1].set_roundabout_exit_begin_heading(280);
    expected_maneuvers[1].set_roundabout_length(1.0);
    expected_maneuvers[1].set_roundabout_exit_length(2.0);
    expected_maneuvers[1].set_roundabout_exit_turn_degree(90);
    expected_maneuvers[1].set_roundabout_exit_shape_index(10);

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.0,
        1,
        0,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_combine_roundabout_maneuvers(&mut maneuvers, &expected_maneuvers);
}

#[test]
fn maneuversbuilder_test_un_collapse_roundabout_maneuvers() {
    // Create maneuver list
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("first st", false)],
        &[],
        &[],
        "",
        1.0,
        1,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        0,
        100,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        1.0,
        1,
        32,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        150,
        250,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutExit,
        &[],
        &[],
        &[],
        "",
        2.0,
        1,
        90,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        280,
        310,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    maneuvers.push(Maneuver::new());
    populate_maneuver(
        maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.0,
        1,
        0,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    ///////////////////////////////////////////////////////////////////////////
    // Create expected maneuver list with no collapsing
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KStart,
        &[("first st", false)],
        &[],
        &[],
        "",
        1.0,
        1,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        0,
        100,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        1.0,
        2,
        32,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        150,
        310,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KRoundaboutExit,
        &[],
        &[],
        &[],
        "",
        2.0,
        1,
        90,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        280,
        310,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    expected_maneuvers.push(Maneuver::new());
    populate_maneuver(
        expected_maneuvers.last_mut().unwrap(),
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.0,
        1,
        0,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        0,
    );

    try_un_collapsed_roundabout_maneuvers(&mut maneuvers, &expected_maneuvers);
}

// Not in the C++ suite: runs the whole `Build` pipeline on a two-edge straight road.
#[test]
fn maneuversbuilder_build_straight_road() {
    let options = Options::default();
    let mut path = TripLeg::default();
    path.location.push(proto::Location::default());
    path.location.push(proto::Location::default());
    path.admin.push(proto::trip_leg::Admin {
        country_code: "US".to_string(),
        state_code: "PA".to_string(),
        ..Default::default()
    });

    // node:0
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Main Street", false)],
        0.1,
        50.0,
        RoadClass::KResidential,
        90,
        90,
        0,
        2,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:1
    path.node.push(Node::default());
    populate_edge(
        last_edge(&mut path),
        &[("Main Street", false)],
        0.2,
        50.0,
        RoadClass::KResidential,
        90,
        90,
        2,
        4,
        Traversability::KBoth,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        &[],
        &[],
        &[],
        &[],
        TravelMode::KDrive,
    );

    // node:2 last node
    path.node.push(Node::default());

    let mut mb = ManeuversBuilder::new(&options, &mut path);
    let maneuvers = mb.build().unwrap();
    assert_eq!(maneuvers.len(), 2);
    assert_eq!(maneuvers[0].r#type(), ManeuverType::KStart);
    assert_eq!(maneuvers[0].begin_node_index(), 0);
    assert_eq!(maneuvers[0].end_node_index(), 2);
    assert!((maneuvers[0].length(proto::options::Units::Kilometers) - 0.3).abs() < 1e-6);
    assert_eq!(maneuvers[0].street_names().len(), 1);
    assert_eq!(maneuvers[1].r#type(), ManeuverType::KDestination);
    assert_eq!(maneuvers[1].end_shape_index(), 4);
}

// Not in the C++ suite: the trip path validation errors of `Produce`.
#[test]
fn maneuversbuilder_build_errors() {
    let options = Options::default();
    let mut path = TripLeg::default();
    let err = ManeuversBuilder::new(&options, &mut path)
        .build()
        .unwrap_err();
    assert_eq!(err.code, 210);
    path.node.push(Node::default());
    let err = ManeuversBuilder::new(&options, &mut path)
        .build()
        .unwrap_err();
    assert_eq!(err.code, 211);
    path.node.push(Node::default());
    let err = ManeuversBuilder::new(&options, &mut path)
        .build()
        .unwrap_err();
    assert_eq!(err.code, 212);
}
