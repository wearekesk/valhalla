//! Port of `test/enhancedtrippath.cc`.
#![allow(clippy::too_many_lines)]

use baldr::turn_lanes::*;
use odin::enhanced_trip_path::{EnhancedTripLegEdge, EnhancedTripLegNode, IntersectingEdgeCounts};
use proto::directions_leg::maneuver::Type as T;
use proto::trip_leg::{Edge, IntersectingEdge, Node, Traversability};
use proto::turn_lane::State as TurnLaneState;
use proto::{TravelMode, TurnLane};

fn try_calculate_right_left_intersecting_edge_counts(
    from_heading: u32,
    node: &Node,
    expected_xedge_counts: &IntersectingEdgeCounts,
) {
    let mut xedge_counts = IntersectingEdgeCounts::default();
    xedge_counts.clear();

    node.calculate_right_left_intersecting_edge_counts(
        from_heading,
        TravelMode::KDrive,
        &mut xedge_counts,
    );
    assert_eq!(xedge_counts.right, expected_xedge_counts.right);
    assert_eq!(
        xedge_counts.right_similar,
        expected_xedge_counts.right_similar
    );
    assert_eq!(
        xedge_counts.right_traversable_outbound,
        expected_xedge_counts.right_traversable_outbound
    );
    assert_eq!(
        xedge_counts.right_similar_traversable_outbound,
        expected_xedge_counts.right_similar_traversable_outbound
    );
    assert_eq!(xedge_counts.left, expected_xedge_counts.left);
    assert_eq!(
        xedge_counts.left_similar,
        expected_xedge_counts.left_similar
    );
    assert_eq!(
        xedge_counts.left_traversable_outbound,
        expected_xedge_counts.left_traversable_outbound
    );
    assert_eq!(
        xedge_counts.left_similar_traversable_outbound,
        expected_xedge_counts.left_similar_traversable_outbound
    );
}

