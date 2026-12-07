//! Port of `test/gurka/test_osrm_serializer.cc`.
#![allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::assert_is_empty
)]

use std::sync::OnceLock;

use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles, buildtiles_with, convert_to_json,
    do_action, do_action_waypoints, node_member, way_member,
};
use midgard::pointll::PointLL;
use proto::options::{Action, Format};
use serde_json::Value;

const NO_OPTIONS: [(&str, &str); 0] = [];
const NO_ADMIN_DB: [(&str, &str); 1] = [("mjolnir.data_processing.use_admin_db", "false")];

fn route(map: &Map, waypoints: &[&str], costing: &str, options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

fn osrm(result: &mut proto::Api) -> Value {
    convert_to_json(result, Format::Osrm).expect("osrm json")
}

fn steps(json: &Value) -> &Vec<Value> {
    json["routes"][0]["legs"][0]["steps"]
        .as_array()
        .expect("steps")
}

fn intersections(step: &Value) -> &Vec<Value> {
    step["intersections"].as_array().expect("intersections")
}

fn bearings_len(intersection: &Value) -> usize {
    intersection["bearings"].as_array().expect("bearings").len()
}

fn has(v: &Value, key: &str) -> bool {
    v.get(key).is_some()
}

fn int(v: &Value) -> i64 {
    v.as_i64().expect("int")
}

fn float(v: &Value) -> f32 {
    v.as_f64().expect("number") as f32
}

fn string(v: &Value) -> &str {
    v.as_str().expect("string")
}

fn len(v: &Value) -> usize {
    v.as_array().expect("array").len()
}

/// The `std::format` route request of two nodes with `extra` members appended.
fn json_request(map: &Map, from: &str, to: &str, extra: &str) -> Value {
    let (f, t) = (map.nodes[from], map.nodes[to]);
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"auto",{extra}}}"#,
        f.lat(),
        f.lng(),
        t.lat(),
        t.lng()
    );
    let mut result = do_action(Action::Route, map, &request, None, None);
    osrm(&mut result)
}

/// Every intersection of every step has the next count of `expected_headings` bearings.
fn expect_heading_counts(json: &Value, expected_headings: &[usize]) {
    let mut index = 0;
    for step in steps(json) {
        for intersection in intersections(step) {
            assert_eq!(expected_headings[index], bearings_len(intersection));
            index += 1;
        }
    }
}

/// Every intersection of step `i` has `expected_headings[i]` bearings.
fn expect_step_heading_counts(json: &Value, expected_headings: &[usize]) {
    for (i, step) in steps(json).iter().enumerate() {
        for intersection in intersections(step) {
            assert_eq!(expected_headings[i], bearings_len(intersection));
        }
    }
}

const NYC: (f64, f64) = (40.735_116_2, -73.985_719);

fn nyc() -> PointLL {
    PointLL::new(NYC.0, NYC.1)
}

#[test]
fn standalone_osrm_serializer_shape() {
    let ascii_map = r"
    B---C---D
    |
    A
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 10.0, nyc());
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_shape",
    );

    // Test that full shape is returned by default
    let mut result = route(&map, &["A", "D"], "auto", &[("/shape_format", "geojson")]);
    let json = osrm(&mut result);
    assert_eq!(len(&json["routes"][0]["geometry"]["coordinates"]), 4);

    // Test that shape is simplified (should simplify out C but not B)
    let mut result = route(
        &map,
        &["A", "D"],
        "auto",
        &[("/generalize", "0"), ("/shape_format", "geojson")],
    );
    let json = osrm(&mut result);
    assert_eq!(len(&json["routes"][0]["geometry"]["coordinates"]), 3);
}

#[test]
fn standalone_heading_number_turn_left() {
    let ascii_map = r"
    B---D
    |
    A
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BD" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 100.0, nyc());
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_turnleft_heading",
    );

    // Test that full shape is returned by default
    let mut result = route(
        &map,
        &["A", "D"],
        "pedestrian",
        &[("/shape_format", "geojson")],
    );
    let json = osrm(&mut result);
    let expected_headings = [1, 2, 1];
    for (i, step) in steps(&json).iter().enumerate() {
        assert_eq!(
            expected_headings[i],
            bearings_len(&step["intersections"][0])
        );
    }
}

#[test]
fn standalone_heading_number_t_route() {
    let ascii_map = r"
    C----B---F
         |
         A
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BF" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 100.0, nyc());
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_troute_heading",
    );

    let mut result = route(&map, &["A", "F"], "pedestrian", &NO_OPTIONS);
    let json = osrm(&mut result);
    expect_step_heading_counts(&json, &[1, 3, 1]);
}

#[test]
fn standalone_heading_number_fork_route() {
    let ascii_map = r"A---B----------C-----D
                                          \        /
                                           E------F";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "primary"},
        "BE" => {"highway" => "primary"},
        "FC" => {"highway" => "primary"},
        "EF" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_forkroad_heading",
    );
    let mut result = route(&map, &["A", "D"], "pedestrian", &NO_OPTIONS);
    let json = osrm(&mut result);
    expect_step_heading_counts(&json, &[1, 3, 3, 1]);
}

