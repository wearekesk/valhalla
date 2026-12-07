//! Port of `test/gurka/test_simple_restrictions.cc`.

use std::sync::OnceLock;

use gurka::assert::{osrm, raw};
use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, Nodes, Relation, RelationMember, buildtiles_with, do_action, do_action_waypoints,
    node_member, way_member,
};
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A---1B----C
    |    |
    D----E----F
    |
    G----H---2I";

        let ids = ["121", "122", "123", "124", "6472927700900931484", "125"];

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "osm_id" => ids[0]},
            "BC" => {"highway" => "primary", "osm_id" => ids[1]},
            "DEF" => {"highway" => "primary", "osm_id" => ids[2]},
            "GHI" => {"highway" => "primary", "osm_id" => ids[3]},
            "ADG" => {"highway" => "primary", "osm_id" => ids[4]},
            "BE" => {"highway" => "primary", "osm_id" => ids[5]},
        };

        let relations = vec![
            Relation {
                members: vec![
                    RelationMember::new(way_member, "BC", "from"),
                    RelationMember::new(way_member, "BE", "to"),
                    RelationMember::new(node_member, "B", "via"),
                ],
                tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
            },
            Relation {
                members: vec![
                    RelationMember::new(way_member, "GHI", "from"),
                    RelationMember::new(way_member, "AB", "to"),
                    RelationMember::new(way_member, "ADG", "via"),
                ],
                tags: gurka::tags! {"type" => "restriction", "restriction" => "no_entry"},
            },
        ];

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &relations,
            "test/data/simple_restrictions",
            [("mjolnir.hierarchy", "false"), ("mjolnir.concurrency", "1")],
        )
    })
}

fn act(action: Action, waypoints: &[&str], costing: &str, options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        action,
        map(),
        waypoints,
        costing,
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn simple_restrictions_force_detour() {
    let mut result = act(Action::Route, &["C", "F"], "auto", &[]);
    osrm::expect_steps(&mut result, &["BC", "ADG", "DEF"], true, "routes");
    raw::expect_path(&result, &["BC", "AB", "ADG", "DEF", "DEF"], "");
}

#[test]
fn simple_restrictions_no_detour_when_reversed() {
    let mut result = act(Action::Route, &["F", "C"], "auto", &[]);
    osrm::expect_steps(&mut result, &["DEF", "BE", "BC"], true, "routes");
    raw::expect_path(&result, &["DEF", "BE", "BC"], "");
}

#[test]
fn simple_restrictions_no_detour_from_different_start() {
    let mut result = act(Action::Route, &["1", "F"], "auto", &[]);
    osrm::expect_steps(&mut result, &["AB", "BE", "DEF"], true, "routes");
    raw::expect_path(&result, &["AB", "BE", "DEF"], "");
}

#[test]
fn simple_restrictions_force_detour_complex() {
    // this test fails if you remove the time dependence because
    // bidirectional a* has a problem with complex restrictions
    let result = do_action(
        Action::Route,
        map(),
        r#"{"locations":[{"lon":0.008084,"lat":-0.003593},
    {"lon":0.00359,"lat":0.0}],"costing":"auto","date_time":{"type":0}}"#,
        None,
        None,
    );
    raw::expect_path(&result, &["GHI", "ADG", "DEF", "BE", "AB"], "");
}

#[test]
fn simple_restrictions_ignore_restriction() {
    let mut result = act(
        Action::Route,
        &["C", "F"],
        "auto",
        &[("/costing_options/auto/ignore_restrictions", "1")],
    );
    osrm::expect_steps(&mut result, &["BC", "BE", "DEF"], true, "routes");
    raw::expect_path(&result, &["BC", "BE", "DEF"], "");
}

#[test]
fn simple_restrictions_ignore_restriction_pedestrian() {
    let mut result = act(Action::Route, &["C", "F"], "pedestrian", &[]);
    osrm::expect_steps(&mut result, &["BC", "BE", "DEF"], true, "routes");
    raw::expect_path(&result, &["BC", "BE", "DEF"], "");
}

#[test]
fn simple_restrictions_ignore_restriction_matching() {
    let mut result = act(
        Action::TraceRoute,
        &["C", "B", "E", "F"],
        "auto",
        &[("/costing_options/auto/ignore_restrictions", "1")],
    );
    osrm::expect_steps(&mut result, &["BC", "BE", "DEF"], true, "matchings");
    raw::expect_path(&result, &["BC", "BE", "DEF"], "");
}
