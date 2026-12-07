//! Port of `test/gurka/test_time_dependent_restrictions.cc`.
//!
//! Both suites build into the same work dir, so the fixture keeps whichever suite's map was built
//! last and rebuilds it when the other suite runs.

use std::sync::{Mutex, MutexGuard};

use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, Relation, RelationMember, node_member, way_member};
use midgard::pointll::PointLL;
use proto::options::Action;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Suite {
    TimeDependentRestrictions,
    InDifferentTimezone,
}

static SUITE_MAP: Mutex<Option<(Suite, Map)>> = Mutex::new(None);

struct Fixture(MutexGuard<'static, Option<(Suite, Map)>>);

impl Fixture {
    fn map(&self) -> &Map {
        &self.0.as_ref().expect("built").1
    }
}

fn fixture(suite: Suite) -> Fixture {
    let mut guard = SUITE_MAP
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.as_ref().is_none_or(|(s, _)| *s != suite) {
        let map = match suite {
            Suite::TimeDependentRestrictions => build_time_dependent_restrictions(),
            Suite::InDifferentTimezone => build_in_different_timezone(),
        };
        *guard = Some((suite, map));
    }
    Fixture(guard)
}

fn tz_option() -> [(&'static str, String); 1] {
    [(
        "mjolnir.timezone",
        test_utils::resolve("test/data/tz.sqlite"),
    )]
}

fn build_time_dependent_restrictions() -> Map {
    let ascii_map = r"
          D----B----A
          |    |
          |    |
          E----C----F
     ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"}, "BC" => {"highway" => "motorway"},
        "BD" => {"highway" => "motorway"}, "CF" => {"highway" => "motorway"},
        "DE" => {"highway" => "motorway"}, "EC" => {"highway" => "motorway"},
    };
    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let relations = vec![Relation {
        members: vec![
            RelationMember::new(way_member, "AB", "from"),
            RelationMember::new(way_member, "BC", "to"),
            RelationMember::new(node_member, "B", "via"),
        ],
        tags: gurka::tags! {
            "type" => "restriction",
            "restriction" => "no_left_turn",
            "hour_on" => "07:00",
            "hour_off" => "19:00",
        },
    }];
    gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        "test/data/gurka_time_dependent_restrictions",
        tz_option(),
    )
}

fn build_in_different_timezone() -> Map {
    let ascii_map = r"
          A----B----C----D
               |         |
               |         |
               E----F----G
     ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"}, "BC" => {"highway" => "motorway"},
        "CD" => {"highway" => "motorway"}, "BE" => {"highway" => "motorway"},
        "DG" => {"highway" => "motorway"}, "EF" => {"highway" => "motorway"},
        "FG" => {"highway" => "motorway"},
    };
    let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(-114.0556, 39.057_120));

    let relations = vec![Relation {
        members: vec![
            RelationMember::new(way_member, "BC", "from"),
            RelationMember::new(way_member, "CD", "to"),
            RelationMember::new(node_member, "C", "via"),
        ],
        tags: gurka::tags! {
            "type" => "restriction",
            "restriction" => "no_straight_on",
            "hour_on" => "08:00",
            "hour_off" => "09:00",
        },
    }];
    gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        "test/data/gurka_time_dependent_restrictions",
        tz_option(),
    )
}

fn route(map: &Map, from: &str, to: &str, date_time_type: i32, value: &str) -> proto::Api {
    let date_time_type = date_time_type.to_string();
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        [
            ("/date_time/type", date_time_type.as_str()),
            ("/date_time/value", value),
        ],
        None,
        None,
        "break",
        None,
    )
}

/// `INSTANTIATE_TEST_SUITE_P(Restrictions, TimeDependentRestrictions, testing::Range(1, 4))`.
/// Note: do not run these tests with `date_time_type=0`.
/// It overwrites specified in the query time by local time.
const RESTRICTIONS_PARAMS: std::ops::Range<i32> = 1..4;

#[test]
fn time_dependent_restrictions_no_restriction_early() {
    let f = fixture(Suite::TimeDependentRestrictions);
    for param in RESTRICTIONS_PARAMS {
        let result = route(f.map(), "A", "F", param, "2021-04-02T06:30");
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CF"], &format!("param {param}"));
    }
}

#[test]
fn time_dependent_restrictions_active_hour_restriction() {
    let f = fixture(Suite::TimeDependentRestrictions);
    for param in RESTRICTIONS_PARAMS {
        let result = route(f.map(), "A", "F", param, "2021-04-02T14:00");
        gurka::assert::raw::expect_path(
            &result,
            &["AB", "BD", "DE", "EC", "CF"],
            &format!("param {param}"),
        );
    }
}

#[test]
fn time_dependent_restrictions_no_restrictions_late() {
    let f = fixture(Suite::TimeDependentRestrictions);
    for param in RESTRICTIONS_PARAMS {
        let result = route(f.map(), "A", "F", param, "2021-04-02T19:20");
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CF"], &format!("param {param}"));
    }
}

/// `INSTANTIATE_TEST_SUITE_P(Restrictions, TimeDependentRestrictionsInDifferentTimezone,
/// testing::Range(1, 3))`.
const IN_DIFFERENT_TIMEZONE_PARAMS: std::ops::Range<i32> = 1..3;

#[test]
fn time_dependent_restrictions_in_different_timezone_no_restriction_early() {
    let f = fixture(Suite::InDifferentTimezone);
    for param in IN_DIFFERENT_TIMEZONE_PARAMS {
        // Earlier time at the neighbor tz or at the restriction
        let time_value = if param == 1 {
            "2021-01-02T06:30"
        } else {
            "2021-01-02T07:30"
        };
        let result = route(f.map(), "A", "D", param, time_value);
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], &format!("param {param}"));
    }
}

#[test]
fn time_dependent_restrictions_in_different_timezone_active_hour_restriction() {
    let f = fixture(Suite::InDifferentTimezone);
    for param in IN_DIFFERENT_TIMEZONE_PARAMS {
        // Active time at the neighbor tz or at the restriction
        let time_value = if param == 1 {
            "2021-01-02T07:30"
        } else {
            "2021-01-02T08:30"
        };
        let result = route(f.map(), "A", "D", param, time_value);
        gurka::assert::raw::expect_path(
            &result,
            &["AB", "BE", "EF", "FG", "DG"],
            &format!("param {param}"),
        );
    }
}

#[test]
fn time_dependent_restrictions_in_different_timezone_no_restrictions_late() {
    let f = fixture(Suite::InDifferentTimezone);
    for param in IN_DIFFERENT_TIMEZONE_PARAMS {
        // Later time at the neighbor tz or at the restriction
        let time_value = if param == 1 {
            "2021-01-02T08:30"
        } else {
            "2021-01-02T09:30"
        };
        let result = route(f.map(), "A", "D", param, time_value);
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], &format!("param {param}"));
    }
}
