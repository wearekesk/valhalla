//! Port of test/instructions.cc. The four `validate_osrm_*` tests serialize through
//! `tyr::serializeDirections`; tyr depends on odin, so they belong with tyr's tests.

mod common;

use odin::MarkupFormatter;
use odin::directions_builder::DirectionsBuilder;

#[allow(clippy::too_many_arguments)]
fn test_instructions(
    filename: &str,
    expected_routes_size: usize,
    expected_legs_size: usize,
    expected_maneuvers_size: usize,
    maneuver_index: usize,
    expected_text_instruction: &str,
    expected_verbal_succinct_transition_instruction: &str,
    expected_verbal_transition_alert_instruction: &str,
    expected_verbal_pre_transition_instruction: &str,
    expected_verbal_post_transition_instruction: &str,
) {
    let path_bytes = common::load_pinpoint(filename);
    assert_ne!(path_bytes.len(), 0);

    let mut request = common::decode_api(&path_bytes);

    DirectionsBuilder::build(&mut request, &MarkupFormatter::default()).unwrap();

    let directions = request.directions.as_ref().unwrap();
    assert_eq!(directions.routes.len(), expected_routes_size);
    assert_eq!(directions.routes[0].legs.len(), expected_legs_size);
    let leg = &directions.routes[0].legs[0];
    assert_eq!(leg.maneuver.len(), expected_maneuvers_size);

    let maneuver = &leg.maneuver[maneuver_index];
    assert_eq!(maneuver.text_instruction, expected_text_instruction);
    assert_eq!(
        maneuver.verbal_succinct_transition_instruction,
        expected_verbal_succinct_transition_instruction
    );
    assert_eq!(
        maneuver.verbal_transition_alert_instruction,
        expected_verbal_transition_alert_instruction
    );
    assert_eq!(
        maneuver.verbal_pre_transition_instruction,
        expected_verbal_pre_transition_instruction
    );
    assert_eq!(
        maneuver.verbal_post_transition_instruction,
        expected_verbal_post_transition_instruction
    );
}

#[test]
fn instructions_validate_ramp_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let expected_maneuvers_size = 3;
    let maneuver_index = 1;

    // Test take toward driving side right
    test_instructions(
        "test/pinpoints/instructions/ramp_take_toward_driving_side_right.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the PA 283 West ramp toward Harrisburg.",
        "",
        "Take the Pennsylvania 2 83 West ramp.",
        "Take the Pennsylvania 2 83 West ramp toward Harrisburg.",
        "Continue for a quarter mile.",
    );

    // Test take toward driving side left
    test_instructions(
        "test/pinpoints/instructions/ramp_take_toward_driving_side_left.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the M11 ramp toward London.",
        "",
        "Take the M11 ramp.",
        "Take the M11 ramp toward London.",
        "Continue for a half mile.",
    );
}

#[test]
fn instructions_validate_exit_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let mut expected_maneuvers_size = 3;
    let maneuver_index = 1;

    // Test exit left on right driving side
    test_instructions(
        "test/pinpoints/instructions/exit_left_driving_side_right.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the I 66 East exit on the left toward Washington.",
        "",
        "Take the Interstate 66 East exit on the left.",
        "Take the Interstate 66 East exit on the left toward Washington.",
        "",
    );

    // Test exit left on left driving side
    test_instructions(
        "test/pinpoints/instructions/exit_left_driving_side_left.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take exit 8 onto A120(W)|A120(W).",
        "",
        "Take exit 8.",
        "Take exit 8 onto A120(W)|A120(W).",
        "",
    );
    expected_maneuvers_size = 4;
    // Test exit non-motorway in PA
    test_instructions(
        "test/pinpoints/instructions/exit_right_nonmotorway_pa.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the PA 934 exit toward I 81/Fort Indiantown Gap/Annville.",
        "",
        "Take the Pennsylvania 9 34 exit.",
        "Take the Pennsylvania 9 34 exit toward Interstate 81, Fort Indiantown Gap.",
        "",
    );

    expected_maneuvers_size = 4;
    // Test exit non-motorway in VA
    test_instructions(
        "test/pinpoints/instructions/exit_right_nonmotorway_va.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the US 15 North exit toward Frederick Maryland.",
        "",
        "Take the U.S. 15 North exit.",
        "Take the U.S. 15 North exit toward Frederick Maryland.",
        "",
    );
}

