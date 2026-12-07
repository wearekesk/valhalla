//! Port of `test/narrativebuilder.cc`.
//!
//! The C++ file has `#ifdef __APPLE__` expectations for transit times (`08:02`); only the glibc
//! branch (`8:02 AM`) is ported because odin's time formatting produces it on every platform.

#![allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools,
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::cast_possible_truncation,
    clippy::needless_pass_by_value,
    clippy::similar_names,
    clippy::field_reassign_with_default
)]

use baldr::verbal_text_formatter::VerbalTextFormatterFactory;
use odin::maneuver::{Maneuver, RelativeDirection, TrailType};
use odin::markup_formatter::MarkupFormatter;
use odin::narrative_builder::NarrativeBuilder;
use odin::narrative_builder_factory::NarrativeBuilderFactory;
use odin::narrative_dictionary::NarrativeDictionary;
use odin::sign::Sign;
use odin::transit_route_info::TransitRouteInfo;
use odin::util::{
    K_ELEMENT_MAX_COUNT, K_LIMIT_BY_CONSEUCTIVE_COUNT, K_VERBAL_DELIM,
    K_VERBAL_POST_ELEMENT_MAX_COUNT, get_locales,
};
use proto::directions_leg::maneuver::{CardinalDirection, Type as ManeuverType};
use proto::lat_lng::{HasLat, HasLng};
use proto::location::SideOfStreet;
use proto::options::{HasLanguage, Units};
use proto::transit_platform_info::Type as TransitPlatformInfoType;
use proto::{LatLng, Location, Options, TransitPlatformInfo, TransitType, TravelMode, TripLeg};

/// `(text, is_route_number)`
type Names<'a> = &'a [(&'a str, bool)];
/// `(text, is_route_number, consecutive_count)`
type SignItems<'a> = &'a [(&'a str, bool, u32)];

fn set_language(options: &mut Options, language: &str) {
    options.has_language = Some(HasLanguage::Language(language.to_string()));
}

fn get_narrative_dictionary(options: &Options) -> &'static NarrativeDictionary {
    let language = match &options.has_language {
        Some(HasLanguage::Language(language)) => language.as_str(),
        None => "",
    };
    get_locales().get(language).expect("Invalid language tag.")
}

fn push_signs(list: &mut Vec<Sign>, items: SignItems<'_>) {
    for &(text, is_route_number, consecutive_count) in items {
        list.push(Sign::new(text, is_route_number, None));
        list.last_mut()
            .unwrap()
            .set_consecutive_count(consecutive_count);
    }
}

fn populate_maneuver(
    maneuver: &mut Maneuver,
    country_code: &str,
    state_code: &str,
    r#type: ManeuverType,
    street_names: Names<'_>,
    begin_street_names: Names<'_>,
    cross_street_names: Names<'_>,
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
    ramp: bool,
    turn_channel: bool,
    ferry: bool,
    rail_ferry: bool,
    roundabout: bool,
    portions_toll: bool,
    portions_unpaved: bool,
    portions_highway: bool,
    internal_intersection: bool,
    exit_numbers: SignItems<'_>,
    exit_branches: SignItems<'_>,
    exit_towards: SignItems<'_>,
    exit_names: SignItems<'_>,
    internal_right_turn_count: u32,
    internal_left_turn_count: u32,
    roundabout_exit_count: u32,
    fork: bool,
    begin_intersecting_edge_name_consistency: bool,
    intersecting_forward_edge: bool,
    verbal_succinct_transition_instruction: &str,
    verbal_transition_alert_instruction: &str,
    verbal_pre_transition_instruction: &str,
    verbal_post_transition_instruction: &str,
    tee: bool,
    unnamed_walkway: bool,
    unnamed_cycleway: bool,
    unnamed_mountain_bike_trail: bool,
    basic_time: f32,
    imminent_verbal_multi_cue: bool,
    drive_on_right: bool,
    has_long_street_name: bool,
) {
    maneuver.set_verbal_formatter(VerbalTextFormatterFactory::create(country_code, state_code));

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
    maneuver.set_ramp(ramp);
    maneuver.set_turn_channel(turn_channel);
    maneuver.set_ferry(ferry);
    maneuver.set_rail_ferry(rail_ferry);
    maneuver.set_roundabout(roundabout);
    maneuver.set_portions_toll(portions_toll);
    maneuver.set_portions_unpaved(portions_unpaved);
    maneuver.set_portions_highway(portions_highway);
    maneuver.set_internal_intersection(internal_intersection);
    maneuver.set_drive_on_right(drive_on_right);
    maneuver.set_long_street_name(has_long_street_name);

    let signs = maneuver.mutable_signs();
    push_signs(signs.mutable_exit_number_list(), exit_numbers);
    push_signs(signs.mutable_exit_branch_list(), exit_branches);
    push_signs(signs.mutable_exit_toward_list(), exit_towards);
    push_signs(signs.mutable_exit_name_list(), exit_names);

    maneuver.set_internal_right_turn_count(internal_right_turn_count);
    maneuver.set_internal_left_turn_count(internal_left_turn_count);
    maneuver.set_roundabout_exit_count(roundabout_exit_count);
    maneuver.set_fork(fork);
    maneuver.set_begin_intersecting_edge_name_consistency(begin_intersecting_edge_name_consistency);
    maneuver.set_intersecting_forward_edge(intersecting_forward_edge);
    maneuver.set_verbal_succinct_transition_instruction(verbal_succinct_transition_instruction);
    maneuver.set_verbal_transition_alert_instruction(verbal_transition_alert_instruction);
    maneuver.set_verbal_pre_transition_instruction(verbal_pre_transition_instruction);
    maneuver.set_verbal_post_transition_instruction(verbal_post_transition_instruction);
    maneuver.set_tee(tee);
    if unnamed_walkway {
        maneuver.set_trail_type(TrailType::UnnamedWalkway);
    }
    if unnamed_cycleway {
        maneuver.set_trail_type(TrailType::UnnamedCycleway);
    }
    if unnamed_mountain_bike_trail {
        maneuver.set_trail_type(TrailType::UnnamedMtbTrail);
    }
    maneuver.set_basic_time(f64::from(basic_time));
    maneuver.set_imminent_verbal_multi_cue(imminent_verbal_multi_cue);
}

fn populate_transit_info(
    transit_info: &mut TransitRouteInfo,
    onestop_id: &str,
    block_id: u32,
    trip_id: u32,
    short_name: &str,
    long_name: &str,
    headsign: &str,
    color: u32,
    text_color: u32,
    description: &str,
    operator_onestop_id: &str,
    operator_name: &str,
    operator_url: &str,
) {
    transit_info.onestop_id = onestop_id.to_string();
    transit_info.block_id = block_id;
    transit_info.trip_id = trip_id;
    transit_info.short_name = short_name.to_string();
    transit_info.long_name = long_name.to_string();
    transit_info.headsign = headsign.to_string();
    transit_info.color = color;
    transit_info.text_color = text_color;
    transit_info.description = description.to_string();
    transit_info.operator_onestop_id = operator_onestop_id.to_string();
    transit_info.operator_name = operator_name.to_string();
    transit_info.operator_url = operator_url.to_string();
}

fn get_transit_platform_info(
    r#type: TransitPlatformInfoType,
    onestop_id: &str,
    name: &str,
    arrival_date_time: &str,
    departure_date_time: &str,
    assumed_schedule: bool,
    lat: f32,
    lng: f32,
) -> TransitPlatformInfo {
    let mut transit_platform_info = TransitPlatformInfo::default();

    transit_platform_info.set_type(r#type);
    transit_platform_info.onestop_id = onestop_id.to_string();
    transit_platform_info.name = name.to_string();
    transit_platform_info.arrival_date_time = arrival_date_time.to_string();
    transit_platform_info.departure_date_time = departure_date_time.to_string();
    transit_platform_info.assumed_schedule = assumed_schedule;
    transit_platform_info.ll = Some(LatLng {
        has_lat: Some(HasLat::Lat(f64::from(lat))),
        has_lng: Some(HasLng::Lng(f64::from(lng))),
    });
    transit_platform_info.station_onestop_id = "TBD".to_string();
    transit_platform_info.station_name = name.to_string();

    transit_platform_info
}

fn try_build(
    options: &Options,
    maneuvers: &mut Vec<Maneuver>,
    expected_maneuvers: &[Maneuver],
    etp: Option<&TripLeg>,
) {
    let markup_formatter = MarkupFormatter::default();
    let mut narrative_builder = NarrativeBuilderFactory::create(options, etp, &markup_formatter)
        .expect("Invalid language tag.");
    narrative_builder.build(maneuvers);

    // Check maneuver list sizes
    assert_eq!(maneuvers.len(), expected_maneuvers.len());

    for (man, expected_man) in maneuvers.iter().zip(expected_maneuvers.iter()) {
        assert_eq!(man.r#type(), expected_man.r#type());
        assert_eq!(man.instruction(), expected_man.instruction());
        assert_eq!(
            man.verbal_succinct_transition_instruction(),
            expected_man.verbal_succinct_transition_instruction()
        );
        assert_eq!(
            man.verbal_transition_alert_instruction(),
            expected_man.verbal_transition_alert_instruction()
        );
        assert_eq!(
            man.verbal_pre_transition_instruction(),
            expected_man.verbal_pre_transition_instruction()
        );
        assert_eq!(
            man.verbal_post_transition_instruction(),
            expected_man.verbal_post_transition_instruction()
        );
        assert_eq!(man.depart_instruction(), expected_man.depart_instruction());
        assert_eq!(
            man.verbal_depart_instruction(),
            expected_man.verbal_depart_instruction()
        );
        assert_eq!(man.arrive_instruction(), expected_man.arrive_instruction());
        assert_eq!(
            man.verbal_arrive_instruction(),
            expected_man.verbal_arrive_instruction()
        );
    }
}

fn verify_to_stay_on(maneuver: &Maneuver, expected_to_stay_on: bool) {
    assert_eq!(maneuver.to_stay_on(), expected_to_stay_on);
}

fn set_expected_maneuver_instructions(
    expected_maneuvers: &mut [Maneuver],
    instruction: &str,
    verbal_succinct_transition_instruction: &str,
    verbal_transition_alert_instruction: &str,
    verbal_pre_transition_instruction: &str,
    verbal_post_transition_instruction: &str,
    depart_instruction: &str,
    verbal_depart_instruction: &str,
    arrive_instruction: &str,
    verbal_arrive_instruction: &str,
) {
    let maneuver = expected_maneuvers.last_mut().unwrap();
    maneuver.set_instruction(instruction);
    maneuver.set_verbal_succinct_transition_instruction(verbal_succinct_transition_instruction);
    maneuver.set_verbal_transition_alert_instruction(verbal_transition_alert_instruction);
    maneuver.set_verbal_pre_transition_instruction(verbal_pre_transition_instruction);
    maneuver.set_verbal_post_transition_instruction(verbal_post_transition_instruction);
    maneuver.set_depart_instruction(depart_instruction);
    maneuver.set_verbal_depart_instruction(verbal_depart_instruction);
    maneuver.set_arrive_instruction(arrive_instruction);
    maneuver.set_verbal_arrive_instruction(verbal_arrive_instruction);
}

fn set_expected_previous_maneuver_instructions(
    expected_maneuvers: &mut [Maneuver],
    instruction: &str,
    verbal_succinct_transition_instruction: &str,
    verbal_transition_alert_instruction: &str,
    verbal_pre_transition_instruction: &str,
    verbal_post_transition_instruction: &str,
) {
    let maneuver = expected_maneuvers.first_mut().unwrap();
    maneuver.set_instruction(instruction);
    maneuver.set_verbal_succinct_transition_instruction(verbal_succinct_transition_instruction);
    maneuver.set_verbal_transition_alert_instruction(verbal_transition_alert_instruction);
    maneuver.set_verbal_pre_transition_instruction(verbal_pre_transition_instruction);
    maneuver.set_verbal_post_transition_instruction(verbal_post_transition_instruction);
}

fn create_verbal_post_maneuver(
    street_names: Names<'_>,
    kilometers: f32,
    r#type: ManeuverType,
) -> Maneuver {
    let mut maneuver = Maneuver::new();
    maneuver.set_street_names_from_pairs(street_names.iter().copied());
    maneuver.set_length(kilometers);
    maneuver.set_type(r#type);

    maneuver
}

fn try_form_verbal_post_transition_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    include_street_names: bool,
    expected: &str,
) {
    assert_eq!(
        nbt.form_verbal_post_transition_instruction(
            &mut maneuver,
            include_street_names,
            K_VERBAL_POST_ELEMENT_MAX_COUNT,
            K_VERBAL_DELIM,
        ),
        expected
    );
}

fn create_verbal_multi_cue_current_maneuver(
    verbal_pre_transition_instruction: &str,
    is_distant_verbal_multi_cue: bool,
    kilometers: f32,
) -> Maneuver {
    let mut maneuver = Maneuver::new();
    maneuver.set_verbal_pre_transition_instruction(verbal_pre_transition_instruction);
    if is_distant_verbal_multi_cue {
        maneuver.set_distant_verbal_multi_cue(true);
    } else {
        maneuver.set_imminent_verbal_multi_cue(true);
    }
    maneuver.set_length(kilometers);

    maneuver
}

fn create_verbal_multi_cue_next_maneuver(verbal_transition_alert_instruction: &str) -> Maneuver {
    let mut maneuver = Maneuver::new();
    maneuver.set_verbal_transition_alert_instruction(verbal_transition_alert_instruction);

    maneuver
}

fn try_form_verbal_multi_cue(
    nbt: &mut NarrativeBuilder<'_>,
    mut current_maneuver: Maneuver,
    mut next_maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_verbal_multi_cue(&mut current_maneuver, &mut next_maneuver, false),
        expected
    );
}

fn try_form_verbal_alert_approach_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    distance: f32,
    verbal_cue: &str,
    expected: &str,
) {
    assert_eq!(
        nbt.form_verbal_alert_approach_instruction(distance, verbal_cue),
        expected
    );
}

fn create_sign_maneuver(
    r#type: ManeuverType,
    relative_direction: RelativeDirection,
    drive_on_right: bool,
    exit_numbers: SignItems<'_>,
    exit_branches: SignItems<'_>,
    exit_towards: SignItems<'_>,
    exit_names: SignItems<'_>,
) -> Maneuver {
    let mut maneuver = Maneuver::new();
    maneuver.set_type(r#type);
    maneuver.set_begin_relative_direction(relative_direction);
    maneuver.set_drive_on_right(drive_on_right);
    let signs = maneuver.mutable_signs();
    push_signs(signs.mutable_exit_number_list(), exit_numbers);
    push_signs(signs.mutable_exit_branch_list(), exit_branches);
    push_signs(signs.mutable_exit_toward_list(), exit_towards);
    push_signs(signs.mutable_exit_name_list(), exit_names);

    maneuver
}

fn try_form_ramp_straight_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_ramp_straight_instruction(
            &mut maneuver,
            K_LIMIT_BY_CONSEUCTIVE_COUNT,
            K_ELEMENT_MAX_COUNT
        ),
        expected
    );
}

fn try_form_ramp_right_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_ramp_instruction(
            &mut maneuver,
            K_LIMIT_BY_CONSEUCTIVE_COUNT,
            K_ELEMENT_MAX_COUNT
        ),
        expected
    );
}

fn try_form_ramp_left_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_ramp_instruction(
            &mut maneuver,
            K_LIMIT_BY_CONSEUCTIVE_COUNT,
            K_ELEMENT_MAX_COUNT
        ),
        expected
    );
}

fn try_form_exit_right_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_exit_instruction(
            &mut maneuver,
            K_LIMIT_BY_CONSEUCTIVE_COUNT,
            K_ELEMENT_MAX_COUNT
        ),
        expected
    );
}

fn try_form_exit_left_instruction(
    nbt: &mut NarrativeBuilder<'_>,
    mut maneuver: Maneuver,
    expected: &str,
) {
    assert_eq!(
        nbt.form_exit_instruction(
            &mut maneuver,
            K_LIMIT_BY_CONSEUCTIVE_COUNT,
            K_ELEMENT_MAX_COUNT
        ),
        expected
    );
}

