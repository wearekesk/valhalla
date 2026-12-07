//! Port of `test/gurka/test_loops.cc`.

use baldr::Use;
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Ways, buildtiles_with, find_edge_by_nodes};

const BUILD_CONFIG: [(&str, &str); 1] = [("mjolnir.shortcuts", "false")];

fn build(ascii_map: &str, grid: f64, ways: &Ways, workdir: &str) -> Map {
    let layout = map_to_coordinates_default(ascii_map, grid);
    buildtiles_with(
        &layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        BUILD_CONFIG,
    )
}

fn check_opposing(map: &Map, expected_edge_count: u32) {
    // then we test the invariant that any edge should be the opposing edge of its opposing edge
    // edge == opposing(opposing(edge))
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let mut actual_edge_count = 0;
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        let mut edge = tile_id;
        while edge.id() < tile.header().directededgecount() {
            actual_edge_count += 1;
            let opposing = reader.get_opposing_edge_id(edge, &mut None);
            let opposing_opposing = reader.get_opposing_edge_id(opposing, &mut None);
            assert_eq!(edge, opposing_opposing);
            edge.increment();
        }
    }

    // it should have the right number of edges
    assert_eq!(expected_edge_count, actual_edge_count);
}

#[test]
fn loops_flat_loop() {
    let ways = gurka::ways! { "ABA" => {"highway" => "motorway"} };
    let map = build(r"A-----B", 10.0, &ways, "test/data/gurka_flat_loop");
    check_opposing(&map, 2);
}

#[test]
fn loops_long_loop() {
    let ways = gurka::ways! { "ABCDEDCBA" => {"highway" => "motorway"} };
    let map = build(r"A--B--C--D--E", 10.0, &ways, "test/data/gurka_long_loop");
    check_opposing(&map, 8);
}

#[test]
fn loops_lollipop() {
    let ascii_map = r"
              C----D
             /      \
      A-----B        |
             \      /
              F----E";
    let ways = gurka::ways! { "ABCDEFBA" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_lollipop");
    check_opposing(&map, 6);
}

#[test]
fn loops_split_hair() {
    let ascii_map = r"
  F--E
      \
       C-----D
      /
  A--B";
    let ways = gurka::ways! { "ABCDCEF" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_split_hair");
    check_opposing(&map, 6);
}

#[test]
fn loops_split_lolli() {
    let ascii_map = r"
  K--J         I----H
      \       /      \
       C--D--E        |
      /       \      /
  A--B         F----G";
    let ways = gurka::ways! { "ABCDEFGHIEDCJK" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_split_lolli");
    check_opposing(&map, 12);
}

#[test]
fn loops_eye() {
    let ascii_map = r"
          J----I
         /      \
  A--B--C        F--G--H
         \      /
          D----E";
    let ways = gurka::ways! { "ABCDEFGHGFIJC" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_eye");
    check_opposing(&map, 10);
}

#[test]
fn loops_bubble() {
    let ascii_map = r"
          H----G
         /      \
  A--B--C--------D--E--F";
    let ways = gurka::ways! { "ABCDEFEDGHC" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_bubble");
    check_opposing(&map, 10);
}

#[test]
fn loops_phi() {
    let ascii_map = r"
              C----D
             /      \
      A-----B--------E
             \      /
              G----F";
    let ways = gurka::ways! { "ABCDEFGBE" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_phi");
    check_opposing(&map, 10);
}

#[test]
fn loops_bow_tie() {
    let ascii_map = r"
              B   F
             / \ / \
            A   C   E
             \ / \ /
              G   D";
    let ways = gurka::ways! { "ABCDEFCGA" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_bow_tie");
    check_opposing(&map, 8);
}

#[test]
fn loops_please_god_why() {
    let ascii_map = r"
              F----G
             /      \
      E--D--C---B----A
          \         /
           I-------H";
    let ways = gurka::ways! { "ABCDEDCFGAHID" => {"highway" => "motorway"} };
    let map = build(ascii_map, 10.0, &ways, "test/data/gurka_please_god_why");
    check_opposing(&map, 12);
}

fn edge_use(map: &Map, begin: &str, end: &str) -> Use {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    find_edge_by_nodes(&reader, &map.nodes, begin, end)
        .1
        .use_type()
}

#[test]
fn loops_use_k_culdesac_false() {
    let ascii_map = r"
          J----I
         /      \
  A--B--C        F--G--H
         \      /\
          D----E  K--L
";
    let ways = gurka::ways! {
        "CDEFIJC" => {"highway" => "residential", "oneway" => "yes"},
        "ABC" => {"highway" => "residential"},
        "FGH" => {"highway" => "residential"},
        "LKF" => {"highway" => "living_street", "oneway" => "yes"},
    };
    let map = build(
        ascii_map,
        100.0,
        &ways,
        "test/data/gurka_use_kCuldesac_false",
    );
    assert_ne!(edge_use(&map, "F", "C"), Use::Culdesac);
}

#[test]
fn loops_use_k_culdesac_true() {
    let ascii_map = r"
          J----I
         /      \
  A--B--C        F
         \      /
          D----E
";
    let ways = gurka::ways! {
        "CDEFIJC" => {"highway" => "residential"},
        "ABC" => {"highway" => "residential"},
    };
    let map = build(
        ascii_map,
        100.0,
        &ways,
        "test/data/gurka_use_kCuldesac_true",
    );
    assert_eq!(edge_use(&map, "C", "F"), Use::Culdesac);
}

#[test]
fn loops_use_k_culdesac_foot_path() {
    let ascii_map = r"
          J----I
         /      \
  A--B--C        F--G--H
         \      /
          D----E
";
    let ways = gurka::ways! {
        "CDEFIJC" => {"highway" => "residential"},
        "ABC" => {"highway" => "residential"},
        "FGH" => {"highway" => "foot_path", "bicycle" => "yes"},
    };
    let map = build(
        ascii_map,
        100.0,
        &ways,
        "test/data/gurka_use_kCuldesac_foot_path",
    );
    assert_eq!(edge_use(&map, "C", "F"), Use::Culdesac);
}

#[test]
fn loops_use_k_culdesac_several_roads_from_one_node() {
    let ascii_map = r"
    J----I
   /      \
  C        F--G--H
   \      /\
    D----E  K--L
";
    let ways = gurka::ways! {
        "CDEFIJC" => {"highway" => "residential"},
        "FGH" => {"highway" => "residential"},
        "FKL" => {"highway" => "residential"},
    };
    let map = build(
        ascii_map,
        100.0,
        &ways,
        "test/data/gurka_use_kCuldesac_several_roads_from_one_node",
    );
    assert_eq!(edge_use(&map, "C", "F"), Use::Culdesac);
}