#[test]
fn instructions_validate_multi_cue_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let expected_maneuvers_size = 4;
    let mut maneuver_index = 1;

    // Test imminent turn
    test_instructions(
        "test/pinpoints/instructions/multi_cue_imminent_turn.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn right onto Linden Road.",
        "Turn right. Then Turn left onto West Caracas Avenue.",
        "Turn right onto Linden Road.",
        "Turn right onto Linden Road. Then Turn left onto West Caracas Avenue.",
        "Continue for 400 feet.",
    );

    maneuver_index = 0;
    // Test the imminent start verbal multi-cue instruction
    test_instructions(
        "test/pinpoints/instructions/multi_cue_start_turn_destination.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Drive north on Hartman Bridge Road/PA 896.",
        "Drive north. Then Turn left onto U.S. 30.",
        "",
        "Drive north on Hartman Bridge Road, Pennsylvania 8 96. Then Turn left onto U.S. 30.",
        "Continue for 200 feet.",
    );

    maneuver_index = 1;
    // Test the distant turn verbal multi-cue instruction
    test_instructions(
        "test/pinpoints/instructions/multi_cue_start_turn_destination.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn left onto US 30/Lincoln Highway East.",
        "Turn left. Then, in 500 feet, Turn right.",
        "Turn left onto U.S. 30.",
        "Turn left onto U.S. 30, Lincoln Highway East. Then, in 500 feet, Turn right.",
        "Continue for 500 feet.",
    );

    maneuver_index = 2;
    // Test the distant destination verbal multi-cue instruction
    test_instructions(
        "test/pinpoints/instructions/multi_cue_start_turn_destination.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn right.",
        "Turn right. Then, in 100 feet, Adidas Outlet will be on the left.",
        "Turn right.",
        "Turn right. Then, in 100 feet, Adidas Outlet will be on the left.",
        "Continue for 100 feet.",
    );
}

#[test]
fn instructions_validate_roundabout_unnamed_cycleway_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let expected_maneuvers_size = 4;
    let mut maneuver_index = 0;

    // Test start maneuver on unnamed cycleway prior to roundabout
    test_instructions(
        "test/pinpoints/instructions/roundabout_unnamed_cycleway.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Bike east on the cycleway.",
        "Bike east. Then Enter the roundabout and take the 2nd exit.",
        "",
        "Bike east on the cycleway. Then Enter the roundabout and take the 2nd exit.",
        "Continue for 200 feet.",
    );

    maneuver_index = 1;
    // Test enter roundabout with unnamed cycleway
    test_instructions(
        "test/pinpoints/instructions/roundabout_unnamed_cycleway.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Enter the roundabout and take the 2nd exit.",
        "Enter the roundabout and take the 2nd exit.",
        "Enter the roundabout and take the 2nd exit.",
        "Enter the roundabout and take the 2nd exit.",
        "",
    );

    maneuver_index = 2;
    // Test exit roundabout onto unnamed cycleway
    test_instructions(
        "test/pinpoints/instructions/roundabout_unnamed_cycleway.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Exit the roundabout onto the cycleway.",
        "Exit the roundabout. Then, in 200 feet, You will arrive at your destination.",
        "",
        "Exit the roundabout onto the cycleway. Then, in 200 feet, You will arrive at your destination.",
        "Continue for 200 feet.",
    );
}