fn populate_start_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_start_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_start_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("US 222", true), ("PA 272", true)],
        &[
            ("North Prince Street", false),
            ("US 222", true),
            ("PA 272", true),
        ],
        &[],
        "",
        5.098166_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        173,
        143,
        0,
        45,
        0,
        88,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_start_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_start_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_start_maneuver_list_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_9(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("US 222", true), ("PA 272", true)],
        &[
            ("North Prince Street", false),
            ("US 222", true),
            ("PA 272", true),
        ],
        &[],
        "",
        5.098166_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        173,
        143,
        0,
        45,
        0,
        88,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_start_maneuver_list_10(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_start_maneuver_list_11(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_12(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_start_maneuver_list_13(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_13_unnamed_walkway(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.050737_f64 as f32,
        35,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        213,
        209,
        0,
        3,
        0,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        true,
        false,
        false,
        36.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_13_pedestrian_crossing(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.050737_f64 as f32,
        35,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        213,
        209,
        0,
        3,
        0,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        true,
        false,
        false,
        36.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_pedestrian_crossing(true);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_14(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("US 222", true), ("PA 272", true)],
        &[
            ("North Prince Street", false),
            ("US 222", true),
            ("PA 272", true),
        ],
        &[],
        "",
        5.098166_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        173,
        143,
        0,
        45,
        0,
        88,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_start_maneuver_list_15(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_start_maneuver_list_16(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.786592_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        88,
        80,
        0,
        1,
        0,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_17(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_start_maneuver_list_18(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("5th Avenue", false)],
        &[],
        &[],
        "",
        0.224001_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouthWest,
        209,
        209,
        0,
        3,
        0,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_18_unnamed_cycleway(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        2.675882_f64 as f32,
        386,
        0,
        RelativeDirection::None,
        CardinalDirection::KEast,
        84,
        70,
        0,
        2,
        0,
        93,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        true,
        false,
        482.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_18_unnamed_mountain_bike_trail(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[],
        &[],
        &[],
        "",
        0.200000_f64 as f32,
        29,
        0,
        RelativeDirection::None,
        CardinalDirection::KWest,
        269,
        221,
        0,
        2,
        0,
        21,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        true,
        36.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_start_maneuver_list_19(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("US 222", true), ("PA 272", true)],
        &[
            ("North Prince Street", false),
            ("US 222", true),
            ("PA 272", true),
        ],
        &[],
        "",
        5.098166_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KSouth,
        173,
        143,
        0,
        45,
        0,
        88,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_destination_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        6,
        6,
        7,
        7,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_destination_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KDestination,
        &[],
        &[],
        &[],
        "",
        0.000000_f64 as f32,
        0,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorth,
        0,
        0,
        120,
        120,
        1756,
        1756,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_destination_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KDestinationRight,
        &[],
        &[],
        &[],
        "",
        0.000000_f64 as f32,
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
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_destination_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KDestinationLeft,
        &[],
        &[],
        &[],
        "",
        0.000000_f64 as f32,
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
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_becomes_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KSlightRight,
        &[("Vine Street", false)],
        &[],
        &[],
        "",
        0.365000_f64 as f32,
        25,
        25,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorth,
        355,
        25,
        47,
        49,
        497,
        504,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        19.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KBecomes,
        &[("Middletown Road", false)],
        &[],
        &[],
        "",
        1.489000_f64 as f32,
        98,
        4,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        29,
        30,
        49,
        65,
        504,
        529,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        97.0,
        false,
        true,
        false,
    );
}

fn populate_continue_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KContinue,
        &[],
        &[],
        &[],
        "",
        0.097000_f64 as f32,
        26,
        0,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        291,
        323,
        1,
        3,
        3,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_continue_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KContinue,
        &[],
        &[],
        &[],
        "",
        0.097000_f64 as f32,
        26,
        0,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        291,
        323,
        1,
        3,
        3,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_continue_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KContinue,
        &[("10th Avenue", false)],
        &[],
        &[],
        "",
        0.481000_f64 as f32,
        34,
        6,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouth,
        185,
        218,
        2,
        5,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_continue_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KContinue,
        &[("10th Avenue", false)],
        &[],
        &[],
        "",
        0.481000_f64 as f32,
        34,
        6,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouth,
        185,
        218,
        2,
        5,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_turn_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KLeft,
        &[],
        &[],
        &[],
        "",
        0.824000_f64 as f32,
        60,
        282,
        RelativeDirection::Left,
        CardinalDirection::KWest,
        260,
        268,
        1,
        2,
        1,
        8,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_turn_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KLeft,
        &[("Middletown Road", false)],
        &[],
        &[],
        "",
        2.011000_f64 as f32,
        152,
        271,
        RelativeDirection::Left,
        CardinalDirection::KNorthEast,
        28,
        14,
        5,
        10,
        40,
        83,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        true,
        false,
        false,
        false,
        129.0,
        false,
        true,
        false,
    );
}

fn populate_turn_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KLeft,
        &[("MD 924", true)],
        &[
            ("North Bond Street", false),
            ("US 1 Business", true),
            ("MD 924", true),
        ],
        &[],
        "",
        0.840369_f64 as f32,
        111,
        282,
        RelativeDirection::Left,
        CardinalDirection::KSouthEast,
        141,
        144,
        2,
        16,
        2,
        27,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_turn_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KRight,
        &[("Sunstone Drive", false)],
        &[],
        &[],
        "",
        0.077000_f64 as f32,
        49,
        89,
        RelativeDirection::Right,
        CardinalDirection::KEast,
        75,
        77,
        1,
        3,
        1,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KRight,
        &[("Sunstone Drive", false)],
        &[],
        &[],
        "",
        0.038000_f64 as f32,
        12,
        90,
        RelativeDirection::Right,
        CardinalDirection::KSouth,
        167,
        167,
        3,
        4,
        3,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        true,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_sharp_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSharpLeft,
        &[],
        &[],
        &[],
        "",
        0.824000_f64 as f32,
        60,
        201,
        RelativeDirection::Left,
        CardinalDirection::KWest,
        260,
        268,
        1,
        2,
        1,
        8,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_sharp_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSharpRight,
        &[("Flatbush Avenue", false)],
        &[],
        &[],
        "",
        0.192229_f64 as f32,
        44,
        147,
        RelativeDirection::Right,
        CardinalDirection::KNorthWest,
        322,
        322,
        1,
        4,
        1,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_sharp_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSharpLeft,
        &[("MD 924", true)],
        &[
            ("North Bond Street", false),
            ("US 1 Business", true),
            ("MD 924", true),
        ],
        &[],
        "",
        0.840369_f64 as f32,
        111,
        201,
        RelativeDirection::Left,
        CardinalDirection::KSouthEast,
        141,
        144,
        2,
        16,
        2,
        27,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_sharp_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KSharpRight,
        &[("Sunstone Drive", false)],
        &[],
        &[],
        "",
        0.077000_f64 as f32,
        49,
        147,
        RelativeDirection::Right,
        CardinalDirection::KEast,
        75,
        77,
        1,
        3,
        1,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KSharpRight,
        &[("Sunstone Drive", false)],
        &[],
        &[],
        "",
        0.038000_f64 as f32,
        12,
        149,
        RelativeDirection::Right,
        CardinalDirection::KSouth,
        167,
        167,
        3,
        4,
        3,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        true,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_bear_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSlightRight,
        &[],
        &[],
        &[],
        "",
        0.018000_f64 as f32,
        9,
        37,
        RelativeDirection::Right,
        CardinalDirection::KNorthWest,
        303,
        303,
        3,
        4,
        12,
        13,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_bear_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSlightLeft,
        &[("Arlen Road", false)],
        &[],
        &[],
        "",
        0.118000_f64 as f32,
        22,
        323,
        RelativeDirection::Left,
        CardinalDirection::KEast,
        86,
        126,
        210,
        212,
        1566,
        1576,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_bear_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KSlightRight,
        &[("US 1 Business", true)],
        &[("Belair Road", false), ("US 1 Business", true)],
        &[],
        "",
        3.431836_f64 as f32,
        275,
        30,
        RelativeDirection::KeepRight,
        CardinalDirection::KNorthEast,
        36,
        115,
        82,
        115,
        257,
        338,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_bear_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KRoundaboutExit,
        &[("US 15", true)],
        &[("Catoctin Mountain Highway", false), ("US 15", true)],
        &[],
        "",
        18.278002_f64 as f32,
        928,
        34,
        RelativeDirection::Right,
        CardinalDirection::KSouth,
        201,
        204,
        161,
        187,
        1461,
        1805,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        900.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KSlightLeft,
        &[("US 15 South", true)],
        &[],
        &[],
        "",
        4.137000_f64 as f32,
        232,
        349,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouth,
        193,
        197,
        187,
        197,
        1805,
        1878,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        200.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_uturn_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KUturnLeft,
        &[],
        &[],
        &[],
        "",
        0.592000_f64 as f32,
        28,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KEast,
        76,
        76,
        3,
        4,
        24,
        25,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_uturn_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KUturnRight,
        &[("Bunker Hill Road", false)],
        &[],
        &[],
        "",
        0.592000_f64 as f32,
        28,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KEast,
        76,
        76,
        3,
        4,
        24,
        25,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_uturn_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KRight,
        &[("Bunker Hill Road", false)],
        &[],
        &[],
        "",
        0.287000_f64 as f32,
        28,
        81,
        RelativeDirection::Right,
        CardinalDirection::KNorthWest,
        335,
        337,
        2,
        3,
        36,
        46,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        20.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KUturnLeft,
        &[("Bunker Hill Road", false)],
        &[],
        &[],
        "",
        0.287000_f64 as f32,
        25,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KSouth,
        157,
        155,
        3,
        4,
        46,
        56,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        20.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_uturn_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KUturnLeft,
        &[],
        &[],
        &[("Devonshire Road", false)],
        "",
        0.072697_f64 as f32,
        47,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthWest,
        212,
        221,
        1,
        3,
        1,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_uturn_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KUturnLeft,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[("Devonshire Road", false)],
        "",
        0.072697_f64 as f32,
        47,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthWest,
        212,
        221,
        1,
        3,
        1,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        0.0,
        false,
        true,
        false,
    );
}

fn populate_uturn_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KStart,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[],
        "",
        0.062923_f64 as f32,
        2,
        0,
        RelativeDirection::None,
        CardinalDirection::KNorthEast,
        36,
        32,
        0,
        1,
        0,
        1,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        2.0,
        false,
        true,
        false,
    );
    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KUturnLeft,
        &[("Jonestown Road", false), ("US 22", true)],
        &[],
        &[("Devonshire Road", false)],
        "",
        0.072697_f64 as f32,
        47,
        180,
        RelativeDirection::Reverse,
        CardinalDirection::KSouthWest,
        212,
        221,
        1,
        3,
        1,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        40.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_ramp_straight_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        2.4_f64 as f32,
        37,
        340,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        60,
        57,
        9,
        10,
        88,
        92,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        30.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_straight_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        0.374000_f64 as f32,
        37,
        340,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        60,
        57,
        9,
        10,
        88,
        92,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("US 322 East", true, 1)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        30.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_straight_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        0.374000_f64 as f32,
        37,
        340,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        60,
        57,
        9,
        10,
        88,
        92,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("Hershey", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        30.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_straight_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        0.374000_f64 as f32,
        37,
        340,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        60,
        57,
        9,
        10,
        88,
        92,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[
            ("US 322 East", true, 1),
            ("US 422 East", true, 1),
            ("US 522 East", true, 1),
            ("US 622 East", true, 1),
            ("US 722 East", true, 1),
        ],
        &[
            ("Hershey", false, 1),
            ("Palmdale", false, 1),
            ("Palmyra", false, 1),
            ("Campbelltown", false, 1),
            ("Eprata", false, 1),
        ],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        30.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_straight_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampStraight,
        &[],
        &[],
        &[],
        "",
        0.374000_f64 as f32,
        37,
        340,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        60,
        57,
        9,
        10,
        88,
        92,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("Gettysburg Pike", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        30.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        false,
        false,
    );
}

fn populate_ramp_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("I 95", true, 0)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        false,
        false,
    );
}

fn populate_ramp_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[("NY 27 East", true), ("South Conduit Avenue", false)],
        &[],
        &[],
        "",
        0.124000_f64 as f32,
        6,
        353,
        RelativeDirection::KeepLeft,
        CardinalDirection::KEast,
        105,
        102,
        24,
        25,
        204,
        206,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("JFK", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        6.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[("NY 27 East", true), ("South Conduit Avenue", false)],
        &[],
        &[],
        "",
        0.124000_f64 as f32,
        6,
        353,
        RelativeDirection::KeepLeft,
        CardinalDirection::KEast,
        105,
        102,
        24,
        25,
        204,
        206,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("South Conduit Avenue", false, 0)],
        &[("JFK", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        6.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("Gettysburg Pike", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        false,
        false,
    );
}

fn populate_ramp_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.256000_f64 as f32,
        46,
        92,
        RelativeDirection::Right,
        CardinalDirection::KEast,
        86,
        129,
        11,
        13,
        51,
        62,
        true,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[],
        &[],
        &[],
        "",
        0.539000_f64 as f32,
        31,
        266,
        RelativeDirection::Left,
        CardinalDirection::KEast,
        86,
        277,
        24,
        26,
        60,
        79,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("PA 283 West", true, 1)],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[],
        &[],
        &[],
        "",
        0.539000_f64 as f32,
        31,
        266,
        RelativeDirection::Left,
        CardinalDirection::KEast,
        86,
        277,
        24,
        26,
        60,
        79,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[
            ("Harrisburg", false, 0),
            ("Harrisburg International Airport", false, 0),
        ],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[],
        &[],
        &[],
        "",
        0.539000_f64 as f32,
        31,
        266,
        RelativeDirection::Left,
        CardinalDirection::KEast,
        86,
        277,
        24,
        26,
        60,
        79,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("PA 283 West", true, 1)],
        &[
            ("Harrisburg", false, 0),
            ("Harrisburg International Airport", false, 0),
        ],
        &[],
        0,
        1,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_9(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.256000_f64 as f32,
        46,
        92,
        RelativeDirection::Right,
        CardinalDirection::KEast,
        86,
        129,
        11,
        13,
        51,
        62,
        true,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("Gettysburg Pike", false, 0)],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_10(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_11(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
    drive_on_right: bool,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("I 95", true, 0)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        drive_on_right,
        false,
    );
}

fn populate_ramp_maneuver_list_12(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[("NY 27 East", true), ("South Conduit Avenue", false)],
        &[],
        &[],
        "",
        0.124000_f64 as f32,
        6,
        353,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        105,
        102,
        24,
        25,
        204,
        206,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("JFK", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        6.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_13(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampLeft,
        &[("NY 27 East", true), ("South Conduit Avenue", false)],
        &[],
        &[],
        "",
        0.124000_f64 as f32,
        6,
        353,
        RelativeDirection::KeepLeft,
        CardinalDirection::KEast,
        105,
        102,
        24,
        25,
        204,
        206,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("South Conduit Avenue", false, 0)],
        &[("JFK", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        6.0,
        false,
        true,
        false,
    );
}

fn populate_ramp_maneuver_list_14(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRampRight,
        &[],
        &[],
        &[],
        "",
        0.234000_f64 as f32,
        9,
        10,
        RelativeDirection::KeepRight,
        CardinalDirection::KEast,
        99,
        137,
        14,
        15,
        61,
        71,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("Gettysburg Pike", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        9.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("US 322 West", true, 2)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[("US 322 West", true, 2)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("US 322 West", true, 2)],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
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
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_10(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("MD 43 East", true, 1)],
        &[],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_12(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("White Marsh", false, 0)],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_14(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("MD 43 East", true, 1)],
        &[("White Marsh", false, 0)],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_15(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_16(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_17(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("US 322 West", true, 2)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_18(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[("US 322 West", true, 2)],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_19(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_20(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
        &[],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_21(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("US 322 West", true, 2)],
        &[("Lewistown", false, 1)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_22(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[("US 322 West", true)],
        &[],
        &[],
        "",
        0.561000_f64 as f32,
        23,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KWest,
        272,
        278,
        42,
        43,
        260,
        264,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[("67 B-A", false, 0)],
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
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        23.0,
        false,
        true,
        false,
    );
}

fn populate_exit_maneuver_list_23(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_25(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("MD 43 East", true, 1)],
        &[],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_27(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[("White Marsh", false, 0)],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        false,
        false,
    );
}

fn populate_exit_maneuver_list_29(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KExitLeft,
        &[("MD 43 East", true)],
        &[],
        &[],
        "",
        1.002000_f64 as f32,
        45,
        356,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthEast,
        135,
        83,
        158,
        160,
        1420,
        1444,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[("MD 43 East", true, 1)],
        &[("White Marsh", false, 0)],
        &[("White Marsh Boulevard", false, 0)],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        46.0,
        false,
        false,
        false,
    );
}

fn populate_keep_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayStraight,
        &[],
        &[],
        &[],
        "",
        0.068000_f64 as f32,
        4,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KEast,
        91,
        97,
        2,
        3,
        8,
        10,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        4.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[("I 895 South", true)],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[("I 895 South", true)],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[],
        &[("Annapolis", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[],
        &[("Annapolis", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[
            ("I 895 South", true, 1),
            ("Baltimore Harbor Tunnel Thruway", false, 0),
        ],
        &[("Annapolis", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KStayRight,
        &[("I 895 South", true)],
        &[],
        &[],
        "",
        14.464000_f64 as f32,
        634,
        2,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouthWest,
        221,
        214,
        21,
        45,
        148,
        323,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[
            ("I 895 South", true, 1),
            ("Baltimore Harbor Tunnel Thruway", false, 0),
        ],
        &[("Annapolis", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        581.0,
        false,
        true,
        false,
    );
}

fn populate_keep_to_stay_on_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[
            ("I 95 South", true),
            ("John F. Kennedy Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        23.639002_f64 as f32,
        843,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        234,
        219,
        24,
        34,
        210,
        380,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        832.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KStayLeft,
        &[("I 95 South", true)],
        &[],
        &[],
        "",
        8.258000_f64 as f32,
        363,
        0,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthWest,
        219,
        232,
        34,
        45,
        380,
        491,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[("I 95 South", true, 0)],
        &[],
        &[],
        0,
        0,
        0,
        true,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        334.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_keep_to_stay_on_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[
            ("I 95 South", true),
            ("John F. Kennedy Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        23.639002_f64 as f32,
        843,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        234,
        219,
        24,
        34,
        210,
        380,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        832.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KStayLeft,
        &[("I 95 South", true)],
        &[],
        &[],
        "",
        8.258000_f64 as f32,
        363,
        0,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthWest,
        219,
        232,
        34,
        45,
        380,
        491,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[("I 95 South", true, 0)],
        &[],
        &[],
        0,
        0,
        0,
        true,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        334.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_keep_to_stay_on_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[
            ("I 95 South", true),
            ("John F. Kennedy Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        23.639002_f64 as f32,
        843,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        234,
        219,
        24,
        34,
        210,
        380,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        832.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KStayLeft,
        &[("I 95 South", true)],
        &[],
        &[],
        "",
        8.258000_f64 as f32,
        363,
        0,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthWest,
        219,
        232,
        34,
        45,
        380,
        491,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[("I 95 South", true, 0)],
        &[("Baltimore", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        334.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_keep_to_stay_on_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[
            ("I 95 South", true),
            ("John F. Kennedy Memorial Highway", false),
        ],
        &[],
        &[],
        "",
        23.639002_f64 as f32,
        843,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        234,
        219,
        24,
        34,
        210,
        380,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        832.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KStayLeft,
        &[("I 95 South", true)],
        &[],
        &[],
        "",
        8.258000_f64 as f32,
        363,
        0,
        RelativeDirection::KeepLeft,
        CardinalDirection::KSouthWest,
        219,
        232,
        34,
        45,
        380,
        491,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[("62", false, 0)],
        &[("I 95 South", true, 0)],
        &[("Baltimore", false, 0)],
        &[],
        0,
        0,
        0,
        true,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        334.0,
        false,
        true,
        false,
    );
    maneuver2.set_to_stay_on(true);
}

fn populate_merge_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[],
        &[],
        &[],
        "",
        0.864000_f64 as f32,
        34,
        6,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouth,
        174,
        241,
        39,
        41,
        158,
        180,
        true,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        &[],
        &[("I 76 West", true, 1)],
        &[("Pittsburgh", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        34.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[],
        &[],
        &[],
        "",
        7.624001_f64 as f32,
        245,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        242,
        293,
        41,
        42,
        180,
        236,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        243.0,
        false,
        true,
        false,
    );
}

fn populate_merge_maneuver_list_1_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[],
        &[],
        &[],
        "",
        0.864000_f64 as f32,
        34,
        6,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouth,
        174,
        241,
        39,
        41,
        158,
        180,
        true,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        &[],
        &[("I 76 West", true, 1)],
        &[("Pittsburgh", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        34.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[("I 76 West", true), ("Pennsylvania Turnpike", false)],
        &[],
        &[],
        "",
        7.624001_f64 as f32,
        245,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        242,
        293,
        41,
        42,
        180,
        236,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        243.0,
        false,
        true,
        false,
    );
}

fn populate_merge_maneuver_list_1_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KExitRight,
        &[],
        &[],
        &[],
        "",
        2.1_f64 as f32,
        34,
        6,
        RelativeDirection::KeepRight,
        CardinalDirection::KSouth,
        174,
        241,
        39,
        41,
        158,
        180,
        true,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        &[],
        &[("I 76 West", true, 1)],
        &[("Pittsburgh", false, 0)],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        34.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KMerge,
        &[("I 76 West", true), ("Pennsylvania Turnpike", false)],
        &[],
        &[],
        "",
        7.624001_f64 as f32,
        245,
        1,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        242,
        293,
        41,
        42,
        180,
        236,
        false,
        false,
        false,
        false,
        false,
        true,
        false,
        true,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        243.0,
        false,
        true,
        false,
    );
}

fn populate_enter_roundabout_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        0.043000_f64 as f32,
        2,
        41,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        264,
        167,
        135,
        139,
        1457,
        1464,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        2,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        2.0,
        false,
        true,
        false,
    );
}

fn populate_enter_roundabout_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
    roundabout_exit_count: u32,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRoundaboutEnter,
        &[],
        &[],
        &[],
        "",
        0.043000_f64 as f32,
        2,
        41,
        RelativeDirection::Right,
        CardinalDirection::KWest,
        264,
        167,
        135,
        139,
        1457,
        1464,
        false,
        false,
        false,
        false,
        true,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        2,
        roundabout_exit_count,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        2.0,
        false,
        true,
        false,
    );
}

fn populate_exit_roundabout_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRoundaboutExit,
        &[],
        &[],
        &[],
        "",
        1.041000_f64 as f32,
        69,
        24,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        224,
        262,
        8,
        11,
        32,
        60,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        64.0,
        false,
        true,
        false,
    );
}

fn populate_exit_roundabout_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRoundaboutExit,
        &[("Philadelphia Road", false), ("MD 7", true)],
        &[],
        &[],
        "",
        1.041000_f64 as f32,
        69,
        24,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        224,
        262,
        8,
        11,
        32,
        60,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        64.0,
        false,
        true,
        false,
    );
}

fn populate_exit_roundabout_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KRoundaboutExit,
        &[("US 15", true)],
        &[("Catoctin Mountain Highway", false), ("US 15", true)],
        &[],
        "",
        18.278002_f64 as f32,
        923,
        34,
        RelativeDirection::Right,
        CardinalDirection::KSouth,
        201,
        204,
        139,
        154,
        1464,
        1808,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        914.0,
        false,
        true,
        false,
    );
}

fn populate_enter_ferry_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryEnter,
        &[],
        &[],
        &[],
        "",
        1.446000_f64 as f32,
        822,
        4,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        280,
        280,
        5,
        6,
        8,
        9,
        false,
        false,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        521.0,
        false,
        true,
        false,
    );
}

fn populate_enter_ferry_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryEnter,
        &[("Millersburg FERRY", false)],
        &[],
        &[],
        "",
        1.446000_f64 as f32,
        822,
        4,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        280,
        280,
        5,
        6,
        8,
        9,
        false,
        false,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        521.0,
        false,
        true,
        false,
    );
}

fn populate_enter_ferry_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryEnter,
        &[("Bridgeport - Port Jefferson", false)],
        &[],
        &[],
        "",
        27.731001_f64 as f32,
        3628,
        24,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        151,
        142,
        3,
        4,
        15,
        30,
        false,
        false,
        true,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        3328.0,
        false,
        true,
        false,
    );
}

fn populate_exit_ferry_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_exit_ferry_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_exit_ferry_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("US 9", true)],
        &[("Cape May-Lewes Ferry Entrance", false), ("US 9", true)],
        &[],
        "",
        0.099000_f64 as f32,
        7,
        356,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        31,
        62,
        23,
        25,
        71,
        75,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        5.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_exit_ferry_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_exit_ferry_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_exit_ferry_maneuver_list_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_9(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("US 9", true)],
        &[("Cape May-Lewes Ferry Entrance", false), ("US 9", true)],
        &[],
        "",
        0.099000_f64 as f32,
        7,
        356,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        31,
        62,
        23,
        25,
        71,
        75,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        5.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_exit_ferry_maneuver_list_10(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_exit_ferry_maneuver_list_11(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_12(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_exit_ferry_maneuver_list_13(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_14(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("US 9", true)],
        &[("Cape May-Lewes Ferry Entrance", false), ("US 9", true)],
        &[],
        "",
        0.099000_f64 as f32,
        7,
        356,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        31,
        62,
        23,
        25,
        71,
        75,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        5.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_exit_ferry_maneuver_list_15(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_exit_ferry_maneuver_list_16(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[],
        &[],
        &[],
        "",
        0.065000_f64 as f32,
        11,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthEast,
        144,
        94,
        4,
        5,
        30,
        32,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_17(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_exit_ferry_maneuver_list_18(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("Ferry Lane", false)],
        &[],
        &[],
        "",
        0.578000_f64 as f32,
        81,
        7,
        RelativeDirection::KeepStraight,
        CardinalDirection::KWest,
        287,
        262,
        6,
        13,
        9,
        40,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        70.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_exit_ferry_maneuver_list_19(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KFerryExit,
        &[("US 9", true)],
        &[("Cape May-Lewes Ferry Entrance", false), ("US 9", true)],
        &[],
        "",
        0.099000_f64 as f32,
        7,
        356,
        RelativeDirection::KeepStraight,
        CardinalDirection::KNorthEast,
        31,
        62,
        23,
        25,
        71,
        75,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        1,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        5.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_transit_connection_start_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionStart,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        28,
        0,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        213,
        212,
        2,
        3,
        2,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
}

fn populate_transit_connection_start_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionStart,
        &[("Townsend Street", false)],
        &[],
        &[],
        "",
        0.084000_f64 as f32,
        60,
        204,
        RelativeDirection::Left,
        CardinalDirection::KSouthWest,
        226,
        175,
        27,
        28,
        733,
        736,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        59.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8yyv42k3-caltrain~sanfranciscostation",
        "CALTRAIN - SAN FRANCISCO STATION",
        "",
        "2016-03-29T08:57-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_connection_start_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionStart,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        28,
        0,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        213,
        212,
        2,
        3,
        2,
        4,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_connection_transfer_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionTransfer,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        25,
        196,
        RelativeDirection::Reverse,
        CardinalDirection::KNorthEast,
        32,
        33,
        11,
        12,
        16,
        18,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
}

fn populate_transit_connection_transfer_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionTransfer,
        &[("Townsend Street", false)],
        &[],
        &[],
        "",
        0.084000_f64 as f32,
        60,
        204,
        RelativeDirection::Left,
        CardinalDirection::KSouthWest,
        226,
        175,
        27,
        28,
        733,
        736,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        59.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8yyv42k3-caltrain~sanfranciscostation",
        "CALTRAIN - SAN FRANCISCO STATION",
        "",
        "2016-03-29T08:57-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_connection_transfer_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionTransfer,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        25,
        196,
        RelativeDirection::Reverse,
        CardinalDirection::KNorthEast,
        32,
        33,
        11,
        12,
        16,
        18,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21s",
        "8 St - NYU",
        "2016-03-29T08:19-04:00",
        "",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_connection_destination_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionDestination,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        25,
        196,
        RelativeDirection::Reverse,
        CardinalDirection::KNorthEast,
        32,
        33,
        11,
        12,
        16,
        18,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
}

fn populate_transit_connection_destination_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionDestination,
        &[("Townsend Street", false)],
        &[],
        &[],
        "",
        0.084000_f64 as f32,
        60,
        204,
        RelativeDirection::Left,
        CardinalDirection::KSouthWest,
        226,
        175,
        27,
        28,
        733,
        736,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        59.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8yyv42k3-caltrain~sanfranciscostation",
        "CALTRAIN - SAN FRANCISCO STATION",
        "",
        "2016-03-29T08:57-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_connection_destination_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitConnectionDestination,
        &[("Broadway", false)],
        &[],
        &[],
        "",
        0.036000_f64 as f32,
        25,
        196,
        RelativeDirection::Reverse,
        CardinalDirection::KNorthEast,
        32,
        33,
        11,
        12,
        16,
        18,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        25.0,
        false,
        true,
        false,
    );
    maneuver.set_transit_connection_platform_info(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21s",
        "8 St - NYU",
        "2016-03-29T08:19-04:00",
        "",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_maneuver_list_0_train(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "",
        "",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));

    maneuver.set_transit_type(TransitType::KRail);
}

fn populate_transit_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_maneuver_list_1_cable_car(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        0.826000_f64 as f32,
        502,
        289,
        RelativeDirection::Left,
        CardinalDirection::KSouth,
        171,
        171,
        2,
        9,
        3,
        24,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        595.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-9q8zn-powell~hyde",
        0,
        26285,
        "",
        "",
        "Powell & Market",
        16777215,
        0,
        "",
        "o-9q8y-sfmta",
        "San Francisco Municipal Transportation Agency",
        "http://www.sfmta.com/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn2c3gg-hydest~vallejost",
        "Hyde St & Vallejo St",
        "2016-05-17T08:06-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn2cpr9-hydest~greenst",
        "Hyde St & Green St",
        "2016-05-17T08:06-04:00",
        "2016-05-17T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn31h5q-hydest~unionst",
        "Hyde St & Union St",
        "2016-05-17T08:06-04:00",
        "2016-05-17T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn32fnv-hydest~filbertst",
        "Hyde St & Filbert St",
        "2016-05-17T08:05-04:00",
        "2016-05-17T08:05-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn32yg5-hydest~greenwichst",
        "Hyde St & Greenwich St",
        "2016-05-17T08:05-04:00",
        "2016-05-17T08:05-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn38ez1-hydest~lombardst",
        "Hyde St & Lombard St",
        "2016-05-17T08:04-04:00",
        "2016-05-17T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn3b9cv-hydest~chestnutst",
        "Hyde St & Chestnut St",
        "2016-05-17T08:04-04:00",
        "2016-05-17T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-9q8zn60kc1-hydest~bayst",
        "Hyde St & Bay St",
        "",
        "2016-05-17T08:03-04:00",
        true,
        0.0,
        0.0,
    ));

    maneuver.set_transit_type(TransitType::KCableCar);
}

fn populate_transit_maneuver_list_1_stop_count_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        0.794000_f64 as f32,
        395,
        10,
        RelativeDirection::KeepLeft,
        CardinalDirection::KNorthEast,
        27,
        27,
        2,
        3,
        3,
        5,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        572.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84508,
        "R",
        "Broadway Local",
        "FOREST HILLS - 71 AV",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rkw4r8c-atlanticav~barclaysctr<r31n",
        "Atlantic Av - Barclays Ctr",
        "2016-05-17T10:08-04:00",
        "",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rkmp4s9-unionst<r32n",
        "Union St",
        "",
        "2016-05-17T10:06-04:00",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_maneuver_list_1_stop_count_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        1.097000_f64 as f32,
        277,
        179,
        RelativeDirection::Reverse,
        CardinalDirection::KSouth,
        187,
        189,
        4,
        6,
        7,
        9,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        false,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        790.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        135877,
        "R",
        "Broadway Local",
        "BAY RIDGE - 95 ST",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20s",
        "14 St - Union Sq",
        "2016-05-17T10:08-04:00",
        "2016-05-17T10:11-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19s",
        "23 St",
        "2016-05-17T10:07-04:00",
        "2016-05-17T10:07-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18s",
        "28 St",
        "",
        "2016-05-17T10:05-04:00",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_maneuver_list_1_stop_count_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "FOREST HILLS - 71 AV",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T10:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T10:07-04:00",
        "2016-03-29T10:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T10:06-04:00",
        "2016-03-29T10:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T10:04-04:00",
        "2016-03-29T10:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T10:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_maneuver_list_1_stop_count_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransit,
        &[],
        &[],
        &[],
        "",
        7.685000_f64 as f32,
        1350,
        175,
        RelativeDirection::Reverse,
        CardinalDirection::KNorthWest,
        307,
        29,
        10,
        18,
        11,
        108,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        5534.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-m",
        0,
        134164,
        "M",
        "QNS BLVD-6th AVE/ Myrtle Local",
        "FOREST HILLS - 71 AV",
        16737049,
        0,
        "Trains operate between Middle Village-Metropolitan Avenue, Queens and Myrtle Avenue, Brooklyn at all times. Service is extended weekdays (except late nights) Continental Ave, Queens, All trains provide local service.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru3006q-23st<d18n",
        "23 St",
        "2016-05-17T10:32-04:00",
        "",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru0jt7k-14st<d19n",
        "14 St",
        "2016-05-17T10:30-04:00",
        "2016-05-17T10:30-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsp47p6-w4st<d20n",
        "W 4 St",
        "2016-05-17T10:29-04:00",
        "2016-05-17T10:29-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsjvd53-broadway~lafayettest<d21n",
        "Broadway-Lafayette St",
        "2016-05-17T10:26-04:00",
        "2016-05-17T10:26-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rskecru-essexst<m18n",
        "Essex St",
        "2016-05-17T10:23-04:00",
        "2016-05-17T10:23-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rt49x7k-marcyav<m16n",
        "Marcy Av",
        "2016-05-17T10:16-04:00",
        "2016-05-17T10:16-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rt4ky8n-hewesst<m14n",
        "Hewes St",
        "2016-05-17T10:15-04:00",
        "2016-05-17T10:15-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rt3cjhx-lorimerst<m13n",
        "Lorimer St",
        "2016-05-17T10:13-04:00",
        "2016-05-17T10:13-04:00",
        false,
        0.0,
        0.0,
    ));

    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rt3m8ny-flushingav<m12n",
        "Flushing Av",
        "",
        "2016-05-17T10:11-04:00",
        false,
        0.0,
        0.0,
    ));
}