#[test]
fn standalone_heading_number_cross_road() {
    let ascii_map = r"
         E
         |
    C----B---F
         |
         A
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BF" => {"highway" => "primary"},
        "BE" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 100.0, nyc());
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_crossroad_heading",
    );

    let mut result = route(&map, &["A", "F"], "pedestrian", &NO_OPTIONS);
    let json = osrm(&mut result);
    expect_step_heading_counts(&json, &[1, 4, 1]);
}

const TWO_CROSS_ROAD: &str = r"
         E   I
         |   |
    C----B---F----G
         |   |
         A   D
  ";

fn two_cross_road_ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {"highway" => "secondary"}, "BE" => {"highway" => "secondary"},
        "BC" => {"highway" => "primary"},   "BF" => {"highway" => "primary"},
        "FG" => {"highway" => "primary"},   "FI" => {"highway" => "service"},
        "FD" => {"highway" => "service"},
    }
}

#[test]
fn standalone_heading_number2_cross_road_pedestrian() {
    let layout = map_to_coordinates(TWO_CROSS_ROAD, 100.0, nyc());
    let map = buildtiles(
        &layout,
        &two_cross_road_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_2crossroad_heading_pedestrian",
    );

    let expected_headings = [1, 4, 4, 1];
    let mut result = route(&map, &["C", "G"], "pedestrian", &NO_OPTIONS);
    let json = osrm(&mut result);
    expect_heading_counts(&json, &expected_headings);

    let mut result = route(&map, &["A", "G"], "pedestrian", &NO_OPTIONS);
    let json = osrm(&mut result);
    expect_heading_counts(&json, &expected_headings);
}

#[test]
fn standalone_heading_number2_cross_road_auto() {
    let layout = map_to_coordinates(TWO_CROSS_ROAD, 100.0, nyc());
    let map = buildtiles(
        &layout,
        &two_cross_road_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/osrm_serializer_route_2crossroad_heading_auto",
    );

    // Expected number of headings at each intersection of a step.
    let expected_headings = [1, 4, 4, 1];
    // route C-G
    {
        let mut result = route(&map, &["C", "G"], "auto", &NO_OPTIONS);
        let json = osrm(&mut result);
        let mut index = 0;

        let out_indexes = [0, 1, 1]; // `out` field expected values
        let mut out_cnt = 0;
        let in_indexes = [3, 3, 0]; // `in` field expected values
        let mut in_cnt = 0;
        for (s, step) in steps(&json).iter().enumerate() {
            for (i, intersection) in intersections(step).iter().enumerate() {
                // Validate `out` edge indexes and headings.
                if has(intersection, "out") {
                    let out_index = int(&intersection["out"]);
                    assert_eq!(
                        out_index, out_indexes[out_cnt],
                        "FAILED at step {s}, intersection {i}"
                    );
                    out_cnt += 1;

                    if has(intersection, "bearing") {
                        // All bearings have the same direction which is 90
                        assert_eq!(int(&intersection["bearing"][out_index as usize]), 90);
                    }
                }

                // Validate `in` edge indexes and headings.
                if has(intersection, "in") {
                    let in_index = int(&intersection["in"]);
                    assert_eq!(
                        in_index, in_indexes[in_cnt],
                        "FAILED at step {s}, intersection {i}"
                    );
                    in_cnt += 1;

                    if has(intersection, "bearings") {
                        // All bearings have the same direction which is 270
                        assert_eq!(int(&intersection["bearings"][in_index as usize]), 270);
                    }
                }

                assert_eq!(expected_headings[index], bearings_len(intersection));
                index += 1;
            }
        }
    }

    // route A-G
    {
        let mut result = route(&map, &["A", "G"], "auto", &NO_OPTIONS);
        let json = osrm(&mut result);
        let mut index = 0;

        // Expected `out` edge indexes.
        let out_indexes = [0, 1, 1];
        let mut out_cnt = 0;

        // Expected `in` edge indexes.
        let in_indexes = [2, 3, 0];
        let mut in_cnt = 0;

        for (step, step_v) in steps(&json).iter().enumerate() {
            for (intersection, isec) in intersections(step_v).iter().enumerate() {
                let at = format!("FAILED at step {step}, intersection {intersection}");
                // Validate `out` edge indexes and headings.
                if has(isec, "out") {
                    let out_index = int(&isec["out"]);
                    assert_eq!(out_index, out_indexes[out_cnt], "{at}");
                    out_cnt += 1;

                    if has(isec, "bearings") {
                        let bearing = int(&isec["bearings"][out_index as usize]);
                        if step == 0 {
                            assert_eq!(bearing, 0, "{at}");
                        } else if step == 1 {
                            // All bearings have the same angle, 90.
                            assert_eq!(bearing, 90, "{at}");
                        } else {
                            // step 3
                            // All bearings have the same angle, 270.
                            assert_eq!(bearing, 270, "{at}");
                        }
                    }
                }

                // Validate `in` edge indexes and headings.
                if has(isec, "in") {
                    let in_index = int(&isec["in"]);
                    assert_eq!(in_index, in_indexes[in_cnt], "{at}");
                    in_cnt += 1;

                    if has(isec, "bearings") {
                        let bearing = int(&isec["bearings"][in_index as usize]);
                        if step == 0 {
                            // All bearings have the same angle, 0.
                            assert_eq!(bearing, 0, "{at}");
                        } else if step == 1 {
                            if intersection == 0 {
                                // All bearings have the same angle, 180.
                                assert_eq!(bearing, 180, "{at}");
                            } else {
                                // All bearings have the same angle, 270.
                                assert_eq!(bearing, 270, "{at}");
                            }
                        } else {
                            // step 3
                            // All bearings have the same angle, 270.
                            assert_eq!(bearing, 270, "{at}");
                        }
                    }
                }

                assert_eq!(expected_headings[index], bearings_len(isec));
                index += 1;
            }
        }
    }
}