#[test]
fn instructions_validate_turn_at_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let expected_maneuvers_size = 3;
    let maneuver_index = 1;

    // Turn right at
    test_instructions(
        "test/pinpoints/instructions/turn_right_at.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn right at 新橋三丁目交番前.",
        "Turn right at 新橋三丁目交番前. Then, in 50 meters, You will arrive at your destination.",
        "Turn right at 新橋三丁目交番前.",
        "Turn right at 新橋三丁目交番前. Then, in 50 meters, You will arrive at your destination.",
        "Continue for 50 meters.",
    );

    // Turn right at using internal edge
    test_instructions(
        "test/pinpoints/instructions/turn_right_at_using_internal_edge.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn right at 万年橋東.",
        "Turn right at 万年橋東. Then You will arrive at your destination.",
        "Turn right at 万年橋東.",
        "Turn right at 万年橋東. Then You will arrive at your destination.",
        "Continue for 50 meters.",
    );

    // Make a right U-turn at
    test_instructions(
        "test/pinpoints/instructions/uturn_right_at.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Make a right U-turn at 銀座五丁目.",
        "Make a right U-turn at 銀座五丁目. Then You will arrive at 15.",
        "Make a right U-turn at 銀座五丁目.",
        "Make a right U-turn at 銀座五丁目. Then You will arrive at 15.",
        "Continue for 30 meters.",
    );

    // Turn left at
    test_instructions(
        "test/pinpoints/instructions/turn_left_at.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn left at 銀座七丁目.",
        "Turn left at 銀座七丁目. Then You will arrive at 花椿通り.",
        "Turn left at 銀座七丁目.",
        "Turn left at 銀座七丁目. Then You will arrive at 花椿通り.",
        "Continue for 20 meters.",
    );
}

#[test]
fn instructions_validate_obvious_maneuver_instructions() {
    let expected_routes_size = 1;
    let expected_legs_size = 1;
    let mut expected_maneuvers_size = 4;
    let mut maneuver_index = 1;

    // Simple name change collapsed
    test_instructions(
        "test/pinpoints/instructions/obvious_maneuver_simple_name_change.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn left onto Vine Street.",
        "Turn left.",
        "Turn left onto Vine Street.",
        "Turn left onto Vine Street.",
        "Continue for 5 miles.",
    );

    // Turn channel to continue collapsed
    test_instructions(
        "test/pinpoints/instructions/obvious_maneuver_turn_channel.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Bear right toward 8th Street.",
        "Bear right toward 8th Street.",
        "Bear right toward 8th Street.",
        "Bear right toward 8th Street.",
        "Continue for a quarter mile.",
    );

    // Suppress use of the begin street name when the step contains an obvious maneuver
    expected_maneuvers_size = 5;
    test_instructions(
        "test/pinpoints/instructions/obvious_maneuver_begin_name.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn left onto Hershey Road/PA 743/PA 341 Truck.",
        "Turn left.",
        "Turn left onto Hershey Road.",
        "Turn left onto Hershey Road, Pennsylvania 7 43.",
        "Continue for 8 miles.",
    );

    // Short continue collapsed
    // no continue on US 422; US 322 and then the PA 39 West/Hersheypark Drive Exit
    expected_maneuvers_size = 5;
    maneuver_index = 1;
    test_instructions(
        "test/pinpoints/instructions/obvious_maneuver_short_continue.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Turn right to take the US 322 East ramp.",
        "",
        "Turn right to take the U.S. 3 22 East ramp.",
        "Turn right to take the U.S. 3 22 East ramp.",
        "Continue for 1 mile.",
    );

    // Exit onto PA 39 West/Hersheypark Drive
    maneuver_index = 2;
    test_instructions(
        "test/pinpoints/instructions/obvious_maneuver_short_continue.pbf",
        expected_routes_size,
        expected_legs_size,
        expected_maneuvers_size,
        maneuver_index,
        "Take the PA 39 West/Hersheypark Drive exit toward Attractions.",
        "",
        "Take the Pennsylvania 39 West exit.",
        "Take the Pennsylvania 39 West, Hersheypark Drive exit toward Attractions.",
        "Continue for a half mile.",
    );
}
