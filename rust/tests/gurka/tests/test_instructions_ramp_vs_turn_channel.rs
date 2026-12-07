//! Port of `test/gurka/test_instructions_ramp_vs_turn_channel.cc`.

use std::sync::OnceLock;

use gurka::assert::raw;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, Ways, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn build(ascii_map: &str, ways: &Ways, workdir: &str) -> Map {
    let gridsize_metres = 20.0;
    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    let admin = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    buildtiles_with(
        &layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.admin", admin.as_str())],
    )
}

/// Routes `from` -> `to` and checks the maneuver types and the instructions of maneuvers 1
/// and 2.
fn check(map: &Map, from: &str, to: &str, turn: ManeuverType, instructions: [[&str; 5]; 2]) {
    let result = do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        [] as [(&str, &str); 0],
        None,
        None,
        "break",
        None,
    );

    // Verify maneuver types
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KSlightRight,
            turn,
            ManeuverType::KDestination,
        ],
    );

    for (maneuver_index, e) in (1..).zip(instructions) {
        raw::expect_instructions_at_maneuver_index(
            &result,
            maneuver_index,
            e[0],
            e[1],
            e[2],
            e[3],
            e[4],
        );
    }
}

// #############################################################################
fn example1() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"

                            M L
                            | |
                            | |
                            | |
                            | |
                            | |
                            | |
                            | |
                            | |
                          H | |
    A-----B--------------------------------C
              D--E--------G-J-K
                 |        | | |
                 |        I | |
                 F          N O
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "primary",
                "name" => "Den Boschsingel",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "2",
                "maxspeed" => "70",
            },
            "BC" => {
                "highway" => "primary",
                "name" => "Den Boschsingel",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "2",
                "maxspeed" => "70",
            },
            "BD" => {
                "highway" => "primary_link",
                "name" => "Den Boschsingel",
                "destination" => "Mechelen",
                "destination:ref" => "N26",
                "oneway" => "yes",
                "maxspeed" => "30",
            },
            "DE" => {
                "highway" => "primary_link",
                "name" => "Den Boschsingel",
                "oneway" => "yes",
                "maxspeed" => "30",
            },
            "EF" => {"highway" => "residential", "name" => "Mechelsevest", "maxspeed" => "30"},
            "EG" => {
                "highway" => "primary_link",
                "name" => "Den Boschsingel",
                "oneway" => "yes",
                "maxspeed" => "30",
            },
            "GJ" => {
                "highway" => "primary_link",
                "name" => "Den Boschsingel",
                "oneway" => "yes",
                "maxspeed" => "30",
            },
            "HGI" => {"highway" => "cycleway", "oneway" => "yes"},
            "JK" => {"highway" => "primary_link", "oneway" => "yes", "maxspeed" => "30"},
            "KL" => {
                "highway" => "primary",
                "name" => "Nieuwe Mechelsesteenweg",
                "ref" => "N26",
                "oneway" => "yes",
                "maxspeed" => "50",
            },
            "MJ" => {
                "highway" => "primary",
                "name" => "Nieuwe Mechelsesteenweg",
                "ref" => "N26",
                "oneway" => "yes",
                "maxspeed" => "50",
            },
            "JN" => {
                "highway" => "tertiary",
                "name" => "Donkerstraat",
                "oneway" => "yes",
                "maxspeed" => "50",
            },
            "OK" => {
                "highway" => "tertiary",
                "name" => "Donkerstraat",
                "oneway" => "yes",
                "maxspeed" => "50",
            },
        };

        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_right_link_then_turn_example1",
        )
    })
}

#[test]
fn instructions_right_link_then_turn_example1_right_link_turn_left() {
    check(
        example1(),
        "A",
        "L",
        ManeuverType::KLeft,
        [
            // Verify the bear right instructions
            [
                "Bear right toward N26/Mechelen.",
                "Bear right toward N26, Mechelen.",
                "Bear right toward N26.",
                "Bear right toward N26, Mechelen.",
                "Continue for 300 meters.",
            ],
            // Verify the turn left instructions
            [
                "Turn left onto Nieuwe Mechelsesteenweg/N26.",
                "Turn left.",
                "Turn left onto Nieuwe Mechelsesteenweg.",
                "Turn left onto Nieuwe Mechelsesteenweg, N26.",
                "Continue for 200 meters.",
            ],
        ],
    );
}

