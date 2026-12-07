//! Port of `test/gurka/test_conditional_restrictions.cc`.

#![allow(clippy::cast_precision_loss)]

use std::collections::HashMap;
use std::sync::OnceLock;

use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, find_edge_by_nodes};
use proto::matrix::Algorithm;
use proto::options::Action;
use valhalla::worker::Error;

const K_DATE_TIME_TYPES: [&str; 3] = ["1", "2", "3"];
const K_MOTOR_VEHICLE_COSTING_MODELS: [&str; 6] = [
    "auto",
    "bus",
    "taxi",
    "motor_scooter",
    "truck",
    "motorcycle",
];

fn tz() -> String {
    test_utils::resolve("test/data/tz.sqlite")
}

fn route(map: &Map, waypoints: &[&str], costing: &str, options: &[(&str, &str)]) -> proto::Api {
    gurka::do_action_waypoints(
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

/// `gurka::do_action(Options::route, ...)` returning what the C++ version throws.
fn try_route(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(&str, &str)],
) -> Result<proto::Api, Error> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        options.iter().copied(),
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    actor.route(&request, None, Some(&mut api)).map(|_| api)
}

/// `EXPECT_THROW` whose `what()` is "No path could be found for input".
fn expect_no_path(result: Result<proto::Api, Error>, message: &str) {
    match result {
        Ok(_) => panic!("Expected route to fail. {message}"),
        Err(e) => assert_eq!(
            e.to_string(),
            "No path could be found for input",
            "{message}"
        ),
    }
}

/// `catch (const valhalla_exception_t& err) { EXPECT_EQ(err.code, code); }`.
fn expect_error_code(result: Result<proto::Api, Error>, code: u32) {
    match result {
        Ok(_) => panic!("Expected route to fail."),
        Err(Error::Valhalla(e)) => assert_eq!(e.code, code),
        Err(e) => panic!("Expected different error code. {e}"),
    }
}

/*
 * Tests the timeAllowed and timeDenied conditional restrictions for auto, bicycle and pedestrian
 * costing. NOTE: To test restrictions, the map must contain more than 1 edge.  If you only have 1
 * edge, then it will never set the date_time info because its traversing a trivial path (see
 * https://github.com/valhalla/valhalla/blob/master/src/thor/triplegbuilder.cc#L1216)
 */
fn conditional_restrictions() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let grid_size_meters = 100.0;

        let ascii_map = r"
         A----B
         |    |
         D    C
          \  /
           E

         F----G----H----I----J----K----L
                             |    |
                             M----N

          R---S---T---U
    ";

        let condition = "(Mar 00:00-07:00;Mar 17:30-24:00;Apr 00:00-07:00;Apr 19:00-24:00;Aug 00:00-07:00;Aug 19:00-24:00)";
        let time_denied = format!("no @ {condition}");
        let yes_allowed = format!("yes @ {condition}");
        let private_allowed = format!("private @ {condition}");
        let delivery_allowed = format!("delivery @ {condition}");
        let designated_allowed = format!("designated @ {condition}");
        let destination_allowed = format!("destination @ {condition}");
        let ways = gurka::ways! {
            "AD" => {
                "highway" => "service",
                "motorcar" => "no",
                "bicycle" => "yes",
                "foot" => "yes",
                "bicycle:conditional" => yes_allowed,
                "foot:conditional" => private_allowed,
            },
            "AB" => {
                "highway" => "service",
                "motorcar:conditional" => delivery_allowed,
                "motorcycle:conditional" => delivery_allowed,
                "moped:conditional" => delivery_allowed,
                "psv:conditional" => delivery_allowed,
                "taxi:conditional" => delivery_allowed,
                "bus:conditional" => delivery_allowed,
                "hov:conditional" => delivery_allowed,
                "emergency:conditional" => delivery_allowed,
                "bicycle:conditional" => time_denied,
                "foot:conditional" => designated_allowed,
            },
            "BC" => {"highway" => "service", "motorcar:conditional" => destination_allowed},
            "CD" => {
                "highway" => "service",
                "motorcar:conditional" => yes_allowed,
                "bicycle:conditional" => time_denied,
                "foot:conditional" => private_allowed,
            },
            "DE" => {
                "highway" => "service",
                "motorcar:conditional" => delivery_allowed,
                "bicycle:conditional" => time_denied,
                "foot:conditional" => designated_allowed,
            },
            "CE" => {
                "highway" => "service",
                "motorcar:conditional" => destination_allowed,
                "bicycle:conditional" => time_denied,
                "foot:conditional" => yes_allowed,
            },

            "FG" => {"highway" => "residential"},
            "GH" => {"highway" => "residential"},
            "HI" => {"highway" => "residential", "motor_vehicle:conditional" => destination_allowed},
            "IJ" => {"highway" => "residential"},
            "JK" => {"highway" => "residential", "motor_vehicle:conditional" => destination_allowed},
            "KL" => {"highway" => "residential"},
            "JM" => {"highway" => "residential"},
            "MN" => {"highway" => "residential"},
            "NK" => {"highway" => "residential"},

            "RS" => {"highway" => "primary"},
            "ST" => {"highway" => "primary", "access:conditional" => time_denied},
            "TU" => {"highway" => "primary"},
        };

        let layout = map_to_coordinates_default(ascii_map, grid_size_meters);
        gurka::buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &gurka::Relations::new(),
            "test/data/conditional_restrictions",
            [("mjolnir.timezone", tz())],
        )
    })
}

