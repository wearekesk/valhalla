//! Port of `test/gurka/test_closure_penalty.cc`.

use std::sync::Arc;

use baldr::GraphId;
use baldr::traffic_tile::{TrafficSpeed, TrafficTileHeader, UNKNOWN_TRAFFIC_SPEED_RAW};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles, do_action, do_action_waypoints, find_edge};
use midgard::pointll::PointLL;
use proto::options::Action;

const TILE_DIR: &str = "test/data/closure_penalty";

fn set_live_speed(live_speed: &mut TrafficSpeed, speed: u32) {
    live_speed.set_breakpoint1(255);
    live_speed.set_overall_encoded_speed(speed >> 1);
    live_speed.set_encoded_speed1(speed >> 1);
}

fn close_dir_edge(
    reader: &GraphReader,
    tile: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    end_node: &str,
    closure_map: &Map,
) {
    let tile_id = GraphId::from_value(tile.tile_id);
    let edge = find_edge(reader, &closure_map.nodes, edge_name, end_node).0;
    if edge.tile_base() == tile_id && edge.id() == index {
        set_live_speed(current, 0);
    }
}

fn close_bidir_edge(
    reader: &GraphReader,
    tile: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    closure_map: &Map,
) {
    let start_node = &edge_name[..1];
    let end_node = &edge_name[edge_name.len() - 1..];
    close_dir_edge(
        reader,
        tile,
        index,
        current,
        edge_name,
        start_node,
        closure_map,
    );
    close_dir_edge(
        reader,
        tile,
        index,
        current,
        edge_name,
        end_node,
        closure_map,
    );
}

fn set_up_test_suite() -> (Map, Arc<GraphReader>) {
    let ascii_map = r"

      A-----B-----C
      |     2     |
      |     |     |
      D-----E-----F
      |     |     |
      G-----H-----I
      |     |     |
      J-----K-----L
      |     |     |
      M-----N-----O
      |     |     |
      P-----Q-----R
      |     |     |
      |     1     |
      S-----T-----U
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "maxspeed" => "30"},
        "BC" => {"highway" => "primary", "maxspeed" => "30"},
        "DE" => {"highway" => "primary", "maxspeed" => "30"},
        "EF" => {"highway" => "primary", "maxspeed" => "30"},
        "GH" => {"highway" => "primary", "maxspeed" => "30"},
        "HI" => {"highway" => "primary", "maxspeed" => "30"},
        "JK" => {"highway" => "primary", "maxspeed" => "30"},
        "KL" => {"highway" => "primary", "maxspeed" => "30"},
        "MN" => {"highway" => "primary", "maxspeed" => "30"},
        "NO" => {"highway" => "primary", "maxspeed" => "30"},
        "PQ" => {"highway" => "primary", "maxspeed" => "30"},
        "QR" => {"highway" => "primary", "maxspeed" => "30"},
        "ST" => {"highway" => "primary", "maxspeed" => "30"},
        "TU" => {"highway" => "primary", "maxspeed" => "30"},
        // left section is slow
        "AD" => {"highway" => "primary", "maxspeed" => "20"},
        "DG" => {"highway" => "primary", "maxspeed" => "20"},
        "GJ" => {"highway" => "primary", "maxspeed" => "20"},
        "JM" => {"highway" => "primary", "maxspeed" => "20"},
        "MP" => {"highway" => "primary", "maxspeed" => "20"},
        "PS" => {"highway" => "primary", "maxspeed" => "20"},
        // middle section is fastest
        "BE" => {"highway" => "primary", "maxspeed" => "45"},
        "EH" => {"highway" => "primary", "maxspeed" => "45"},
        "HK" => {"highway" => "primary", "maxspeed" => "45"},
        "KN" => {"highway" => "primary", "maxspeed" => "45"},
        "NQ" => {"highway" => "primary", "maxspeed" => "45"},
        "QT" => {"highway" => "primary", "maxspeed" => "45"},
        // right section slower than middle
        "CF" => {"highway" => "primary", "maxspeed" => "35"},
        "FI" => {"highway" => "primary", "maxspeed" => "35"},
        "IL" => {"highway" => "primary", "maxspeed" => "35"},
        "LO" => {"highway" => "primary", "maxspeed" => "35"},
        "OR" => {"highway" => "primary", "maxspeed" => "35"},
        "RU" => {"highway" => "primary", "maxspeed" => "35"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        100.0,
        PointLL::new(f64::from(0.05f32), f64::from(0.2f32)),
    );
    let mut closure_map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), TILE_DIR);

    closure_map
        .config
        .put(
            "mjolnir.traffic_extract",
            &test_utils::resolve(&format!("{TILE_DIR}/traffic.tar")),
        )
        .unwrap();
    test_utils::build_live_traffic_data_default(&closure_map.config);

    let reader =
        test_utils::make_clean_graphreader(&closure_map.config.get_child("mjolnir").unwrap());
    (closure_map, reader)
}