fn node_with_heading(begin_heading: u32) -> Node {
    Node {
        edge: Some(Edge {
            begin_heading,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn add_xedge(node: &mut Node, begin_heading: u32, driveability: Option<Traversability>) {
    node.intersecting_edge.push(IntersectingEdge {
        begin_heading,
        driveability: driveability.map_or(0, |d| d as i32),
        ..Default::default()
    });
}

fn counts(v: [u32; 8]) -> IntersectingEdgeCounts {
    IntersectingEdgeCounts::new(v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7])
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_straight_straight() {
    // Path straight, intersecting straight
    let mut node1 = node_with_heading(5);
    add_xedge(&mut node1, 355, Some(Traversability::KBoth));
    try_calculate_right_left_intersecting_edge_counts(0, &node1, &counts([0, 0, 0, 0, 1, 1, 1, 1]));

    // Path straight, intersecting straight
    let mut node2 = node_with_heading(355);
    add_xedge(&mut node2, 5, Some(Traversability::KForward));
    try_calculate_right_left_intersecting_edge_counts(0, &node2, &counts([1, 1, 1, 1, 0, 0, 0, 0]));
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_slight_right_straight() {
    // Path slight right, intersecting straight
    let mut node1 = node_with_heading(11);
    add_xedge(&mut node1, 0, Some(Traversability::KBackward));
    try_calculate_right_left_intersecting_edge_counts(0, &node1, &counts([0, 0, 0, 0, 1, 1, 0, 0]));

    // Path slight right, intersecting straight
    let mut node2 = node_with_heading(105);
    add_xedge(&mut node2, 85, Some(Traversability::KNone));
    try_calculate_right_left_intersecting_edge_counts(
        90,
        &node2,
        &counts([0, 0, 0, 0, 1, 1, 0, 0]),
    );
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_slight_left_straight() {
    // Path slight left, intersecting straight
    let mut node1 = node_with_heading(345);
    add_xedge(&mut node1, 355, None);
    try_calculate_right_left_intersecting_edge_counts(0, &node1, &counts([1, 1, 0, 0, 0, 0, 0, 0]));

    // Path slight left, intersecting straight
    let mut node2 = node_with_heading(255);
    add_xedge(&mut node2, 275, None);
    try_calculate_right_left_intersecting_edge_counts(
        270,
        &node2,
        &counts([1, 1, 0, 0, 0, 0, 0, 0]),
    );
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_slight_left_right_left() {
    // Path slight left, intersecting right and left
    let mut node1 = node_with_heading(340);
    for h in [45, 90, 135, 315, 270, 225] {
        add_xedge(&mut node1, h, None);
    }
    try_calculate_right_left_intersecting_edge_counts(0, &node1, &counts([3, 0, 0, 0, 3, 1, 0, 0]));

    // Path slight left, intersecting right and left
    let mut node2 = node_with_heading(60);
    add_xedge(&mut node2, 157, Some(Traversability::KBoth));
    add_xedge(&mut node2, 337, Some(Traversability::KForward));
    try_calculate_right_left_intersecting_edge_counts(
        80,
        &node2,
        &counts([1, 0, 1, 0, 1, 0, 1, 0]),
    );
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_sharp_right_right_left() {
    // Path sharp right, intersecting right and left
    let mut node1 = node_with_heading(352);
    for h in [355, 270, 180, 90, 10] {
        add_xedge(&mut node1, h, None);
    }
    try_calculate_right_left_intersecting_edge_counts(
        180,
        &node1,
        &counts([1, 1, 0, 0, 4, 0, 0, 0]),
    );
}

#[test]
fn enhanced_trip_path_calculate_right_left_intersecting_edge_counts_sharp_left_right_left() {
    // Path sharp left, intersecting right and left
    let mut node1 = node_with_heading(10);
    for h in [90, 180, 270, 352, 355, 5] {
        add_xedge(&mut node1, h, None);
    }
    try_calculate_right_left_intersecting_edge_counts(
        180,
        &node1,
        &counts([5, 0, 0, 0, 1, 1, 0, 0]),
    );
}

fn lane(directions_mask: u16) -> TurnLane {
    TurnLane {
        directions_mask: u32::from(directions_mask),
        ..Default::default()
    }
}

#[test]
fn enhanced_trip_path_default_turn_lane_state_true() {
    let mut edge = Edge::default();
    edge.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    assert_eq!(edge.turn_lanes[0].state, TurnLaneState::KInvalid as i32);
}

fn try_has_active_turn_lane(edge: &Edge, expected: bool) {
    assert_eq!(edge.has_active_turn_lane(), expected);
}

#[test]
fn enhanced_trip_path_has_active_turn_lane_false() {
    let mut edge = Edge::default();
    edge.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    try_has_active_turn_lane(&edge, false);
}

#[test]
fn enhanced_trip_path_has_active_turn_lane_true() {
    let mut edge = Edge::default();
    edge.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge.turn_lanes.push(lane(K_TURN_LANE_RIGHT));

    // Left active
    edge.turn_lanes[0].state = TurnLaneState::KActive as i32;
    try_has_active_turn_lane(&edge, true);

    // Straight active
    edge.turn_lanes[0].state = TurnLaneState::KInvalid as i32;
    edge.turn_lanes[1].state = TurnLaneState::KActive as i32;
    try_has_active_turn_lane(&edge, true);

    // Right active
    edge.turn_lanes[1].state = TurnLaneState::KInvalid as i32;
    edge.turn_lanes[2].state = TurnLaneState::KActive as i32;
    try_has_active_turn_lane(&edge, true);
}

fn try_has_non_directional_turn_lane(edge: &Edge, expected: bool) {
    assert_eq!(edge.has_non_directional_turn_lane(), expected);
}

#[test]
fn enhanced_trip_path_has_non_directional_turn_lane_false() {
    let mut edge = Edge::default();
    edge.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    try_has_non_directional_turn_lane(&edge, false);
}

#[test]
fn enhanced_trip_path_has_non_directional_turn_lane_true() {
    let mut edge_1 = Edge::default();
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_NONE));
    try_has_non_directional_turn_lane(&edge_1, true);

    let mut edge_2 = Edge::default();
    edge_2.turn_lanes.push(lane(K_TURN_LANE_EMPTY));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    try_has_non_directional_turn_lane(&edge_2, true);
}

fn clear_active_turn_lanes(edge: &mut Edge) {
    for turn_lane in &mut edge.turn_lanes {
        turn_lane.state = TurnLaneState::KInvalid as i32;
    }
}

fn try_activate_turn_lanes(
    edge: &mut Edge,
    turn_lane_direction: u16,
    remaining_step_distance: f32,
    curr_maneuver_type: T,
    next_maneuver_type: T,
    expected_activated_count: u16,
) {
    let activated_count = edge.activate_turn_lanes(
        turn_lane_direction,
        remaining_step_distance,
        curr_maneuver_type,
        next_maneuver_type,
    );
    assert_eq!(
        activated_count, expected_activated_count,
        "Incorrect activated count returned from ActivateTurnLanes({turn_lane_direction}, \
         {remaining_step_distance}, {}, {}) - found: {activated_count} | expected: \
         {expected_activated_count}",
        curr_maneuver_type as i32, next_maneuver_type as i32
    );
}

#[test]
fn enhanced_trip_path_test_activate_turn_lanes() {
    //
    // Test various active angles
    //
    let mut edge_1 = Edge::default();
    edge_1.turn_lanes.push(lane(K_TURN_LANE_REVERSE));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_LEFT | K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_THROUGH | K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_RIGHT));

    let remaining_step_distance: f32 = 2.0; // kilometers
    let next_maneuver_type = T::KRight;

    // Reverse active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_REVERSE,
        remaining_step_distance,
        T::KUturnLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_LEFT,
        remaining_step_distance,
        T::KSharpLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_LEFT,
        remaining_step_distance,
        T::KLeft,
        next_maneuver_type,
        3,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight left non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Through active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        4,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight right non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_RIGHT,
        remaining_step_distance,
        T::KRight,
        next_maneuver_type,
        2,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_RIGHT,
        remaining_step_distance,
        T::KSharpRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    //
    // Test slight left, through, and merge right
    //
    let mut edge_2 = Edge::default();
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_RIGHT));

    // Slight left active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        2,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Through active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        3,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Merge-to-right active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_MERGE_TO_RIGHT,
        remaining_step_distance,
        T::KMergeRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    //
    // Test merge left, through, and slight right
    //
    let mut edge_3 = Edge::default();
    edge_3.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_LEFT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));

    // Merge-to-left active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_MERGE_TO_LEFT,
        remaining_step_distance,
        T::KMergeLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Through active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        3,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Slight right active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        2,
    );
    clear_active_turn_lanes(&mut edge_3);

    //
    // Test u-turn maneuver with left/right lane
    //
    let mut edge_4 = Edge::default();
    edge_4.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    edge_4.turn_lanes.push(lane(K_TURN_LANE_RIGHT));

    // Both left turns active
    try_activate_turn_lanes(
        &mut edge_4,
        K_TURN_LANE_LEFT,
        remaining_step_distance,
        T::KLeft,
        next_maneuver_type,
        2,
    );
    clear_active_turn_lanes(&mut edge_4);

    // Left most turn active
    try_activate_turn_lanes(
        &mut edge_4,
        K_TURN_LANE_LEFT,
        remaining_step_distance,
        T::KUturnLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_4);

    // Both right turns active
    try_activate_turn_lanes(
        &mut edge_4,
        K_TURN_LANE_RIGHT,
        remaining_step_distance,
        T::KRight,
        next_maneuver_type,
        2,
    );
    clear_active_turn_lanes(&mut edge_4);

    // Right most turn active
    try_activate_turn_lanes(
        &mut edge_4,
        K_TURN_LANE_RIGHT,
        remaining_step_distance,
        T::KUturnRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_4);
}