/*************************************************************/

#[test]
fn conditional_restrictions_no_restriction_auto_no_date() {
    let map = conditional_restrictions();
    let mut result = route(map, &["A", "E"], "auto", &[]);
    gurka::assert::osrm::expect_steps(&mut result, &["AB", "BC", "CE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CE"], "");
}

#[test]
fn conditional_restrictions_no_restriction_auto() {
    let map = conditional_restrictions();
    let mut result = route(
        map,
        &["A", "E"],
        "auto",
        &[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-04-15T06:00"),
        ],
    );
    gurka::assert::osrm::expect_steps(&mut result, &["AB", "BC", "CE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CE"], "");
}

#[test]
fn conditional_restrictions_restriction_auto() {
    let map = conditional_restrictions();
    let mut result = route(
        map,
        &["A", "E"],
        "auto",
        &[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-04-02T12:00"),
        ],
    );
    gurka::assert::osrm::expect_steps(&mut result, &["AB", "BC", "CE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CE"], "");
}

#[test]
fn conditional_restrictions_no_restriction_bike_no_date() {
    let map = conditional_restrictions();
    let mut result = route(map, &["A", "E"], "bicycle", &[]);
    gurka::assert::osrm::expect_steps(&mut result, &["AD", "DE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AD", "DE"], "");
}

#[test]
fn conditional_restrictions_no_restriction_bike() {
    let map = conditional_restrictions();
    let mut result = route(
        map,
        &["A", "E"],
        "bicycle",
        &[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-04-02T12:00"),
        ],
    );
    gurka::assert::osrm::expect_steps(&mut result, &["AD", "DE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AD", "DE"], "");
}

#[test]
fn conditional_restrictions_restriction_bike() {
    let map = conditional_restrictions();
    // this tests that the expected exception is thrown and that it has the correct message
    expect_no_path(
        try_route(
            map,
            &["A", "E"],
            "bicycle",
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-04-02T20:00"),
            ],
        ),
        "",
    );
}

#[test]
fn conditional_restrictions_no_restriction_pedestrian_no_date() {
    let map = conditional_restrictions();
    let mut result = route(map, &["A", "E"], "pedestrian", &[]);
    gurka::assert::osrm::expect_steps(&mut result, &["AD", "DE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AD", "DE"], "");
}

#[test]
fn conditional_restrictions_no_restriction_pedestrian() {
    let map = conditional_restrictions();
    let mut result = route(
        map,
        &["A", "E"],
        "pedestrian",
        &[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-04-02T20:00"),
        ],
    );
    gurka::assert::osrm::expect_steps(&mut result, &["AD", "DE"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["AD", "DE"], "");
}

#[test]
fn conditional_restrictions_restriction_pedestrian() {
    let map = conditional_restrictions();
    // this tests that the expected exception is thrown and that it has the correct message
    expect_no_path(
        try_route(
            map,
            &["A", "E"],
            "pedestrian",
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-04-02T12:00"),
            ],
        ),
        "",
    );
}

