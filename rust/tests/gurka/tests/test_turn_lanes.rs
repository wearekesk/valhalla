//! Port of `test/gurka/test_turn_lanes.cc`.

#![allow(
    clippy::too_many_lines,
    clippy::unreadable_literal,
    clippy::cast_sign_loss
)]

use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles, buildtiles_with, way_member,
};
use midgard::pointll::PointLL;
use odin::enhanced_trip_path::{EnhancedTripLeg, EnhancedTripLegEdge};
use proto::directions_leg::maneuver::Type as M;
use proto::options::{Action, Format};
use serde_json::Value;

fn route(map: &Map, waypoints: &[&str]) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn validate_turn_lanes(result: &proto::Api, expected_lanes: &[(usize, &str)]) {
    let etl = &result.trip.as_ref().unwrap().routes[0].legs[0];

    assert_eq!(expected_lanes.len(), (etl.node_size() - 1) as usize);

    for i in 1..etl.node_size() {
        let prev_edge = etl.get_prev_edge(i);
        assert!(prev_edge.is_some(), "Expected prev_edge on node index {i}");
        let prev_edge = prev_edge.unwrap();
        let expected = expected_lanes[(i - 1) as usize];
        assert_eq!(
            prev_edge.turn_lanes.len(),
            expected.0,
            "Incorrect lane count on node index {i}"
        );
        assert_eq!(
            prev_edge.turn_lanes_to_string(),
            expected.1,
            "Incorrect turn:lanes on node index {i}"
        );
    }
}

/*************************************************************/
#[test]
fn standalone_turn_lanes() {
    let ascii_map = r"
    A----B----C
         |
         D";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary", "lanes" => "4", "turn:lanes" => "left|||right"},
        "DB" => {
            "highway" => "primary",
            "lanes:forward" => "3",
            "lanes:backward" => "0",
            "turn:lanes" => "left|none|none",
        },
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_1",
    );

    let mut result = route(&map, &["D", "C"]);

    gurka::assert::osrm::expect_steps(&mut result, &["DB", "ABC"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["DB", "ABC"], "");

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KRight, M::KDestination]);
    gurka::assert::raw::expect_path_length(&result, 0.7, 0.001);

    validate_turn_lanes(
        &result,
        &[
            (3, "[ left | through | through;*right* ACTIVE ]"),
            (4, "[ left | through | through | right ]"),
        ],
    );

    let result = route(&map, &["A", "D"]);
    validate_turn_lanes(
        &result,
        &[
            (4, "[ left | through | through | *right* ACTIVE ]"),
            (0, ""),
        ],
    );

    let result = route(&map, &["C", "D"]);
    validate_turn_lanes(&result, &[(0, ""), (0, "")]);

    let result = route(&map, &["D", "C"]);
    validate_turn_lanes(
        &result,
        &[
            (3, "[ left | through | through;*right* ACTIVE ]"),
            (4, "[ left | through | through | right ]"),
        ],
    );
}

// Split lane example - 5-way intersection
// (40.856684, -73.869336)
#[test]
fn standalone_turn_lanes_split_lane() {
    let ascii_map = r"
        C
        |
        |  D--E
    A---B<
        |  F--G
        |
        H
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "trunk",
            "name" => "Bronx and Pelham Parkway",
            "oneway" => "yes",
            "lanes" => "3",
            "turn:lanes" => "left|through;left|through;right",
        },
        "CBH" => {"highway" => "primary", "name" => "Boston Road"},
        "BDE" => {
            "highway" => "trunk",
            "name" => "Bronx and Pelham Parkway",
            "oneway" => "yes",
            "lanes" => "3",
            "turn:lanes" => "through|through|through",
        },
        "BFG" => {
            "highway" => "tertiary",
            "name" => "Pelham Parkway South",
            "oneway" => "yes",
            "lanes" => "1",
            "turn:lanes" => "through",
        },
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_2",
    );

    // A -> C - takes the leftmost left lane
    let result = route(&map, &["A", "C"]);
    validate_turn_lanes(
        &result,
        &[
            (
                3,
                "[ *left* ACTIVE | *left*;through VALID | through;right ]",
            ),
            (0, ""),
        ],
    );

    // A -> E - takes the leftmost through lane
    let result = route(&map, &["A", "E"]);
    validate_turn_lanes(
        &result,
        &[
            (
                3,
                "[ left | left;*through* ACTIVE | *through*;right VALID ]",
            ),
            (0, ""), // TODO lanes are tossed when all are through
        ],
    );

    // A -> G - takes the rightmost through lane
    let mut result = route(&map, &["A", "G"]);
    gurka::assert::osrm::expect_steps(
        &mut result,
        &["Bronx and Pelham Parkway", "Pelham Parkway South"],
        true,
        "routes",
    );
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KSlightRight, M::KDestination]);
    validate_turn_lanes(
        &result,
        &[
            (3, "[ left | left;through | through;*right* ACTIVE ]"),
            (0, ""), // TODO lanes are tossed when all are through
        ],
    );

    // A -> H - takes the right lane
    let result = route(&map, &["A", "H"]);
    validate_turn_lanes(
        &result,
        &[
            (3, "[ left | left;through | through;*right* ACTIVE ]"),
            (0, ""),
        ],
    );
}