#[test]
fn enhanced_trip_path_test_activate_turn_lanes_short_next_right() {
    //
    // Test various active angles
    //
    let mut edge_1 = Edge::default();
    edge_1.turn_lanes.push(lane(K_TURN_LANE_REVERSE));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_LEFT | K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_THROUGH | K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_RIGHT));

    let remaining_step_distance: f32 = 0.1; // kilometers
    let next_maneuver_type = T::KRight;

    // Reverse active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_REVERSE,
        remaining_step_distance,
        T::KUturnLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_LEFT,
        remaining_step_distance,
        T::KSharpLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_LEFT,
        remaining_step_distance,
        T::KLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight left non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Through active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight right non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_RIGHT,
        remaining_step_distance,
        T::KRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_RIGHT,
        remaining_step_distance,
        T::KSharpRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    //
    // Test slight left, through, and merge right
    //
    let mut edge_2 = Edge::default();
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_RIGHT));

    // Slight left active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Through active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Merge-to-right active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_MERGE_TO_RIGHT,
        remaining_step_distance,
        T::KMergeRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    //
    // Test merge left, through, and slight right
    //
    let mut edge_3 = Edge::default();
    edge_3.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_LEFT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));

    // Merge-to-left active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_MERGE_TO_LEFT,
        remaining_step_distance,
        T::KMergeLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Through active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Slight right active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);
}