fn set_unknown_live_speed_on_all_edges(closure_map: &Map) {
    test_utils::customize_live_traffic_data(&closure_map.config, |_, _, _, current| {
        set_live_speed(current, UNKNOWN_TRAFFIC_SPEED_RAW);
    });
}

/// The closure requests: the origin always includes closures, the destination only when
/// `to_include_closures`; `extra` is prepended to the costing options.
fn request(
    map: &Map,
    from: &str,
    to: &str,
    to_include_closures: bool,
    costing: &str,
    extra: &str,
) -> String {
    let f = &map.nodes[from];
    let t = &map.nodes[to];
    let to_filter = if to_include_closures {
        r#","search_filter":{"exclude_closures":false}"#
    } else {
        ""
    };
    format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6},"search_filter":{{"exclude_closures":false}}}},{{"lat":{:.6},"lon":{:.6}{to_filter}}}],"costing":"{costing}", "costing_options": {{"{costing}": {{{extra}"speed_types":["freeflow","constrained","predicted","current"]}}}}, "date_time":{{"type":"3", "value": "current"}}}}"#,
        f.lat(),
        f.lng(),
        t.lat(),
        t.lng(),
    )
}

fn avoid_closure(closure_map: &Map, reader: &Arc<GraphReader>, costing: &str) {
    {
        let result = do_action_waypoints(
            Action::Route,
            closure_map,
            &["1", "C"],
            costing,
            [("/date_time/type", "3"), ("/date_time/value", "current")],
            Some(reader.clone()),
            None,
            "break",
            None,
        );
        gurka::assert::raw::expect_path(&result, &["QT", "NQ", "KN", "HK", "EH", "BE", "BC"], "");
    }

    // Close entire stretch of center road
    test_utils::customize_live_traffic_data(&closure_map.config, |reader, tile, index, current| {
        close_bidir_edge(reader, tile, index, current, "BE", closure_map);
        close_bidir_edge(reader, tile, index, current, "EH", closure_map);
        close_bidir_edge(reader, tile, index, current, "HK", closure_map);
        close_bidir_edge(reader, tile, index, current, "NQ", closure_map);
        close_bidir_edge(reader, tile, index, current, "QT", closure_map);
    });

    // Route from closed edge to an open one
    {
        let req = request(closure_map, "1", "C", false, costing, "");
        let result = do_action(Action::Route, closure_map, &req, Some(reader.clone()), None);
        gurka::assert::raw::expect_path(
            &result,
            &["QT", "TU", "RU", "OR", "LO", "IL", "FI", "CF"],
            "",
        );
    }

    // Route from & to closed edge
    {
        let req = request(closure_map, "1", "2", true, costing, "");
        let result = do_action(Action::Route, closure_map, &req, Some(reader.clone()), None);
        gurka::assert::raw::expect_path(
            &result,
            &["QT", "TU", "RU", "OR", "LO", "IL", "FI", "CF", "BC", "BE"],
            "",
        );
    }

    {
        let req = request(closure_map, "1", "A", false, costing, "");
        let result = do_action(Action::Route, closure_map, &req, Some(reader.clone()), None);
        gurka::assert::raw::expect_path(
            &result,
            &["QT", "ST", "PS", "MP", "JM", "GJ", "DG", "AD"],
            "",
        );
    }

    // Change closure factor to 1.0, this means no added penalty to closed edges
    {
        let req = request(
            closure_map,
            "1",
            "2",
            true,
            costing,
            r#""closure_factor": 1.0, "#,
        );
        let result = do_action(Action::Route, closure_map, &req, Some(reader.clone()), None);
        gurka::assert::raw::expect_path(&result, &["QT", "NQ", "KN", "HK", "EH", "BE"], "");
    }
}

fn build_params() -> Vec<&'static str> {
    // Return the different costings we want to test closures against
    vec![
        "auto",
        "motorcycle",
        "motor_scooter",
        "bus",
        "truck",
        "taxi",
    ]
}

// INSTANTIATE_TEST_SUITE_P(Test, ClosurePenalty, ValuesIn(buildParams())), run in order like the
// suite's shared map requires
#[test]
fn closure_penalty_avoid_closure() {
    let (closure_map, reader) = set_up_test_suite();
    for costing in build_params() {
        eprintln!("[ RUN      ] Test/ClosurePenalty.AvoidClosure/{costing}");
        set_unknown_live_speed_on_all_edges(&closure_map);
        avoid_closure(&closure_map, &reader, costing);
        set_unknown_live_speed_on_all_edges(&closure_map);
    }
}