fn destination_restriction_case(from: &str, to: &str, date_time: &str, expected: &[&str]) {
    let map = conditional_restrictions();
    for date_time_type in K_DATE_TIME_TYPES {
        for costing in K_MOTOR_VEHICLE_COSTING_MODELS {
            let result = route(
                map,
                &[from, to],
                costing,
                &[
                    ("/date_time/type", date_time_type),
                    ("/date_time/value", date_time),
                ],
            );
            gurka::assert::raw::expect_path(
                &result,
                expected,
                &format!("Date time type: {date_time_type}, costing type: {costing}"),
            );
        }
    }
}

#[test]
fn conditional_restrictions_destination_restriction_on_last_edge_is_valid() {
    destination_restriction_case("F", "I", "2020-04-04T20:00", &["FG", "GH", "HI"]);
}

#[test]
fn conditional_restrictions_destination_restriction_on_last_edge_is_not_valid() {
    destination_restriction_case("F", "I", "2020-04-04T12:00", &["FG", "GH", "HI"]);
}

#[test]
fn conditional_restrictions_destination_restriction_on_mid_edge_is_valid_only_alternative() {
    destination_restriction_case("F", "J", "2020-04-04T20:00", &["FG", "GH", "HI", "IJ"]);
}

#[test]
fn conditional_restrictions_destination_restriction_on_mid_edge_is_not_valid_only_alternative() {
    destination_restriction_case("F", "J", "2020-04-04T12:00", &["FG", "GH", "HI", "IJ"]);
}

#[test]
fn conditional_restrictions_destination_restriction_on_mid_edge_is_valid_many_alternatives() {
    destination_restriction_case(
        "I",
        "L",
        "2020-04-04T20:00",
        &["IJ", "JM", "MN", "NK", "KL"],
    );
}

#[test]
fn conditional_restrictions_destination_restriction_on_mid_edge_is_not_valid_many_alternatives() {
    destination_restriction_case("I", "L", "2020-04-04T12:00", &["IJ", "JK", "KL"]);
}

#[test]
fn conditional_restrictions_access_conditional() {
    let map = conditional_restrictions();
    let mut all_costings: Vec<&str> = K_MOTOR_VEHICLE_COSTING_MODELS.to_vec();
    all_costings.push("bicycle");
    all_costings.push("pedestrian");

    let wypoints = ["R", "U"];
    let expected_path = ["RS", "ST", "TU"];
    let good_time = "2020-04-02T12:00";
    let bad_time = "2020-04-02T20:00";

    for costing in all_costings {
        // no time - all good
        let result = route(map, &wypoints, costing, &[]);
        gurka::assert::raw::expect_path(&result, &expected_path, costing);

        // time outside of restriction - all good
        let result = route(
            map,
            &wypoints,
            costing,
            &[("/date_time/type", "1"), ("/date_time/value", good_time)],
        );
        gurka::assert::raw::expect_path(&result, &expected_path, costing);

        // time inside of restriction - no path
        expect_no_path(
            try_route(
                map,
                &wypoints,
                costing,
                &[("/date_time/type", "1"), ("/date_time/value", bad_time)],
            ),
            costing,
        );

        // time inside of restriction - all good if restrictions are ignored
        let ignore_restrictions = format!("/costing_options/{costing}/ignore_restrictions");
        let result = route(
            map,
            &wypoints,
            costing,
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", bad_time),
                (ignore_restrictions.as_str(), "1"),
            ],
        );
        gurka::assert::raw::expect_path(&result, &expected_path, costing);

        // 'access' vs 'restriction' might be difficult to articulate. As per
        // https://wiki.openstreetmap.org/wiki/Key:access#Access_time_and_other_conditional_restrictions,
        // the `access:conditional` falls under the 'conditional restrictions' category, so
        // `ignore_access` doesn't apply (and also because it is implemented via conditional
        // restrictions).
        let ignore_access = format!("/costing_options/{costing}/ignore_access");
        expect_no_path(
            try_route(
                map,
                &wypoints,
                costing,
                &[
                    ("/date_time/type", "1"),
                    ("/date_time/value", bad_time),
                    (ignore_access.as_str(), "1"),
                ],
            ),
            costing,
        );
    }
}