#[test]
fn enhanced_trip_path_test_activate_turn_lanes_short_next_left() {
    //
    // Test various active angles
    //
    let mut edge_1 = Edge::default();
    edge_1.turn_lanes.push(lane(K_TURN_LANE_REVERSE));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_LEFT));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_LEFT | K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_1
        .turn_lanes
        .push(lane(K_TURN_LANE_THROUGH | K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_RIGHT));
    edge_1.turn_lanes.push(lane(K_TURN_LANE_SHARP_RIGHT));

    let remaining_step_distance: f32 = 0.1; // kilometers
    let next_maneuver_type = T::KLeft;

    // Reverse active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_REVERSE,
        remaining_step_distance,
        T::KUturnLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_LEFT,
        remaining_step_distance,
        T::KSharpLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Left active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_LEFT,
        remaining_step_distance,
        T::KLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight left non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Through active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Slight right non-active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        0,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_RIGHT,
        remaining_step_distance,
        T::KRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    // Sharp right active
    try_activate_turn_lanes(
        &mut edge_1,
        K_TURN_LANE_SHARP_RIGHT,
        remaining_step_distance,
        T::KSharpRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_1);

    //
    // Test slight left, through, and merge right
    //
    let mut edge_2 = Edge::default();
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_LEFT));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_2.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_RIGHT));

    // Slight left active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_SLIGHT_LEFT,
        remaining_step_distance,
        T::KSlightLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Through active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    // Merge-to-right active
    try_activate_turn_lanes(
        &mut edge_2,
        K_TURN_LANE_MERGE_TO_RIGHT,
        remaining_step_distance,
        T::KMergeRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_2);

    //
    // Test merge left, through, and slight right
    //
    let mut edge_3 = Edge::default();
    edge_3.turn_lanes.push(lane(K_TURN_LANE_MERGE_TO_LEFT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_THROUGH));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));
    edge_3.turn_lanes.push(lane(K_TURN_LANE_SLIGHT_RIGHT));

    // Merge-to-left active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_MERGE_TO_LEFT,
        remaining_step_distance,
        T::KMergeLeft,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Through active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_THROUGH,
        remaining_step_distance,
        T::KContinue,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);

    // Slight right active
    try_activate_turn_lanes(
        &mut edge_3,
        K_TURN_LANE_SLIGHT_RIGHT,
        remaining_step_distance,
        T::KSlightRight,
        next_maneuver_type,
        1,
    );
    clear_active_turn_lanes(&mut edge_3);
}