fn populate_transit_transfer_maneuver_list_0_no_name(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitTransfer,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "",
        "",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_transfer_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitTransfer,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_transfer_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitTransfer,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "FOREST HILLS - 71 AV",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_remain_on_maneuver_list_0_no_name(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitRemainOn,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "",
        "",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_remain_on_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitRemainOn,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_transit_remain_on_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KTransitRemainOn,
        &[],
        &[],
        &[],
        "",
        2.180000_f64 as f32,
        362,
        164,
        RelativeDirection::Reverse,
        CardinalDirection::KNorth,
        16,
        7,
        3,
        7,
        4,
        11,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        1570.0,
        false,
        true,
        false,
    );

    populate_transit_info(
        maneuver.mutable_transit_info(),
        "r-dr5r-r",
        0,
        84452,
        "R",
        "Broadway Local",
        "FOREST HILLS - 71 AV",
        16567306,
        0,
        "Trains operate local between Forest Hills-71 Av, Queens, and 95 St/4 Av, Brooklyn, at all times except late nights. During late nights, trains operate only in Brooklyn between 36 St and 95 St/4 Av.",
        "o-dr5r-nyct",
        "MTA New York City Transit",
        "http://web.mta.info/",
    );

    // Insert the transit stops in reverse order (end to begin of line)
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru65x7v-34st~heraldsq<r17n",
        "34 St - Herald Sq",
        "2016-03-29T08:08-04:00",
        "",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru37pdw-28st<r18n",
        "28 St",
        "2016-03-29T08:07-04:00",
        "2016-03-29T08:07-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5ru2dx73-23st<r19n",
        "23 St",
        "2016-03-29T08:06-04:00",
        "2016-03-29T08:06-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsr9wyg-14st~unionsq<r20n",
        "14 St - Union Sq",
        "2016-03-29T08:04-04:00",
        "2016-03-29T08:04-04:00",
        true,
        0.0,
        0.0,
    ));
    maneuver.insert_transit_stop(&get_transit_platform_info(
        TransitPlatformInfoType::KStation,
        "s-dr5rsq8pqg-8st~nyu<r21n",
        "8 St - NYU",
        "",
        "2016-03-29T08:02-04:00",
        true,
        0.0,
        0.0,
    ));
}