#[test]
fn stand_alone_test_dimensional_and_timed_restrictions() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {"highway" => "secondary"},
        "CD" => {"highway" => "secondary"},
        "AE" => {
            "highway" => "secondary",
            "maxheight" => "1",
            "hgv:conditional" => "yes @ (09:00-18:00)",
        },
        "EF" => {"highway" => "secondary"},
    };

    let ascii_map = r"
      A----------B-----C----D
      |
      E
      |
      |
      F
    ";

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let map = gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &gurka::Relations::new(),
        "test/data/test_maxaxles_timed",
        [("mjolnir.timezone", tz())],
    );

    // this one should fail not because of time constraint but because of maxheight
    expect_error_code(
        try_route(
            &map,
            &["D", "F"],
            "truck",
            &[
                ("/costing_options/truck/height", "3"),
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-10-10T16:00"),
            ],
        ),
        442,
    );
}

// Consecutive destination-only edges, static or conditional, form a zone.
const K_ZONE_CONDITION: &str = "destination @ (Mo-Su 09:00-17:00)";
const K_RESTRICTED: &str = "2020-04-02T12:00";
const K_UNRESTRICTED: &str = "2020-04-02T20:00";
const K_DEST_ONLY_PENALTY: i64 = 600;

fn destination_only_zones() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
       A----B----C----D----E----F----G----H----I
            |                   |    |         |
            J-------------------K    +----L----+
                                     |         |
                                     +----M----+
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BC" => {"highway" => "residential", "motor_vehicle" => "destination"},
            "CD" => {"highway" => "residential", "motor_vehicle" => "destination"},
            "DE" => {"highway" => "residential", "motor_vehicle:conditional" => K_ZONE_CONDITION},
            "EF" => {"highway" => "residential", "motor_vehicle:conditional" => K_ZONE_CONDITION},
            "FG" => {"highway" => "residential"},
            "GH" => {"highway" => "residential", "motor_vehicle:conditional" => K_ZONE_CONDITION},
            "HI" => {"highway" => "residential", "bicycle:conditional" => K_ZONE_CONDITION},
            "GL" => {"highway" => "residential", "motor_vehicle" => "destination"},
            "LI" => {"highway" => "residential"},
            "GM" => {"highway" => "residential"},
            "MI" => {"highway" => "residential"},
            "BJ" => {"highway" => "residential", "hgv" => "destination"},
            "JK" => {"highway" => "residential", "hgv:conditional" => K_ZONE_CONDITION},
            "KF" => {"highway" => "residential"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        gurka::buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &gurka::Relations::new(),
            "test/data/destination_only_zones",
            [
                ("mjolnir.timezone", tz()),
                // loki drops date_time from a matrix request beyond this
                (
                    "service_limits.max_timedep_distance_matrix",
                    "50000".to_owned(),
                ),
            ],
        )
    })
}

// warning 401 means the first pass found no route and destination-only was relaxed
fn used_relaxed_pass(result: &proto::Api) -> bool {
    result
        .info
        .as_ref()
        .is_some_and(|i| i.warnings.iter().any(|w| w.code == 401))
}

// Starts at F because access isn't checked on the origin edge.
#[test]
fn destination_only_zones_through_traffic_excluded() {
    let map = destination_only_zones();
    for dt in K_DATE_TIME_TYPES {
        let result = route(
            map,
            &["F", "I"],
            "auto",
            &[("/date_time/type", dt), ("/date_time/value", K_RESTRICTED)],
        );
        gurka::assert::raw::expect_path(
            &result,
            &["FG", "GM", "MI"],
            &format!("date_time type {dt}"),
        );
        assert!(!used_relaxed_pass(&result), "date_time type {dt}");
    }
}

