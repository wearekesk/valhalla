//! Port of `test/gurka/test_zero_length_route.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, buildtiles, convert_to_json, do_action_waypoints};
use proto::options::{Action, Format};

#[test]
fn stand_alone_zero_length() {
    let ascii_map = r"A---1----B";
    let ways = gurka::ways! { "AB" => {"highway" => "primary"} };
    let layout = map_to_coordinates_default(ascii_map, 1000.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_instructions_zero_length",
    );
    let mut raw_result = do_action_waypoints(
        Action::Route,
        &map,
        &["1", "1"],
        "auto",
        [] as [(&str, &str); 0],
        None,
        None,
        "break",
        None,
    );

    let result = convert_to_json(&mut raw_result, Format::Osrm).unwrap();

    assert_eq!(result["routes"][0]["distance"].as_f64(), Some(0.0));
    let steps = result["routes"][0]["legs"][0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    for step in steps {
        assert_eq!(step["distance"].as_f64(), Some(0.0));
    }
}