fn populate_post_transit_connection_destination_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_post_transit_connection_destination_maneuver_list_1(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_2(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_post_transit_connection_destination_maneuver_list_3(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_4(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false)],
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KTransit); // So it will just say Head
}

fn populate_post_transit_connection_destination_maneuver_list_5(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_post_transit_connection_destination_maneuver_list_6(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_7(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_post_transit_connection_destination_maneuver_list_8(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_9(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false)],
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KDrive);
}

fn populate_post_transit_connection_destination_maneuver_list_10(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_post_transit_connection_destination_maneuver_list_11(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_12(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_post_transit_connection_destination_maneuver_list_13(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_14(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false)],
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KPedestrian);
}

fn populate_post_transit_connection_destination_maneuver_list_15(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_post_transit_connection_destination_maneuver_list_16(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_17(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_post_transit_connection_destination_maneuver_list_18(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
    maneuver.set_include_verbal_pre_transition_length(true);
}

fn populate_post_transit_connection_destination_maneuver_list_19(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver,
        country_code,
        state_code,
        ManeuverType::KPostTransitConnectionDestination,
        &[("6th Avenue", false)],
        &[("6th Avenue", false), ("Avenue of the Americas", false)],
        &[],
        "",
        0.088000_f64 as f32,
        66,
        2,
        RelativeDirection::KeepStraight,
        CardinalDirection::KSouthWest,
        210,
        211,
        8,
        11,
        13,
        17,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        0,
        0,
        false,
        true,
        false,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        62.0,
        false,
        true,
        false,
    );
    maneuver.set_travel_mode(TravelMode::KBicycle);
}

fn populate_verbal_multi_cue_maneuver_list_0(
    maneuvers: &mut Vec<Maneuver>,
    country_code: &str,
    state_code: &str,
) {
    maneuvers.push(Maneuver::new());
    let maneuver1 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver1,
        country_code,
        state_code,
        ManeuverType::KLeft,
        &[("North Plum Street", false)],
        &[],
        &[],
        "",
        0.074000_f64 as f32,
        19,
        270,
        RelativeDirection::Left,
        CardinalDirection::KNorth,
        352,
        352,
        2,
        3,
        2,
        3,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        4.0,
        false,
        true,
        false,
    );

    maneuvers.push(Maneuver::new());
    let maneuver2 = maneuvers.last_mut().unwrap();
    populate_maneuver(
        maneuver2,
        country_code,
        state_code,
        ManeuverType::KLeft,
        &[("East Fulton Street", false)],
        &[],
        &[],
        "",
        0.120478_f64 as f32,
        29,
        269,
        RelativeDirection::Left,
        CardinalDirection::KWest,
        261,
        263,
        3,
        5,
        3,
        5,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        &[],
        &[],
        &[],
        &[],
        0,
        1,
        0,
        false,
        true,
        true,
        "",
        "",
        "",
        "",
        false,
        false,
        false,
        false,
        12.0,
        false,
        true,
        false,
    );
}

#[test]
fn narrative_builder_test_build_start_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head east.",
        "Head east.",
        "",
        "Head east.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head east.",
        "Head east for a half mile.",
        "",
        "Head east for a half mile.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 5th Avenue.",
        "Head southwest.",
        "",
        "Head southwest on 5th Avenue.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 5th Avenue.",
        "Head southwest for 700 feet.",
        "",
        "Head southwest on 5th Avenue for 700 feet.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head south on North Prince Street/US 222/PA 272. Continue on US 222/PA 272.",
        "Head south.",
        "",
        "Head south on North Prince Street, U.S. 2 22.",
        "Continue on U.S. 2 22, Pennsylvania 2 72 for 3 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive east.",
        "Drive east.",
        "",
        "Drive east.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_6(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_6(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive east.",
        "Drive east for a half mile.",
        "",
        "Drive east for a half mile.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_7_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_7(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_7(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest on 5th Avenue.",
        "Drive southwest.",
        "",
        "Drive southwest on 5th Avenue.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_8_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_8(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest on 5th Avenue.",
        "Drive southwest for 700 feet.",
        "",
        "Drive southwest on 5th Avenue for 700 feet.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_9_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_9(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_9(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive south on North Prince Street/US 222/PA 272. Continue on US 222/PA 272.",
        "Drive south.",
        "",
        "Drive south on North Prince Street, U.S. 2 22.",
        "Continue on U.S. 2 22, Pennsylvania 2 72 for 3 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_10_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_10(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_10(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk east.",
        "Walk east.",
        "",
        "Walk east.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_11_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_11(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_11(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk east.",
        "Walk east for a half mile.",
        "",
        "Walk east for a half mile.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_12_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_12(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_12(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on 5th Avenue.",
        "Walk southwest.",
        "",
        "Walk southwest on 5th Avenue.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_13_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on 5th Avenue.",
        "Walk southwest for 700 feet.",
        "",
        "Walk southwest on 5th Avenue for 700 feet.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_13_unnamed_walkway_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13_unnamed_walkway(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13_unnamed_walkway(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on the walkway.",
        "Walk southwest for 200 feet.",
        "",
        "Walk southwest on the walkway for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_13_pedestrian_crossing_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13_pedestrian_crossing(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_13_pedestrian_crossing(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on the crosswalk.",
        "Walk southwest for 200 feet.",
        "",
        "Walk southwest on the crosswalk for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_14_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_14(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_14(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk south on North Prince Street/US 222/PA 272. Continue on US 222/PA 272.",
        "Walk south.",
        "",
        "Walk south on North Prince Street, U.S. 2 22.",
        "Continue on U.S. 2 22, Pennsylvania 2 72 for 3 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_15_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_15(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_15(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike east.",
        "Bike east.",
        "",
        "Bike east.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_16_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_16(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_16(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike east.",
        "Bike east for a half mile.",
        "",
        "Bike east for a half mile.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_17_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_17(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_17(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest on 5th Avenue.",
        "Bike southwest.",
        "",
        "Bike southwest on 5th Avenue.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_18_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest on 5th Avenue.",
        "Bike southwest for 700 feet.",
        "",
        "Bike southwest on 5th Avenue for 700 feet.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_18_unnamed_cycleway_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18_unnamed_cycleway(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18_unnamed_cycleway(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike east on the cycleway.",
        "Bike east for 1.5 miles.",
        "",
        "Bike east on the cycleway for 1.5 miles.",
        "Continue for 1.5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_18_unnamed_mountain_bike_trail_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18_unnamed_mountain_bike_trail(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_18_unnamed_mountain_bike_trail(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike west on the mountain bike trail.",
        "Bike west for 700 feet.",
        "",
        "Bike west on the mountain bike trail for 700 feet.",
        "Continue for 700 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_19_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_19(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_19(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike south on North Prince Street/US 222/PA 272. Continue on US 222/PA 272.",
        "Bike south.",
        "",
        "Bike south on North Prince Street, U.S. 2 22.",
        "Continue on U.S. 2 22, Pennsylvania 2 72 for 3 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_0_kilometers_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head east.",
        "Head east.",
        "",
        "Head east.",
        "Continue for 800 meters.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_1_kilometers_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head east.",
        "Head east for 800 meters.",
        "",
        "Head east for 800 meters.",
        "Continue for 800 meters.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_2_kilometers_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 5th Avenue.",
        "Head southwest.",
        "",
        "Head southwest on 5th Avenue.",
        "Continue for 200 meters.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_3_kilometers_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 5th Avenue.",
        "Head southwest for 200 meters.",
        "",
        "Head southwest on 5th Avenue for 200 meters.",
        "Continue for 200 meters.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_build_start_instructions_4_kilometers_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_start_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head south on North Prince Street/US 222/PA 272. Continue on US 222/PA 272.",
        "Head south.",
        "",
        "Head south on North Prince Street, U.S. 2 22.",
        "Continue on U.S. 2 22, Pennsylvania 2 72 for 5 kilometers.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormDestinationInstruction
// 0 "You have arrived at your destination."
// 0 "You will arrive at your destination."
// 0 "You have arrived at your destination."
#[test]
fn narrative_builder_test_build_destination_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "You have arrived at your destination.",
        "",
        "You will arrive at your destination.",
        "You have arrived at your destination.",
        "",
        "",
        "",
        "",
        "",
    );

    // Add location info to trip path
    let mut path = TripLeg::default();
    // origin
    path.location.push(Location::default());
    // destination
    path.location.push(Location::default());

    try_build(&options, &mut maneuvers, &expected_maneuvers, Some(&path));
}

///////////////////////////////////////////////////////////////////////////////
// FormDestinationInstruction
// 1 "You have arrived at <LOCATION_NAME|LOCATION_STREET_ADDRESS>."
// 1 "You will arrive at <LOCATION_NAME|LOCATION_STREET_ADDRESS>."
// 1 "You have arrived at <LOCATION_NAME|LOCATION_STREET_ADDRESS>."
#[test]
fn narrative_builder_test_build_destination_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "You have arrived at 3206 Powelton Avenue.",
        "",
        "You will arrive at 32 o6 Powelton Avenue.",
        "You have arrived at 32 o6 Powelton Avenue.",
        "",
        "",
        "",
        "",
        "",
    );

    // Add location info to trip path
    let mut path = TripLeg::default();
    // origin
    path.location.push(Location::default());
    // destination
    let mut location = Location::default();
    location.street = "3206 Powelton Avenue".to_string();
    path.location.push(location);

    try_build(&options, &mut maneuvers, &expected_maneuvers, Some(&path));
}

///////////////////////////////////////////////////////////////////////////////
// FormDestinationInstruction
// 2 "Your destination is on the <SOS>."
// 2 "Your destination will be on the <SOS>."
// 2 "Your destination is on the <SOS>."
#[test]
fn narrative_builder_test_build_destination_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Your destination is on the right.",
        "",
        "Your destination will be on the right.",
        "Your destination is on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    // Add location info to trip path
    let mut path = TripLeg::default();
    // origin
    path.location.push(Location::default());
    // destination
    let mut location = Location::default();
    location.set_side_of_street(SideOfStreet::KRight);
    path.location.push(location);

    try_build(&options, &mut maneuvers, &expected_maneuvers, Some(&path));
}

///////////////////////////////////////////////////////////////////////////////
// FormDestinationInstruction
// 3 "<LOCATION_NAME|LOCATION_STREET_ADDRESS> is on the <SOS>."
// 3 "<LOCATION_NAME|LOCATION_STREET_ADDRESS> will be on the <SOS>"
// 3 "<LOCATION_NAME|LOCATION_STREET_ADDRESS> is on the <SOS>."
#[test]
fn narrative_builder_test_build_destination_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_destination_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Lancaster Brewing Company is on the left.",
        "",
        "Lancaster Brewing Company will be on the left.",
        "Lancaster Brewing Company is on the left.",
        "",
        "",
        "",
        "",
        "",
    );

    // Add location info to trip path
    let mut path = TripLeg::default();
    // origin
    path.location.push(Location::default());
    // destination
    let mut location = Location::default();
    location.name = "Lancaster Brewing Company".to_string();
    location.set_side_of_street(SideOfStreet::KLeft);
    path.location.push(location);

    try_build(&options, &mut maneuvers, &expected_maneuvers, Some(&path));
}

///////////////////////////////////////////////////////////////////////////////
// FormBecomesInstruction
// "0": "<PREV_STREET_NAMES> becomes <STREET_NAMES>."
// no verbal alert
// "0": "<PREV_STREET_NAMES> becomes <STREET_NAMES>."
#[test]
fn narrative_builder_test_build_becomes_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "VA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_becomes_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_becomes_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Bear right onto Vine Street.",
        "Bear right.",
        "Bear right onto Vine Street.",
        "Bear right onto Vine Street.",
        "Continue for a quarter mile.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Vine Street becomes Middletown Road.",
        "",
        "",
        "Vine Street becomes Middletown Road.",
        "Continue for 1 mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_continue_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Continue.",
        "",
        "Continue.",
        "Continue.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_continue_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Continue.",
        "",
        "Continue.",
        "Continue for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_continue_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Continue on 10th Avenue.",
        "",
        "Continue on 10th Avenue.",
        "Continue on 10th Avenue.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_continue_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_continue_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Continue on 10th Avenue.",
        "",
        "Continue on 10th Avenue.",
        "Continue on 10th Avenue for a quarter mile.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 0 "Turn <RELATIVE_DIRECTION>."
// 0 "Turn <RELATIVE_DIRECTION>."
// 0 "Turn <RELATIVE_DIRECTION>."
#[test]
fn narrative_builder_test_build_turn_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left.",
        "Turn left.",
        "Turn left.",
        "Turn left.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), false);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left onto Middletown Road.",
        "Turn left.",
        "Turn left onto Middletown Road.",
        "Turn left onto Middletown Road.",
        "Continue for 1 mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), false);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_1_miles_cs_cz() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "cs-CZ");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Odbočte vlevo na Middletown Road.",
        "Odbočte vlevo.",
        "Odbočte vlevo na Middletown Road.",
        "Odbočte vlevo na Middletown Road.",
        "Pokračujte 1 míli.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_1_miles_de_de() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "de-DE");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Links auf Middletown Road abbiegen.",
        "Links abbiegen.",
        "Links auf Middletown Road abbiegen.",
        "Links auf Middletown Road abbiegen.",
        "eine Meile weiter der Route folgen.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_1_miles_it_it() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "it-IT");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Svolta a sinistra su Middletown Road.",
        "Svolta a sinistra.",
        "Svolta a sinistra su Middletown Road.",
        "Svolta a sinistra su Middletown Road.",
        "Continua per 1 miglio.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 2 "Turn <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>."
// 2 "Turn <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(1)>."
// 2 "Turn <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "MD";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left onto North Bond Street/US 1 Business/MD 924. Continue on MD 924.",
        "Turn left.",
        "Turn left onto North Bond Street.",
        "Turn left onto North Bond Street, U.S. 1 Business.",
        "Continue on Maryland 9 24 for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), false);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 3 "Turn <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
// 3 "Turn <RELATIVE_DIRECTION> to stay on <STREET_NAMES(1)>."
// 3 "Turn <RELATIVE_DIRECTION> to stay on <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_turn_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "VA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_turn_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right onto Sunstone Drive.",
        "Turn right. Then Turn right to stay on Sunstone Drive.",
        "Turn right onto Sunstone Drive.",
        "Turn right onto Sunstone Drive. Then Turn right to stay on Sunstone Drive.",
        "Continue for 300 feet.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right to stay on Sunstone Drive.",
        "Turn right.",
        "Turn right to stay on Sunstone Drive.",
        "Turn right to stay on Sunstone Drive.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 0 "Make a sharp <RELATIVE_DIRECTION>."
