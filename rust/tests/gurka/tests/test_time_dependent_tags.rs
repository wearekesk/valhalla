//! Port of `test/gurka/test_time_dependent_tags.cc`.

use std::sync::{Mutex, MutexGuard};

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, NodeLayout, Relation, RelationMember, Tags, Ways, node_member, way_member};
use proto::options::Action;

/// `DayAndHourRestrictions` and `ConditionalEdgeRestriction` share a work dir.
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Fixture {
    ways: Ways,
    layout: NodeLayout,
    restriction_members: Vec<RelationMember>,
    working_hours: Vec<&'static str>,
}

fn fixture() -> Fixture {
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
    let restriction_members = vec![
        RelationMember::new(way_member, "AB", "from"),
        RelationMember::new(way_member, "BC", "to"),
        RelationMember::new(node_member, "B", "via"),
    ];
    let working_hours = vec![
        "2021-04-22T06:30",
        "2021-04-22T14:00",
        "2021-04-22T23:00",
        "2021-04-25T14:00",
        "2021-04-25T23:00",
    ];
    Fixture {
        ways,
        layout,
        restriction_members,
        working_hours,
    }
}

fn build(f: &Fixture, tags: Tags, workdir: &str) -> Map {
    let restrictions = vec![Relation {
        members: f.restriction_members.clone(),
        tags,
    }];
    let tz = test_utils::resolve("test/data/tz.sqlite");
    gurka::buildtiles_with(
        &f.layout,
        &f.ways,
        &gurka::Nodes::new(),
        &restrictions,
        workdir,
        [("mjolnir.timezone", tz.as_str())],
    )
}

fn route_at(map: &Map, date_time: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &["A", "F"],
        "auto",
        [("/date_time/type", "1"), ("/date_time/value", date_time)],
        None,
        None,
        "break",
        None,
    )
}

const RESTRICTED: [&str; 5] = ["AB", "BD", "DE", "EC", "CF"];
const UNRESTRICTED: [&str; 3] = ["AB", "BC", "CF"];

#[test]
fn time_dependent_tags_hour_restrictions() {
    let _guard = lock();
    let f = fixture();
    let hour_only = gurka::tags! {
        "type" => "restriction",
        "restriction" => "no_left_turn",
        "hour_on" => "07:00",
        "hour_off" => "19:00",
    };
    let map = build(
        &f,
        hour_only,
        "test/data/gurka_time_dependent_restrictions_hour",
    );

    for (x, working_hour) in f.working_hours.iter().enumerate() {
        let result = route_at(&map, working_hour);
        if x == 1 || x == 3 {
            //  Restriction is on.
            gurka::assert::raw::expect_path(&result, &RESTRICTED, "");
        } else {
            //  Restriction is off.
            gurka::assert::raw::expect_path(&result, &UNRESTRICTED, "");
        }
    }
}

#[test]
fn time_dependent_tags_day_restrictions() {
    let _guard = lock();
    let f = fixture();
    let day_hour = gurka::tags! {
        "type" => "restriction",
        "restriction" => "no_left_turn",
        "day_on" => "Monday",
        "day_off" => "Friday",
    };
    let map = build(
        &f,
        day_hour,
        "test/data/gurka_time_dependent_restrictions_day",
    );

    for (x, working_hour) in f.working_hours.iter().enumerate() {
        let result = route_at(&map, working_hour);
        if x == 0 || x == 1 || x == 2 {
            //  Restriction is on.
            gurka::assert::raw::expect_path(&result, &RESTRICTED, "");
        } else {
            //  Restriction is off.
            gurka::assert::raw::expect_path(&result, &UNRESTRICTED, "");
        }
    }
}

#[test]
fn time_dependent_tags_day_and_hour_restrictions() {
    let _guard = lock();
    let f = fixture();
    let day_hour = gurka::tags! {
        "type" => "restriction", "restriction" => "no_left_turn",
        "day_on" => "Monday",    "day_off" => "Friday",
        "hour_on" => "07:00",    "hour_off" => "19:00",
    };
    let map = build(
        &f,
        day_hour,
        "test/data/gurka_time_dependent_restrictions_day_and_hour",
    );

    for (x, working_hour) in f.working_hours.iter().enumerate() {
        let result = route_at(&map, working_hour);
        if x == 1 {
            //  Restriction is on.
            gurka::assert::raw::expect_path(&result, &RESTRICTED, "");
        } else {
            //  Restriction is off.
            gurka::assert::raw::expect_path(&result, &UNRESTRICTED, "");
        }
    }
}

#[test]
fn time_dependent_tags_conditional_edge_restriction() {
    let _guard = lock();
    let f = fixture();
    // almost a year.
    let day_hour = gurka::tags! {
        "type" => "restriction",
        "restriction:conditional" => "no_left_turn @ (Apr 24-Apr 21 7:00-19:00)",
    };
    let map = build(
        &f,
        day_hour,
        "test/data/gurka_time_dependent_restrictions_day_and_hour",
    );

    for (x, working_hour) in f.working_hours.iter().enumerate() {
        let result = route_at(&map, working_hour);
        if x == 3 {
            // Restriction is on.
            gurka::assert::raw::expect_path(&result, &RESTRICTED, "");
        } else {
            // Restriction is off.
            gurka::assert::raw::expect_path(&result, &UNRESTRICTED, "");
        }
    }
}

#[test]
fn time_dependent_tags_ignore_partial_restriction() {
    let _guard = lock();
    let f = fixture();
    let partial_restrictions = [
        ("day_on", "Thursday"),
        ("day_off", "Thursday"),
        ("hour_on", "07:00"),
        ("hour_off", "19:00"),
    ];

    for (k, v) in partial_restrictions {
        let partial_restriction_tags = gurka::tags! {
            "type" => "restriction",
            "restriction" => "no_left_turn",
            k => v,
        };
        let map = build(
            &f,
            partial_restriction_tags,
            "test/data/gurka_time_dependent_restrictions_partial",
        );

        for working_hour in &f.working_hours {
            //  Restriction is always off.
            let result = route_at(&map, working_hour);
            gurka::assert::raw::expect_path(&result, &UNRESTRICTED, "");
        }
    }
}