// Zero penalty: time-dependent takes the shortest branch, bidirectional's first pass rejects it.
#[test]
fn destination_only_zones_zero_penalty_treats_conditional_like_static() {
    let map = destination_only_zones();
    for dt in ["1", "2"] {
        let result = route(
            map,
            &["F", "I"],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", K_RESTRICTED),
                ("/costing_options/auto/destination_only_penalty", "0"),
            ],
        );
        gurka::assert::raw::expect_path(
            &result,
            &["FG", "GH", "HI"],
            &format!("date_time type {dt}"),
        );
    }

    let bidirectional = route(
        map,
        &["F", "I"],
        "auto",
        &[
            ("/date_time/type", "3"),
            ("/date_time/value", K_RESTRICTED),
            ("/costing_options/auto/destination_only_penalty", "0"),
        ],
    );
    gurka::assert::raw::expect_path(&bidirectional, &["FG", "GM", "MI"], "");
}

#[test]
fn destination_only_zones_through_traffic_allowed_when_restriction_inactive() {
    let map = destination_only_zones();
    for dt in K_DATE_TIME_TYPES {
        let result = route(
            map,
            &["F", "I"],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", K_UNRESTRICTED),
            ],
        );
        gurka::assert::raw::expect_path(
            &result,
            &["FG", "GH", "HI"],
            &format!("date_time type {dt}"),
        );
    }
}

/// A zero penalty route at the restricted time, for each of `date_time_types`, that must take
/// `expected` without relaxing destination-only.
fn zero_penalty_zone_case(date_time_types: &[&str], from: &str, to: &str, expected: &[&str]) {
    let map = destination_only_zones();
    for dt in date_time_types {
        let result = route(
            map,
            &[from, to],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", K_RESTRICTED),
                ("/costing_options/auto/destination_only_penalty", "0"),
            ],
        );
        gurka::assert::raw::expect_path(&result, expected, &format!("date_time type {dt}"));
        assert!(!used_relaxed_pass(&result), "date_time type {dt}");
    }
}

#[test]
fn destination_only_zones_enter_one_edge() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "G", "E", &["FG", "EF"]);
}

#[test]
fn destination_only_zones_leave_one_edge() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "E", "G", &["EF", "FG"]);
}

#[test]
fn destination_only_zones_enter_two_edges() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "G", "D", &["FG", "EF", "DE"]);
}

#[test]
fn destination_only_zones_leave_two_edges() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "D", "G", &["DE", "EF", "FG"]);
}

// Start on a static destination-only edge and continue into a conditional one.
#[test]
fn destination_only_zones_static_origin_through_conditional() {
    zero_penalty_zone_case(&["1", "3"], "C", "G", &["CD", "DE", "EF", "FG"]);
}

#[test]
fn destination_only_zones_static_destination_through_conditional() {
    zero_penalty_zone_case(&["2", "3"], "G", "C", &["FG", "EF", "DE", "CD"]);
}

#[test]
fn destination_only_zones_conditional_origin_through_static() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "E", "A", &["DE", "CD", "BC", "AB"]);
}

#[test]
fn destination_only_zones_conditional_destination_through_static() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "A", "E", &["AB", "BC", "CD", "DE"]);
}

// Destination-only edges must still be avoided after leaving the zone.
#[test]
fn destination_only_zones_still_applies_after_leaving_zone() {
    let map = destination_only_zones();
    for dt in K_DATE_TIME_TYPES {
        let result = route(
            map,
            &["E", "I"],
            "auto",
            &[("/date_time/type", dt), ("/date_time/value", K_RESTRICTED)],
        );
        gurka::assert::raw::expect_path(
            &result,
            &["EF", "FG", "GM", "MI"],
            &format!("date_time type {dt}"),
        );
        assert!(!used_relaxed_pass(&result), "date_time type {dt}");
    }
}

#[test]
fn destination_only_zones_destination_in_downstream_zone() {
    zero_penalty_zone_case(&K_DATE_TIME_TYPES, "E", "H", &["EF", "FG", "GH"]);
}

fn expect_near(actual: f64, expected: f64, margin: f64, message: &str) {
    assert!(
        (actual - expected).abs() <= margin,
        "{actual} is not within {margin} of {expected}. {message}"
    );
}