// 0 "Make a sharp <RELATIVE_DIRECTION>."
// 0 "Make a sharp <RELATIVE_DIRECTION>."
#[test]
fn narrative_builder_test_build_sharp_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a sharp left.",
        "Make a sharp left.",
        "Make a sharp left.",
        "Make a sharp left.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 1 "Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_sharp_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a sharp right onto Flatbush Avenue.",
        "Make a sharp right.",
        "Make a sharp right onto Flatbush Avenue.",
        "Make a sharp right onto Flatbush Avenue.",
        "Continue for 600 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 2 "Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>."
// 2 "Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(1)>."
// 2 "Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_sharp_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "MD";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a sharp left onto North Bond Street/US 1 Business/MD 924. Continue on MD 924.",
        "Make a sharp left.",
        "Make a sharp left onto North Bond Street.",
        "Make a sharp left onto North Bond Street, U.S. 1 Business.",
        "Continue on Maryland 9 24 for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTurnInstruction
// 3 "Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
// 3 "Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES(1)>."
// 3 "Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES(2)>."
// todo: check why the test case has been disabled in previous test suite and why it doesn't pass now
#[test]
#[ignore = "DISABLED_ in upstream gtest"]
fn narrative_builder_disabled_test_build_sharp_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "VA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_sharp_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right onto Sunstone Drive.",
        "Turn right.",
        "Turn right onto Sunstone Drive.",
        "Turn right onto Sunstone Drive. Then Turn right to stay on Sunstone Drive.",
        "Continue for 300 feet.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a sharp right to stay on Sunstone Drive.",
        "",
        "Make a sharp right to stay on Sunstone Drive.",
        "Make a sharp right to stay on Sunstone Drive.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormBearInstruction
// 0 "Bear <RELATIVE_DIRECTION>."
// 0 "Bear <RELATIVE_DIRECTION>."
// 0 "Bear <RELATIVE_DIRECTION>."
#[test]
fn narrative_builder_test_build_bear_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "MD";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bear right.",
        "Bear right.",
        "Bear right.",
        "Bear right.",
        "Continue for 60 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormBearInstruction
// 1 "Bear <RELATIVE_DIRECTION> onto <STREET_NAMES>."
// 1 "Bear <RELATIVE_DIRECTION> onto <STREET_NAMES(1)>."
// 1 "Bear <RELATIVE_DIRECTION> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_bear_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "MD";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bear left onto Arlen Road.",
        "Bear left.",
        "Bear left onto Arlen Road.",
        "Bear left onto Arlen Road.",
        "Continue for 400 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormBearInstruction
// 2 "Bear <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>."
// 2 "Bear <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(1)>."
// 2 "Bear <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_bear_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "MD";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bear right onto Belair Road/US 1 Business. Continue on US 1 Business.",
        "Bear right.",
        "Bear right onto Belair Road.",
        "Bear right onto Belair Road, U.S. 1 Business.",
        "Continue on U.S. 1 Business for 2 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormBearInstruction
// 3 "Bear <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
// 3 "Bear <RELATIVE_DIRECTION> to stay on <STREET_NAMES(1)>."
// 3 "Bear <RELATIVE_DIRECTION> to stay on <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_bear_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "VA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_bear_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the roundabout onto Catoctin Mountain Highway/US 15. Continue on US 15.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout onto Catoctin Mountain Highway, U.S. 15.",
        "Continue on U.S. 15 for 11 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bear left to stay on US 15 South.",
        "Bear left.",
        "Bear left to stay on U.S. 15 South.",
        "Bear left to stay on U.S. 15 South.",
        "Continue for 3 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 0 "Make a <RELATIVE_DIRECTION> U-turn."
// 0 "Make a <RELATIVE_DIRECTION> U-turn."
// 0 "Make a <RELATIVE_DIRECTION> U-turn."
#[test]
fn narrative_builder_test_build_uturn_instructions_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a left U-turn.",
        "Make a left U-turn.",
        "Make a left U-turn.",
        "Make a left U-turn.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 1 "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>."
// 1 "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES(1)>."
// 1 "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_uturn_instructions_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a right U-turn onto Bunker Hill Road.",
        "Make a right U-turn.",
        "Make a right U-turn onto Bunker Hill Road.",
        "Make a right U-turn onto Bunker Hill Road.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 2 "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>."
// 2 "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES(1)>."
// 2 "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_uturn_instructions_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right onto Bunker Hill Road.",
        "Turn right.",
        "Turn right onto Bunker Hill Road.",
        "Turn right onto Bunker Hill Road.",
        "Continue for 900 feet.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a left U-turn to stay on Bunker Hill Road.",
        "Make a left U-turn.",
        "Make a left U-turn to stay on Bunker Hill Road.",
        "Make a left U-turn to stay on Bunker Hill Road.",
        "Continue for 900 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 3 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>."
// 3 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(1)>."
// 3 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_uturn_instructions_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a left U-turn at Devonshire Road.",
        "Make a left U-turn.",
        "Make a left U-turn at Devonshire Road.",
        "Make a left U-turn at Devonshire Road.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 4 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> onto <STREET_NAMES>."
// 3 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(1)>."
// 4 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(2)> onto <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_uturn_instructions_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a left U-turn at Devonshire Road onto Jonestown Road/US 22.",
        "Make a left U-turn.",
        "Make a left U-turn at Devonshire Road.",
        "Make a left U-turn at Devonshire Road onto Jonestown Road, U.S. 22.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormUturnInstruction
// 5 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> to stay on <STREET_NAMES>."
// 3 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(1)>."
// 5 "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES(2)> to stay on <STREET_NAMES(2)>."
#[test]
fn narrative_builder_test_build_uturn_instructions_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_uturn_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive northeast on Jonestown Road/US 22.",
        "Drive northeast. Then Make a left U-turn at Devonshire Road.",
        "",
        "Drive northeast on Jonestown Road, U.S. 22. Then Make a left U-turn at Devonshire Road.",
        "Continue for 200 feet.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Make a left U-turn at Devonshire Road to stay on Jonestown Road/US 22.",
        "Make a left U-turn.",
        "Make a left U-turn at Devonshire Road.",
        "Make a left U-turn at Devonshire Road to stay on Jonestown Road, U.S. 22.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampStraightInstruction
// 0 "Stay straight to take the ramp."
// 0 "Stay straight to take the ramp."
// 0 "Stay straight to take the ramp."
#[test]
fn narrative_builder_test_build_ramp_straight_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Stay straight to take the ramp.",
        "",
        "Stay straight to take the ramp.",
        "Stay straight to take the ramp.",
        "Continue for 1.5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampStraightInstruction
// 1 "Stay straight to take the <BRANCH_SIGN> ramp."
// 1 "Stay straight to take the <BRANCH_SIGN> ramp."
// 1 "Stay straight to take the <BRANCH_SIGN> ramp."
#[test]
fn narrative_builder_test_build_ramp_straight_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Stay straight to take the US 322 East ramp.",
        "",
        "Stay straight to take the U.S. 3 22 East ramp.",
        "Stay straight to take the U.S. 3 22 East ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampStraightInstruction
// 2 "Stay straight to take the ramp toward <TOWARD_SIGN>."
// 2 "Stay straight to take the ramp toward <TOWARD_SIGN>."
// 2 "Stay straight to take the ramp toward <TOWARD_SIGN>."
#[test]
fn narrative_builder_test_build_ramp_straight_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Stay straight to take the ramp toward Hershey.",
        "",
        "Stay straight to take the ramp toward Hershey.",
        "Stay straight to take the ramp toward Hershey.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampStraightInstruction
// 3 "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>."
// 1 "Stay straight to take the <BRANCH_SIGN> ramp"
// 3 "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>."
#[test]
fn narrative_builder_test_build_ramp_straight_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Stay straight to take the US 322 East/US 422 East/US 522 East/US 622 East ramp toward Hershey/Palmdale/Palmyra/Campbelltown.",
        "",
        "Stay straight to take the U.S. 3 22 East ramp.",
        "Stay straight to take the U.S. 3 22 East, U.S. 4 22 East ramp toward Hershey, Palmdale.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampStraightInstruction
// 4 "Stay straight to take the <NAME_SIGN> ramp."
// 3 "Stay straight to take the <NAME_SIGN> ramp."
// 4 "Stay straight to take the <NAME_SIGN> ramp."
#[test]
fn narrative_builder_test_build_ramp_straight_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_straight_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Stay straight to take the Gettysburg Pike ramp.",
        "",
        "Stay straight to take the Gettysburg Pike ramp.",
        "Stay straight to take the Gettysburg Pike ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
// "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
// "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_ramp_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the ramp on the right.",
        "",
        "Take the ramp on the right.",
        "Take the ramp on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
// "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
// "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_ramp_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the I 95 ramp on the right.",
        "",
        "Take the Interstate 95 ramp on the right.",
        "Take the Interstate 95 ramp on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the ramp on the left toward JFK.",
        "",
        "Take the ramp on the left toward JFK.",
        "Take the ramp on the left toward JFK.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>",
// "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the South Conduit Avenue ramp on the left toward JFK.",
        "",
        "Take the South Conduit Avenue ramp on the left.",
        "Take the South Conduit Avenue ramp on the left toward JFK.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
// "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
// "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_ramp_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the Gettysburg Pike ramp on the right.",
        "",
        "Take the Gettysburg Pike ramp on the right.",
        "Take the Gettysburg Pike ramp on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
// "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
// "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
#[test]
fn narrative_builder_test_build_ramp_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right to take the ramp.",
        "",
        "Turn right to take the ramp.",
        "Turn right to take the ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
