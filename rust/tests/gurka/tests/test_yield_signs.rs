//! Port of `test/gurka/test_yield_signs.cc`.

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
fn standalone_yield_signs() {
    let workdir = test_utils::resolve("test/data/gurka_yeild_signs");
    std::fs::create_dir_all(&workdir).unwrap();

    let nodes = gurka::nodes! {
        "1" => {"highway" => "give_way", "direction" => "backward"},
        "2" => {"highway" => "give_way", "direction" => "forward"},
        "3" => {"highway" => "give_way"},
        "B" => {"highway" => "give_way", "give_way" => "minor"},
        "O" => {"highway" => "give_way"},
        "4" => {"highway" => "give_way", "direction" => "forward"},
        "5" => {"highway" => "give_way"},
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

    // edges should not be marked with a yield sign as they are not minor
    let (ab, ba) = edges(&graph_reader, &map, "AB", "B");
    assert!(!ab.yield_sign());
    assert!(!ba.yield_sign());

    // CB edge should be marked with a yield sign as there is a yield sign in the backward direction
    let (bc, cb) = edges(&graph_reader, &map, "B1C", "C");
    assert!(!bc.yield_sign());
    assert!(cb.yield_sign());

    // FB should be marked with a yield sign
    let (bf, fb) = edges(&graph_reader, &map, "BF", "F");
    assert!(!bf.yield_sign());
    assert!(fb.yield_sign());

    // BI should be marked with a yield sign
    let (bi, ib) = edges(&graph_reader, &map, "BI", "I");
    assert!(!bi.yield_sign());
    assert!(ib.yield_sign());

    // edge DC should only be marked with a yield sign
    let (dc, cd) = edges(&graph_reader, &map, "D2C", "C");
    assert!(dc.yield_sign());
    assert!(!cd.yield_sign());

    // edges CE should be marked with a yield sign as there is no direction.
    // due to the onewayness on EC, we toss the yield sign
    let (ce, ec) = edges(&graph_reader, &map, "C3E", "E");
    assert!(ce.yield_sign());
    assert!(!ec.yield_sign());

    let (no, on) = edges(&graph_reader, &map, "NO", "O");
    assert!(no.yield_sign());
    assert!(!on.yield_sign());

    let (om, mo) = edges(&graph_reader, &map, "OM", "M");
    assert!(!om.yield_sign());
    assert!(mo.yield_sign());

    let (oq, qo) = edges(&graph_reader, &map, "OQ", "Q");
    assert!(!oq.yield_sign());
    assert!(qo.yield_sign());

    let (ot, to) = edges(&graph_reader, &map, "OT", "T");
    assert!(!to.yield_sign()); // false here due to being a oneway edge
    assert!(!ot.yield_sign());

    let (rm, mr) = edges(&graph_reader, &map, "R4M", "M");
    assert!(rm.yield_sign());
    assert!(!mr.yield_sign());

    let (tu, ut) = edges(&graph_reader, &map, "T5U", "U");
    assert!(tu.yield_sign());
    assert!(!ut.yield_sign()); // no yield sign as we are a oneway road
}