#[test]
fn instructions_right_link_then_turn_example1_right_link_turn_right_in_middle_of_link() {
    check(
        example1(),
        "A",
        "F",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward N26/Mechelen.",
                "Bear right toward N26, Mechelen. Then Turn right onto Mechelsevest.",
                "Bear right toward N26.",
                "Bear right toward N26, Mechelen. Then Turn right onto Mechelsevest.",
                "Continue for 90 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto Mechelsevest.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto Mechelsevest.",
                "Turn right onto Mechelsevest. Then You will arrive at your destination.",
                "Continue for 60 meters.",
            ],
        ],
    );
}

// #############################################################################
fn example2() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
             DP
             ||
        R----|O---------------Q
             ||
        S----|M---------------N
             ||
             |K----L
             ||
             ||
             |I----J
             ||
             ||
         G---CF----H
             ||
             ||
             |E
             B
             |
             |
             A
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "North Capitol Street Northeast", "oneway" => "yes"},
            "BC" => {"highway" => "primary", "name" => "North Capitol Street Northeast", "oneway" => "yes"},
            "CD" => {"highway" => "primary", "name" => "North Capitol Street Northeast", "oneway" => "yes"},
            "BE" => {
                "highway" => "primary_link",
                "name" => "",
                "destination:street:to" => "New York Avenue",
                "oneway" => "yes",
            },
            "EF" => {
                "highway" => "primary_link",
                "name" => "",
                "destination:street:to" => "New York Avenue",
                "oneway" => "yes",
            },
            "FI" => {
                "highway" => "primary_link",
                "name" => "",
                "destination:street:to" => "New York Avenue",
                "oneway" => "yes",
            },
            "GC" => {"highway" => "secondary", "name" => "M Street Northwest", "oneway" => "yes"},
            "CF" => {"highway" => "secondary", "name" => "M Street Northwest", "oneway" => "yes"},
            "FH" => {"highway" => "tertiary", "name" => "M Street Northeast", "oneway" => "yes"},
            "IJ" => {"highway" => "residential", "name" => "Patterson Street Northeast"},
            "IK" => {"highway" => "primary_link", "name" => "", "oneway" => "yes"},
            "KL" => {"highway" => "residential", "name" => "N Street Northeast", "oneway" => "yes"},
            "KM" => {"highway" => "primary_link", "name" => "", "oneway" => "yes"},
            "SMN" => {
                "highway" => "trunk",
                "name" => "New York Avenue Northeast",
                "ref" => "US 50;US 1 Alternate",
                "oneway" => "yes",
            },
            "MO" => {"highway" => "primary_link", "name" => "", "oneway" => "yes"},
            "QOR" => {
                "highway" => "trunk",
                "name" => "New York Avenue Northeast",
                "ref" => "US 50;US 1 Alternate",
                "oneway" => "yes",
            },
            "OP" => {"highway" => "primary_link", "name" => "", "oneway" => "yes"},
        };

        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_right_link_then_turn_example2",
        )
    })
}

// Verify maneuver types (turn_degree=302)
#[test]
fn instructions_right_link_then_turn_example2_right_link_turn1st_right() {
    check(
        example2(),
        "A",
        "H",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto M Street Northeast.",
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto M Street Northeast.",
                "Continue for 80 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto M Street Northeast.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto M Street Northeast.",
                "Turn right onto M Street Northeast. Then You will arrive at your destination.",
                "Continue for 60 meters.",
            ],
        ],
    );
}

#[test]
fn instructions_right_link_then_turn_example2_right_link_turn2nd_right() {
    check(
        example2(),
        "A",
        "J",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto Patterson Street Northeast.",
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto Patterson Street Northeast.",
                "Continue for 100 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto Patterson Street Northeast.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto Patterson Street Northeast.",
                "Turn right onto Patterson Street Northeast. Then You will arrive at your destination.",
                "Continue for 60 meters.",
            ],
        ],
    );
}