// Shared turn lane example
// (40.053550, -76.309125)
#[test]
fn standalone_turn_lanes_shared_turn_lane() {
    let ascii_map = r"
    A---B---D---E---G
        |       |
        C       F
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "lanes:forward" => "3",
            "turn:lanes:forward" => "through|through|right",
        },
        "BC" => {"highway" => "residential"},
        "BD" => {
            "highway" => "primary",
            "lanes:forward" => "3",
            "turn:lanes:forward" => "through|through|right",
        },
        "DE" => {
            "highway" => "primary",
            "lanes:forward" => "3",
            "turn:lanes:forward" => "through|through|right",
        },
        "EF" => {"highway" => "residential"},
        "EG" => {
            "highway" => "primary",
            "lanes:forward" => "2",
            "turn:lanes:forward" => "through|through",
        },
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_3",
    );

    // A -> G  - only through lanes should be active throughout
    let result = route(&map, &["A", "G"]);
    validate_turn_lanes(
        &result,
        &[
            (3, "[ *through* ACTIVE | *through* VALID | right ]"),
            (3, "[ *through* ACTIVE | *through* VALID | right ]"),
            (3, "[ *through* ACTIVE | *through* VALID | right ]"),
            (0, ""),
        ],
    );

    // A -> C - right lane should always be active
    let result = route(&map, &["A", "C"]);
    validate_turn_lanes(
        &result,
        &[(3, "[ through | through | *right* ACTIVE ]"), (0, "")],
    );

    // A -> F - only right lane after B should be active, before that rightmost right lane should
    // be active
    let result = route(&map, &["A", "F"]);
    validate_turn_lanes(
        &result,
        &[
            (3, "[ *through* VALID | *through* ACTIVE | right ]"),
            (3, "[ through | through | *right* ACTIVE ]"),
            (3, "[ through | through | *right* ACTIVE ]"),
            (0, ""),
        ],
    );
}

