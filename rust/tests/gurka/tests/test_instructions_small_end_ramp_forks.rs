//! Port of `test/gurka/test_instructions_small_end_ramp_forks.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn suite_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 20.0;

        let ascii_map = r"

                   J F
                   | |
                   | |
          A-B     -D-E----K
             \-C<  | |
                  -G |
                   | |
                   H I
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway", "name" => "", "ref" => "PA 283", "oneway" => "yes"},
            "BC" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Elizabethtown;Hershey",
                "destination:ref" => "PA 743",
            },
            "CD" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Elizabethtown",
                "destination:ref" => "PA 743 South",
            },
            "DE" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "EF" => {"highway" => "primary", "name" => "Hershey Road", "ref" => "PA 743", "oneway" => "yes"},
            "CG" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Hershey",
                "destination:ref" => "PA 743 North",
            },
            "GH" => {"highway" => "primary", "name" => "Hershey Road", "ref" => "PA 743", "oneway" => "yes"},
            "JD" => {"highway" => "primary", "name" => "Hershey Road", "ref" => "PA 743", "oneway" => "yes"},
            "DG" => {"highway" => "primary", "name" => "Hershey Road", "ref" => "PA 743", "oneway" => "yes"},
            "IE" => {"highway" => "primary", "name" => "Hershey Road", "ref" => "PA 743", "oneway" => "yes"},
            "EK" => {"highway" => "primary", "name" => "Ridge Road"},
        };

        let layout =
            map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(5.107_937_4, 52.088_717_4));

        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_small_end_ramp_forks",
            [(
                "mjolnir.admin",
                format!(
                    "{}test/data/netherlands_admin.sqlite",
                    test_utils::source_dir()
                ),
            )],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &[from, to],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

// Left
#[test]
fn instructions_small_end_ramp_forks_left_turn() {
    let result = route("A", "F");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KExitRight,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 2;

    // Verify the turn left instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left onto Hershey Road/PA 743.",
        "Turn left. Then You will arrive at your destination.",
        "Turn left onto Hershey Road.",
        "Turn left onto Hershey Road, PA 743. Then You will arrive at your destination.",
        "Continue for 60 meters.",
    );
}

// Left/Straight
#[test]
fn instructions_small_end_ramp_forks_keep_left_continue() {
    let result = route("A", "K");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KExitRight,
            ManeuverType::KStayLeft,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 3;

    // Verify the keep left toward instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Continue on Ridge Road.",
        "",
        "Continue on Ridge Road.",
        "Continue on Ridge Road. Then You will arrive at your destination.",
        "Continue for 90 meters.",
    );
}

// Right
#[test]
fn instructions_small_end_ramp_forks_right_turn() {
    let result = route("A", "H");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KExitRight,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 2;

    //  Verify the turn right instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto Hershey Road/PA 743.",
        "Turn right. Then You will arrive at your destination.",
        "Turn right onto Hershey Road.",
        "Turn right onto Hershey Road, PA 743. Then You will arrive at your destination.",
        "Continue for 40 meters.",
    );
}