// The matrix starts only from D, so the state must carry over from DE into EF (detour: 3900m).
#[test]
fn destination_only_zones_time_distance_matrix_crosses_zone_to_endpoint() {
    let map = destination_only_zones();
    let result = gurka::do_action_matrix(
        Action::SourcesToTargets,
        map,
        &["D"],
        &["G"],
        "auto",
        [("/date_time/type", "1"), ("/date_time/value", K_RESTRICTED)],
        None,
        None,
        None,
    );
    let matrix = result.matrix.as_ref().unwrap();
    assert_eq!(matrix.algorithm(), Algorithm::TimeDistanceMatrix);
    expect_near(f64::from(matrix.distances[0]), 1500.0, 10.0, "");
}

// CostMatrix expands from both ends, so each tree has to cross EF to connect E and G.
#[test]
fn destination_only_zones_cost_matrix_crosses_zone_to_endpoint() {
    let map = destination_only_zones();
    let result = gurka::do_action_matrix(
        Action::SourcesToTargets,
        map,
        &["E", "G"],
        &["G", "E"],
        "auto",
        [
            ("/prioritize_bidirectional", "1"),
            ("/date_time/type", "1"),
            ("/date_time/value", K_RESTRICTED),
        ],
        None,
        None,
        None,
    );
    let matrix = result.matrix.as_ref().unwrap();
    assert_eq!(matrix.algorithm(), Algorithm::CostMatrix);
    expect_near(
        f64::from(matrix.distances[0]),
        1000.0,
        10.0,
        "forward tree from E",
    );
    expect_near(
        f64::from(matrix.distances[3]),
        1000.0,
        10.0,
        "reverse tree from E",
    );
}

// The penalty changes cost but not time, so compare /expansion costs rather than the polygon.
#[test]
fn destination_only_zones_isochrone_active_conditional_adds_dest_only_penalty() {
    let map = destination_only_zones();
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let gh = find_edge_by_nodes(&reader, &map.nodes, "G", "H").0.value;
    let gl = find_edge_by_nodes(&reader, &map.nodes, "G", "L").0.value;

    let edge_costs = |date_time: &str| {
        let result = gurka::do_action_waypoints(
            Action::Expansion,
            map,
            &["F"],
            "auto",
            [
                ("/action", "isochrone"),
                ("/expansion_properties/0", "edge_id"),
                ("/expansion_properties/1", "cost"),
                ("/contours/0/time", "60"),
                ("/date_time/type", "1"),
                ("/date_time/value", date_time),
            ],
            None,
            None,
            "break",
            None,
        );
        let e = result.expansion.as_ref().unwrap();
        let mut costs: HashMap<u64, u32> = HashMap::new();
        for (id, cost) in e.edge_id.iter().zip(&e.costs) {
            costs.entry(*id).or_insert(*cost);
        }
        costs
    };

    let restricted = edge_costs(K_RESTRICTED);
    let unrestricted = edge_costs(K_UNRESTRICTED);

    expect_near(
        (i64::from(restricted[&gh]) - i64::from(unrestricted[&gh])) as f64,
        K_DEST_ONLY_PENALTY as f64,
        2.0,
        "an active restriction costs the same as a regular destination-only edge",
    );
    assert_eq!(
        restricted[&gl], unrestricted[&gl],
        "a regular destination-only edge costs the same either way"
    );
}

// The reverse search adds the penalty once on zone entry (only conditional edges show this).
#[test]
fn destination_only_zones_reverse_search_adds_penalty_once_on_zone_entry() {
    let map = destination_only_zones();
    // arrive_by runs only the reverse search, and G->D enters the zone at EF and stays inside
    let result = gurka::do_action_waypoints(
        Action::Expansion,
        map,
        &["G", "D"],
        "auto",
        [
            ("/action", "route"),
            ("/expansion_properties/0", "edge_id"),
            ("/expansion_properties/1", "cost"),
            ("/date_time/type", "2"),
            ("/date_time/value", K_RESTRICTED),
        ],
        None,
        None,
        "break",
        None,
    );

    let expansion = result.expansion.as_ref().unwrap();
    let mut costs: HashMap<u64, u32> = HashMap::new();
    for (id, cost) in expansion.edge_id.iter().zip(&expansion.costs) {
        costs
            .entry(*id)
            .and_modify(|c| *c = (*c).min(*cost))
            .or_insert(*cost);
    }

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    // the reverse search labels the opposing edges, so check both directions
    let cost_of = |a: &str, b: &str| -> i64 {
        for (first, second) in [(a, b), (b, a)] {
            let id = find_edge_by_nodes(&reader, &map.nodes, first, second)
                .0
                .value;
            if let Some(c) = costs.get(&id) {
                return i64::from(*c);
            }
        }
        panic!("{a}{b} was never expanded");
    };

    let entering_zone = cost_of("G", "F") - cost_of("F", "E");
    let already_inside = cost_of("F", "E") - cost_of("E", "D");
    expect_near(
        (entering_zone - already_inside) as f64,
        K_DEST_ONLY_PENALTY as f64,
        20.0,
        "",
    );
}