// "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
// "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
#[test]
fn narrative_builder_test_build_ramp_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_6(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_6(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left to take the PA 283 West ramp.",
        "",
        "Turn left to take the Pennsylvania 2 83 West ramp.",
        "Turn left to take the Pennsylvania 2 83 West ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
// "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
// "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_7_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_7(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_7(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left to take the ramp toward Harrisburg/Harrisburg International Airport.",
        "",
        "Turn left to take the ramp toward Harrisburg.",
        "Turn left to take the ramp toward Harrisburg, Harrisburg International Airport.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
// "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
// "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_8_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_8(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left to take the PA 283 West ramp toward Harrisburg/Harrisburg International Airport.",
        "",
        "Turn left to take the Pennsylvania 2 83 West ramp.",
        "Turn left to take the Pennsylvania 2 83 West ramp toward Harrisburg, Harrisburg International Airport.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
// "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
// "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
#[test]
fn narrative_builder_test_build_ramp_9_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_9(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_9(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn right to take the Gettysburg Pike ramp.",
        "",
        "Turn right to take the Gettysburg Pike ramp.",
        "Turn right to take the Gettysburg Pike ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "10": "Take the ramp.",
// "10": "Take the ramp.",
// "10": "Take the ramp.",
#[test]
fn narrative_builder_test_build_ramp_10_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_10(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_10(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the ramp.",
        "",
        "Take the ramp.",
        "Take the ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "11": "Take the <BRANCH_SIGN> ramp.",
// "11": "Take the <BRANCH_SIGN> ramp.",
// "11": "Take the <BRANCH_SIGN> ramp.",
#[test]
fn narrative_builder_test_build_ramp_11_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_11(&mut maneuvers, country_code, state_code, true);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_11(&mut expected_maneuvers, country_code, state_code, true);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the I 95 ramp.",
        "",
        "Take the Interstate 95 ramp.",
        "Take the Interstate 95 ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "12": "Take the ramp toward <TOWARD_SIGN>.",
// "12": "Take the ramp toward <TOWARD_SIGN>.",
// "12": "Take the ramp toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_12_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_12(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_12(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the ramp toward JFK.",
        "",
        "Take the ramp toward JFK.",
        "Take the ramp toward JFK.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
// "10": "Take the <BRANCH_SIGN> ramp",
// "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_ramp_13_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_13(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_13(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the South Conduit Avenue ramp on the left toward JFK.",
        "",
        "Take the South Conduit Avenue ramp on the left.",
        "Take the South Conduit Avenue ramp on the left toward JFK.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormRampInstruction
// "14": "Take the <NAME_SIGN> ramp.",
// "14": "Take the <NAME_SIGN> ramp.",
// "14": "Take the <NAME_SIGN> ramp.",
#[test]
fn narrative_builder_test_build_ramp_14_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_14(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_ramp_maneuver_list_14(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the Gettysburg Pike ramp.",
        "",
        "Take the Gettysburg Pike ramp.",
        "Take the Gettysburg Pike ramp.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "0": "Take the exit on the <RELATIVE_DIRECTION>.",
// "0": "Take the exit on the <RELATIVE_DIRECTION>.",
// "0": "Take the exit on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_exit_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the exit on the right.",
        "",
        "Take the exit on the right.",
        "Take the exit on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
// "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
// "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_exit_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A on the right.",
        "",
        "Take exit 67 B-A on the right.",
        "Take exit 67 B-A on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_exit_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the US 322 West exit on the right.",
        "",
        "Take the U.S. 3 22 West exit on the right.",
        "Take the U.S. 3 22 West exit on the right.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "3": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
// "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
// "3": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A on the right onto US 322 West.",
        "",
        "Take exit 67 B-A on the right.",
        "Take exit 67 B-A on the right onto U.S. 3 22 West.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the exit on the right toward Lewistown.",
        "",
        "Take the exit on the right toward Lewistown.",
        "Take the exit on the right toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "5": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
// "5": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A on the right toward Lewistown.",
        "",
        "Take exit 67 B-A on the right.",
        "Take exit 67 B-A on the right toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "6": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "6": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_6(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_6(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the US 322 West exit on the right toward Lewistown.",
        "",
        "Take the U.S. 3 22 West exit on the right.",
        "Take the U.S. 3 22 West exit on the right toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "7": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
// <TOWARD_SIGN>.", "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.", "7": "Take exit
// <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_7_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_7(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_7(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A on the right onto US 322 West toward Lewistown/State College.",
        "",
        "Take exit 67 B-A on the right.",
        "Take exit 67 B-A on the right onto U.S. 3 22 West toward Lewistown, State College.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
#[test]
fn narrative_builder_test_build_exit_8_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_8(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit on the left.",
        "",
        "Take the White Marsh Boulevard exit on the left.",
        "Take the White Marsh Boulevard exit on the left.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "10": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
// "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
// "10": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_10_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_10(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_10(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit on the left onto MD 43 East.",
        "",
        "Take the Maryland 43 East exit on the left.",
        "Take the White Marsh Boulevard exit on the left onto Maryland 43 East.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "12": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "12": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_12_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_12(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_12(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit on the left toward White Marsh.",
        "",
        "Take the exit on the left toward White Marsh.",
        "Take the White Marsh Boulevard exit on the left toward White Marsh.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "14": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
// <TOWARD_SIGN>." "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.", "14": "Take the
// <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>."
#[test]
fn narrative_builder_test_build_exit_14_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_14(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_14(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit on the left onto MD 43 East toward White Marsh.",
        "",
        "Take the Maryland 43 East exit on the left.",
        "Take the White Marsh Boulevard exit on the left onto Maryland 43 East toward White Marsh.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "15": "Take the exit.",
// "15": "Take the exit.",
// "15": "Take the exit.",
#[test]
fn narrative_builder_test_build_exit_15_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_15(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_15(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the exit.",
        "",
        "Take the exit.",
        "Take the exit.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "16": "Take exit <NUMBER_SIGN>.",
// "16": "Take exit <NUMBER_SIGN>.",
// "16": "Take exit <NUMBER_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_16_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_16(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_16(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A.",
        "",
        "Take exit 67 B-A.",
        "Take exit 67 B-A.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "17": "Take the <BRANCH_SIGN> exit.",
// "17": "Take the <BRANCH_SIGN> exit.",
// "17": "Take the <BRANCH_SIGN> exit.",
#[test]
fn narrative_builder_test_build_exit_17_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_17(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_17(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the US 322 West exit.",
        "",
        "Take the U.S. 3 22 West exit.",
        "Take the U.S. 3 22 West exit.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "18": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN>.",
// "15": "Take exit <NUMBER_SIGN>.",
// "18": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_18_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_18(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_18(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A onto US 322 West.",
        "",
        "Take exit 67 B-A.",
        "Take exit 67 B-A onto U.S. 3 22 West.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "19": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "19": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "19": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_19_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_19(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_19(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the exit toward Lewistown.",
        "",
        "Take the exit toward Lewistown.",
        "Take the exit toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "20": "Take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
// "16": "Take exit <NUMBER_SIGN>.",
// "20": "Take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_20_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_20(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_20(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A toward Lewistown.",
        "",
        "Take exit 67 B-A.",
        "Take exit 67 B-A toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "21": "Take the <BRANCH_SIGN> exit toward <TOWARD_SIGN>.",
// "17": "Take the <BRANCH_SIGN> exit.",
// "21": "Take the <BRANCH_SIGN> exit toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_21_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_21(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_21(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the US 322 West exit toward Lewistown.",
        "",
        "Take the U.S. 3 22 West exit.",
        "Take the U.S. 3 22 West exit toward Lewistown.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "22": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
// "16": "Take exit <NUMBER_SIGN>.",
// "22": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_22_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_22(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_22(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take exit 67 B-A onto US 322 West toward Lewistown/State College.",
        "",
        "Take exit 67 B-A.",
        "Take exit 67 B-A onto U.S. 3 22 West toward Lewistown, State College.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "23": "Take the <NAME_SIGN> exit.",
// "23": "Take the <NAME_SIGN> exit.",
// "23": "Take the <NAME_SIGN> exit.",
#[test]
fn narrative_builder_test_build_exit_23_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_23(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_23(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit.",
        "",
        "Take the White Marsh Boulevard exit.",
        "Take the White Marsh Boulevard exit.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "25": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN>.",
// "17": "Take the <BRANCH_SIGN> exit.",
// "25": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_25_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_25(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_25(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit onto MD 43 East.",
        "",
        "Take the Maryland 43 East exit.",
        "Take the White Marsh Boulevard exit onto Maryland 43 East.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "27": "Take the <NAME_SIGN> exit toward <TOWARD_SIGN>.",
// "19": "Take the exit toward <TOWARD_SIGN>.",
// "27": "Take the <NAME_SIGN> exit toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_27_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_27(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_27(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit toward White Marsh.",
        "",
        "Take the exit toward White Marsh.",
        "Take the White Marsh Boulevard exit toward White Marsh.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitInstruction
// "29": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
// "17": "Take the <BRANCH_SIGN> exit.",
// "29": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_exit_29_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_29(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_maneuver_list_29(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the White Marsh Boulevard exit onto MD 43 East toward White Marsh.",
        "",
        "Take the Maryland 43 East exit.",
        "Take the White Marsh Boulevard exit onto Maryland 43 East toward White Marsh.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "0": "Keep <RELATIVE_DIRECTION> at the fork.",
// "0": "Keep <RELATIVE_DIRECTION> at the fork.",
// "0": "Keep <RELATIVE_DIRECTION> at the fork.",
#[test]
fn narrative_builder_test_build_keep_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep straight at the fork.",
        "",
        "Keep straight at the fork.",
        "Keep straight at the fork.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
#[test]
fn narrative_builder_test_build_keep_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take exit 62.",
        "",
        "Keep right to take exit 62.",
        "Keep right to take exit 62.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
// "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
// "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_keep_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take I 895 South.",
        "",
        "Keep right to take Interstate 8 95 South.",
        "Keep right to take Interstate 8 95 South.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
// "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_keep_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take exit 62 onto I 895 South.",
        "",
        "Keep right to take exit 62.",
        "Keep right to take exit 62 onto Interstate 8 95 South.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
// "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_keep_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right toward Annapolis.",
        "",
        "Keep right toward Annapolis.",
        "Keep right toward Annapolis.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "5": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
// "5": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_keep_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take exit 62 toward Annapolis.",
        "",
        "Keep right to take exit 62.",
        "Keep right to take exit 62 toward Annapolis.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "6": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
// "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
// "6": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_keep_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_6(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_6(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take I 895 South toward Annapolis.",
        "",
        "Keep right to take Interstate 8 95 South.",
        "Keep right to take Interstate 8 95 South toward Annapolis.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepInstruction
// "7": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward
// <TOWARD_SIGN>." "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.", "7": "Keep
// <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward <TOWARD_SIGN>."
#[test]
fn narrative_builder_test_build_keep_7_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_7(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_maneuver_list_7(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep right to take exit 62 onto I 895 South toward Annapolis.",
        "",
        "Keep right to take exit 62.",
        "Keep right to take exit 62 onto Interstate 8 95 South toward Annapolis.",
        "Continue for 9 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepToStayOnInstruction
// "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
// "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
// "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_keep_to_stay_on_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 95 South/John F. Kennedy Memorial Highway.",
        "Merge.",
        "",
        "Merge onto Interstate 95 South, John F. Kennedy Memorial Highway.",
        "Continue for 15 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep left to stay on I 95 South.",
        "",
        "Keep left to stay on Interstate 95 South.",
        "Keep left to stay on Interstate 95 South.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepToStayOnInstruction
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
// "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
// "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_keep_to_stay_on_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 95 South/John F. Kennedy Memorial Highway.",
        "Merge.",
        "",
        "Merge onto Interstate 95 South, John F. Kennedy Memorial Highway.",
        "Continue for 15 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep left to take exit 62 to stay on I 95 South.",
        "",
        "Keep left to stay on Interstate 95 South.",
        "Keep left to take exit 62 to stay on Interstate 95 South.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepToStayOnInstruction
// "2": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
// "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
// "2": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
#[test]
fn narrative_builder_test_build_keep_to_stay_on_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 95 South/John F. Kennedy Memorial Highway.",
        "Merge.",
        "",
        "Merge onto Interstate 95 South, John F. Kennedy Memorial Highway.",
        "Continue for 15 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep left to stay on I 95 South toward Baltimore.",
        "",
        "Keep left to stay on Interstate 95 South.",
        "Keep left to stay on Interstate 95 South toward Baltimore.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormKeepToStayOnInstruction
// "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES> toward
// <TOWARD_SIGN>." "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.", "3": "Keep
// <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES> toward <TOWARD_SIGN>."
#[test]
fn narrative_builder_test_build_keep_to_stay_on_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_keep_to_stay_on_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 95 South/John F. Kennedy Memorial Highway.",
        "Merge.",
        "",
        "Merge onto Interstate 95 South, John F. Kennedy Memorial Highway.",
        "Continue for 15 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Keep left to take exit 62 to stay on I 95 South toward Baltimore.",
        "",
        "Keep left to stay on Interstate 95 South.",
        "Keep left to take exit 62 to stay on Interstate 95 South toward Baltimore.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    verify_to_stay_on(maneuvers.last().unwrap(), true);
}

///////////////////////////////////////////////////////////////////////////////
// FormMergeInstruction
// "0": "Merge.",
// No alert since prior maneuver is not > 2 km
// "0": "Merge.",
#[test]
fn narrative_builder_test_build_merge_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the I 76 West exit toward Pittsburgh.",
        "",
        "Take the Interstate 76 West exit.",
        "Take the Interstate 76 West exit toward Pittsburgh.",
        "",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge.",
        "Merge.",
        "",
        "Merge.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormMergeInstruction
// "1": "Merge onto <STREET_NAMES>."
// No alert since prior maneuver is not > 2 km
// "1": "Merge onto <STREET_NAMES>."
#[test]
fn narrative_builder_test_build_merge_1_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_1_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_1_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the I 76 West exit toward Pittsburgh.",
        "",
        "Take the Interstate 76 West exit.",
        "Take the Interstate 76 West exit toward Pittsburgh.",
        "",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 76 West/Pennsylvania Turnpike.",
        "Merge.",
        "",
        "Merge onto Interstate 76 West, Pennsylvania Turnpike.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormMergeInstruction
// "1": "Merge onto <STREET_NAMES>."
// "1": "Merge onto <STREET_NAMES>."
// "1": "Merge onto <STREET_NAMES>."
#[test]
fn narrative_builder_test_build_merge_1_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_1_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_merge_maneuver_list_1_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the I 76 West exit toward Pittsburgh.",
        "",
        "Take the Interstate 76 West exit.",
        "Take the Interstate 76 West exit toward Pittsburgh.",
        "Continue for 1.5 miles.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Merge onto I 76 West/Pennsylvania Turnpike.",
        "Merge.",
        "Merge onto Interstate 76 West.",
        "Merge onto Interstate 76 West, Pennsylvania Turnpike.",
        "Continue for 5 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormEnterRoundaboutInstruction
// "0": "Enter the roundabout.",
// "0": "Enter the roundabout.",
// "0": "Enter the roundabout.",
#[test]
fn narrative_builder_test_build_enter_roundabout_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_roundabout_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_roundabout_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Enter the roundabout.",
        "Enter the roundabout.",
        "Enter the roundabout.",
        "Enter the roundabout.",
        "",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormEnterRoundaboutInstruction
// "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit."
// "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit."
// "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit."
#[test]
fn narrative_builder_test_build_enter_roundabout_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let k_expected_ordinal_values = [
        "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th",
    ];

    for (ordinal_value, roundabout_exit_count) in k_expected_ordinal_values.into_iter().zip(1_u32..)
    {
        // Configure maneuvers
        let mut maneuvers: Vec<Maneuver> = Vec::new();
        populate_enter_roundabout_maneuver_list_1(
            &mut maneuvers,
            country_code,
            state_code,
            roundabout_exit_count,
        );

        // Configure expected maneuvers based on directions options
        let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
        populate_enter_roundabout_maneuver_list_1(
            &mut expected_maneuvers,
            country_code,
            state_code,
            roundabout_exit_count,
        );
        let expected = format!("Enter the roundabout and take the {ordinal_value} exit.");
        set_expected_maneuver_instructions(
            &mut expected_maneuvers,
            &expected,
            &expected,
            &expected,
            &expected,
            "",
            "",
            "",
            "",
            "",
        );

        try_build(&options, &mut maneuvers, &expected_maneuvers, None);
    }
}

///////////////////////////////////////////////////////////////////////////////
// FormExitRoundaboutInstruction
// "0": "Exit the roundabout.",
// No verbal alert
// "0": "Exit the roundabout.",
#[test]
fn narrative_builder_test_build_exit_roundabout_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the roundabout.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitRoundaboutInstruction
// "1": "Exit the roundabout onto <STREET_NAMES>.",
// No verbal alert
// "1": "Exit the roundabout onto <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_exit_roundabout_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the roundabout onto Philadelphia Road/MD 7.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout onto Philadelphia Road, Maryland 7.",
        "Continue for a half mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormExitRoundaboutInstruction
// "2": "Exit the roundabout onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>."
// No verbal alert
// "2": "Exit the roundabout onto <BEGIN_STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_exit_roundabout_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_roundabout_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the roundabout onto Catoctin Mountain Highway/US 15. Continue on US 15.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout onto Catoctin Mountain Highway, U.S. 15.",
        "Continue on U.S. 15 for 11 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormEnterFerryInstruction
// "0": "Take the Ferry.",
// "0": "Take the Ferry.",
// "0": "Take the Ferry.",
#[test]
fn narrative_builder_test_build_enter_ferry_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the Ferry.",
        "",
        "Take the Ferry.",
        "Take the Ferry.",
        "Continue for 1 mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormEnterFerryInstruction
// "1": "Take the <STREET_NAMES>.",
// "1": "Take the <STREET_NAMES>.",
// "1": "Take the <STREET_NAMES>.",
#[test]
fn narrative_builder_test_build_enter_ferry_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the Millersburg FERRY.",
        "",
        "Take the Millersburg FERRY.",
        "Take the Millersburg FERRY.",
        "Continue for 1 mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormEnterFerryInstruction
// "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
// "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
// "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
#[test]
fn narrative_builder_test_build_enter_ferry_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_enter_ferry_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the Bridgeport - Port Jefferson Ferry.",
        "",
        "Take the Bridgeport - Port Jefferson Ferry.",
        "Take the Bridgeport - Port Jefferson Ferry.",
        "Continue for 17 miles.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southeast.",
        "Head southeast.",
        "",
        "Head southeast.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southeast.",
        "Head southeast for 200 feet.",
        "",
        "Head southeast for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_2(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head west on Ferry Lane.",
        "Head west.",
        "",
        "Head west on Ferry Lane.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_3(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_3(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head west on Ferry Lane.",
        "Head west for a quarter mile.",
        "",
        "Head west on Ferry Lane for a quarter mile.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_4(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head northeast on Cape May-Lewes Ferry Entrance/US 9. Continue on US 9.",
        "Head northeast.",
        "",
        "Head northeast on Cape May-Lewes Ferry Entrance, U.S. 9.",
        "Continue on U.S. 9 for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_5(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_5(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southeast.",
        "Drive southeast.",
        "",
        "Drive southeast.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_6(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_6(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southeast.",
        "Drive southeast for 200 feet.",
        "",
        "Drive southeast for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_7_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_7(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_7(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive west on Ferry Lane.",
        "Drive west.",
        "",
        "Drive west on Ferry Lane.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_8_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_8(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive west on Ferry Lane.",
        "Drive west for a quarter mile.",
        "",
        "Drive west on Ferry Lane for a quarter mile.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_9_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_9(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_9(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive northeast on Cape May-Lewes Ferry Entrance/US 9. Continue on US 9.",
        "Drive northeast.",
        "",
        "Drive northeast on Cape May-Lewes Ferry Entrance, U.S. 9.",
        "Continue on U.S. 9 for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_10_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_10(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_10(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southeast.",
        "Walk southeast.",
        "",
        "Walk southeast.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_11_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_11(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_11(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southeast.",
        "Walk southeast for 200 feet.",
        "",
        "Walk southeast for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_12_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_12(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_12(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk west on Ferry Lane.",
        "Walk west.",
        "",
        "Walk west on Ferry Lane.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_13_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_13(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_13(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk west on Ferry Lane.",
        "Walk west for a quarter mile.",
        "",
        "Walk west on Ferry Lane for a quarter mile.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_14_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_14(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_14(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk northeast on Cape May-Lewes Ferry Entrance/US 9. Continue on US 9.",
        "Walk northeast.",
        "",
        "Walk northeast on Cape May-Lewes Ferry Entrance, U.S. 9.",
        "Continue on U.S. 9 for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_15_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_15(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_15(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southeast.",
        "Bike southeast.",
        "",
        "Bike southeast.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_16_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_16(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_16(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southeast.",
        "Bike southeast for 200 feet.",
        "",
        "Bike southeast for 200 feet.",
        "Continue for 200 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_17_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_17(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_17(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike west on Ferry Lane.",
        "Bike west.",
        "",
        "Bike west on Ferry Lane.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_18_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_18(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_18(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike west on Ferry Lane.",
        "Bike west for a quarter mile.",
        "",
        "Bike west on Ferry Lane for a quarter mile.",
        "Continue for a quarter mile.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_exit_ferry_19_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_19(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_exit_ferry_maneuver_list_19(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike northeast on Cape May-Lewes Ferry Entrance/US 9. Continue on US 9.",
        "Bike northeast.",
        "",
        "Bike northeast on Cape May-Lewes Ferry Entrance, U.S. 9.",
        "Continue on U.S. 9 for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionStartInstruction
// "0": "Enter the station.",
// No verbal alert
// "0": "Enter the station.",
#[test]
fn narrative_builder_test_build_transit_connection_start_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_0(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Enter the station.",
        "",
        "",
        "Enter the station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionStartInstruction
// "1": "Enter the <TRANSIT_STOP>."
// No verbal alert
// "1": "Enter the <TRANSIT_STOP>."
#[test]
fn narrative_builder_test_build_transit_connection_start_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Enter the CALTRAIN - SAN FRANCISCO STATION.",
        "",
        "",
        "Enter the CALTRAIN - SAN FRANCISCO STATION.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionStartInstruction
// "2": "Enter the <TRANSIT_STOP> <STATION_LABEL>."
// No verbal alert
// "2": "Enter the <TRANSIT_STOP> <STATION_LABEL>."
#[test]
fn narrative_builder_test_build_transit_connection_start_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_start_maneuver_list_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Enter the 8 St - NYU Station.",
        "",
        "",
        "Enter the 8 St - NYU Station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionTransferInstruction
// "0": "Transfer at the station.",
// No verbal alert
// "0": "Transfer at the station.",
#[test]
fn narrative_builder_test_build_transit_connection_transfer_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_0(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer at the station.",
        "",
        "",
        "Transfer at the station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionTransferInstruction
// "1": "Transfer at the <TRANSIT_STOP>."
// No verbal alert
// "1": "Transfer at the <TRANSIT_STOP>."
#[test]
fn narrative_builder_test_build_transit_connection_transfer_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer at the CALTRAIN - SAN FRANCISCO STATION.",
        "",
        "",
        "Transfer at the CALTRAIN - SAN FRANCISCO STATION.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionTransferInstruction
// "2": "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."
// No verbal alert
// "2": "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."
#[test]
fn narrative_builder_test_build_transit_connection_transfer_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_transfer_maneuver_list_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer at the 8 St - NYU Station.",
        "",
        "",
        "Transfer at the 8 St - NYU Station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionDestinationInstruction
// "0": "Exit the station.",
// No verbal alert
// "0": "Exit the station.",
#[test]
fn narrative_builder_test_build_transit_connection_destination_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_0(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_0(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the station.",
        "",
        "",
        "Exit the station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionDestinationInstruction
// "1": "Exit the <TRANSIT_STOP>."
// No verbal alert
// "1": "Exit the <TRANSIT_STOP>."
#[test]
fn narrative_builder_test_build_transit_connection_destination_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_1(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the CALTRAIN - SAN FRANCISCO STATION.",
        "",
        "",
        "Exit the CALTRAIN - SAN FRANCISCO STATION.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitConnectionDestinationInstruction
// "2": "Exit the <TRANSIT_STOP> <STATION_LABEL>."
// No verbal alert
// "2": "Exit the <TRANSIT_STOP> <STATION_LABEL>."
#[test]
fn narrative_builder_test_build_transit_connection_destination_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_2(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_connection_destination_maneuver_list_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Exit the 8 St - NYU Station.",
        "",
        "",
        "Exit the 8 St - NYU Station.",
        "Continue for 100 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "0": "Take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Take the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_0_train_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_0_train(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_0_train(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the train. (4 stops)",
        "",
        "",
        "Take the train.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "0": "Take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Take the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the R. (4 stops)",
        "",
        "",
        "Take the R.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_cable_car_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_cable_car(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_cable_car(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the cable car toward Powell & Market. (7 stops)",
        "",
        "",
        "Take the cable car toward Powell & Market.",
        "Travel 7 stops.",
        "Depart: 8:03 AM from Hyde St & Bay St.",
        "Depart at 8:03 AM from Hyde St & Bay St.",
        "Arrive: 8:06 AM at Hyde St & Vallejo St.",
        "Arrive at 8:06 AM at Hyde St & Vallejo St.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_1_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the R toward FOREST HILLS - 71 AV. (1 stop)",
        "",
        "",
        "Take the R toward FOREST HILLS - 71 AV.",
        "Travel 1 stop.",
        "Depart: 10:06 AM from Union St.",
        "Depart at 10:06 AM from Union St.",
        "Arrive: 10:08 AM at Atlantic Av - Barclays Ctr.",
        "Arrive at 10:08 AM at Atlantic Av - Barclays Ctr.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_2_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the R toward BAY RIDGE - 95 ST. (2 stops)",
        "",
        "",
        "Take the R toward BAY RIDGE - 95 ST.",
        "Travel 2 stops.",
        "Depart: 10:05 AM from 28 St.",
        "Depart at 10:05 AM from 28 St.",
        "Arrive: 10:08 AM at 14 St - Union Sq.",
        "Arrive at 10:08 AM at 14 St - Union Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_4_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_4(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the R toward FOREST HILLS - 71 AV. (4 stops)",
        "",
        "",
        "Take the R toward FOREST HILLS - 71 AV.",
        "Travel 4 stops.",
        "Depart: 10:02 AM from 8 St - NYU.",
        "Depart at 10:02 AM from 8 St - NYU.",
        "Arrive: 10:08 AM at 34 St - Herald Sq.",
        "Arrive at 10:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_8_miles_en_us() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_8(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Take the M toward FOREST HILLS - 71 AV. (8 stops)",
        "",
        "",
        "Take the M toward FOREST HILLS - 71 AV.",
        "Travel 8 stops.",
        "Depart: 10:11 AM from Flushing Av.",
        "Depart at 10:11 AM from Flushing Av.",
        "Arrive: 10:32 AM at 23 St.",
        "Arrive at 10:32 AM at 23 St.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_1_miles_cs_cz() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "cs-CZ");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Jeďte R směrem na FOREST HILLS - 71 AV. (1 zastávka)",
        "",
        "",
        "Jeďte R směrem na FOREST HILLS - 71 AV.",
        "Cestování 1 zastávka.",
        "Vyjeďte: 10:06 z Union St.",
        "Vyjeďte v 10:06 z Union St.",
        "Přijeďte: 10:08 do Atlantic Av - Barclays Ctr.",
        "Přijeďte v 10:08 do Atlantic Av - Barclays Ctr.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_2_miles_cs_cz() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "cs-CZ");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_2(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Jeďte R směrem na BAY RIDGE - 95 ST. (2 zastávky)",
        "",
        "",
        "Jeďte R směrem na BAY RIDGE - 95 ST.",
        "Cestování 2 zastávky.",
        "Vyjeďte: 10:05 z 28 St.",
        "Vyjeďte v 10:05 z 28 St.",
        "Přijeďte: 10:08 do 14 St - Union Sq.",
        "Přijeďte v 10:08 do 14 St - Union Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_4_miles_cs_cz() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "cs-CZ");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_4(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_4(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Jeďte R směrem na FOREST HILLS - 71 AV. (4 zastávky)",
        "",
        "",
        "Jeďte R směrem na FOREST HILLS - 71 AV.",
        "Cestování 4 zastávky.",
        "Vyjeďte: 10:02 z 8 St - NYU.",
        "Vyjeďte v 10:02 z 8 St - NYU.",
        "Přijeďte: 10:08 do 34 St - Herald Sq.",
        "Přijeďte v 10:08 do 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitInstruction
// "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_1_stop_count_8_miles_cs_cz() {
    let country_code = "US";
    let state_code = "NY";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "cs-CZ");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_8(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_maneuver_list_1_stop_count_8(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Jeďte M směrem na FOREST HILLS - 71 AV. (8 zastávky)",
        "",
        "",
        "Jeďte M směrem na FOREST HILLS - 71 AV.",
        "Cestování 8 zastávky.",
        "Vyjeďte: 10:11 z Flushing Av.",
        "Vyjeďte v 10:11 z Flushing Av.",
        "Přijeďte: 10:32 do 23 St.",
        "Přijeďte v 10:32 do 23 St.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitTransferInstruction
// "0": "Transfer to take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Transfer to take the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_transfer_0_no_name_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_0_no_name(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_0_no_name(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer to take the train. (4 stops)",
        "",
        "",
        "Transfer to take the train.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitTransferInstruction
// "0": "Transfer to take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Transfer to take the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_transfer_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer to take the R. (4 stops)",
        "",
        "",
        "Transfer to take the R.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitTransferInstruction
// "1": "Transfer to take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Transfer to take the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_transfer_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_transfer_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Transfer to take the R toward FOREST HILLS - 71 AV. (4 stops)",
        "",
        "",
        "Transfer to take the R toward FOREST HILLS - 71 AV.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitRemainOnInstruction
// "0": "Remain on the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Remain on the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_remain_on_0_no_name_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_0_no_name(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_0_no_name(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Remain on the train. (4 stops)",
        "",
        "",
        "Remain on the train.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitRemainOnInstruction
// "0": "Remain on the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
// No verbal alert
// "0": "Remain on the <TRANSIT_NAME>.",
#[test]
fn narrative_builder_test_build_transit_remain_on_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Remain on the R. (4 stops)",
        "",
        "",
        "Remain on the R.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormTransitRemainOnInstruction
// "1": "Remain on the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
// <TRANSIT_STOP_COUNT_LABEL>)" No verbal alert "1": "Remain on the <TRANSIT_NAME> toward
// <TRANSIT_HEADSIGN>."
#[test]
fn narrative_builder_test_build_transit_remain_on_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_1(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_transit_remain_on_maneuver_list_1(&mut expected_maneuvers, country_code, state_code);
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Remain on the R toward FOREST HILLS - 71 AV. (4 stops)",
        "",
        "",
        "Remain on the R toward FOREST HILLS - 71 AV.",
        "Travel 4 stops.",
        "Depart: 8:02 AM from 8 St - NYU.",
        "Depart at 8:02 AM from 8 St - NYU.",
        "Arrive: 8:08 AM at 34 St - Herald Sq.",
        "Arrive at 8:08 AM at 34 St - Herald Sq.",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_0(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_0(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest.",
        "Head southwest.",
        "",
        "Head southwest.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_1_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_1(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_1(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest.",
        "Head southwest for 300 feet.",
        "",
        "Head southwest for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_2_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_2(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_2(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 6th Avenue/Avenue of the Americas.",
        "Head southwest.",
        "",
        "Head southwest on 6th Avenue, Avenue of the Americas.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_3_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_3(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_3(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 6th Avenue/Avenue of the Americas.",
        "Head southwest for 300 feet.",
        "",
        "Head southwest on 6th Avenue, Avenue of the Americas for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_4_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_4(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_4(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Head southwest on 6th Avenue/Avenue of the Americas. Continue on 6th Avenue.",
        "Head southwest.",
        "",
        "Head southwest on 6th Avenue, Avenue of the Americas.",
        "Continue on 6th Avenue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_5_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_5(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_5(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest.",
        "Drive southwest.",
        "",
        "Drive southwest.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_6_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_6(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_6(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest.",
        "Drive southwest for 300 feet.",
        "",
        "Drive southwest for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_7_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_7(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_7(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest on 6th Avenue/Avenue of the Americas.",
        "Drive southwest.",
        "",
        "Drive southwest on 6th Avenue, Avenue of the Americas.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_8_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_8(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_8(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest on 6th Avenue/Avenue of the Americas.",
        "Drive southwest for 300 feet.",
        "",
        "Drive southwest on 6th Avenue, Avenue of the Americas for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_9_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_9(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_9(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Drive southwest on 6th Avenue/Avenue of the Americas. Continue on 6th Avenue.",
        "Drive southwest.",
        "",
        "Drive southwest on 6th Avenue, Avenue of the Americas.",
        "Continue on 6th Avenue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_10_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_10(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_10(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest.",
        "Walk southwest.",
        "",
        "Walk southwest.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_11_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_11(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_11(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest.",
        "Walk southwest for 300 feet.",
        "",
        "Walk southwest for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_12_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_12(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_12(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on 6th Avenue/Avenue of the Americas.",
        "Walk southwest.",
        "",
        "Walk southwest on 6th Avenue, Avenue of the Americas.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_13_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_13(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_13(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on 6th Avenue/Avenue of the Americas.",
        "Walk southwest for 300 feet.",
        "",
        "Walk southwest on 6th Avenue, Avenue of the Americas for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_14_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_14(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_14(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Walk southwest on 6th Avenue/Avenue of the Americas. Continue on 6th Avenue.",
        "Walk southwest.",
        "",
        "Walk southwest on 6th Avenue, Avenue of the Americas.",
        "Continue on 6th Avenue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_15_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_15(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_15(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest.",
        "Bike southwest.",
        "",
        "Bike southwest.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_16_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_16(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_16(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest.",
        "Bike southwest for 300 feet.",
        "",
        "Bike southwest for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_17_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_17(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_17(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest on 6th Avenue/Avenue of the Americas.",
        "Bike southwest.",
        "",
        "Bike southwest on 6th Avenue, Avenue of the Americas.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_18_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_18(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_18(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest on 6th Avenue/Avenue of the Americas.",
        "Bike southwest for 300 feet.",
        "",
        "Bike southwest on 6th Avenue, Avenue of the Americas for 300 feet.",
        "Continue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
#[test]
fn narrative_builder_test_build_post_transit_connection_destination_19_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_19(
        &mut maneuvers,
        country_code,
        state_code,
    );

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_post_transit_connection_destination_maneuver_list_19(
        &mut expected_maneuvers,
        country_code,
        state_code,
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Bike southwest on 6th Avenue/Avenue of the Americas. Continue on 6th Avenue.",
        "Bike southwest.",
        "",
        "Bike southwest on 6th Avenue, Avenue of the Americas.",
        "Continue on 6th Avenue for 300 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

///////////////////////////////////////////////////////////////////////////////
// FormVerbalMultiCue
// 0 "<CURRENT_VERBAL_CUE> Then <NEXT_VERBAL_CUE>"
#[test]
fn narrative_builder_test_build_verbal_multi_cue_0_miles_en_us() {
    let country_code = "US";
    let state_code = "PA";

    // Configure directions options
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    // Configure maneuvers
    let mut maneuvers: Vec<Maneuver> = Vec::new();
    populate_verbal_multi_cue_maneuver_list_0(&mut maneuvers, country_code, state_code);

    // Configure expected maneuvers based on directions options
    let mut expected_maneuvers: Vec<Maneuver> = Vec::new();
    populate_verbal_multi_cue_maneuver_list_0(&mut expected_maneuvers, country_code, state_code);
    set_expected_previous_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left onto North Plum Street.",
        "Turn left. Then Turn left onto East Fulton Street.",
        "Turn left onto North Plum Street.",
        "Turn left onto North Plum Street. Then Turn left onto East Fulton Street.",
        "Continue for 200 feet.",
    );
    set_expected_maneuver_instructions(
        &mut expected_maneuvers,
        "Turn left onto East Fulton Street.",
        "Turn left.",
        "Turn left onto East Fulton Street.",
        "Turn left onto East Fulton Street.",
        "Continue for 400 feet.",
        "",
        "",
        "",
        "",
    );

    try_build(&options, &mut maneuvers, &expected_maneuvers, None);
}

#[test]
fn narrative_builder_test_form_verbal_post_transition_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt_km = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // Verify kilometer whole number
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 4.0, ManeuverType::KRight),
        false,
        "Continue for 4 kilometers.",
    );

    // Verify kilometers round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 3.4, ManeuverType::KRight),
        false,
        "Continue for 3 kilometers.",
    );

    // Verify kilometers round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 3.6, ManeuverType::KRight),
        false,
        "Continue for 4 kilometers.",
    );

    // Verify kilometers street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.8, ManeuverType::KRight),
        true,
        "Continue on Main Street for 3 kilometers.",
    );

    // Verify 2.5 kilometers round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.7, ManeuverType::KRight),
        false,
        "Continue for 2.5 kilometers.",
    );

    // Verify 2.5 kilometers round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.3, ManeuverType::KRight),
        false,
        "Continue for 2.5 kilometers.",
    );

    // Verify 2 kilometers round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.2, ManeuverType::KRight),
        false,
        "Continue for 2 kilometers.",
    );

    // Verify 2 kilometers round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.8, ManeuverType::KRight),
        false,
        "Continue for 2 kilometers.",
    );

    // Verify 1.5 kilometers round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.7, ManeuverType::KRight),
        false,
        "Continue for 1.5 kilometers.",
    );

    // Verify 1.5 kilometers round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.3, ManeuverType::KRight),
        false,
        "Continue for 1.5 kilometers.",
    );

    // Verify 1 kilometer round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.1, ManeuverType::KRight),
        false,
        "Continue for 1 kilometer.",
    );

    // Verify 1 kilometer round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.95, ManeuverType::KRight),
        false,
        "Continue for 1 kilometer.",
    );

    // Verify 1 kilometer street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.0, ManeuverType::KRight),
        true,
        "Continue on Main Street for 1 kilometer.",
    );

    // Verify 900 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.94, ManeuverType::KRight),
        false,
        "Continue for 900 meters.",
    );

    // Verify 900 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.85, ManeuverType::KRight),
        false,
        "Continue for 900 meters.",
    );

    // Verify 900 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.9, ManeuverType::KRight),
        true,
        "Continue on Main Street for 900 meters.",
    );

    // Verify 400 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.44, ManeuverType::KRight),
        false,
        "Continue for 400 meters.",
    );

    // Verify 400 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.35, ManeuverType::KRight),
        false,
        "Continue for 400 meters.",
    );

    // Verify 400 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.4, ManeuverType::KRight),
        true,
        "Continue on Main Street for 400 meters.",
    );

    // Verify 100 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.14, ManeuverType::KRight),
        false,
        "Continue for 100 meters.",
    );

    // Verify 100 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.095, ManeuverType::KRight),
        false,
        "Continue for 100 meters.",
    );

    // Verify 100 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.1, ManeuverType::KRight),
        true,
        "Continue on Main Street for 100 meters.",
    );

    // Verify 90 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.094, ManeuverType::KRight),
        false,
        "Continue for 90 meters.",
    );

    // Verify 90 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.085, ManeuverType::KRight),
        false,
        "Continue for 90 meters.",
    );

    // Verify 90 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.09, ManeuverType::KRight),
        true,
        "Continue on Main Street for 90 meters.",
    );

    // Verify 30 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.034, ManeuverType::KRight),
        false,
        "Continue for 30 meters.",
    );

    // Verify 30 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.025, ManeuverType::KRight),
        false,
        "Continue for 30 meters.",
    );

    // Verify 30 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.03, ManeuverType::KRight),
        true,
        "Continue on Main Street for 30 meters.",
    );

    // Verify 10 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.012, ManeuverType::KRight),
        false,
        "Continue for 10 meters.",
    );

    // Verify 10 meters round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0096, ManeuverType::KRight),
        false,
        "Continue for 10 meters.",
    );

    // Verify 10 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.01, ManeuverType::KRight),
        true,
        "Continue on Main Street for 10 meters.",
    );

    // Verify less than 10 meters round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0094, ManeuverType::KRight),
        false,
        "Continue for less than 10 meters.",
    );

    // Verify less than 10 meters
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0088, ManeuverType::KRight),
        false,
        "Continue for less than 10 meters.",
    );

    // Verify less than 10 meters street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_km,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.005, ManeuverType::KRight),
        true,
        "Continue on Main Street for less than 10 meters.",
    );

    /////////////////////////////////////////////////////////////////////////////

    options.set_units(Units::Miles);

    let mut nbt_mi = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // Verify mile whole number
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 4.828032, ManeuverType::KRight),
        false,
        "Continue for 3 miles.",
    );

    // Verify large number
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 92.21541, ManeuverType::KRight),
        false,
        "Continue for 57 miles.",
    );

    // Verify miles round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 3.604931, ManeuverType::KRight),
        false,
        "Continue for 2 miles.",
    );

    // Verify miles round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.848539, ManeuverType::KRight),
        false,
        "Continue for 2 miles.",
    );

    // Verify miles street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 3.637117, ManeuverType::KRight),
        true,
        "Continue on Main Street for 2 miles.",
    );

    // Verify 1.5 miles round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.73588, ManeuverType::KRight),
        false,
        "Continue for 1.5 miles.",
    );

    // Verify 1.5 miles round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.09215, ManeuverType::KRight),
        false,
        "Continue for 1.5 miles.",
    );

    // Verify 1.5 mile street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 2.41402, ManeuverType::KRight),
        true,
        "Continue on Main Street for 1.5 miles.",
    );

    // Verify 1 mile round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.657624, ManeuverType::KRight),
        false,
        "Continue for 1 mile.",
    );

    // Verify 1 mile round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.561064, ManeuverType::KRight),
        false,
        "Continue for 1 mile.",
    );

    // Verify 1 mile street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 1.60934, ManeuverType::KRight),
        true,
        "Continue on Main Street for 1 mile.",
    );

    // Verify half mile round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.965606, ManeuverType::KRight),
        false,
        "Continue for a half mile.",
    );

    // Verify half mile round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.643738, ManeuverType::KRight),
        false,
        "Continue for a half mile.",
    );

    // Verify half mile street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.804672, ManeuverType::KRight),
        true,
        "Continue on Main Street for a half mile.",
    );

    // Verify quarter mile round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.5632704, ManeuverType::KRight),
        false,
        "Continue for a quarter mile.",
    );

    // Verify quarter mile round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(
            &[("Main Street", false)],
            0.30632398537,
            ManeuverType::KRight,
        ),
        false,
        "Continue for a quarter mile.",
    );

    // Verify quarter mile street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.402336, ManeuverType::KRight),
        true,
        "Continue on Main Street for a quarter mile.",
    );

    // Verify 500 feet round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.155448, ManeuverType::KRight),
        false,
        "Continue for 500 feet.",
    );

    // Verify 500 feet round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.149352, ManeuverType::KRight),
        false,
        "Continue for 500 feet.",
    );

    // Verify 500 feet street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.1524, ManeuverType::KRight),
        true,
        "Continue on Main Street for 500 feet.",
    );

    // Verify 100 feet round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.036576, ManeuverType::KRight),
        false,
        "Continue for 100 feet.",
    );

    // Verify 100 feet round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.028956, ManeuverType::KRight),
        false,
        "Continue for 100 feet.",
    );

    // Verify 100 feet street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.03048, ManeuverType::KRight),
        true,
        "Continue on Main Street for 100 feet.",
    );

    // Verify 90 feet round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0283464, ManeuverType::KRight),
        false,
        "Continue for 90 feet.",
    );

    // Verify 90 feet round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0268224, ManeuverType::KRight),
        false,
        "Continue for 90 feet.",
    );

    // Verify 90 feet street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.027432, ManeuverType::KRight),
        true,
        "Continue on Main Street for 90 feet.",
    );

    // Verify 10 feet round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.0036576, ManeuverType::KRight),
        false,
        "Continue for 10 feet.",
    );

    // Verify 10 feet round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.00292608, ManeuverType::KRight),
        false,
        "Continue for 10 feet.",
    );

    // Verify 10 feet street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.003048, ManeuverType::KRight),
        true,
        "Continue on Main Street for 10 feet.",
    );

    // Verify less than 10 feet round down
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.00280416, ManeuverType::KRight),
        false,
        "Continue for less than 10 feet.",
    );

    // Verify less than 10 feet round up
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.00268224, ManeuverType::KRight),
        false,
        "Continue for less than 10 feet.",
    );

    // Verify less than 10 feet street name
    try_form_verbal_post_transition_instruction(
        &mut nbt_mi,
        create_verbal_post_maneuver(&[("Main Street", false)], 0.001524, ManeuverType::KRight),
        true,
        "Continue on Main Street for less than 10 feet.",
    );
}

