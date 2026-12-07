//! Port of `test/gurka/test_use_direction_on_ways.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use proto::options::Action;

fn suite_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
         A--B
            |
         D--C
         |
         E
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "ref" => "US 30;US 222", "direction" => "East;North"},
            "BC" => {"highway" => "primary", "int_ref" => "I-95;US 40", "int_direction" => "North;East"},
            "CD" => {
                "highway" => "primary",
                "ref" => "US 15",
                "direction" => "South",
                "int_ref" => "I-80;US 15",
                "int_direction" => "West;South",
            },
            "DE" => {
                "highway" => "primary",
                "ref" => "US 119",
                "direction" => "South",
                "int_ref" => "I-99;US XX;US 119",
                "int_direction" => "North;;South",
            },
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/use_direction_on_ways",
            [("mjolnir.data_processing.use_direction_on_ways", "true")],
        )
    })
}

#[test]
fn use_direction_on_ways_check_names_and_refs() {
    let mut result = gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &["A", "E"],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    );
    gurka::assert::osrm::expect_steps(&mut result, &["AB", "BC", "CD", "DE"], true, "routes");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "AB/US 30 East/US 222 North",
            "BC/I-95 North/US 40 East",
            "CD/US 15 South/I-80 West",
            "DE/US 119 South/I-99 North/US XX",
        ],
        "",
    );

    let maneuvers = &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver;
    let names = |i: usize| -> Vec<&str> {
        maneuvers[i]
            .street_name
            .iter()
            .map(|s| s.value.as_str())
            .collect()
    };

    // test direction is used correctly
    assert_eq!(maneuvers[0].street_name.len(), 3);
    assert_eq!(names(0)[0], "AB");
    assert_eq!(names(0)[1], "US 30 East");
    assert_eq!(names(0)[2], "US 222 North");

    // int_refs are copied to refs
    assert_eq!(maneuvers[1].street_name.len(), 3);
    assert_eq!(names(1)[0], "BC");
    assert_eq!(names(1)[1], "I-95 North");
    assert_eq!(names(1)[2], "US 40 East");

    // ensure dups are removed
    assert_eq!(maneuvers[2].street_name.len(), 3);
    assert_eq!(names(2)[0], "CD");
    assert_eq!(names(2)[1], "US 15 South");
    assert_eq!(names(2)[2], "I-80 West");

    // test empty directionals
    assert_eq!(maneuvers[3].street_name.len(), 4);
    assert_eq!(names(3)[0], "DE");
    assert_eq!(names(3)[1], "US 119 South");
    assert_eq!(names(3)[2], "I-99 North");
    assert_eq!(names(3)[3], "US XX");
}