#[test]
fn standalone_heading_number_auto_route() {
    let ascii_map = r"
         I                    L
         |                   /
         |                  /
   E-----F-----------------G-----K
         |                /
         |               /
         |              /
    A----B-------------C
    |    |
    J    D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},       "BC" => {"highway" => "primary"},
        "EF" => {"highway" => "secondary"},     "FG" => {"highway" => "secondary"},
        "GK" => {"highway" => "secondary"},     "JA" => {"highway" => "secondary"},
        "DB" => {"highway" => "secondary"},     "BF" => {"highway" => "secondary"},
        "FI" => {"highway" => "secondary"},     "CG" => {"highway" => "motorway_link"},
        "GL" => {"highway" => "motorway_link"},
    };

    let relations: Relations = vec![
        Relation {
            members: vec![
                RelationMember::new(way_member, "AB", "from"),
                RelationMember::new(way_member, "BC", "to"),
                RelationMember::new(node_member, "C", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "only_straight_on"},
        },
        Relation {
            members: vec![
                RelationMember::new(way_member, "CG", "from"),
                RelationMember::new(way_member, "GK", "to"),
                RelationMember::new(node_member, "G", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "only_right_turn"},
        },
    ];

    let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(0.0, 0.0));
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/osrm_serializer_auto_route",
    );

    // route J-A-C-G-K
    let mut result = route(&map, &["J", "K"], "auto", &NO_OPTIONS);

    gurka::assert::osrm::expect_steps(&mut result, &["JA", "AB", "CG", "GK"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["JA", "AB", "BC", "CG", "GK"], "");

    let json = osrm(&mut result);

    // 5 steps/maneuvers expected for route `J-A-C-G-K`.
    assert_eq!(steps(&json).len(), 5);

    // Validate number of bearings at each intersection of each step.
    expect_heading_counts(&json, &[1, 2, 4, 2, 4, 1]);

    // Expected `out` edge indexes.
    let out_indexes = [0, 0, 1, 0, 1];
    // Expected `in` edge indexes.
    // No `in` for the 1st step
    let in_indexes = [-1, 1, 3, 1, 2, 0];

    // Expected `out` edge heading.
    let out_headings = [360, 90, 90, 45, 90];

    // Expected `in` edge heading.
    // No `in` for the 1st step
    let in_headings = [-1, 180, 270, 270, 225, 270];
    let mut index = 0;

    // Validating `in` and `out` edge indexes and bearings at each intersection of each step.
    for (step, step_v) in steps(&json).iter().enumerate() {
        for (intersection, isec) in intersections(step_v).iter().enumerate() {
            let at = format!("FAILED at step {step}, intersection {intersection}");
            if step == 0 {
                assert!(!has(isec, "in"), "{at}");
                assert!(has(isec, "out"));

                let out_index = int(&isec["out"]);
                assert_eq!(out_index, out_indexes[index], "{at}");

                assert!(has(isec, "bearings"));

                let out_heading = int(&isec["bearings"][out_index as usize]);
                assert_eq!(out_heading, out_headings[index], "{at}");
                index += 1;
            } else if step < 4 {
                assert!(has(isec, "out"));

                let out_index = int(&isec["out"]);
                assert_eq!(out_index, out_indexes[index], "{at}");

                assert!(has(isec, "bearings"));

                let out_heading = int(&isec["bearings"][out_index as usize]);
                assert_eq!(out_heading, out_headings[index], "{at}");

                assert!(has(isec, "in"));

                let in_index = int(&isec["in"]);
                assert_eq!(in_index, in_indexes[index], "{at}");

                let in_heading = int(&isec["bearings"][in_index as usize]);
                assert_eq!(in_heading, in_headings[index], "{at}");
                index += 1;
            } else {
                assert!(has(isec, "in"));
                assert!(!has(isec, "out"));

                let in_index = int(&isec["in"]);
                assert_eq!(in_index, in_indexes[index], "{at}");

                assert!(has(isec, "bearings"));

                let in_heading = int(&isec["bearings"][in_index as usize]);
                assert_eq!(in_heading, in_headings[index], "{at}");
                index += 1;
            }
        }
    }
}

