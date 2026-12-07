//! Tests of the gurka framework itself.

use std::collections::HashMap;

use gurka::detail::{
    build_pbf, build_valhalla_request, map_to_coordinates, map_to_coordinates_default,
};
use gurka::{BuildStage, NodeLayout, Relation, RelationMember, node_member, way_member};
use midgard::pointll::PointLL;

// gridsize * x / 6378160.0 (kRadEarthMeters is a float) * 180 / pi, and the inverse mercator for y
const LON_500M: f64 = 0.004_491_560_223_723_011;
const LAT_200M: f64 = -0.001_796_624_089_192_599_6;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-15
}

#[test]
fn map_to_coordinates_grid_math() {
    let layout = map_to_coordinates_default(
        r"
    A----B
    |
    C
  ",
        100.0,
    );
    assert_eq!(layout.len(), 3);
    assert_eq!(layout["A"], PointLL::new(0.0, 0.0));
    assert_eq!(layout["B"].lng(), LON_500M);
    assert_eq!(layout["B"].lat(), 0.0);
    assert_eq!(layout["C"].lng(), 0.0);
    assert!(close(layout["C"].lat(), LAT_200M), "{}", layout["C"].lat());
}

#[test]
fn map_to_coordinates_topleft_and_common_indent() {
    let layout = map_to_coordinates("  1\n A", 10.0, PointLL::new(0.1, 52.0));
    assert_eq!(layout["1"].lng(), 0.100_089_831_204_474_47);
    assert_eq!(layout["1"].lat(), 52.0);
    assert_eq!(layout["A"].lng(), 0.1);
    assert!(
        close(layout["A"].lat(), 51.999_910_168_795_52),
        "{}",
        layout["A"].lat()
    );
}

#[test]
fn map_to_coordinates_ignores_non_alnum_and_blank_lines() {
    let layout = map_to_coordinates_default("A-.*|/\\B\n\n   \nC", 1.0);
    assert_eq!(
        layout.keys().map(String::as_str).collect::<Vec<_>>(),
        ["A", "B", "C"]
    );
    assert_eq!(layout["C"].lng(), 0.0);
    assert!(layout["C"].lat() < layout["A"].lat());
}

#[test]
#[should_panic(expected = "Duplicate node name")]
fn map_to_coordinates_rejects_duplicates() {
    let _ = map_to_coordinates_default("A--A", 10.0);
}

#[derive(Debug, PartialEq)]
enum Read {
    Node(i64, i32, i32, Vec<(String, String)>),
    Way(i64, Vec<i64>, Vec<(String, String)>),
    Relation(i64, Vec<(String, i64, String)>, Vec<(String, String)>),
}

fn read_back(path: &str) -> Vec<Read> {
    let reader = osmpbf::ElementReader::from_path(path).unwrap();
    let mut out = Vec::new();
    let tags = |it: &mut dyn Iterator<Item = (&str, &str)>| {
        it.map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect::<Vec<_>>()
    };
    reader
        .for_each(|e| match e {
            osmpbf::Element::DenseNode(n) => {
                assert_eq!(n.info().unwrap().version(), 1);
                out.push(Read::Node(
                    n.id(),
                    n.decimicro_lon(),
                    n.decimicro_lat(),
                    tags(&mut n.tags()),
                ));
            }
            osmpbf::Element::Node(_) => panic!("libosmium writes dense nodes"),
            osmpbf::Element::Way(w) => {
                assert_eq!(w.info().changeset(), Some(1001));
                out.push(Read::Way(w.id(), w.refs().collect(), tags(&mut w.tags())));
            }
            osmpbf::Element::Relation(r) => {
                let members = r
                    .members()
                    .map(|m| {
                        (
                            format!("{:?}", m.member_type),
                            m.member_id,
                            m.role().unwrap().to_owned(),
                        )
                    })
                    .collect();
                out.push(Read::Relation(r.id(), members, tags(&mut r.tags())));
            }
        })
        .unwrap();
    out
}

