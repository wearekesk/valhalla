//! Port of `test/gurka/test_filter.cc`.

use std::sync::OnceLock;

use baldr::GraphId;
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, buildtiles_with, find_edge, find_edge_with};
use midgard::pointll::PointLL;
use proto::options::Action;

fn admin(name: &str) -> String {
    format!("{}test/data/{name}", test_utils::source_dir())
}

fn filter_data() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = "
\t\tA--------B--------C
                         |
                         |
                         |
                         D
    ";

        // Notice that we have a different name in the forward and backward direction. This test
        // confirms that if we filter out footways (i.e., pedestrian edges), the names are still
        // created correctly in the forward and backward direction
        let ways = gurka::ways! {
            "ABC" => {
                "highway" => "residential",
                "name:forward" => "name in forward dir",
                "name:backward" => "name in backward dir",
                "osm_id" => "100",
            },
            "BD" => {"highway" => "footway"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(-82.68811, 40.22535),
        );

        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_filter",
            [
                ("mjolnir.admin", admin("language_admin.sqlite")),
                ("mjolnir.include_pedestrian", "false".to_owned()),
            ],
        )
    })
}

#[test]
fn filter_data_check_street_names_after_filter() {
    let the_map = filter_data();
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (_, abc_edge, _, cba_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::INVALID,
        100,
        false,
    );
    assert!(abc_edge.is_some());
    assert!(cba_edge.is_some());
    let abc_edge = abc_edge.unwrap();
    let cba_edge = cba_edge.unwrap();

    let tile = graph_reader.get_graph_tile(abc_edge.endnode()).unwrap();
    let edgeinfo = tile.edgeinfo(&abc_edge).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);
    assert_eq!(names_and_types[0].0, "name in forward dir");

    let tile = graph_reader.get_graph_tile(cba_edge.endnode()).unwrap();
    let edgeinfo = tile.edgeinfo(&cba_edge).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);
    assert_eq!(names_and_types[0].0, "name in backward dir");
}

#[test]
fn standalone_ferry_edges() {
    // Ferry edges get their speed based on the `duration` tag. It might go wrong if car and
    // pedestrian ramps are mapped as separate edge so with `--mjolnir-include-pedestrian=False`
    // when small edge between two ramps merges with ferry edge, the overall speed gets screwed.

    let ascii_map = r"
    A---B-C                                G
         \ \                              /
          D=E============================F
    ";
    let ways = gurka::ways! {
        "ABD" => {"highway" => "service", "foot" => "yes"},
        "BCE" => {"highway" => "footway"},
        "DEF" => {"route" => "ferry", "duration" => "1:00"}, // 1h
        "FG" => {"highway" => "service", "foot" => "yes"},
    };

    let layout = map_to_coordinates_default(ascii_map, 200.0);

    {
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_filter_ferry",
            [("mjolnir.include_pedestrian", "true")],
        );
        let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
        let big = find_edge(&reader, &layout, "DEF", "F");
        assert_eq!(big.1.as_ref().unwrap().speed(), 6);
        assert_eq!(big.1.as_ref().unwrap().length(), 5800);
        assert_eq!(big.3.as_ref().unwrap().speed(), 6);
        assert_eq!(big.3.as_ref().unwrap().length(), 5800);

        // Smaller edge should have the same speed.
        let small = find_edge(&reader, &layout, "DEF", "D");
        assert_eq!(small.1.as_ref().unwrap().speed(), 6);
        assert_eq!(small.1.as_ref().unwrap().length(), 400);
        assert_eq!(small.3.as_ref().unwrap().speed(), 6);
        assert_eq!(small.3.as_ref().unwrap().length(), 400);
    }

    {
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_filter_ferry_no_pedestrian",
            [
                ("mjolnir.admin", admin("language_admin.sqlite")),
                ("mjolnir.include_pedestrian", "false".to_owned()),
            ],
        );
        let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

        let big = find_edge(&reader, &layout, "DEF", "F");
        assert_eq!(big.1.as_ref().unwrap().speed(), 6);
        assert_eq!(big.1.as_ref().unwrap().length(), 6200); // merged
        assert_eq!(big.3.as_ref().unwrap().speed(), 6);
        assert_eq!(big.3.as_ref().unwrap().length(), 6200);

        // Small and big edges got merged.
        let small = find_edge(&reader, &layout, "DEF", "D");
        assert_eq!(small.1.as_ref().unwrap().speed(), 6);
        assert_eq!(small.1.as_ref().unwrap().length(), 6200);
        assert_eq!(small.3.as_ref().unwrap().speed(), 6);
        assert_eq!(small.3.as_ref().unwrap().length(), 6200);
        assert_eq!(big.0, small.2);
        assert_eq!(big.2, small.0);
    }
}

#[test]
fn standalone_match_aggregated_loop() {
    let ascii_map = r"
      d      c      b      a
      |      4   3  |      |
      D------C------B------A
      |                    |
      |1                   J------K
      |                    |
      F----2-G------H------I
      |      |      |      |
      f      g      h      i
  ";

    let ways = gurka::ways! {
        "ABCDFGHIJA" => {"highway" => "service", "service" => "parking_aisle", "maxspeed" => "30"},
        // Footways that split the loop and which are filtered out with include_pedestrian=false
        "KJ" => {"highway" => "service"},
        "Aa" => {"highway" => "footway"},
        "Bb" => {"highway" => "footway"},
        "Cc" => {"highway" => "footway"},
        "Dd" => {"highway" => "footway"},
        "Ff" => {"highway" => "footway"},
        "Gg" => {"highway" => "footway"},
        "Hh" => {"highway" => "footway"},
        "Ii" => {"highway" => "footway"},
    };

    let gridsize = 5.0;
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_filter_loop",
        [("mjolnir.include_pedestrian", "false")],
    );

    let mut trace_json = String::new();
    gurka::do_action_waypoints(
        Action::TraceAttributes,
        &map,
        &["1", "2", "3", "4"],
        "auto",
        [("/elevation_interval", "30")],
        None,
        Some(&mut trace_json),
        "break",
        None,
    );

    let result: serde_json::Value = serde_json::from_str(&trace_json).expect("valid json");
    assert!(result.get("edges").is_some());
    let edges = result["edges"].as_array().unwrap();
    // The loop is kept split (not aggregated back into a single loop edge), so the trace
    // traverses multiple edges — all from the same parking_aisle way.
    assert!(edges.len() >= 2);
    assert_eq!(edges[0]["names"][0].as_str().unwrap(), "ABCDFGHIJA");
    assert_eq!(edges[1]["names"][0].as_str().unwrap(), "ABCDFGHIJA");
}