// Multiple turn lanes with short arrival
#[test]
fn standalone_turn_lanes_multi_lane_short() {
    let ascii_map = r"
            E
            |
       1    |    2
            |
            |
            |
            |
    A---B---C---D
            |
            |
          3 F 4
            |
            |
            G
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "lanes:forward" => "5",
            "driving_side" => "right",
            "turn:lanes:forward" => "left|left|through|right|right",
        },
        "BC" => {
            "highway" => "primary",
            "lanes:forward" => "5",
            "driving_side" => "right",
            "turn:lanes:forward" => "left|left|through|right|right",
        },
        "CD" => {"highway" => "trunk", "driving_side" => "right"},
        "ECFG" => {"highway" => "trunk", "driving_side" => "right"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_4",
        [("mjolnir.data_processing.use_admin_db", "false")],
    );

    let both_left = "[ *left* ACTIVE | *left* ACTIVE | through | right | right ]";

    // TODO - side of street not being set correctly
    // // A -> 1 - takes leftmost left lane
    let result = route(&map, &["A", "1"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KLeft, M::KDestinationLeft]);
    validate_turn_lanes(&result, &[(5, both_left), (5, both_left), (0, "")]);

    // // A -> 2 - takes rightmost left lane
    let result = route(&map, &["A", "2"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KLeft, M::KDestinationRight]);
    validate_turn_lanes(&result, &[(5, both_left), (5, both_left), (0, "")]);

    // A -> E - takes leftmost left lane (left side driving)
    let result = route(&map, &["A", "E"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KLeft, M::KDestination]);
    validate_turn_lanes(&result, &[(5, both_left), (5, both_left), (0, "")]);

    // A -> 3 - takes rightmost right lane
    let result = route(&map, &["A", "3"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KRight, M::KDestinationRight]);
    let lanes = "[ left | left | through | *right* VALID | *right* ACTIVE ]";
    validate_turn_lanes(&result, &[(5, lanes), (5, lanes), (0, "")]);

    // A -> 4 - takes leftmost right lane
    let result = route(&map, &["A", "4"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KRight, M::KDestinationLeft]);
    let lanes = "[ left | left | through | *right* ACTIVE | *right* VALID ]";
    validate_turn_lanes(&result, &[(5, lanes), (5, lanes), (0, "")]);

    // makes the data left side driving.
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_5",
        [("mjolnir.data_processing.use_admin_db", "true")],
    );

    // A -> F - takes leftmost right lane (left side driving)
    let result = route(&map, &["A", "F"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KRight, M::KDestination]);
    let lanes = "[ left | left | through | *right* ACTIVE | *right* VALID ]";
    validate_turn_lanes(&result, &[(5, lanes), (5, lanes), (0, "")]);

    // A -> G - takes both right lanes as destination is far away from previous transition
    let result = route(&map, &["A", "G"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KRight, M::KDestination]);
    let lanes = "[ left | left | through | *right* ACTIVE | *right* ACTIVE ]";
    validate_turn_lanes(&result, &[(5, lanes), (5, lanes), (0, "")]);
}

fn primary_oneway(name: &str) -> gurka::Tags {
    gurka::tags! {"highway" => "primary", "oneway" => "yes", "name" => name}
}

fn with(mut tags: gurka::Tags, extra: &[(&str, &str)]) -> gurka::Tags {
    for (k, v) in extra {
        tags.insert((*k).to_owned(), (*v).to_owned());
    }
    tags
}

#[test]
fn standalone_turn_lanes_u_turns() {
    let gridsize_metres = 10.0;

    let ascii_map = r"
              E D
              | |
              | |
              | |
              | |
         L----F-C----K
              | |
         I----G-B----J
              | |
              | |
              | |
              | |
              H A
    ";

    let blp = "Broken Land Parkway";
    let mut ways = gurka::Ways::new();
    ways.insert(
        "AB".into(),
        with(
            primary_oneway(blp),
            &[
                ("lanes", "5"),
                ("turn:lanes", "left|left|through|right|right"),
            ],
        ),
    );
    ways.insert(
        "EF".into(),
        with(
            primary_oneway(blp),
            &[("lanes", "4"), ("turn:lanes", "reverse|left|through|right")],
        ),
    );
    for name in ["BC", "CD", "FG", "GH"] {
        ways.insert(name.into(), primary_oneway(blp));
    }
    ways.insert("IG".into(), primary_oneway("Patuxent Woods Drive"));
    for name in ["GB", "BJ", "KC", "CF"] {
        ways.insert(name.into(), primary_oneway("Snowden River Parkway"));
    }
    ways.insert("FL".into(), primary_oneway("Patuxent Woods Drive"));

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.1079374, 52.0887174),
    );

    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_6",
    );

    // Test U-turn using left-only lanes. The left-most left lane should be
    // active & rest invalid
    let result = route(&map, &["A", "H"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KUturnLeft, M::KDestination]);
    let lanes = "[ *left* ACTIVE | left | through | right | right ]";
    validate_turn_lanes(
        &result,
        &[(5, lanes), (5, lanes), (0, ""), (0, ""), (0, "")],
    );

    // Test using reverse lanes. The reverse lane should be active & the rest
    // invalid
    let result = route(&map, &["E", "D"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KUturnLeft, M::KDestination]);
    let lanes = "[ *reverse* ACTIVE | left | through | right ]";
    validate_turn_lanes(
        &result,
        &[(4, lanes), (4, lanes), (0, ""), (0, ""), (0, "")],
    );
}

