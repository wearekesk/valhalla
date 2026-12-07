//! Port of `test/gurka/test_stop_signs.cc`.

use std::collections::HashMap;

use baldr::DirectedEdge;
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{BuildStage, Map, Nodes, find_edge};
use midgard::pointll::PointLL;

fn build_pbf_map(workdir: &str, nodes: &Nodes) -> Map {
    let ascii_map = r"

               F        G         H                 P
               |        |         |                 |
               |        |/-----2--D--------L--------M-----4--R--------S
      A--------B-----1--C                           |
               |        |\-----3--E--------N--------O--------T-----5--U
               |        |         |                 |
               I        J         K                 Q
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "B1C" => {"highway" => "primary"},
        "C3E" => {"highway" => "primary", "oneway" => "yes"},
        "EN" => {"highway" => "primary", "oneway" => "yes"},
        "NO" => {"highway" => "primary", "oneway" => "yes"},
        "OT" => {"highway" => "primary", "oneway" => "yes"},
        "T5U" => {"highway" => "primary", "oneway" => "yes"},
        "ML" => {"highway" => "primary", "oneway" => "yes"},
        "SR" => {"highway" => "primary", "oneway" => "yes"},
        "R4M" => {"highway" => "primary", "oneway" => "yes"},
        "LD" => {"highway" => "primary", "oneway" => "yes"},
        "D2C" => {"highway" => "primary", "oneway" => "yes"},
        "DH" => {"highway" => "residential"},
        "EK" => {"highway" => "residential"},
        "CG" => {"highway" => "residential"},
        "CJ" => {"highway" => "residential"},
        "BF" => {"highway" => "residential"},
        "BI" => {"highway" => "residential"},
        "OQ" => {"highway" => "residential"},
        "OM" => {"highway" => "residential"},
        "MP" => {"highway" => "residential"},
    };

    let gridsize = 100.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.107_937_4, 52.088_717_4));

    let pbf_filename = format!("{workdir}/map.pbf");
    build_pbf(&layout, &ways, nodes, &Vec::new(), &pbf_filename, true).unwrap();

    Map {
        config: Config::default(),
        nodes: layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    }
}

fn edges(reader: &GraphReader, map: &Map, way: &str, end: &str) -> (DirectedEdge, DirectedEdge) {
    let (_, edge, _, opp) = find_edge(reader, &map.nodes, way, end);
    (*edge.expect("edge"), *opp.expect("opposing edge"))
}

#[test]
fn standalone_stop_signs() {
    let workdir = test_utils::resolve("test/data/gurka_stop_signs");
    std::fs::create_dir_all(&workdir).unwrap();

    let nodes = gurka::nodes! {
        "1" => {"highway" => "stop", "direction" => "backward"},
        "2" => {"highway" => "stop", "direction" => "forward"},
        "3" => {"highway" => "stop"},
        "B" => {"highway" => "stop", "stop" => "minor"},
        "O" => {"highway" => "stop"},
        "4" => {"highway" => "stop", "direction" => "forward"},
        "5" => {"highway" => "stop"},
    };
    let mut map = build_pbf_map(&workdir, &nodes);

    let sqlite = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    let pt = &mut map.config;
    pt.put("mjolnir.tile_dir", &format!("{workdir}/tiles"))
        .unwrap();
    pt.put("mjolnir.admin", &sqlite).unwrap();

    let input_files = vec![format!("{workdir}/map.pbf")];
    mjolnir::build_tile_set::build_tile_set(
        pt,
        &input_files,
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    let graph_reader = GraphReader::new(&pt.get_child("mjolnir").unwrap()).unwrap();

    // edges should not be marked with a stop sign as they are not minor
    let (ab, ba) = edges(&graph_reader, &map, "AB", "B");
    assert!(!ab.stop_sign());
    assert!(!ba.stop_sign());

    // CB edge should be marked with a stop sign as there is a stop sign in the backward direction
    let (bc, cb) = edges(&graph_reader, &map, "B1C", "C");
    assert!(!bc.stop_sign());
    assert!(cb.stop_sign());

    // FB should be marked with a stop sign
    let (bf, fb) = edges(&graph_reader, &map, "BF", "F");
    assert!(!bf.stop_sign());
    assert!(fb.stop_sign());

    // BI should be marked with a stop sign
    let (bi, ib) = edges(&graph_reader, &map, "BI", "I");
    assert!(!bi.stop_sign());
    assert!(ib.stop_sign());

    // edge DC should only be marked with a stop sign
    let (dc, cd) = edges(&graph_reader, &map, "D2C", "C");
    assert!(dc.stop_sign());
    assert!(!cd.stop_sign());

    // edges CE should be marked with a stop sign as there is no direction.
    // due to the onewayness on EC, we toss the stop sign
    let (ce, ec) = edges(&graph_reader, &map, "C3E", "E");
    assert!(ce.stop_sign());
    assert!(!ec.stop_sign());

    let (no, on) = edges(&graph_reader, &map, "NO", "O");
    assert!(no.stop_sign());
    assert!(!on.stop_sign());

    let (om, mo) = edges(&graph_reader, &map, "OM", "M");
    assert!(!om.stop_sign());
    assert!(mo.stop_sign());

    let (oq, qo) = edges(&graph_reader, &map, "OQ", "Q");
    assert!(!oq.stop_sign());
    assert!(qo.stop_sign());

    let (ot, to) = edges(&graph_reader, &map, "OT", "T");
    assert!(!to.stop_sign()); // false here due to being a oneway edge
    assert!(!ot.stop_sign());

    let (rm, mr) = edges(&graph_reader, &map, "R4M", "M");
    assert!(rm.stop_sign());
    assert!(!mr.stop_sign());

    let (tu, ut) = edges(&graph_reader, &map, "T5U", "U");
    assert!(tu.stop_sign());
    assert!(!ut.stop_sign()); // no stop sign as we are a oneway road
}
