//! Port of `test/gurka/test_traffic_signals.cc`.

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

fn node_signal(reader: &GraphReader, node_id: baldr::GraphId) -> bool {
    let tile = reader.get_graph_tile(node_id).unwrap();
    tile.node_by_id(node_id).unwrap().traffic_signal()
}

#[test]
fn standalone_traffic_signals() {
    let workdir = test_utils::resolve("test/data/gurka_traffic_signals");
    std::fs::create_dir_all(&workdir).unwrap();

    let nodes = gurka::nodes! {
        "1" => {"highway" => "traffic_signals", "traffic_signals:direction" => "backward"},
        "2" => {"highway" => "traffic_signals", "traffic_signals:direction" => "forward"},
        "3" => {"highway" => "traffic_signals"},
        "B" => {"highway" => "traffic_signals"},
        "O" => {"highway" => "traffic_signals"},
        "4" => {"highway" => "traffic_signals", "traffic_signals:direction" => "forward"},
        "5" => {"highway" => "traffic_signals"},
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
    let r = &graph_reader;

    // edges should not be marked with a signal, but the B node should.
    let (ab, ba) = edges(r, &map, "AB", "B");
    assert!(node_signal(r, ab.endnode()));
    assert!(!ab.traffic_signal());
    assert!(!ba.traffic_signal());
    assert!(!node_signal(r, ba.endnode()));

    // edge CB should only be marked with a signal
    let (bc, cb) = edges(r, &map, "B1C", "C");
    assert!(!node_signal(r, bc.endnode()));
    assert!(!bc.traffic_signal());
    assert!(cb.traffic_signal());

    // edge DC should only be marked with a signal
    let (dc, cd) = edges(r, &map, "D2C", "C");
    assert!(!node_signal(r, dc.endnode()));
    assert!(dc.traffic_signal());
    assert!(!cd.traffic_signal());

    // edges CE and EC should be marked with a signal as there is no direction.
    // due to the onewayness on EC, we toss the signal
    let (ce, ec) = edges(r, &map, "C3E", "E");
    assert!(!node_signal(r, ce.endnode()));
    assert!(ce.traffic_signal());
    assert!(!ec.traffic_signal());

    let (no, on) = edges(r, &map, "NO", "O");
    assert!(node_signal(r, no.endnode()));
    assert!(!no.traffic_signal());
    assert!(!on.traffic_signal());

    let (om, mo) = edges(r, &map, "OM", "M");
    assert!(!om.traffic_signal());
    assert!(!mo.traffic_signal());

    let (oq, qo) = edges(r, &map, "OQ", "Q");
    assert!(!oq.traffic_signal());
    assert!(!qo.traffic_signal());

    // no traffic signal should exist at the end nodes, but should have one on the edge for RM
    let (rm, mr) = edges(r, &map, "R4M", "M");
    assert!(!node_signal(r, rm.endnode()));
    assert!(rm.traffic_signal());
    assert!(!mr.traffic_signal());
    assert!(!node_signal(r, rm.endnode()));

    // no traffic signal should exist at the end nodes, but should have one on the edge for TU.
    // Testing lack of traffic_signals:direction for oneways.
    let (tu, ut) = edges(r, &map, "T5U", "U");
    assert!(!node_signal(r, tu.endnode()));
    assert!(tu.traffic_signal());
    assert!(!ut.traffic_signal());
    assert!(!node_signal(r, ut.endnode()));
}
