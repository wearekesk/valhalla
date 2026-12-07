//! Port of `test/gurka/test_alternates.cc`.

use gurka::detail::{get_paths, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, buildtiles};
use proto::options::Action;

fn route_with_alternates(map: &Map, alternates: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &["A", "D"],
        "auto",
        [("/alternates", alternates)],
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn alternates_test_short_route() {
    let ascii_map = r"
               E---------F
               |         |
       A-------B---------C-------D
               |         |
               |         |
               G---------H
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "maxspeed" => "60"},
        "BC" => {"highway" => "primary", "maxspeed" => "60"},
        "CD" => {"highway" => "primary", "maxspeed" => "60"},

        "BGHC" => {"highway" => "primary", "maxspeed" => "60"},
        "BEFC" => {"highway" => "primary", "maxspeed" => "60"},
    };

    let layout = map_to_coordinates_default(ascii_map, 1000.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/alternates_short",
    );

    let result = route_with_alternates(&map, "2");
    let paths = get_paths(&result);

    assert_eq!(paths.len(), 3, "Unexpected number of routes");

    assert_eq!(paths[0], ["AB", "BC", "CD"], "Wrong shortest route");
    // ~4 min longer
    assert_eq!(
        paths[1],
        ["AB", "BEFC", "CD"],
        "Wrong first alternative route"
    );
    // ~6 min longer
    assert_eq!(
        paths[2],
        ["AB", "BGHC", "CD"],
        "Wrong second alternative route"
    );
}

#[test]
fn alternates_test_long_route() {
    let ascii_map = r"
                             E---------------------------F
                             |                           |
       A---------------------B---------------------------C----------------------D
                             |                           |
                             |                           |
                             G---------------------------H
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "maxspeed" => "60"},
        "BC" => {"highway" => "motorway", "maxspeed" => "90"},
        "CD" => {"highway" => "primary", "maxspeed" => "60"},

        "BGHC" => {"highway" => "motorway", "maxspeed" => "90"},
        "BEFC" => {"highway" => "motorway", "maxspeed" => "90"},
    };

    let layout = map_to_coordinates_default(ascii_map, 10000.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/alternates_long",
    );

    let result = route_with_alternates(&map, "2");
    let paths = get_paths(&result);

    assert_eq!(paths.len(), 3, "Unexpected number of routes");

    assert_eq!(paths[0], ["AB", "BC", "CD"], "Wrong shortest route");
    // ~27 min longer
    assert_eq!(
        paths[1],
        ["AB", "BEFC", "CD"],
        "Wrong first alternative route"
    );
    // ~40 min longer
    assert_eq!(
        paths[2],
        ["AB", "BGHC", "CD"],
        "Wrong second alternative route"
    );
}

#[test]
fn alternates_test_too_long_detour() {
    let ascii_map = r"
       A------------B-C------------D
                    | |
                    | |
                    | |
                    | |
                    | |
                    E-F
    ";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "primary", "maxspeed" => "60"},
        "BE" => {"highway" => "motorway", "maxspeed" => "120"},
        "EF" => {"highway" => "motorway", "maxspeed" => "120"},
        "FC" => {"highway" => "motorway", "maxspeed" => "120"},
    };

    let layout = map_to_coordinates_default(ascii_map, 2000.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/alternates_too_long_detour",
    );

    let result = route_with_alternates(&map, "1");
    let paths = get_paths(&result);

    assert_eq!(paths.len(), 1, "Got alternative with too long detour");
}