#[test]
fn standalone_turn_lanes_internals_turn_channels() {
    let gridsize_metres = 10.0;

    let ascii_map = r"
              E D
              | |
              | |
              | |
              | |
         L----F-C-----K
              | |
         I----G-B--N--J
              | | /
              | |/
              | M
              | |
              H A
    ";

    let blp = "Broken Land Parkway";
    let srp = "Snowden River Parkway";
    let internal = ("internal_intersection", "true");
    let mut ways = gurka::Ways::new();
    ways.insert(
        "AM".into(),
        with(
            primary_oneway(blp),
            &[("lanes", "5"), ("turn:lanes", "through|through|right")],
        ),
    );
    ways.insert(
        "MB".into(),
        with(
            primary_oneway(blp),
            &[
                ("lanes", "5"),
                internal,
                ("turn:lanes", "left|through|through"),
            ],
        ),
    );
    ways.insert(
        "EF".into(),
        with(
            primary_oneway(blp),
            &[("lanes", "4"), ("turn:lanes", "reverse|left|through|right")],
        ),
    );
    ways.insert("BC".into(), with(primary_oneway(blp), &[internal]));
    ways.insert("CD".into(), primary_oneway(blp));
    ways.insert("FG".into(), with(primary_oneway(blp), &[internal]));
    ways.insert("GH".into(), primary_oneway(blp));
    ways.insert("IG".into(), primary_oneway("Patuxent Woods Drive"));
    ways.insert("GB".into(), with(primary_oneway(srp), &[internal]));
    ways.insert("BN".into(), with(primary_oneway(srp), &[internal]));
    ways.insert("NJ".into(), primary_oneway(srp));
    ways.insert("KC".into(), primary_oneway(srp));
    ways.insert("CF".into(), with(primary_oneway(srp), &[internal]));
    ways.insert("FL".into(), primary_oneway("Patuxent Woods Drive"));

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.1079374, 52.0887174),
    );

    let expected = [
        (3, "[ *through* ACTIVE | *through* VALID | right ]"),
        (3, "[ *left* ACTIVE | through | through ]"),
        (3, "[ *left* ACTIVE | through | through ]"),
        (0, ""),
        (0, ""),
    ];

    for (workdir, infer) in [
        ("test/data/gurka_turn_lanes_7", "false"),
        ("test/data/gurka_turn_lanes_8", "true"),
    ] {
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            workdir,
            [(
                "mjolnir.data_processing.infer_internal_intersections",
                infer,
            )],
        );

        let result = route(&map, &["A", "L"]);

        gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KLeft, M::KDestination]);
        validate_turn_lanes(&result, &expected);
    }
}

fn restriction(members: &[(&str, &str)]) -> Relation {
    Relation {
        members: members
            .iter()
            .map(|(r, role)| RelationMember::new(way_member, r, role))
            .collect(),
        tags: gurka::tags! {"type" => "restriction", "restriction" => "no_u_turn"},
    }
}

