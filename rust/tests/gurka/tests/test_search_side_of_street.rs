//! Port of `test/gurka/test_search_side_of_street.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles, do_action};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
         7                            5
                       3
                                      6
        A1-------------2--------------B
        |                             |
        |              4              |
        |                             |
        |                             |
        D-----------------------------C
    ";
        let layout = map_to_coordinates_default(ascii_map, 10.0);

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "CD" => {"highway" => "primary"},
            "DA" => {"highway" => "primary"},
        };

        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_search_side_of_street",
        )
    })
}

fn route(from: &str, to: &str, expected: ManeuverType) {
    let map = map();
    let (f, t) = (&map.nodes[from], &map.nodes[to]);
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"auto"}}"#,
        f.lat(),
        f.lng(),
        t.lat(),
        t.lng()
    );
    let result = do_action(Action::Route, map, &request, None, None);
    gurka::assert::raw::expect_maneuvers(&result, &[ManeuverType::KStart, expected]);
}

fn route_display(from: &str, to: &str, display: &str, expected: ManeuverType) {
    let map = map();
    let (f, t, d) = (&map.nodes[from], &map.nodes[to], &map.nodes[display]);
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6},"display_lat":{:.6},"display_lon":{:.6}}}],"costing":"auto"}}"#,
        f.lat(),
        f.lng(),
        t.lat(),
        t.lng(),
        d.lat(),
        d.lng()
    );
    let result = do_action(Action::Route, map, &request, None, None);
    gurka::assert::raw::expect_maneuvers(&result, &[ManeuverType::KStart, expected]);
}

#[test]
fn search_side_of_street_input_straight() {
    route("1", "2", ManeuverType::KDestination);
}

#[test]
fn search_side_of_street_input_left() {
    route("1", "3", ManeuverType::KDestinationLeft);
}

#[test]
fn search_side_of_street_input_right() {
    route("1", "4", ManeuverType::KDestinationRight);
}

#[test]
fn search_side_of_street_input_right_display_left() {
    // display_ll is on the left and overrides the input point being on the right
    route_display("1", "4", "3", ManeuverType::KDestinationLeft);
}

#[test]
fn search_side_of_street_input_left_display_right() {
    route_display("1", "3", "4", ManeuverType::KDestinationRight);
}

#[test]
fn search_side_of_street_input_right_display_ahead_left() {
    // point 5 is left enough of the tangent line so is considered left side of street
    route_display("1", "4", "5", ManeuverType::KDestinationLeft);
}

#[test]
fn search_side_of_street_input_right_display_ahead_straight_left() {
    // point 6 is not left enough so is considered straight ahead
    route_display("1", "4", "6", ManeuverType::KDestination);
}

#[test]
fn search_side_of_street_input_right_display_behind_left() {
    // point 7 is behind and left enough of the tangent line so is considered left side of street
    route_display("1", "4", "7", ManeuverType::KDestinationLeft);
}