fn s(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

#[test]
fn pbf_round_trip_ids_order_and_tags() {
    let layout: NodeLayout = map_to_coordinates_default("A--B--C\n   D", 100.0);
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary", "osm_id" => "2", "name" => "Main"},
        "BD" => {"highway" => "service"},
    };
    let nodes = gurka::nodes! { "C" => {"osm_id" => "100", "barrier" => "gate"} };
    let relations = vec![Relation {
        members: vec![
            RelationMember::new(way_member, "AB", "from"),
            RelationMember::new(node_member, "B", "via"),
            RelationMember::new(way_member, "BD", "to"),
        ],
        tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
    }];

    let dir = test_utils::resolve("test/data/gurka_framework_pbf");
    std::fs::create_dir_all(&dir).unwrap();
    let file = format!("{dir}/map.pbf");
    let (node_ids, way_ids) = build_pbf(&layout, &ways, &nodes, &relations, &file, true).unwrap();

    // nodes in name order: A=1, B=2, C pinned, D=3; ways: AB=4, BC pinned (not reserved), BD=5;
    // the relation takes the counter's current value
    let expected_nodes: HashMap<String, u64> = [("A", 1), ("B", 2), ("C", 100), ("D", 3)]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
    let expected_ways: HashMap<String, u64> = [("AB", 4), ("BC", 2), ("BD", 5)]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
    assert_eq!(node_ids, expected_nodes);
    assert_eq!(way_ids, expected_ways);

    let fix = |p: PointLL| {
        (
            gurka::pbf::double_to_fix(p.lng()),
            gurka::pbf::double_to_fix(p.lat()),
        )
    };
    let (a, b, c, d) = (
        fix(layout["A"]),
        fix(layout["B"]),
        fix(layout["C"]),
        fix(layout["D"]),
    );
    let read = read_back(&file);
    assert_eq!(
        read,
        vec![
            Read::Node(1, a.0, a.1, vec![s("name", "A")]),
            Read::Node(2, b.0, b.1, vec![s("name", "B")]),
            Read::Node(3, d.0, d.1, vec![s("name", "D")]),
            Read::Node(
                100,
                c.0,
                c.1,
                vec![s("name", "C"), s("barrier", "gate"), s("osm_id", "100")]
            ),
            Read::Way(
                2,
                vec![2, 100],
                vec![s("highway", "primary"), s("name", "Main"), s("osm_id", "2")]
            ),
            Read::Way(
                4,
                vec![1, 2],
                vec![s("name", "AB"), s("highway", "primary")]
            ),
            Read::Way(
                5,
                vec![2, 3],
                vec![s("name", "BD"), s("highway", "service")]
            ),
            Read::Relation(
                5,
                vec![
                    ("Way".to_owned(), 4, "from".to_owned()),
                    ("Node".to_owned(), 2, "via".to_owned()),
                    ("Way".to_owned(), 5, "to".to_owned()),
                ],
                vec![s("restriction", "no_left_turn"), s("type", "restriction")],
            ),
        ]
    );
}

#[test]
fn pbf_strict_rejects_unknown_nodes_and_ways() {
    let layout = map_to_coordinates_default("A--B", 100.0);
    let dir = test_utils::resolve("test/data/gurka_framework_pbf_strict");
    std::fs::create_dir_all(&dir).unwrap();
    let file = format!("{dir}/map.pbf");
    let ways = gurka::ways! { "AC" => {"highway" => "primary"} };
    let err = build_pbf(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Vec::new(),
        &file,
        true,
    )
    .unwrap_err();
    assert_eq!(err, "Node C was referred to but was not in the ASCII map");

    let ways = gurka::ways! { "AB" => {"highway" => "primary"} };
    let relations = vec![Relation {
        members: vec![RelationMember::new(way_member, "XY", "from")],
        tags: gurka::Tags::new(),
    }];
    let err = build_pbf(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        &file,
        true,
    )
    .unwrap_err();
    assert_eq!(err, "Relation member refers to an undefined way XY");
}

