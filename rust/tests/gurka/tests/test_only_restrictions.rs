//! Port of `test/gurka/test_only_restrictions.cc`.

use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, Ways, assert, buildtiles_with,
    do_action_waypoints, way_member,
};
use proto::options::Action;

const NO_OPTS: [(&str, &str); 0] = [];

fn build(ascii_map: &str, ways: &Ways, relations: &Relations, workdir: &str) -> Map {
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    buildtiles_with(
        &layout,
        ways,
        &Nodes::new(),
        relations,
        workdir,
        [("mjolnir.concurrency", "1")],
    )
}

fn restriction(from: &str, via: &str, to: &str, kind: &str) -> Relations {
    vec![Relation {
        members: vec![
            RelationMember::new(way_member, from, "from"),
            RelationMember::new(way_member, via, "via"),
            RelationMember::new(way_member, to, "to"),
        ],
        tags: gurka::tags! {"type" => "restriction", "restriction" => kind},
    }]
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        NO_OPTS,
        None,
        None,
        "break",
        None,
    )
}

/// `gurka::do_action` for a route that may throw.
fn try_route(map: &Map, from: &str, to: &str) -> Result<proto::Api, valhalla::actor::Error> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, &[from, to])],
        "auto",
        NO_OPTS,
        "break",
    );
    let reader =
        gurka::test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    actor.route(&request, None, Some(&mut api))?;
    Ok(api)
}

#[test]
fn only_restrictions_straight() {
    let ascii_map = r"
   A-B-C-D-E-F
";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"}, "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"}, "DE" => {"highway" => "primary"},
        "EF" => {"highway" => "primary"},
    };
    let relations = restriction("BC", "CD", "DE", "only_straight_on");
    let map = build(
        ascii_map,
        &ways,
        &relations,
        "test/data/only_restrictions_straight",
    );

    for from in map.nodes.keys() {
        for to in map.nodes.keys() {
            if from == to {
                continue;
            }
            let result = route(&map, from, to);
            assert_eq!(result.trip.as_ref().map_or(0, |t| t.routes.len()), 1);
        }
    }
}

#[test]
fn only_restrictions_one_neighbour() {
    let ascii_map = r"
         1
        /
     B-C---D---E
";
    let ways = gurka::ways! {
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary", "oneway" => "yes"},
        "DE" => {"highway" => "primary"},
        "C1" => {"highway" => "primary"},
    };
    let relations = restriction("BC", "CD", "DE", "only_left_turn");
    let map = build(
        ascii_map,
        &ways,
        &relations,
        "test/data/only_restrictions_one_neighbour",
    );

    match try_route(&map, "B", "1") {
        Ok(result) => assert::raw::expect_path(&result, &["Unexpected path found"], ""),
        Err(e) => assert_eq!(e.to_string(), "No path could be found for input"),
    }
}

#[test]
fn only_restrictions_many_neighbours() {
    let ascii_map = r"
           1   3--5
           |   |
  A----B---C---D---E-----F
           |   |
           2   4
";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "oneway" => "yes"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "DE" => {"highway" => "primary", "oneway" => "yes"},
        "EF" => {"highway" => "primary"},
        "C1" => {"highway" => "primary"},
        "C2" => {"highway" => "primary"},
        "D3" => {"highway" => "primary"},
        "D4" => {"highway" => "primary"},
        "35" => {"highway" => "primary"},
    };
    let relations = restriction("BC", "CD", "DE", "only_right_turn");
    let map = build(
        ascii_map,
        &ways,
        &relations,
        "test/data/only_restrictions_many_neighbours",
    );

    for from in ["A", "B"] {
        for to in ["1", "2", "3", "4", "5"] {
            match try_route(&map, from, to) {
                Ok(result) => assert::raw::expect_path(
                    &result,
                    &[format!("Unexpected path found for request {from} -> {to}")],
                    "",
                ),
                Err(e) => assert_eq!(e.to_string(), "No path could be found for input"),
            }
        }
    }
}