// Costings other than auto are restricted by their own tags, which auto ignores.
#[test]
fn destination_only_zones_other_costings_read_their_own_tags() {
    let map = destination_only_zones();
    for dt in K_DATE_TIME_TYPES {
        let trace = format!("date_time type {dt}");
        let restricted = [("/date_time/type", dt), ("/date_time/value", K_RESTRICTED)];
        // HI is restricted for bicycle only, auto is already kept off GH
        let bicycle = route(map, &["F", "I"], "bicycle", &restricted);
        gurka::assert::raw::expect_path(&bicycle, &["FG", "GM", "MI"], &format!("bicycle {trace}"));

        // the bypass is a zone for truck only, so truck stays on the main road and auto leaves it
        let truck = route(map, &["A", "F"], "truck", &restricted);
        gurka::assert::raw::expect_path(
            &truck,
            &["AB", "BC", "CD", "DE", "EF"],
            &format!("truck {trace}"),
        );
        let car = route(map, &["A", "F"], "auto", &restricted);
        gurka::assert::raw::expect_path(&car, &["AB", "BJ", "JK", "KF"], &format!("auto {trace}"));
    }
}

#[test]
fn stand_alone_conditional_private_is_destination_only() {
    let ascii_map = r"
        A----B--X--C----D
             |     |
             E-----F
      ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BXC" => {
            "highway" => "residential",
            "motor_vehicle:conditional" => "private @ (Mo-Fr 07:30-08:00; PH off; SH off)",
        },
        "CD" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FC" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &gurka::Relations::new(),
        "test/data/conditional_private",
        [("mjolnir.timezone", tz())],
    );

    // 2020-04-02 is a Thursday
    for dt in K_DATE_TIME_TYPES {
        let inactive = route(
            &map,
            &["A", "D"],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", "2020-04-02T12:00"),
            ],
        );
        gurka::assert::raw::expect_path(
            &inactive,
            &["AB", "BXC", "CD"],
            &format!("date_time type {dt}"),
        );

        let through = route(
            &map,
            &["A", "D"],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", "2020-04-02T07:40"),
            ],
        );
        gurka::assert::raw::expect_path(
            &through,
            &["AB", "BE", "EF", "FC", "CD"],
            &format!("date_time type {dt}"),
        );

        let destination = route(
            &map,
            &["A", "X"],
            "auto",
            &[
                ("/date_time/type", dt),
                ("/date_time/value", "2020-04-02T07:40"),
            ],
        );
        gurka::assert::raw::expect_path(
            &destination,
            &["AB", "BXC"],
            &format!("date_time type {dt}"),
        );
    }
}

#[test]
fn stand_alone_multiple_timed_restrictions() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {
            "highway" => "secondary",
            "hgv:conditional" => "yes @ (09:00-12:00)",
            "access:conditional" => "no @ (13:00-14:00)",
        },
    };
    let ascii_map = r"
        A----B----C
      ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &gurka::Relations::new(),
        "test/data/multi_timed",
        [("mjolnir.timezone", tz())],
    );

    // 16:00 is outside both windows, so BC (open 09:00-12:00 only) must not be routable
    expect_error_code(
        try_route(
            &map,
            &["A", "C"],
            "truck",
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-10-10T16:00"),
            ],
        ),
        442,
    );
}
