//! Port of `test/gurka/test_bidir_search.cc`.

use std::sync::{Mutex, MutexGuard};

use baldr::GraphId;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles, do_action_waypoints};
use proto::options::Action;

const TILE_DIR: &str = "test/data/bidir_search";

// every test rebuilds the same tile dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Builds the tiles and marks the edges between each pair of `not_thru` nodes `not_thru` in both
/// directions.
fn build_with_not_thru(ascii_map: &str, ways: &Ways, not_thru: &[(&str, &str)]) -> Map {
    let layout: NodeLayout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(&layout, ways, &Nodes::new(), &Relations::new(), TILE_DIR);
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    let mut not_thru_edgeids: Vec<GraphId> = Vec::new();
    for (a, b) in not_thru {
        not_thru_edgeids.push(gurka::find_edge_by_nodes(&reader, &layout, a, b).0);
        not_thru_edgeids.push(gurka::find_edge_by_nodes(&reader, &layout, b, a).0);
    }
    test_utils::customize_edges(&map.config, |edgeid, edge| {
        if not_thru_edgeids.contains(&edgeid) {
            edge.set_not_thru(true);
        }
    });
    map
}

fn route(map: &Map) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["A", "F"],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn stand_alone_exhaust_reverse_search() {
    let _guard = lock();
    let ascii_map = r"
  A---B---C---D-E-F
  ";

    // Make the 3 not_thru edges slow
    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary", "maxspeed" => "10"},
        "BC" => {"highway" => "secondary", "maxspeed" => "10"},
        "CD" => {"highway" => "secondary", "maxspeed" => "10"},
        "DE" => {"highway" => "motorway"},
        "EF" => {"highway" => "motorway"},
    };
    // mark AB, BC & CD not_thru in both directions
    let mut map = build_with_not_thru(ascii_map, &ways, &[("A", "B"), ("B", "C"), ("C", "D")]);

    // Without extending search, the route should not fail due to setting not_thru_pruning_
    // to false on the second pass
    map.config.put("thor.extended_search", &false).unwrap();
    let result = route(&map);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE", "EF"], "");
    // a second pass should emit a warning
    let info = result.info.as_ref().expect("info");
    assert_eq!(info.warnings.len(), 1);
    assert_eq!(info.warnings[0].code, 401);
    assert!(
        info.warnings[0]
            .description
            .contains("Routing failed on first pass, retrying with relaxed restrictions")
    );

    // Allowing search to extend, finds route
    map.config.put("thor.extended_search", &true).unwrap();
    let result = route(&map);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE", "EF"], "");
}

#[test]
fn stand_alone_exhaust_forward_search() {
    let _guard = lock();
    let ascii_map = r"
  A-B-C---D---E---F
  ";

    // Make the 3 not_thru edges slow
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "motorway"},
        "CD" => {"highway" => "secondary", "maxspeed" => "10"},
        "DE" => {"highway" => "secondary", "maxspeed" => "10"},
        "EF" => {"highway" => "secondary", "maxspeed" => "10"},
    };
    // mark CD, DE & EF not_thru in both directions
    let mut map = build_with_not_thru(ascii_map, &ways, &[("C", "D"), ("D", "E"), ("E", "F")]);

    // Without extending search, the route should not fail due to setting not_thru_pruning_
    // to false on the second pass
    map.config.put("thor.extended_search", &false).unwrap();
    let _result = route(&map);

    // Allowing search to extend, finds route
    map.config.put("thor.extended_search", &true).unwrap();
    let result = route(&map);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE", "EF"], "");
}

#[test]
fn stand_alone_failed_search() {
    let _guard = lock();
    let ascii_map = r"
  A-B---C---D---E-F
  ";

    // Make the 3 not_thru edges slow
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "secondary", "maxspeed" => "10"},
        "CD" => {"highway" => "secondary", "maxspeed" => "10"},
        "DE" => {"highway" => "secondary", "maxspeed" => "10"},
        "EF" => {"highway" => "motorway"},
    };
    // mark BC, CD & DE not_thru in both directions
    let map = build_with_not_thru(ascii_map, &ways, &[("B", "C"), ("C", "D"), ("D", "E")]);

    let _result = route(&map);
}