#[test]
fn narrative_builder_test_form_verbal_multi_cue() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt_km = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    try_form_verbal_multi_cue(
        &mut nbt_km,
        create_verbal_multi_cue_current_maneuver("Turn left onto North Plum Street.", false, 0.0),
        create_verbal_multi_cue_next_maneuver("Turn right onto East Fulton Street."),
        "Turn left onto North Plum Street. Then Turn right onto East Fulton Street.",
    );

    try_form_verbal_multi_cue(
        &mut nbt_km,
        create_verbal_multi_cue_current_maneuver("Turn left onto North Plum Street.", true, 0.16),
        create_verbal_multi_cue_next_maneuver("Turn right onto East Fulton Street."),
        "Turn left onto North Plum Street. Then, in 200 meters, Turn right onto East Fulton Street.",
    );

    /////////////////////////////////////////////////////////////////////////////

    options.set_units(Units::Miles);

    let mut nbt_mi = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    try_form_verbal_multi_cue(
        &mut nbt_mi,
        create_verbal_multi_cue_current_maneuver("Turn left onto North Plum Street.", true, 0.16),
        create_verbal_multi_cue_next_maneuver("Turn right onto East Fulton Street."),
        "Turn left onto North Plum Street. Then, in 500 feet, Turn right onto East Fulton Street.",
    );
}