#[test]
fn standalone_turn_lanes_internals_and_restrictions() {
    let gridsize_metres = 10.0;

    let ascii_map = r"
                   E D
                   | |
                   | |
         N    P    | |
         |    |    | |
    Q----M----L----F-C----K
         |    |    | |
    R----O----I----G-B----J
                   | |
                   | |
                   | |
                   | |
                   H A
    ";

    let blp = "Broken Land Parkway";
    let pwd = "Patuxent Woods Drive";
    let srp = "Snowden River Parkway";
    let mut ways = gurka::Ways::new();
    ways.insert(
        "ABC".into(),
        with(
            primary_oneway(blp),
            &[
                ("lanes", "5"),
                ("turn:lanes", "left|left|through|right|right"),
            ],
        ),
    );
    ways.insert(
        "EF".into(),
        with(
            primary_oneway(blp),
            &[("lanes", "4"), ("turn:lanes", "reverse|left|through|right")],
        ),
    );
    for name in ["CD", "FG", "GH"] {
        ways.insert(name.into(), primary_oneway(blp));
    }
    for name in ["FL", "LM"] {
        ways.insert(
            name.into(),
            with(
                primary_oneway(pwd),
                &[("lanes", "3"), ("turn:lanes", "||right")],
            ),
        );
    }
    for name in ["MQ", "RO", "OI", "IG"] {
        ways.insert(name.into(), primary_oneway(pwd));
    }
    ways.insert("LI".into(), primary_oneway("Small Internal Street"));
    ways.insert("MO".into(), primary_oneway("Small Internal Street"));
    ways.insert("LP".into(), primary_oneway("First Street"));
    ways.insert("MN".into(), primary_oneway("Second Street"));
    for name in ["GB", "BJ", "KC", "CF"] {
        ways.insert(name.into(), primary_oneway(srp));
    }

    let relations = vec![
        restriction(&[("CF", "from"), ("GB", "to"), ("FG", "via")]),
        restriction(&[("FL", "from"), ("IG", "to"), ("LI", "via")]),
    ];

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.1079374, 52.0887174),
    );

    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/gurka_turn_lanes_9",
    );

    // Test U-turn using left-only lanes. The left-most left lane should be
    // active & rest invalid
    let result = route(&map, &["A", "H"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KUturnLeft, M::KDestination]);
    let lanes = "[ *left* ACTIVE | left | through | right | right ]";
    validate_turn_lanes(
        &result,
        &[(5, lanes), (5, lanes), (0, ""), (0, ""), (0, "")],
    );

    // Test using reverse lanes. The reverse lane should be active & the rest
    // invalid
    let result = route(&map, &["E", "D"]);
    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KUturnLeft, M::KDestination]);
    let lanes = "[ *reverse* ACTIVE | left | through | right ]";
    validate_turn_lanes(
        &result,
        &[
            (4, lanes),
            (4, lanes),
            (0, ""),
            (5, "[ left | left | *through* ACTIVE | right | right ]"),
            (0, ""),
        ],
    );

    let result = route(&map, &["K", "J"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KUturnLeft, M::KDestination]);
    validate_turn_lanes(
        &result,
        &[
            (0, ""),
            (0, ""),
            // restriction does not allow a left to be added.
            (3, "[ *through* ACTIVE | *through* VALID | right ]"),
            // no restriction allows a left to be added.
            (3, "[ *left*;through ACTIVE | through | right ]"),
            (0, ""),
            (0, ""),
            (0, ""),
            (0, ""),
            (0, ""),
        ],
    );
}

/// Verify common lane attributes:
/// - has valid & active booleans
/// - has a non-empty indications array
#[allow(clippy::assert_is_empty)] // printing an empty array adds nothing
fn verify_lane_schema(lanes: &Value) {
    for lane in lanes.as_array().unwrap() {
        assert!(lane.get("valid").is_some());
        assert!(lane["valid"].is_boolean());
        assert!(lane.get("active").is_some());
        assert!(lane["active"].is_boolean());
        assert!(lane.get("indications").is_some());
        assert!(lane["indications"].is_array());
        assert!(!lane["indications"].as_array().unwrap().is_empty());
    }
}

/// One lane's `active`, `valid`, `indications` and `valid_indication` (absent when `None`).
fn expect_lane(
    lane: &Value,
    active: bool,
    valid: bool,
    indications: &[&str],
    valid_indication: Option<&str>,
) {
    assert_eq!(lane["active"].as_bool().unwrap(), active);
    assert_eq!(lane["valid"].as_bool().unwrap(), valid);
    let actual = lane["indications"].as_array().unwrap();
    assert_eq!(actual.len(), indications.len());
    for (a, e) in actual.iter().zip(indications) {
        assert_eq!(a.as_str().unwrap(), *e);
    }
    match valid_indication {
        Some(v) => {
            assert!(lane.get("valid_indication").is_some());
            assert_eq!(lane["valid_indication"].as_str().unwrap(), v);
        }
        None => assert!(lane.get("valid_indication").is_none()),
    }
}