fn voice_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 50.0;

        let ascii_map = r"
             X   Y
              \  |           --M--N
               \ |  __ -- ¯¯
    A----------BCD<
                 |  ¯¯ -- __
                 |           --E--F
                 Z
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "maxspeed" => "80", "name" => "10th Avenue SE"},
            "BC" => {"highway" => "primary", "maxspeed" => "50", "name" => "10th Avenue SE"},
            "CD" => {"highway" => "primary", "maxspeed" => "30", "name" => "10th Avenue SE"},
            "CX" => {"highway" => "primary", "maxspeed" => "30", "name" => "Sidestreet"},
            "DMN" => {"highway" => "primary", "maxspeed" => "30", "name" => "Heinrich Street"},
            "DEF" => {"highway" => "primary", "maxspeed" => "30", "name" => "Alfred Street"},
            "YDZ" => {"highway" => "primary", "name" => "Market Street", "oneway" => "yes"},
        };

        let layout = map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(0.0, 0.0));
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/osrm_serializer_voice",
            NO_ADMIN_DB,
        )
    })
}

fn voice_request(from: &str, to: &str, language: &str) -> Value {
    json_request(
        voice_map(),
        from,
        to,
        &format!(r#""voice_instructions":true,"language":"{language}""#),
    )
}

#[test]
fn voice_instructions_voice_instructions_present() {
    let json = voice_request("A", "F", "en-US");
    let steps = steps(&json);
    assert!(!steps.is_empty());
    // Validate that each step (except the last one) has voiceInstructions with announcement,
    // ssmlAnnouncement and distanceAlongGeometry
    for step in &steps[..steps.len() - 1] {
        assert!(has(step, "voiceInstructions"));
        assert!(step["voiceInstructions"].is_array());

        assert!(!step["voiceInstructions"].as_array().unwrap().is_empty());
        for instr in step["voiceInstructions"].as_array().unwrap() {
            assert!(has(instr, "announcement"));
            assert!(has(instr, "ssmlAnnouncement"));
            assert!(has(instr, "distanceAlongGeometry"));
        }
    }

    // Validate the last step as empty voiceInstructions
    let last = &steps[steps.len() - 1];
    assert!(has(last, "voiceInstructions"));
    assert!(last["voiceInstructions"].is_array());
    assert_eq!(len(&last["voiceInstructions"]), 0);
}

// depart_instruction
//
// 13 grids * 50m/grid = 650m
// => distanceAlongGeometry = 650m
//
// verbal_transition_alert_instruction
//
// The idea is that the instructions come a fixed amount of seconds before the maneuver takes place.
// For whatever reasons, a distance in meters from the end of the maneuver needs to be provided
// though. When different speeds are used on the road, they all need to be taken into account.
//
// CD: 50m / 30km/h = 50m * 3,600s / 30,000m = 50m * 0.12s/m = 6s
// BC: 50m / 50km/h = 50m * 3,600s / 50,000m = 50m * 0.072s/m = 3.6s
// SECONDS_BEFORE_VERBAL_TRANSITION_ALERT_INSTRUCTION = 35s
// AB: 35s - 6s - 3.6s = 25.4s
//     25.4s * 80 km/h = 25.4s * 80,000m / 3600s ~= 564m
// => distanceAlongGeometry = 564,45m + 50m + 50m = 664m
// => larger then depart_instruction/the maneuver -> won't be played
//
// verbal_pre_transition_instruction
//
// SECONDS_BEFORE_VERBAL_PRE_TRANSITION_INSTRUCTION = 10s
// AB: 10s - 6s - 3.6s = 0.4s
//     0.4s * 80 km/h = 0.4s * 80,000m / 3600s ~= 9m
// => distanceAlongGeometry = 9m + 50m + 50m = 109m
#[test]
fn voice_instructions_distance_along_geometry_voice_instructions() {
    let json = voice_request("A", "D", "en-US");
    let steps = steps(&json);

    let depart_instruction = &steps[0]["voiceInstructions"][0];
    assert_eq!(
        string(&depart_instruction["announcement"]),
        "Drive east on 10th Avenue SE. Then, in 700 meters, You will arrive at your destination."
    );
    assert_eq!(float(&depart_instruction["distanceAlongGeometry"]), 650.0);
    let verbal_pre_transition_instruction = &steps[0]["voiceInstructions"][1];
    assert_eq!(
        string(&verbal_pre_transition_instruction["announcement"]),
        "You have arrived at your destination."
    );
    assert_eq!(
        float(&verbal_pre_transition_instruction["distanceAlongGeometry"]).round(),
        109.0
    );
}

#[test]
fn voice_instructions_short_depart_voice_instructions() {
    let json = voice_request("C", "F", "en-US");
    let steps = steps(&json);

    assert_eq!(len(&steps[0]["voiceInstructions"]), 2);

    let depart_instruction = &steps[0]["voiceInstructions"][0];
    assert_eq!(
        string(&depart_instruction["announcement"]),
        "Drive east on 10th Avenue SE. Then Bear right onto Alfred Street."
    );
    assert_eq!(float(&depart_instruction["distanceAlongGeometry"]), 50.0);
    let verbal_transition_alert_instruction = &steps[0]["voiceInstructions"][1];
    assert_eq!(
        string(&verbal_transition_alert_instruction["announcement"]),
        "Bear right onto Alfred Street."
    );
    assert_eq!(
        float(&verbal_transition_alert_instruction["distanceAlongGeometry"]),
        12.5
    );
}

#[test]
fn voice_instructions_short_intermediate_step_voice_instructions() {
    let json = voice_request("X", "Z", "en-US");
    let steps = steps(&json);

    assert_eq!(len(&steps[1]["voiceInstructions"]), 1); // just pre tansition instruction

    let verbal_pre_transition_instruction = &steps[1]["voiceInstructions"][0];
    assert_eq!(
        string(&verbal_pre_transition_instruction["announcement"]),
        "Turn right onto Market Street. Then You will arrive at your destination."
    );
    assert_eq!(
        float(&verbal_pre_transition_instruction["distanceAlongGeometry"]),
        50.0
    );
}

#[test]
fn voice_instructions_all_voice_instructions() {
    let json = voice_request("A", "F", "en-US");
    let steps = steps(&json);

    let depart_instruction = &steps[0]["voiceInstructions"][0];
    assert_eq!(
        string(&depart_instruction["announcement"]),
        "Drive east on 10th Avenue SE. Then Bear right onto Alfred Street."
    );
    assert_eq!(float(&depart_instruction["distanceAlongGeometry"]), 650.0);

    let bear_right_instruction = &steps[0]["voiceInstructions"][1];
    assert_eq!(
        string(&bear_right_instruction["announcement"]),
        "Bear right onto Alfred Street."
    );
    assert_eq!(
        float(&bear_right_instruction["distanceAlongGeometry"]).round(),
        109.0
    );

    let continue_instruction = &steps[1]["voiceInstructions"][0];
    assert_eq!(
        string(&continue_instruction["announcement"]),
        "Continue for 900 meters."
    );
    assert_eq!(float(&continue_instruction["distanceAlongGeometry"]), 847.0);

    let arrive_instruction = &steps[1]["voiceInstructions"][1];
    assert_eq!(
        string(&arrive_instruction["announcement"]),
        "In 300 meters, You will arrive at your destination."
    );
    // ~= 291.6
    assert!(float(&arrive_instruction["distanceAlongGeometry"]) > 291.0);
    assert!(float(&arrive_instruction["distanceAlongGeometry"]) < 292.0);

    let final_arrive_instruction = &steps[1]["voiceInstructions"][2];
    assert_eq!(
        string(&final_arrive_instruction["announcement"]),
        "You have arrived at your destination."
    );
    // ~= 83.3
    assert!(float(&final_arrive_instruction["distanceAlongGeometry"]) > 83.0);
    assert!(float(&final_arrive_instruction["distanceAlongGeometry"]) < 84.0);

    assert_eq!(len(&steps[2]["voiceInstructions"]), 0);
}

#[test]
fn voice_instructions_default_voice_locale_present() {
    let json = voice_request("A", "F", "en-US");
    // Validate that each route has the default voiceLocale
    for route in json["routes"].as_array().unwrap() {
        assert!(has(route, "voiceLocale"));
        assert_eq!(string(&route["voiceLocale"]), "en-US");
    }
}

#[test]
fn voice_instructions_voice_locale_present() {
    let json = voice_request("A", "F", "de-DE");
    // Validate that each route has the voiceLocale from the options
    for route in json["routes"].as_array().unwrap() {
        assert!(has(route, "voiceLocale"));
        assert_eq!(string(&route["voiceLocale"]), "de-DE");
    }
}

/// Each step but the last has well formed `bannerInstructions`.
fn expect_banner_shape(step: &Value) {
    assert!(has(step, "bannerInstructions"));
    assert!(step["bannerInstructions"].is_array());
    assert!(!step["bannerInstructions"].as_array().unwrap().is_empty());
    for instr in step["bannerInstructions"].as_array().unwrap() {
        assert!(has(instr, "distanceAlongGeometry"));
        assert!(has(instr, "primary"));
        assert!(has(&instr["primary"], "type"));
        assert!(has(&instr["primary"], "text"));
        assert!(has(&instr["primary"], "components"));
        assert!(instr["primary"]["components"].is_array());
    }
}

fn expect_empty_banner(step: &Value) {
    assert!(has(step, "bannerInstructions"));
    assert!(step["bannerInstructions"].is_array());
    assert_eq!(len(&step["bannerInstructions"]), 0);
}

#[test]
fn standalone_banner_instructions() {
    let ascii_map = r"
    A-------------1-B---X
                     \
                      \-2
                        |
    Y-------------------C---D
                        Z
  ";

    let ways = gurka::ways! {
        "A1" => {"name" => "Alley Broadway", "highway" => "motorway"},
        "1B" => {
            "name" => "Alley Broadway",
            "highway" => "motorway",
            "lanes" => "2",
            "turn:lanes" => "through|through;slight_right",
        },
        "B2" => {
            "name" => "Broadway Course",
            "highway" => "motorway_link",
            "destination" => "Destiny Town",
        },
        "2C" => {
            "name" => "Broadway Course",
            "highway" => "motorway_link",
            "destination" => "Destiny Town",
            "lanes" => "2",
            "turn:lanes" => "left|right",
        },
        "CD" => {"name" => "Course Drive", "highway" => "primary", "ref" => "R2"},
        "BX" => {"highway" => "motorway"},
        "CY" => {"highway" => "primary"},
        "CZ" => {"highway" => "primary"},
    };
    let nodes = gurka::nodes! { "B" => {"highway" => "motorway_junction", "ref" => "10"} };
    let layout = map_to_coordinates(ascii_map, 50.0, PointLL::new(0.0, 0.0));
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/osrm_serializer_banner_instructions",
    );

    let json = json_request(&map, "A", "D", r#""banner_instructions":true"#);

    let steps = steps(&json);
    assert!(!steps.is_empty());

    // Validate that each step (except the last one) has bannerInstructions with primary
    for step in &steps[..steps.len() - 1] {
        expect_banner_shape(step);

        // Validate the last step has empty bannerInstructions
        expect_empty_banner(&steps[steps.len() - 1]);
    }

    // validate first step has two bannerInstruction
    // validate first step's distance of first bannerInstruction
    assert_eq!(
        float(&steps[0]["bannerInstructions"][0]["distanceAlongGeometry"]),
        800.0
    );

    // validate first step's first bannerInstructions' primary instructions
    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];
    assert_eq!(string(&primary_0["type"]), "off ramp");
    assert_eq!(string(&primary_0["modifier"]), "slight right");
    assert_eq!(string(&primary_0["text"]), "Broadway Course");
    assert_eq!(string(&primary_0["text"]), "Broadway Course");
    assert_eq!(len(&primary_0["components"]), 3);
    assert_eq!(string(&primary_0["components"][0]["type"]), "exit");
    assert_eq!(string(&primary_0["components"][0]["text"]), "Exit");
    assert_eq!(string(&primary_0["components"][1]["type"]), "exit-number");
    assert_eq!(string(&primary_0["components"][1]["text"]), "10");
    assert_eq!(string(&primary_0["components"][2]["type"]), "text");
    assert_eq!(
        string(&primary_0["components"][2]["text"]),
        "Broadway Course"
    );

    // validate the first step's secondary instructions
    assert!(has(&steps[0]["bannerInstructions"][0], "secondary"));
    assert!(has(&steps[0]["bannerInstructions"][0]["secondary"], "text"));
    assert!(has(&steps[0]["bannerInstructions"][1], "secondary"));
    assert!(has(&steps[0]["bannerInstructions"][1]["secondary"], "text"));
    let secondary_0 = &steps[0]["bannerInstructions"][0]["secondary"];
    assert!(has(secondary_0, "text"));
    assert_eq!(string(&secondary_0["text"]), "Destiny Town");
    assert!(has(secondary_0, "components"));
    assert!(secondary_0["components"].is_array());
    assert_eq!(len(&secondary_0["components"]), 1);
    assert!(secondary_0["components"][0].is_object());
    assert_eq!(string(&secondary_0["components"][0]["type"]), "text");
    assert_eq!(
        string(&secondary_0["components"][0]["text"]),
        "Destiny Town"
    );

    // validate the first step's second bannerInstructions' sub instructions
    assert!(!has(&steps[0]["bannerInstructions"][0], "sub"));
    assert!(has(&steps[0]["bannerInstructions"][1], "sub"));
    assert!(has(&steps[0]["bannerInstructions"][1], "primary"));
    assert!(has(&steps[0]["bannerInstructions"][1], "secondary"));
    assert_eq!(
        float(&steps[0]["bannerInstructions"][1]["distanceAlongGeometry"]),
        400.0
    );
    let sub_0 = &steps[0]["bannerInstructions"][1]["sub"];
    assert!(has(sub_0, "components"));
    assert!(sub_0["components"].is_array());
    assert_eq!(len(&sub_0["components"]), 2);
    for component in sub_0["components"].as_array().unwrap() {
        assert_eq!(string(&component["type"]), "lane");
        assert!(component["directions"].is_array());
    }
    assert_eq!(string(&sub_0["components"][0]["directions"][0]), "straight");
    assert_eq!(sub_0["components"][0]["active"].as_bool(), Some(false));
    assert_eq!(string(&sub_0["components"][1]["directions"][0]), "straight");
    assert_eq!(
        string(&sub_0["components"][1]["directions"][1]),
        "slight right"
    );
    assert_eq!(
        string(&sub_0["components"][1]["active_direction"]),
        "slight right"
    );
    assert_eq!(sub_0["components"][1]["active"].as_bool(), Some(true));

    // validate second step's primary instructions
    assert_eq!(len(&steps[1]["bannerInstructions"]), 1);
    assert!(float(&steps[1]["bannerInstructions"][0]["distanceAlongGeometry"]) > 310.0);
    assert!(float(&steps[1]["bannerInstructions"][0]["distanceAlongGeometry"]) < 340.0);
    let primary_1 = &steps[1]["bannerInstructions"][0]["primary"];
    assert_eq!(string(&primary_1["type"]), "turn");
    assert_eq!(string(&primary_1["modifier"]), "left");
    assert_eq!(string(&primary_1["text"]), "Course Drive");
    assert!(has(primary_1, "components"));
    assert!(primary_1["components"].is_array());
    assert_eq!(len(&primary_1["components"]), 3);
    assert!(primary_1["components"][0].is_object());
    assert_eq!(string(&primary_1["components"][0]["type"]), "text");
    assert_eq!(string(&primary_1["components"][0]["text"]), "Course Drive");
    assert_eq!(string(&primary_1["components"][1]["type"]), "delimiter");
    assert_eq!(string(&primary_1["components"][1]["text"]), "/");
    assert_eq!(string(&primary_1["components"][2]["type"]), "text");
    assert_eq!(string(&primary_1["components"][2]["text"]), "R2");

    // validate the second step's second bannerInstructions' sub instructions
    assert!(has(&steps[1]["bannerInstructions"][0], "sub"));
    let sub_1 = &steps[1]["bannerInstructions"][0]["sub"];
    assert!(has(sub_1, "components"));
    assert!(sub_1["components"].is_array());
    assert_eq!(len(&sub_1["components"]), 2);
    for component in sub_1["components"].as_array().unwrap() {
        assert_eq!(string(&component["type"]), "lane");
        assert!(component["directions"].is_array());
    }
    assert_eq!(string(&sub_1["components"][0]["directions"][0]), "left");
    assert_eq!(sub_1["components"][0]["active"].as_bool(), Some(true));
    assert_eq!(string(&sub_1["components"][0]["active_direction"]), "left");
    assert_eq!(string(&sub_1["components"][1]["directions"][0]), "right");
    assert_eq!(sub_1["components"][1]["active"].as_bool(), Some(false));

    // validate third step's primary instructions
    let primary_2 = &steps[2]["bannerInstructions"][0]["primary"];
    assert_eq!(string(&primary_2["type"]), "arrive");
    assert_eq!(
        string(&primary_2["text"]),
        "You have arrived at your destination."
    );
}