#[test]
fn instructions_right_link_then_turn_example2_right_link_turn3rd_right() {
    check(
        example2(),
        "A",
        "L",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto N Street Northeast.",
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto N Street Northeast.",
                "Continue for 200 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto N Street Northeast.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto N Street Northeast.",
                "Turn right onto N Street Northeast. Then You will arrive at your destination.",
                "Continue for 60 meters.",
            ],
        ],
    );
}

#[test]
fn instructions_right_link_then_turn_example2_right_link_turn4th_right() {
    check(
        example2(),
        "A",
        "N",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto US 50.",
                "Bear right toward New York Avenue.",
                "Bear right toward New York Avenue. Then Turn right onto US 50.",
                "Continue for 200 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto US 50/US 1 Alternate/New York Avenue Northeast.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto US 50.",
                "Turn right onto US 50, US 1 Alternate. Then You will arrive at your destination.",
                "Continue for 200 meters.",
            ],
        ],
    );
}

// #############################################################################
fn example3() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
             C
             |
     H-------|-F-----------G
             | |
             | |
             | E
             | |\
             | D \
             |/   \
             B     I
             |
             |
             |
             |
             A
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "primary",
                "name" => "Den Boschsingel",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "BC" => {
                "highway" => "primary",
                "name" => "Den Boschsingel",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "BD" => {
                "highway" => "primary_link",
                "name" => "Den Boschsingel",
                "oneway" => "yes",
                "destination" => "Centrum;Brussel",
                "destination:ref" => "N2",
                "lanes" => "1",
            },
            "DE" => {
                "highway" => "primary_link",
                "name" => "'s-Hertogenlaan",
                "oneway" => "yes",
                "lanes" => "1",
            },
            "EF" => {
                "highway" => "primary_link",
                "name" => "'s-Hertogenlaan",
                "oneway" => "yes",
                "lanes" => "1",
            },
            "FG" => {
                "highway" => "primary",
                "name" => "Brusselsesteenweg",
                "ref" => "N2",
                "oneway" => "no",
                "lanes" => "1",
            },
            "FH" => {
                "highway" => "primary",
                "name" => "Brusselsesteenweg",
                "ref" => "N2",
                "oneway" => "no",
                "lanes" => "1",
            },
            "IE" => {
                "highway" => "residential",
                "name" => "'s-Hertogenlaan",
                "oneway" => "yes",
                "lanes" => "1",
            },
        };

        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_right_link_then_turn_example3",
        )
    })
}

#[test]
fn instructions_right_link_then_turn_example3_right_link_turn_right() {
    check(
        example3(),
        "A",
        "G",
        ManeuverType::KRight,
        [
            // Verify the bear right instructions
            [
                "Bear right toward N2/Centrum/Brussel.",
                "Bear right toward N2, Centrum. Then Turn right onto Brusselsesteenweg.",
                "Bear right toward N2.",
                "Bear right toward N2, Centrum. Then Turn right onto Brusselsesteenweg.",
                "Continue for 100 meters.",
            ],
            // Verify the turn right instructions
            [
                "Turn right onto Brusselsesteenweg/N2.",
                "Turn right. Then You will arrive at your destination.",
                "Turn right onto Brusselsesteenweg.",
                "Turn right onto Brusselsesteenweg, N2. Then You will arrive at your destination.",
                "Continue for 100 meters.",
            ],
        ],
    );
}

#[test]
fn instructions_right_link_then_turn_example3_right_link_turn_left() {
    check(
        example3(),
        "A",
        "H",
        ManeuverType::KLeft,
        [
            // Verify the bear right instructions
            [
                "Bear right toward N2/Centrum/Brussel.",
                "Bear right toward N2, Centrum. Then Turn left onto Brusselsesteenweg.",
                "Bear right toward N2.",
                "Bear right toward N2, Centrum. Then Turn left onto Brusselsesteenweg.",
                "Continue for 100 meters.",
            ],
            // Verify the turn left instructions
            [
                "Turn left onto Brusselsesteenweg/N2.",
                "Turn left. Then You will arrive at your destination.",
                "Turn left onto Brusselsesteenweg.",
                "Turn left onto Brusselsesteenweg, N2. Then You will arrive at your destination.",
                "Continue for 100 meters.",
            ],
        ],
    );
}