/// The osrm steps of the single route leg, after checking the route, leg and step counts.
fn osrm_steps(result: &mut proto::Api, step_count: usize) -> Vec<Value> {
    let directions = gurka::convert_to_json(result, Format::Osrm).unwrap();
    assert_eq!(directions["routes"].as_array().unwrap().len(), 1);
    assert_eq!(directions["routes"][0]["legs"].as_array().unwrap().len(), 1);
    let steps = directions["routes"][0]["legs"][0]["steps"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(steps.len(), step_count);
    steps
}

/// The `lanes` of an intersection, after checking it has `count` of them and their schema.
fn lanes_of(intersection: &Value, count: usize) -> &Value {
    assert!(intersection.get("lanes").is_some());
    assert_eq!(intersection["lanes"].as_array().unwrap().len(), count);
    verify_lane_schema(&intersection["lanes"]);
    &intersection["lanes"]
}

#[test]
fn standalone_turn_lanes_serialized_response() {
    let ascii_map = r"
        C   J
        |   |
    A---B G I
        | | |
        D-E-H
        |
        F
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "trunk", "lanes" => "3", "turn:lanes" => "left|right|right"},
        "BC" => {
            "highway" => "primary",
            "oneway" => "-1",
            "lanes" => "3",
            "turn:lanes:backward" => "reverse;left|left;through|through",
        },
        "BD" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "3",
            // TODO add reverse;left and show its not handled
            "turn:lanes:forward" => "reverse;left|left;through|through",
        },
        "DE" => {"highway" => "primary", "oneway" => "yes"},
        "EG" => {"highway" => "primary", "oneway" => "yes"},
        "DF" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "2",
            "turn:lanes" => "through|through",
        },
        "JI" => {
            "highway" => "trunk",
            "oneway" => "yes",
            "lanes" => "2",
            "turn:lanes:forward" => "|reverse;right",
        },
        "IH" => {
            "highway" => "trunk",
            "oneway" => "yes",
            "lanes" => "2",
            "turn:lanes:forward" => "|reverse;right",
        },
        "EH" => {"highway" => "primary", "oneway" => "-1"},
    };

    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_10",
    );

    {
        // A->E : Both right lanes should be valid and left-most right lane should
        // be active. For following step, both left lanes should be valid and the
        // left-most left lane should be active.
        let mut result = route(&map, &["A", "E"]);
        let steps = osrm_steps(&mut result, 4);

        {
            // Validate lane object of second step
            let lanes = lanes_of(&steps[1]["intersections"][0], 3);
            // lane 0 - active: false, valid: false
            expect_lane(&lanes[0], false, false, &["left"], None);
            // lane 1 - active: true, valid: true, active_ind: right
            expect_lane(&lanes[1], true, true, &["right"], Some("right"));
            // lane 2 - active: false, valid: true, active_ind: right
            expect_lane(&lanes[2], false, true, &["right"], Some("right"));
        }

        {
            // Validate lane object of third step
            let lanes = lanes_of(&steps[2]["intersections"][0], 3);
            // lane 0 - active: true, valid: true
            // TODO: Note that the order of the indications array is reverse, ["left", "uturn"]
            // when it should be ["uturn", "left"]. This is due to not knowing whether a uturn
            // is a left or right uturn in serialization.
            expect_lane(&lanes[0], true, true, &["left", "uturn"], Some("left"));
            // lane 1 - active: true, valid: true, active_ind: left
            expect_lane(&lanes[1], false, true, &["left", "straight"], Some("left"));
            // lane 2 - active: false, valid: false
            expect_lane(&lanes[2], false, false, &["straight"], None);
        }
    }

    {
        // C->G: test that left uturn gets activated
        let mut result = route(&map, &["C", "G"]);
        let steps = osrm_steps(&mut result, 3);

        // Validate second lane object of first step, then first lane object of second step
        for intersection in [&steps[0]["intersections"][1], &steps[1]["intersections"][0]] {
            let lanes = lanes_of(intersection, 3);
            // lane 0 - active: true, valid: true, active_ind: uturn
            // TODO: Note that the order of the indications array is reverse, ["left", "uturn"]
            // when it should be ["uturn", "left"]. This is due to not knowing whether a uturn
            // is a left or right uturn in serialization.
            expect_lane(&lanes[0], true, true, &["left", "uturn"], Some("uturn"));
            // lane 1 - active: false, valid: false
            expect_lane(&lanes[1], false, false, &["left", "straight"], None);
            // lane 2 - active: false, valid: false
            expect_lane(&lanes[2], false, false, &["straight"], None);
        }
    }

    {
        // J->G: test that right uturn gets activated
        let mut result = route(&map, &["J", "G"]);
        let steps = osrm_steps(&mut result, 3);

        // Validate second intersection of first step, then first intersection of second step
        for intersection in [&steps[0]["intersections"][1], &steps[1]["intersections"][0]] {
            let lanes = lanes_of(intersection, 2);
            // lane 0 - active: false, valid: false
            expect_lane(&lanes[0], false, false, &["straight"], None);

            // lane 1 - active: true, valid: true, active_ind: uturn
            expect_lane(&lanes[1], true, true, &["right", "uturn"], Some("uturn"));
        }
    }
}