#[test]
fn standalone_banner_instructions_roundabout() {
    let ascii_map = r"
           B
          3|
         J-I-H
        /K   |
    A---1D   |
         |   |
         E-F-G
          \2
           L
  ";

    let ways = gurka::ways! {
        "A1D" => {"name" => "Road Name", "highway" => "primary", "oneway" => "yes"},
        "DEFGHIJKD" => {"name" => "Small Roundabout", "highway" => "primary", "junction" => "roundabout"},
        "B3J" => {"name" => "Other", "highway" => "primary", "oneway" => "yes"},
        "IB" => {"name" => "Other", "highway" => "primary", "oneway" => "yes"},
        "L2F" => {"name" => "Other", "highway" => "primary", "oneway" => "yes"},
        "EL" => {"name" => "Other", "highway" => "primary", "oneway" => "yes"},
    };
    let nodes = gurka::nodes! {
        "1" => {"highway" => "give_way", "direction" => "forward"},
        "2" => {"highway" => "give_way", "direction" => "forward"},
        "3" => {"highway" => "give_way", "direction" => "forward"},
    };
    let layout = map_to_coordinates(ascii_map, 20.0, PointLL::new(0.0, 0.0));

    let map = buildtiles_with(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/osrm_serializer_banner_instructions_roundabout",
        NO_ADMIN_DB,
    );

    let json = json_request(&map, "A", "B", r#""banner_instructions":true"#);

    let steps = steps(&json);
    assert!(!steps.is_empty());

    // Validate that each step (except the last one) has bannerInstructions with primary
    for step in &steps[..steps.len() - 1] {
        expect_banner_shape(step);
    }

    // Validate the last step has empty bannerInstructions
    expect_empty_banner(&steps[steps.len() - 1]);

    // validate first step's primary instructions
    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];
    assert_eq!(string(&primary_0["type"]), "rotary");
    assert!(has(primary_0, "degrees"));
    assert_eq!(float(&primary_0["degrees"]), 270.0);
    assert_eq!(string(&primary_0["text"]), "Other");
}

