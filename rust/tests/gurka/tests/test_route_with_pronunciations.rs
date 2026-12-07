//! Port of `test/gurka/test_route_with_pronunciations.cc`.

#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]

use std::collections::HashMap;
use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::Maneuver;
use proto::options::Action;
use proto::pronunciation::Alphabet;
use proto::{TripSign, TripSignElement};

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";
        let ways = gurka::ways! {
            "ABEF" => {"highway" => "motorway", "name" => "", "ref" => "I 70", "oneway" => "yes"},
            "GHKL" => {"highway" => "motorway", "name" => "", "ref" => "I 70", "oneway" => "yes"},
            "JICDMN" => {
                "highway" => "primary",
                "name" => "Lancaster Road",
                "name:pronunciation" => "ˈlæŋkəstər ˈɹoʊd",
                "ref" => "SR 37",
                "ref:pronunciation" => "ˈsinjər 37",
            },
            "BC" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "126B",
                "junction:ref:pronunciation" => "1 26bi",
                "destination" => "Granville;Lancaster",
                "destination:pronunciation" => "ˈgɹænvɪl;ˈlæŋkəstər",
                "destination:street" => "Lancaster Road",
                "destination:street:pronunciation" => "ˈlæŋkəstər ˈɹoʊd",
                "destination:ref" => "SR 37",
                "destination:ref:pronunciation" => "ˈsinjər 37",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "I 70 East",
            },
            "HI" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "126B",
                "junction:ref:pronunciation" => "1 26bi",
                "destination:street:to" => "Main Street",
                "destination:street:to:pronunciation" => "meɪn strit",
                "destination:ref:to" => "I 80",
                "destination:ref:to:pronunciation" => "aɪ 80",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "I 70 West",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "name" => "Granville Road",
                "name:pronunciation" => "ˈgɹænvɪl ˈɹoʊd",
            },
            "DP" => {
                "highway" => "secondary_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Granville",
                "destination:pronunciation" => "ˈgɹænvɪl",
                "destination:street" => "Granville Road",
                "destination:street:pronunciation" => "ˈgɹænvɪl ˈɹoʊd",
            },
        };
        let nodes = gurka::nodes! {
            "M" => {
                "highway" => "traffic_signals",
                "name" => "M Junction",
                "name:pronunciation" => "ɛm ˈʤʌŋkʃən",
            },
        };
        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.107_937_4, 52.088_717_4),
        );
        let build_config = [
            (
                "mjolnir.admin".to_owned(),
                format!(
                    "{}test/data/netherlands_admin.sqlite",
                    test_utils::source_dir()
                ),
            ),
            (
                "odin.markup_formatter.markup_enabled".to_owned(),
                "true".to_owned(),
            ),
            (
                "odin.markup_formatter.phoneme_format".to_owned(),
                "<TEXTUAL_STRING> (<span class=<QUOTES>phoneme<QUOTES>>/<VERBAL_STRING>/</span>)"
                    .to_owned(),
            ),
        ];
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/gurka_route_with_streetname_and_sign_pronunciation",
            build_config,
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        "auto",
        HashMap::<String, String>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn maneuver(result: &proto::Api, index: usize) -> &Maneuver {
    &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver[index]
}

fn sign(result: &proto::Api, index: usize) -> &TripSign {
    maneuver(result, index).sign.as_ref().unwrap()
}

fn expect_pronunciation(element: &TripSignElement, alphabet: Alphabet, value: &str) {
    let p = element.pronunciation.as_ref().unwrap();
    assert_eq!(p.alphabet(), alphabet);
    assert_eq!(p.value, value);
}

#[test]
fn route_with_streetname_and_sign_pronunciation_check_street_names_and_signs1() {
    let result = route("A", "D");
    gurka::assert::raw::expect_path(&result, &["I 70", "", "Lancaster Road/SR 37"], "");

    // Verify starting on I 70
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "I 70"
    );

    // Verify sign pronunciations - alphabet & value
    maneuver_index += 1;
    let s = sign(&result, maneuver_index);
    assert_eq!(s.exit_onto_streets.len(), 2);
    assert_eq!(s.exit_onto_streets[0].text, "SR 37");
    assert_eq!(s.exit_onto_streets[1].text, "Lancaster Road");
    expect_pronunciation(&s.exit_onto_streets[1], Alphabet::KIpa, "ˈlæŋkəstər ˈɹoʊd");

    assert_eq!(s.exit_toward_locations.len(), 2);
    assert_eq!(s.exit_toward_locations[0].text, "Granville");
    expect_pronunciation(&s.exit_toward_locations[0], Alphabet::KIpa, "ˈgɹænvɪl");
    assert_eq!(s.exit_toward_locations[1].text, "Lancaster");
    expect_pronunciation(&s.exit_toward_locations[1], Alphabet::KIpa, "ˈlæŋkəstər");

    // Verify sign pronunciation instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index as i32,
        "Take exit 126B onto SR 37/Lancaster Road toward Granville/Lancaster.",
        "",
        "Take exit 126B (<span class=\"phoneme\">/1 26bi/</span>).",
        "Take exit 126B (<span class=\"phoneme\">/1 26bi/</span>) onto SR 37 (<span class=\"phoneme\">/ˈsinjər 37/</span>), Lancaster Road (<span class=\"phoneme\">/ˈlæŋkəstər ˈɹoʊd/</span>) toward Granville (<span class=\"phoneme\">/ˈgɹænvɪl/</span>), Lancaster (<span class=\"phoneme\">/ˈlæŋkəstər/</span>).",
        "",
    );

    // Verify street name pronunciation - alphabet & value
    maneuver_index += 1;
    let m = maneuver(&result, maneuver_index);
    assert_eq!(m.street_name.len(), 2);
    assert_eq!(m.street_name[0].value, "Lancaster Road");
    let p = m.street_name[0].pronunciation.as_ref().unwrap();
    assert_eq!(p.alphabet(), Alphabet::KIpa);
    assert_eq!(p.value, "ˈlæŋkəstər ˈɹoʊd");
    assert_eq!(m.street_name[1].value, "SR 37");

    // Verify street name pronunciation instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index as i32,
        "Turn right onto Lancaster Road/SR 37.",
        "Turn right.",
        "Turn right onto Lancaster Road (<span class=\"phoneme\">/ˈlæŋkəstər ˈɹoʊd/</span>).",
        "Turn right onto Lancaster Road (<span class=\"phoneme\">/ˈlæŋkəstər ˈɹoʊd/</span>), SR 37 (<span class=\"phoneme\">/ˈsinjər 37/</span>).",
        "Continue for 400 meters.",
    );
}

