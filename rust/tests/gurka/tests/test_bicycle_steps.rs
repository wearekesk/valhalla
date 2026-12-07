//! Port of `test/gurka/test_bicycle_steps.cc`.

use std::sync::OnceLock;

use gurka::detail::{get_paths, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, assert, buildtiles, do_action_waypoints};
use proto::options::Action;

const NO_OPTS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;
        let ascii_map = r"
      A--B----------------------------------------C
         |                                        |
         |                                        |
         X                                        |
         D----------------------------------------E
         |
         F
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BXD" => {"highway" => "steps"},
            "BC" => {"highway" => "residential"},
            "CE" => {"highway" => "residential"},
            "DE" => {"highway" => "residential"},
            "DF" => {"highway" => "residential"},
        };
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/bicycle_steps",
        )
    })
}

fn route<K: AsRef<str>, V: AsRef<str>>(
    from: &str,
    to: &str,
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        costing,
        options,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn bicycle_steps_default_avoids_steps() {
    let result = route("A", "F", "bicycle", NO_OPTS);
    assert::raw::expect_path(&result, &["AB", "BC", "CE", "DE", "DF"], "");
}

#[test]
fn bicycle_steps_low_steps_factor_takes_steps() {
    let result = route(
        "A",
        "F",
        "bicycle",
        [("/costing_options/bicycle/steps_factor", "1")],
    );
    assert::raw::expect_path(&result, &["AB", "BXD", "DF"], "");
}

#[test]
fn bicycle_steps_default_does_not_snap_to_steps() {
    let result = route("X", "F", "bicycle", NO_OPTS);
    let paths = get_paths(&result);
    assert_ne!(paths.as_slice(), &[] as &[Vec<String>]);
    assert_eq!(paths[0].iter().filter(|n| *n == "BXD").count(), 0);
}

#[test]
fn bicycle_steps_exclude_steps_false_snaps_to_steps() {
    let result = route(
        "X",
        "F",
        "bicycle",
        [("/locations/0/search_filter/exclude_steps", "0")],
    );
    assert::raw::expect_path(&result, &["BXD", "DF"], "");
}

#[test]
fn bicycle_steps_pedestrian_snaps_to_steps_by_default() {
    let result = route("X", "F", "pedestrian", NO_OPTS);
    assert::raw::expect_path(&result, &["BXD", "DF"], "");
}

#[test]
fn bicycle_steps_pedestrian_exclude_steps() {
    let result = route(
        "X",
        "F",
        "pedestrian",
        [("/locations/0/search_filter/exclude_steps", "1")],
    );
    let paths = get_paths(&result);
    assert_ne!(paths.as_slice(), &[] as &[Vec<String>]);
    assert_eq!(paths[0].iter().filter(|n| *n == "BXD").count(), 0);
}