#[test]
fn narrative_builder_test_form_verbal_alert_approach_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Kilometers);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt_km = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    try_form_verbal_alert_approach_instruction(
        &mut nbt_km,
        0.125,
        "Turn right onto Main Street.",
        "In 100 meters, Turn right onto Main Street.",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_km,
        0.4,
        "Turn right onto Main Street.",
        "In 400 meters, Turn right onto Main Street.",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_km,
        0.8,
        "Turn right onto Main Street.",
        "In 800 meters, Turn right onto Main Street.",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_km,
        1.0,
        "Take exit 1 30.",
        "In 1 kilometer, Take exit 1 30.",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_km,
        3.0,
        "Take exit 9 on the left.",
        "In 3 kilometers, Take exit 9 on the left.",
    );

    /////////////////////////////////////////////////////////////////////////////

    options.set_units(Units::Miles);
    let mut nbt_mi = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    try_form_verbal_alert_approach_instruction(
        &mut nbt_mi,
        0.125,
        "Turn right onto Main Street",
        "In 700 feet, Turn right onto Main Street",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_mi,
        0.25,
        "Turn right onto Main Street",
        "In a quarter mile, Turn right onto Main Street",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_mi,
        0.5,
        "Turn right onto Main Street",
        "In a half mile, Turn right onto Main Street",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_mi,
        1.0,
        "Take exit 31C on the left.",
        "In 1 mile, Take exit 31C on the left.",
    );

    try_form_verbal_alert_approach_instruction(
        &mut nbt_mi,
        2.0,
        "Take exit 3 26.",
        "In 2 miles, Take exit 3 26.",
    );
}

#[test]
fn narrative_builder_test_form_ramp_straight_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // phrase_id = 0
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Stay straight to take the ramp.",
    );

    // phrase_id = 1
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Stay straight to take the I 95 South ramp.",
    );

    // phrase_id = 1; Test that exit name is not used when a branch exists
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Stay straight to take the I 95 South ramp.",
    );

    // phrase_id = 2
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Stay straight to take the ramp toward Baltimore.",
    );

    // phrase_id = 2; Test that exit name is not used when a toward exists
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Stay straight to take the ramp toward Baltimore.",
    );

    // phrase_id = 3
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Stay straight to take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 3; Test that exit name is not used when a branch or toward exists
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Stay straight to take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 4
    try_form_ramp_straight_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampStraight,
            RelativeDirection::KeepStraight,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Stay straight to take the Gettysburg Pike ramp.",
    );
}

#[test]
fn narrative_builder_test_form_ramp_right_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // phrase_id = 0
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the ramp on the right.",
    );

    // phrase_id = 1
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South ramp on the right.",
    );

    // phrase_id = 1; Test that exit name is not used when a branch exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp on the right.",
    );

    // phrase_id = 2
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the ramp on the right toward Baltimore.",
    );

    // phrase_id = 2; Test that exit name is not used when a toward exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the ramp on the right toward Baltimore.",
    );

    // phrase_id = 3
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South ramp on the right toward Baltimore.",
    );

    // phrase_id = 3; Test that exit name is not used when a branch or toward
    // exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp on the right toward Baltimore.",
    );

    // phrase_id = 4
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike ramp on the right.",
    );

    // phrase_id = 5
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::Right,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Turn right to take the ramp.",
    );

    // phrase_id = 6
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::Right,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Turn right to take the I 95 South ramp.",
    );

    // phrase_id = 7
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::Right,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Turn right to take the ramp toward Baltimore.",
    );

    // phrase_id = 8
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::Right,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Turn right to take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 9
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::Right,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Turn right to take the Gettysburg Pike ramp.",
    );

    // phrase_id = 10
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the ramp.",
    );

    // phrase_id = 11
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South ramp.",
    );

    // phrase_id = 11; Test that exit name is not used when a branch exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp.",
    );

    // phrase_id = 12
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the ramp toward Baltimore.",
    );

    // phrase_id = 12; Test that exit name is not used when a toward exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the ramp toward Baltimore.",
    );

    // phrase_id = 13
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 13; Test that exit name is not used when a branch or toward
    // exists
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 14
    try_form_ramp_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike ramp.",
    );
}

#[test]
fn narrative_builder_test_form_ramp_left_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // phrase_id = 0
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the ramp on the left.",
    );

    // phrase_id = 1
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South ramp on the left.",
    );

    // phrase_id = 1; Test that exit name is not used when a branch exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp on the left.",
    );

    // phrase_id = 2
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the ramp on the left toward Baltimore.",
    );

    // phrase_id = 2; Test that exit name is not used when a toward exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the ramp on the left toward Baltimore.",
    );

    // phrase_id = 3
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South ramp on the left toward Baltimore.",
    );

    // phrase_id = 3; Test that exit name is not used when a branch or toward
    // exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp on the left toward Baltimore.",
    );

    // phrase_id = 4
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike ramp on the left.",
    );

    // phrase_id = 5
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::Left,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Turn left to take the ramp.",
    );

    // phrase_id = 6
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::Left,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Turn left to take the I 95 South ramp.",
    );

    // phrase_id = 7
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::Left,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Turn left to take the ramp toward Baltimore.",
    );

    // phrase_id = 8
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::Left,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Turn left to take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 9
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::Left,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Turn left to take the Gettysburg Pike ramp.",
    );

    // phrase_id = 10
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the ramp.",
    );

    // phrase_id = 11
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South ramp.",
    );

    // phrase_id = 11; Test that exit name is not used when a branch exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp.",
    );

    // phrase_id = 12
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the ramp toward Baltimore.",
    );

    // phrase_id = 12; Test that exit name is not used when a toward exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the ramp toward Baltimore.",
    );

    // phrase_id = 13
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 13; Test that exit name is not used when a branch or toward
    // exists
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the I 95 South ramp toward Baltimore.",
    );

    // phrase_id = 14
    try_form_ramp_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KRampLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike ramp.",
    );
}

#[test]
fn narrative_builder_test_form_exit_right_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // phrase_id = 0
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the exit on the right.",
    );

    // phrase_id = 1
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[("67A", false, 0)],
            &[],
            &[],
            &[],
        ),
        "Take exit 67A on the right.",
    );

    // phrase_id = 1; Test that name is ignored when number is present
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[("67A", false, 0)],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take exit 67A on the right.",
    );

    // phrase_id = 2
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South exit on the right.",
    );

    // phrase_id = 3
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take exit 67A on the right onto I 95 South.",
    );

    // phrase_id = 4
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the exit on the right toward Baltimore.",
    );

    // phrase_id = 5
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[("67A", false, 0)],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A on the right toward Baltimore.",
    );

    // phrase_id = 6
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South exit on the right toward Baltimore.",
    );

    // phrase_id = 7
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A on the right onto I 95 South toward Baltimore.",
    );

    // phrase_id = 8
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the right.",
    );

    // phrase_id = 10
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("US 15", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the right onto US 15.",
    );

    // phrase_id = 12
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the right toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 14
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            false,
            &[],
            &[("US 15", true, 0)],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the right onto US 15 toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 15
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the exit.",
    );

    // phrase_id = 16
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[("67A", false, 0)],
            &[],
            &[],
            &[],
        ),
        "Take exit 67A.",
    );

    // phrase_id = 16; Test that name is ignored when number is present
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[("67A", false, 0)],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take exit 67A.",
    );

    // phrase_id = 17
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South exit.",
    );

    // phrase_id = 18
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take exit 67A onto I 95 South.",
    );

    // phrase_id = 19
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the exit toward Baltimore.",
    );

    // phrase_id = 20
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[("67A", false, 0)],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A toward Baltimore.",
    );

    // phrase_id = 21
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South exit toward Baltimore.",
    );

    // phrase_id = 22
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A onto I 95 South toward Baltimore.",
    );

    // phrase_id = 23
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit.",
    );

    // phrase_id = 25
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("US 15", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit onto US 15.",
    );

    // phrase_id = 27
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 29
    try_form_exit_right_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitRight,
            RelativeDirection::KeepRight,
            true,
            &[],
            &[("US 15", true, 0)],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit onto US 15 toward Harrisburg/Gettysburg.",
    );
}

#[test]
fn narrative_builder_test_form_exit_left_instruction() {
    let markup_formatter = MarkupFormatter::default();
    let mut options = Options::default();
    options.set_units(Units::Miles);
    set_language(&mut options, "en-US");

    let dictionary = get_narrative_dictionary(&options);

    let mut nbt = NarrativeBuilder::new(&options, None, dictionary, &markup_formatter);

    // phrase_id = 0
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the exit on the left.",
    );

    // phrase_id = 1
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[("67A", false, 0)],
            &[],
            &[],
            &[],
        ),
        "Take exit 67A on the left.",
    );

    // phrase_id = 1; Test that name is ignored when number is present
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[("67A", false, 0)],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take exit 67A on the left.",
    );

    // phrase_id = 2
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South exit on the left.",
    );

    // phrase_id = 3
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take exit 67A on the left onto I 95 South.",
    );

    // phrase_id = 4
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the exit on the left toward Baltimore.",
    );

    // phrase_id = 5
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[("67A", false, 0)],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A on the left toward Baltimore.",
    );

    // phrase_id = 6
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South exit on the left toward Baltimore.",
    );

    // phrase_id = 7
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A on the left onto I 95 South toward Baltimore.",
    );

    // phrase_id = 8
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the left.",
    );

    // phrase_id = 10
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("US 15", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the left onto US 15.",
    );

    // phrase_id = 12
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the left toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 14
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            true,
            &[],
            &[("US 15", true, 0)],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit on the left onto US 15 toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 15
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[],
            &[],
        ),
        "Take the exit.",
    );

    // phrase_id = 16
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[("67A", false, 0)],
            &[],
            &[],
            &[],
        ),
        "Take exit 67A.",
    );

    // phrase_id = 16; Test that name is ignored when number is present
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[("67A", false, 0)],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take exit 67A.",
    );

    // phrase_id = 17
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take the I 95 South exit.",
    );

    // phrase_id = 18
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[],
            &[],
        ),
        "Take exit 67A onto I 95 South.",
    );

    // phrase_id = 19
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the exit toward Baltimore.",
    );

    // phrase_id = 20
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[("67A", false, 0)],
            &[],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A toward Baltimore.",
    );

    // phrase_id = 21
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take the I 95 South exit toward Baltimore.",
    );

    // phrase_id = 22
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[("67A", false, 0)],
            &[("I 95 South", true, 0)],
            &[("Baltimore", false, 0)],
            &[],
        ),
        "Take exit 67A onto I 95 South toward Baltimore.",
    );

    // phrase_id = 23
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit.",
    );

    // phrase_id = 25
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("US 15", true, 0)],
            &[],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit onto US 15.",
    );

    // phrase_id = 27
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit toward Harrisburg/Gettysburg.",
    );

    // phrase_id = 29
    try_form_exit_left_instruction(
        &mut nbt,
        create_sign_maneuver(
            ManeuverType::KExitLeft,
            RelativeDirection::KeepLeft,
            false,
            &[],
            &[("US 15", true, 0)],
            &[("Harrisburg", false, 0), ("Gettysburg", false, 0)],
            &[("Gettysburg Pike", false, 0)],
        ),
        "Take the Gettysburg Pike exit onto US 15 toward Harrisburg/Gettysburg.",
    );
}