#[test]
fn request_builder_matches_cpp_layout() {
    let lls = vec![PointLL::new(1.0, 2.5), PointLL::new(-3.25, 4.0)];
    let req = build_valhalla_request(
        &["locations"],
        std::slice::from_ref(&lls),
        "auto",
        [("/date_time/type", "0")],
        "break",
    );
    assert_eq!(
        req,
        r#"{"locations":[{"lon":1.0,"lat":2.5,"type":"break"},{"lon":-3.25,"lat":4.0,"type":"break"}],"costing":"auto","costing_options":{"auto":{"speed_types":["freeflow","constrained","predicted","current"]}},"verbose":true,"date_time":{"type":"0"},"shape_match":"map_snap"}"#
    );

    let req = build_valhalla_request(
        &["shape"],
        &[lls],
        "bicycle",
        [
            ("/costing_options/bicycle/speed_types/-", "freeflow"),
            ("/exclude_locations/-", "x"),
        ],
        "",
    );
    let v: serde_json::Value = serde_json::from_str(&req).unwrap();
    assert_eq!(
        v["costing_options"]["bicycle"]["speed_types"],
        serde_json::json!(["freeflow"])
    );
    assert_eq!(v["exclude_locations"], serde_json::json!(["x"]));
    assert!(v["shape"][0].get("type").is_none());
}

#[test]
fn buildtiles_and_find_helpers() {
    let ascii_map = r"
      A----B----C
           |
           D
    ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "residential", "osm_id" => "777"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = gurka::buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Vec::new(),
        "test/data/gurka_framework_build",
    );
    assert_eq!(map.way_osm_ids["BD"], 777);

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let (id, edge, opp_id, opp) = gurka::find_edge(&reader, &map.nodes, "AB", "B");
    assert!(id.is_valid() && opp_id.is_valid());
    let (edge, opp) = (edge.unwrap(), opp.unwrap());
    assert_eq!(reader.get_opposing_edge_id(id, &mut None), opp_id);
    let b = gurka::find_node(&reader, &map.nodes, "B");
    assert_eq!(edge.endnode(), b);
    assert_eq!(opp.endnode(), gurka::find_node(&reader, &map.nodes, "A"));

    let (by_nodes_id, _) = gurka::find_edge_by_nodes(&reader, &map.nodes, "A", "B");
    assert_eq!(by_nodes_id, id);

    let (bd_id, bd, _, _) = gurka::find_edge_with(
        &reader,
        &map.nodes,
        "",
        "D",
        baldr::GraphId::INVALID,
        777,
        false,
    );
    assert!(bd.is_some());
    assert_eq!(reader.edgeinfo_names(bd_id).unwrap(), vec!["BD".to_owned()]);

    let (missing, none, _, _) = gurka::find_edge(&reader, &map.nodes, "AB", "D");
    assert!(!missing.is_valid() && none.is_none());

    let geojson: serde_json::Value =
        serde_json::from_str(&gurka::dump_geojson_graph(&map)).unwrap();
    assert_eq!(geojson["type"], "FeatureCollection");
    assert!(geojson["features"].as_array().unwrap().len() >= 6 + 4);
}

#[test]
fn resume_requires_a_previous_build() {
    let layout = map_to_coordinates_default("A--B", 100.0);
    let ways = gurka::ways! { "AB" => {"highway" => "primary"} };
    let config = test_utils::make_config_default("test/data/gurka_framework_no_resume");
    let _ = std::fs::remove_dir_all(config.get::<String>("mjolnir.tile_dir").unwrap());
    let err = gurka::try_buildtiles_config(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Vec::new(),
        &config,
        BuildStage::ParseNodes,
        BuildStage::ParseNodes,
    )
    .unwrap_err();
    assert!(err.starts_with("Can't resume from stage"), "{err}");
}