#[test]
fn route_with_streetname_and_sign_pronunciation_check_street_names_and_signs2() {
    let result = route("G", "J");
    gurka::assert::raw::expect_path(&result, &["I 70", "", "Lancaster Road/SR 37"], "");

    // Verify starting on I 70
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "I 70"
    );

    // Verify sign pronunciations - alphabet & value
    maneuver_index += 1;
    let s = sign(&result, maneuver_index);
    assert_eq!(s.exit_toward_locations.len(), 2);
    assert_eq!(s.exit_toward_locations[0].text, "I 80");
    expect_pronunciation(&s.exit_toward_locations[0], Alphabet::KIpa, "aɪ 80");
    assert_eq!(s.exit_toward_locations[1].text, "Main Street");
    expect_pronunciation(&s.exit_toward_locations[1], Alphabet::KIpa, "meɪn strit");

    // Verify sign pronunciation instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index as i32,
        "Take exit 126B toward I 80/Main Street.",
        "",
        "Take exit 126B (<span class=\"phoneme\">/1 26bi/</span>).",
        "Take exit 126B (<span class=\"phoneme\">/1 26bi/</span>) toward I 80 (<span class=\"phoneme\">/aɪ 80/</span>), Main Street (<span class=\"phoneme\">/meɪn strit/</span>).",
        "",
    );
}

#[test]
fn route_with_streetname_and_sign_pronunciation_check_guide_signs() {
    let result = route("J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Lancaster Road/SR 37",
            "Lancaster Road/SR 37",
            "Lancaster Road/SR 37",
            "",
            "Granville Road",
        ],
        "",
    );

    // Verify starting on Lancaster Road/SR 37
    let mut maneuver_index = 0;
    let m = maneuver(&result, maneuver_index);
    assert_eq!(m.street_name.len(), 2);
    assert_eq!(m.street_name[0].value, "Lancaster Road");
    assert_eq!(m.street_name[1].value, "SR 37");

    // Verify guide sign pronunciations - alphabet & value
    maneuver_index += 1;
    let s = sign(&result, maneuver_index);
    assert_eq!(s.guide_onto_streets.len(), 1);
    assert_eq!(s.guide_onto_streets[0].text, "Granville Road");
    expect_pronunciation(&s.guide_onto_streets[0], Alphabet::KIpa, "ˈgɹænvɪl ˈɹoʊd");

    assert_eq!(s.guide_toward_locations.len(), 1);
    assert_eq!(s.guide_toward_locations[0].text, "Granville");
    expect_pronunciation(&s.guide_toward_locations[0], Alphabet::KIpa, "ˈgɹænvɪl");

    // Verify guide sign pronunciation instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index as i32,
        "Turn right toward Granville Road/Granville.",
        "Turn right toward Granville Road (<span class=\"phoneme\">/ˈgɹænvɪl ˈɹoʊd/</span>), Granville (<span class=\"phoneme\">/ˈgɹænvɪl/</span>).",
        "Turn right toward Granville Road (<span class=\"phoneme\">/ˈgɹænvɪl ˈɹoʊd/</span>).",
        "Turn right toward Granville Road (<span class=\"phoneme\">/ˈgɹænvɪl ˈɹoʊd/</span>), Granville (<span class=\"phoneme\">/ˈgɹænvɪl/</span>).",
        "Continue for 500 meters.",
    );
}

#[test]
fn route_with_streetname_and_sign_pronunciation_check_junction_name() {
    let result = route("J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Lancaster Road/SR 37",
            "Lancaster Road/SR 37",
            "Lancaster Road/SR 37",
            "Lancaster Road/SR 37",
            "Granville Road",
        ],
        "",
    );

    // Verify starting on Lancaster Road/SR 37
    let mut maneuver_index = 0;
    let m = maneuver(&result, maneuver_index);
    assert_eq!(m.street_name.len(), 2);
    assert_eq!(m.street_name[0].value, "Lancaster Road");
    assert_eq!(m.street_name[1].value, "SR 37");

    // Verify guide sign pronunciations - alphabet & value
    maneuver_index += 1;
    let s = sign(&result, maneuver_index);
    assert_eq!(s.junction_names.len(), 1);
    assert_eq!(s.junction_names[0].text, "M Junction");
    expect_pronunciation(&s.junction_names[0], Alphabet::KIpa, "ɛm ˈʤʌŋkʃən");

    // Verify junction name pronunciation instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index as i32,
        "Turn left at M Junction.",
        "Turn left at M Junction (<span class=\"phoneme\">/ɛm ˈʤʌŋkʃən/</span>).",
        "Turn left at M Junction (<span class=\"phoneme\">/ɛm ˈʤʌŋkʃən/</span>).",
        "Turn left at M Junction (<span class=\"phoneme\">/ɛm ˈʤʌŋkʃən/</span>).",
        "Continue for 400 meters.",
    );
}