fn rotary_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                              V
                              |
                              |
                              |
                              U
                             / \
                            3   |
                            K---J
                       L---/     \---I
                    --/               \--
                   /                     \
                  M                       H
                  |                       |
            /----N                         G-2--\
      Q----R     |                         |     S------T
            \--1-A                         F----/
                  |                       |
                  B                       E
                   \                     /
                    --\               /--
                       C---\     /---D
                            Y---Z


    ";

        let ways = gurka::ways! {
            "ABCYZDEFG" => {"name" => "Grand Rotary", "highway" => "primary", "junction" => "circular"},
            "GHIJK" => {"name" => "Grand Rotary", "highway" => "primary", "junction" => "circular"},
            "KLMNA" => {"name" => "Grand Rotary", "highway" => "primary", "junction" => "circular"},

            "QR" => {"name" => "Western Road", "highway" => "primary"},
            "R1A" => {"name" => "Western Road", "highway" => "primary", "oneway" => "yes"},
            "NR" => {"name" => "Western Road", "highway" => "primary", "oneway" => "yes"},

            "TS" => {"name" => "Eastern Road", "highway" => "primary"},
            "S2G" => {"name" => "Eastern Road", "highway" => "primary", "oneway" => "yes"},
            "FS" => {"name" => "Eastern Road", "highway" => "primary", "oneway" => "yes"},

            "UV" => {"name" => "Northern Road", "highway" => "primary"},
            "U3K" => {"name" => "Northern Road", "highway" => "primary", "oneway" => "yes"},
            "JU" => {"name" => "Northern Road", "highway" => "primary", "oneway" => "yes"},
        };
        let nodes = gurka::nodes! {
            "1" => {"highway" => "give_way", "direction" => "forward"},
            "2" => {"highway" => "give_way", "direction" => "forward"},
            "3" => {"highway" => "give_way", "direction" => "forward"},
        };
        let layout = map_to_coordinates(ascii_map, 10.0, PointLL::new(13.34792, 52.51585));

        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/osrm_serializer_banner_instructions_rotary",
            NO_ADMIN_DB,
        )
    })
}

