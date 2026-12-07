//! Port of `test/gurka/test_precision.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A-1--B-C----\
                 D------\
                         -----E--2---F";
        let ways = gurka::ways! { "ABCDEF" => {"highway" => "primary"} };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/precision",
            [("mjolnir.hierarchy", "false"), ("mjolnir.concurrency", "1")],
        )
    })
}

fn check(from: &str, to: &str, expected: [&str; 6]) {
    let map = map();
    let result = do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    );
    let shape: Vec<PointLL> =
        midgard::encoded::decode_default(&result.trip.as_ref().unwrap().routes[0].legs[0].shape)
            .unwrap();
    let expected_shape: Vec<PointLL> = expected.iter().map(|n| map.nodes[*n]).collect();

    assert_eq!(shape.len(), expected_shape.len());
    for (s, e) in shape.iter().zip(&expected_shape) {
        assert!((s.lat() - e.lat()).abs() <= 0.000_001, "{s:?} vs {e:?}");
        assert!((s.lng() - e.lng()).abs() <= 0.000_001, "{s:?} vs {e:?}");
    }
}

#[test]
fn precision_waypoints_on_nodes() {
    check("A", "F", ["A", "B", "C", "D", "E", "F"]);
}

#[test]
fn precision_partial_offset_check_one() {
    check("1", "2", ["1", "B", "C", "D", "E", "2"]);
}

#[test]
fn precision_partial_offset_check_two() {
    check("A", "2", ["A", "B", "C", "D", "E", "2"]);
}

#[test]
fn precision_partial_offset_check_three() {
    check("1", "F", ["1", "B", "C", "D", "E", "F"]);
}
