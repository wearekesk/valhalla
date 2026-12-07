//! Port of `test/gurka/test_probable_restrictions.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::expect_path;
use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles_with, do_action_waypoints,
    node_member, way_member,
};
use proto::options::Action;

fn probable_restrictions() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
     I----G----D----B----A
     |    |    |    |
     |    |    |    |
     J----H----E----C----F
     ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"}, "BC" => {"highway" => "motorway"},
            "BD" => {"highway" => "motorway"}, "CF" => {"highway" => "motorway"},
            "DE" => {"highway" => "motorway"}, "EC" => {"highway" => "motorway"},
            "DG" => {"highway" => "motorway"}, "GH" => {"highway" => "motorway"},
            "HE" => {"highway" => "motorway"}, "GI" => {"highway" => "motorway"},
            "IJ" => {"highway" => "motorway"}, "JH" => {"highway" => "motorway"},
        };
        let layout = map_to_coordinates_default(ascii_map, 10.0);
        let restriction = |from: &str, to: &str, via: &str, tags: gurka::Tags| Relation {
            members: vec![
                RelationMember::new(way_member, from, "from"),
                RelationMember::new(way_member, to, "to"),
                RelationMember::new(node_member, via, "via"),
            ],
            tags,
        };
        let relations: Relations = vec![
            restriction(
                "AB",
                "BC",
                "B",
                gurka::tags! {
                    "type" => "restriction",
                    // probable restriction will get tossed due to a regular restriction
                    "restriction:probable" => "no_left_turn @ probability=100",
                    "restriction" => "no_left_turn",
                    "hour_on" => "07:00",
                    "hour_off" => "19:00",
                },
            ),
            restriction(
                "BD",
                "DE",
                "D",
                gurka::tags! {
                    "type" => "restriction",
                    "restriction:conditional" => "no_left_turn @ (07:00-19:00)",
                    // probable restriction will get tossed due to a conditional restriction
                    "restriction:probable" => "no_left_turn @ probability=100",
                },
            ),
            restriction(
                "DG",
                "GH",
                "G",
                gurka::tags! {
                    "type" => "restriction",
                    // restriction will be ignored because the probability is less than 100
                    "restriction:probable" => "no_left_turn @ probability=75",
                },
            ),
            restriction(
                "HE",
                "EC",
                "E",
                gurka::tags! {
                    "type" => "restriction",
                    "restriction:probable" => "only_straight_on @ probability=100",
                },
            ),
            restriction(
                "GI",
                "IJ",
                "I",
                gurka::tags! {
                    "type" => "restriction",
                    "restriction:probable" => "no_left_turn @ probability=0",
                },
            ),
        ];
        let tz = test_utils::resolve("test/data/tz.sqlite");
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &relations,
            "test/data/gurka_time_probable_restrictions",
            [("mjolnir.timezone", tz.as_str())],
        )
    })
}

// Note: do not run these tests with date_time_type=0.
// It overwrites specified in the query time by local time.
// INSTANTIATE_TEST_SUITE_P(Restrictions, ProbableRestrictions, testing::Range(1, 4))
const PARAMS: std::ops::Range<i32> = 1..4;

fn route(param: i32, extra: &[(&str, &str)]) -> proto::Api {
    let date_time_type = param.to_string();
    let mut options: Vec<(&str, &str)> = vec![("/date_time/type", date_time_type.as_str())];
    options.extend_from_slice(extra);
    do_action_waypoints(
        Action::Route,
        probable_restrictions(),
        &["A", "F"],
        "auto",
        options,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn probable_restrictions_no_restriction_early() {
    for param in PARAMS {
        let result = route(param, &[("/date_time/value", "2021-04-02T06:30")]);
        expect_path(&result, &["AB", "BC", "CF"], &format!("param {param}"));
    }
}

#[test]
fn probable_restrictions_active_hour_restriction() {
    for param in PARAMS {
        let result = route(param, &[("/date_time/value", "2021-04-02T14:00")]);
        expect_path(
            &result,
            &["AB", "BD", "DG", "GH", "HE", "EC", "CF"],
            &format!("param {param}"),
        );
    }
}

#[test]
fn probable_restrictions_active_hour_restriction_with_probability() {
    for param in PARAMS {
        let result = route(
            param,
            &[
                ("/date_time/value", "2021-04-02T14:00"),
                ("/costing_options/auto/restriction_probability", "40"),
            ],
        );
        expect_path(
            &result,
            &["AB", "BD", "DG", "GI", "IJ", "JH", "HE", "EC", "CF"],
            &format!("param {param}"),
        );
    }
}

#[test]
fn probable_restrictions_active_hour_restriction_with_high_probability() {
    for param in PARAMS {
        let result = route(
            param,
            &[
                ("/date_time/value", "2021-04-02T14:00"),
                ("/costing_options/auto/restriction_probability", "1040"),
            ],
        );
        expect_path(
            &result,
            &["AB", "BD", "DG", "GH", "HE", "EC", "CF"],
            &format!("param {param}"),
        );
    }
}

#[test]
fn probable_restrictions_no_restriction_early_with_low_probability() {
    for param in PARAMS {
        let result = route(
            param,
            &[
                ("/date_time/value", "2021-04-02T06:30"),
                ("/costing_options/auto/restriction_probability", "0"),
            ],
        );
        expect_path(&result, &["AB", "BC", "CF"], &format!("param {param}"));
    }
}

#[test]
fn probable_restrictions_no_restrictions_late() {
    for param in PARAMS {
        let result = route(param, &[("/date_time/value", "2021-04-02T19:20")]);
        expect_path(&result, &["AB", "BC", "CF"], &format!("param {param}"));
    }
}