fn forks_ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "name" => "Frankfurter Ring",
            "oneway" => "yes",
            "lanes" => "3",
            "turn:lanes" => "left|through|through;right",
        },
        "BG" => {"highway" => "tertiary", "name" => "Knorrstraße"},
        "BH" => {"highway" => "tertiary", "name" => "Knorrstraße"},
        "BC" => {
            "highway" => "primary",
            "name" => "Frankfurter Ring",
            "oneway" => "yes",
            "lanes" => "3",
            "turn:lanes" => "left|through|through;right",
        },
        "CI" => {"highway" => "tertiary", "name" => "Am Nordring"},
        "CJ" => {"highway" => "tertiary", "name" => "Am Nordring"},
        "CD" => {
            "highway" => "primary",
            "name" => "Frankfurter Ring",
            "oneway" => "yes",
            "lanes" => "2",
            "turn:lanes" => "through|slight_right",
        },
        "DE" => {"highway" => "primary", "name" => "Frankfurter Ring", "oneway" => "yes", "lanes" => "1"},
        "DF" => {"highway" => "primary", "name" => "Frankfurter Ring", "oneway" => "yes", "lanes" => "2"},
    }
}

const FORKS_MAP: &str = "
        H   J
        |   |          E
    A---B---C---D<
        |   |          F
        G   I
  ";

#[test]
fn standalone_turn_lanes_forks() {
    let gridsize_metres = 500.0;

    let layout = map_to_coordinates(
        FORKS_MAP,
        gridsize_metres,
        PointLL::new(5.1079374, 52.0887174),
    );

    let map = buildtiles(
        &layout,
        &forks_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_11",
    );

    // Keep left
    let result = route(&map, &["A", "E"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KStayLeft, M::KDestination]);

    let lanes = "[ left | *through* ACTIVE | *through*;right ACTIVE ]";
    validate_turn_lanes(
        &result,
        &[
            (3, lanes),
            (3, lanes),
            (2, "[ *through* ACTIVE | slight_right ]"),
            (0, ""),
        ],
    );

    // Keep right
    let result = route(&map, &["A", "F"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KStayRight, M::KDestination]);

    validate_turn_lanes(
        &result,
        &[
            (3, lanes),
            (3, lanes),
            (2, "[ through | *slight_right* ACTIVE ]"),
            (0, ""),
        ],
    );
}

#[test]
fn standalone_short_turn_lanes_forks() {
    let gridsize_metres = 20.0;

    let layout = map_to_coordinates(
        FORKS_MAP,
        gridsize_metres,
        PointLL::new(5.1079374, 52.0887174),
    );

    let map = buildtiles(
        &layout,
        &forks_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turn_lanes_12",
    );

    // Keep left
    let result = route(&map, &["A", "E"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KStayLeft, M::KDestination]);

    let lanes = "[ left | *through* ACTIVE | *through*;right VALID ]";
    validate_turn_lanes(
        &result,
        &[
            (3, lanes),
            (3, lanes),
            (2, "[ *through* ACTIVE | slight_right ]"),
            (0, ""),
        ],
    );

    // Keep right
    let result = route(&map, &["A", "F"]);

    gurka::assert::raw::expect_maneuvers(&result, &[M::KStart, M::KStayRight, M::KDestination]);

    let lanes = "[ left | *through* VALID | *through*;right ACTIVE ]";
    validate_turn_lanes(
        &result,
        &[
            (3, lanes),
            (3, lanes),
            (2, "[ through | *slight_right* ACTIVE ]"),
            (0, ""),
        ],
    );
}