fn rotary_request(from: &str, to: &str) -> Value {
    json_request(rotary_map(), from, to, r#""banner_instructions":true"#)
}

/// A rotary banner primary of `kind` towards `text` whose degrees lie in `(lo, hi)`.
fn expect_rotary_primary(primary: &Value, kind: &str, lo: f32, hi: f32, text: &str) {
    assert_eq!(string(&primary["type"]), kind);
    assert!(has(primary, "degrees"));
    assert!(float(&primary["degrees"]) > lo);
    assert!(float(&primary["degrees"]) < hi);
    assert!(has(primary, "driving_side"));
    assert_eq!(string(&primary["driving_side"]), "right");
    assert_eq!(string(&primary["text"]), text);
}

#[test]
fn rotary_banner_instructions_rotary_west_north() {
    let json = rotary_request("Q", "V");
    let steps = steps(&json);

    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_0, "rotary", 225.0, 315.0, "Northern Road");

    let primary_1 = &steps[1]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_1, "exit rotary", 225.0, 315.0, "Northern Road");
}

#[test]
fn rotary_banner_instructions_on_rotary() {
    let json = rotary_request("A", "V");
    let steps = steps(&json);

    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];

    assert_eq!(string(&primary_0["type"]), "exit roundabout");
    assert!(has(primary_0, "degrees"));
    assert!(has(primary_0, "driving_side"));
    assert_eq!(string(&primary_0["driving_side"]), "right");
    assert_eq!(string(&primary_0["text"]), "Northern Road");
}

#[test]
fn rotary_banner_instructions_rotary_east_north() {
    let json = rotary_request("T", "V");
    let steps = steps(&json);

    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_0, "rotary", 45.0, 135.0, "Northern Road");

    let primary_1 = &steps[1]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_1, "exit rotary", 45.0, 135.0, "Northern Road");
}

#[test]
fn rotary_banner_instructions_rotary_east_west() {
    let json = rotary_request("Q", "T");
    let steps = steps(&json);

    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_0, "rotary", 135.0, 225.0, "Eastern Road");

    let primary_1 = &steps[1]["bannerInstructions"][0]["primary"];
    expect_rotary_primary(primary_1, "exit rotary", 135.0, 225.0, "Eastern Road");
}

#[test]
fn rotary_end_on_rotary() {
    // This is just a test that ending on the rotary doesn't cause a segfault :D
    let json = rotary_request("Q", "F");
    let steps = steps(&json);

    let primary_0 = &steps[0]["bannerInstructions"][0]["primary"];

    assert_eq!(string(&primary_0["type"]), "rotary");
    assert!(has(primary_0, "degrees"));
}
