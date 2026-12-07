//! Port of `test/graphparser.cc`: runs the three parser passes over the committed PBFs and checks
//! the `.bin` outputs and `OSMData`.

// OSM ids are written as in the C++ test
#![allow(clippy::unreadable_literal)]

use std::path::PathBuf;

use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_LCN,
    K_MCN, K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_RCN, K_TAXI_ACCESS,
    K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS, NodeType, RestrictionType,
};
use config::Config;
use mjolnir::osmdata::{OSMBSSNode, OSMData, OSMWayNode};
use mjolnir::osmnode::OSMNode;
use mjolnir::osmway::OSMWay;
use mjolnir::pbfgraphparser::PBFGraphParser;
use mjolnir::seq::Sequence;
use prost::Message;

fn data(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// The per-test temp files (the C++ test shares fixed names in the working directory).
struct Files {
    _dir: tempfile::TempDir,
    ways: String,
    way_nodes: String,
    access: String,
    from_restriction: String,
    to_restriction: String,
    bss_nodes: String,
    linguistic_node: String,
}

impl Files {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
        Self {
            ways: p("test_ways.bin"),
            way_nodes: p("test_way_nodes.bin"),
            access: p("test_access.bin"),
            from_restriction: p("test_from_complex_restrictions.bin"),
            to_restriction: p("test_to_complex_restrictions.bin"),
            bss_nodes: p("test_bss_nodes.bin"),
            linguistic_node: p("test_linguistic_node.bin"),
            _dir: dir,
        }
    }
}

/// `DoConfig` (`test/test_config_gp`).
fn conf() -> Config {
    Config::from_value(serde_json::json!({
        "mjolnir": { "id_table_size": 1000, "tile_dir": "test/data/parser_tiles" }
    }))
    .unwrap()
}

/// `ParseWays` + `ParseRelations` + `ParseNodes` over one PBF.
fn parse(conf: &Config, pbf: &str, f: &Files) -> OSMData {
    let pt = conf.get_child("mjolnir").unwrap();
    let input = vec![data(pbf)];
    let mut osmdata =
        PBFGraphParser::parse_ways(&pt, &input, &f.ways, &f.way_nodes, &f.access).unwrap();
    PBFGraphParser::parse_relations(&pt, &input, &f.from_restriction, &f.to_restriction, &mut osmdata)
        .unwrap();
    PBFGraphParser::parse_nodes(&pt, &input, &f.way_nodes, &f.bss_nodes, &f.linguistic_node, &mut osmdata)
        .unwrap();
    osmdata
}

fn way_nodes_by_id(f: &Files) -> Sequence<OSMWayNode> {
    let mut way_nodes: Sequence<OSMWayNode> = Sequence::open(&f.way_nodes, false).unwrap();
    way_nodes.sort(|a, b| a.node.osmid_ < b.node.osmid_, 2, Sequence::<OSMWayNode>::default_sort_buffer_size()).unwrap();
    way_nodes
}

fn ways_by_id(f: &Files) -> Sequence<OSMWay> {
    let mut ways: Sequence<OSMWay> = Sequence::open(&f.ways, false).unwrap();
    ways.sort(|a, b| a.way_id() < b.way_id(), 2, Sequence::<OSMWay>::default_sort_buffer_size()).unwrap();
    ways
}

fn get_node(node_id: u64, way_nodes: &mut Sequence<OSMWayNode>) -> OSMNode {
    let target = OSMWayNode { node: OSMNode::new(node_id), ..OSMWayNode::default() };
    let found = way_nodes.find(&target, |a, b| a.node.osmid_ < b.node.osmid_).unwrap();
    assert!(found != way_nodes.end(), "Couldn't find node: {node_id}");
    way_nodes.get_at(found).node
}

fn get_way(way_id: u64, ways: &mut Sequence<OSMWay>) -> OSMWay {
    let target = OSMWay::new(way_id);
    let found = ways.find(&target, |a, b| a.way_id() < b.way_id()).unwrap();
    assert!(found != ways.end(), "Couldn't find way: {way_id}");
    ways.get_at(found)
}

const ALL_ACCESS: u32 = (K_AUTO_ACCESS
    | K_HOV_ACCESS
    | K_TAXI_ACCESS
    | K_TRUCK_ACCESS
    | K_BUS_ACCESS
    | K_EMERGENCY_ACCESS
    | K_PEDESTRIAN_ACCESS
    | K_WHEELCHAIR_ACCESS
    | K_BICYCLE_ACCESS
    | K_MOPED_ACCESS
    | K_MOTORCYCLE_ACCESS) as u32;

/// Checks the forward/backward access flags in the C++ order: auto, moped/bus..., as named.
macro_rules! access {
    ($w:expr, $($f:ident = $v:expr),* $(,)?) => {
        $( assert_eq!($w.$f(), $v, concat!(stringify!($f), " of ", stringify!($w))); )*
    };
}

fn bike_network_of(osmdata: &OSMData, way_id: u64, collapse_mtb: bool) -> u32 {
    let mut bike_network = 0u32;
    for b in osmdata.bike_relations.equal_range(way_id) {
        let n = u32::from(b.bike_network);
        if collapse_mtb && n & u32::from(K_MCN) != 0 {
            bike_network |= u32::from(K_MCN);
        } else {
            bike_network |= n;
        }
    }
    bike_network
}

#[test]
fn test_bollards_gates_and_access() {
    let f = Files::new();
    let osmdata = parse(&conf(), "liechtenstein-latest.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);
    let mut ways = ways_by_id(&f);

    // bus access tests.
    let w = get_way(85744121, &mut ways);
    access!(w, auto_forward = false, moped_forward = false, bike_forward = true,
        bus_forward = true, pedestrian_forward = true, pedestrian_backward = true,
        auto_backward = false, moped_backward = false, bike_backward = false, bus_backward = false);

    for id in [86260080u64, 161683833] {
        let w = get_way(id, &mut ways);
        access!(w, auto_forward = true, bike_forward = true, bus_forward = true,
            moped_forward = true, pedestrian_forward = true, pedestrian_backward = true,
            auto_backward = true, bike_backward = true, bus_backward = true, moped_backward = true);
    }

    // We split set the uses at bollards and gates.
    assert!(get_node(392700757, &mut way_nodes).intersection(), "Bollard not marked as intersection.");
    assert!(get_node(376947468, &mut way_nodes).intersection(), "Gate not marked as intersection.");

    // Is a gate with foot and bike flags set; however, access is private.
    let node = get_node(2949666866, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Gate);
    assert_eq!(node.access(), ALL_ACCESS);

    // block
    let node = get_node(1819036441, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Bollard);
    assert_eq!(node.access(), u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS));

    // border control
    let node = get_node(3256854624, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::BorderControl);
    assert_eq!(node.access(), ALL_ACCESS);

    // has bike tag but all should have access
    let node = get_node(696222071, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.access(), ALL_ACCESS);

    // Is a bollard with no flags set.
    let node = get_node(569645326, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Bollard);
    assert_eq!(node.access(), u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS));

    // Is a bollard=block with foot flag set.
    let node = get_node(1819036441, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Bollard);
    assert_eq!(node.access(), u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS));

    let way_25452580 = get_way(25452580, &mut ways);
    assert_eq!(bike_network_of(&osmdata, 25452580, false), u32::from(K_RCN), "rcn not marked on way 25452580.");
    assert_eq!(way_25452580.bike_network(), 0, "rcn not marked on way 25452580.");

    let way_74584853 = get_way(74584853, &mut ways);
    let bn = bike_network_of(&osmdata, 74584853, true);
    assert!(
        bn & u32::from(K_MCN) != 0 && bn & u32::from(K_LCN) != 0 && way_74584853.bike_network() == 0,
        "lcn and mtb not marked on way 74584853."
    );

    let way_75786176 = get_way(75786176, &mut ways);
    let bn = bike_network_of(&osmdata, 75786176, true);
    assert!(
        bn & u32::from(K_MCN) != 0 && bn & u32::from(K_RCN) != 0 && way_75786176.bike_network() == 0,
        "rcn and mtb not marked on way 75786176."
    );
}

#[test]
fn test_removable_bollards() {
    let f = Files::new();
    parse(&conf(), "rome.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);

    // Is a bollard=rising is saved as a gate...with foot flag and bike set.
    let node = get_node(2425784125, &mut way_nodes);
    assert!(node.intersection(), "Rising Bollard not marked as intersection.");
    assert_eq!(node.type_(), NodeType::Gate);
    assert_eq!(node.access(), ALL_ACCESS);
}

#[test]
fn test_bicycle_traffic_signals() {
    let f = Files::new();
    parse(&conf(), "nyc.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);
    let node = get_node(42439096, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.traffic_signal());
}

#[test]
fn test_exits() {
    let f = Files::new();
    let osmdata = parse(&conf(), "harrisburg.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);

    let node = get_node(33698177, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.has_ref());
    assert_eq!(osmdata.node_names.name(node.ref_index()), "51A-B", "Ref not set correctly .");

    let node = get_node(1901353894, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.has_ref());
    assert_eq!(osmdata.node_names.name(node.name_index()), "Harrisburg East", "node name not set correctly .");

    let node = get_node(462240654, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(osmdata.node_names.name(node.exit_to_index()), "PA441", "node exit_to not set correctly .");
}

#[test]
fn test_baltimore_area() {
    let f = Files::new();
    let osmdata = parse(&conf(), "baltimore.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(216240466, &mut ways);
    access!(w, auto_forward = false, bus_forward = false, moped_forward = false,
        bike_forward = true, pedestrian_forward = true, pedestrian_backward = true,
        auto_backward = false, bus_backward = false, moped_backward = false, bike_backward = true);

    let w = get_way(138388359, &mut ways);
    access!(w, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = true,
        bus_backward = true, moped_backward = true, bike_backward = true);

    let w = get_way(133689121, &mut ways);
    access!(w, auto_forward = false, bus_forward = false, moped_forward = false,
        bike_forward = false, pedestrian_forward = true, pedestrian_backward = true,
        auto_backward = false, bus_backward = false, moped_backward = false, bike_backward = false);

    let w = get_way(49641455, &mut ways);
    access!(w, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = false,
        bus_backward = false, moped_backward = false, bike_backward = false);

    let w = get_way(192573108, &mut ways);
    access!(w, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = true,
        bus_backward = true, moped_backward = true, bike_backward = true);

    let mut way_nodes = way_nodes_by_id(&f);
    let node = get_node(49473254, &mut way_nodes);
    assert!(node.intersection(), "Toll Booth 49473254");
    assert_eq!(node.type_(), NodeType::TollBooth, "Toll Booth 49473254");

    let res = osmdata.restrictions.equal_range(98040438);
    assert!(!res.is_empty(), "Failed to find 98040438 restriction.");
    for r in res {
        if r.to() == 6003340 {
            assert_eq!(r.via(), 2123388822, "98040438 restriction test failed for to: 6003340");
            assert_eq!(r.type_(), RestrictionType::NoLeftTurn);
        } else if r.to() == 98040438 {
            assert_eq!(r.via(), 2123388822, "98040438 restriction test failed for to: 98040438");
            assert_eq!(r.type_(), RestrictionType::NoUTurn);
        } else {
            panic!("98040438 restriction test failed.");
        }
    }
}

#[test]
fn test_bike() {
    let f = Files::new();
    parse(&conf(), "bike.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(6885577, &mut ways);
    access!(w, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = false,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = true,
        bus_backward = true, moped_backward = true, bike_backward = true);

    let w = get_way(156539494, &mut ways);
    access!(w, auto_forward = false, bus_forward = false, moped_forward = false,
        bike_forward = true, pedestrian_forward = false, pedestrian_backward = false,
        auto_backward = false, bus_backward = false, moped_backward = false, bike_backward = false);

    let w = get_way(6885404, &mut ways);
    access!(w, auto_forward = false, bus_forward = false, moped_forward = false,
        bike_forward = true, pedestrian_forward = false, pedestrian_backward = false,
        auto_backward = false, bus_backward = false, moped_backward = false, bike_backward = true);

    let w2 = get_way(156539492, &mut ways);
    access!(w2, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = false,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = true,
        bus_backward = true, moped_backward = true, bike_backward = false);

    // (the C++ checks way_156539492's pedestrian flags inside the 156539491 block too)
    let w = get_way(156539491, &mut ways);
    access!(w, auto_forward = true, bus_forward = true, moped_forward = true, bike_forward = true);
    access!(w2, pedestrian_forward = true, pedestrian_backward = true);
    access!(w, auto_backward = true, bus_backward = true, moped_forward = true, bike_backward = true);
}

#[test]
fn test_bus() {
    let f = Files::new();
    parse(&conf(), "bus.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(14327599, &mut ways);
    access!(w, auto_forward = false, moped_forward = false, bus_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = false,
        moped_backward = false, bus_backward = false, bike_backward = true);

    let w = get_way(87358588, &mut ways);
    access!(w, auto_forward = false, moped_forward = false, bus_forward = false,
        bike_forward = true, pedestrian_forward = true, pedestrian_backward = true,
        auto_backward = false, moped_backward = false, bus_backward = false, bike_backward = true);

    let w = get_way(49771553, &mut ways);
    access!(w, auto_forward = true, moped_forward = true, bus_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = true,
        moped_backward = true, bus_backward = true, bike_backward = true);

    let w = get_way(225895737, &mut ways);
    access!(w, auto_forward = true, moped_forward = true, bus_forward = true, bike_forward = true,
        pedestrian_forward = true, pedestrian_backward = true, auto_backward = false,
        moped_backward = false, bus_backward = false, bike_backward = false);
}

/// The parse half of `TestImportBssNode`: the Rome bike share station lands in
/// `bss_nodes.bin` with its serialized `BikeShareStationInfo`.
#[test]
fn test_import_bss_node_parse() {
    let mut c = conf();
    c.put("mjolnir.import_bike_share_stations", &true).unwrap();
    let f = Files::new();
    let osmdata = parse(&c, "rome.osm.pbf", &f);

    let bss: Sequence<OSMBSSNode> = Sequence::open(&f.bss_nodes, false).unwrap();
    let infos: Vec<proto::BikeShareStationInfo> = bss
        .iter()
        .map(|n| {
            assert_eq!(n.node.type_(), NodeType::BikeShare);
            proto::BikeShareStationInfo::decode(osmdata.node_names.name_bytes(n.bss_info_index))
                .unwrap()
        })
        .collect();
    assert!(
        infos.iter().any(|i| i.r#ref == "2"
            && i.network == "Atac Bikesharing"
            && i.capacity == 13
            && i.operator == "ATAC"),
        "the Atac station is missing: {infos:?}"
    );
}

#[test]
#[ignore = "needs Wave 3 graph build (GraphBuilder::BuildEdges/Build, BssBuilder::Build)"]
fn test_import_bss_node() {
    // C++: after parsing rome.osm.pbf with import_bike_share_stations, BuildEdges + Build +
    // BssBuilder::Build, the last node of local tile 759649 is a kBikeShare node with 4 bss
    // connection edges (pedestrian/pedestrian, pedestrian/pedestrian, pedestrian/bicycle,
    // bicycle/pedestrian), each kPavedRough, CycleLane::kNone, kResidential, Use::kRoad, with a
    // kBssInfo tagged value {ref "2", network "Atac Bikesharing", capacity 13, operator "ATAC"},
    // and the two end nodes' last two edges are the matching bss connections.
    panic!("GraphBuilder / BssBuilder are ported in Wave 3 (C4)");
}

/// Output bytes do not depend on the rayon thread count (PLAN §2.4b).
#[test]
fn test_output_independent_of_thread_count() {
    let run = |threads: usize| {
        let f = Files::new();
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| parse(&conf(), "liechtenstein-latest.osm.pbf", &f));
        let read = |p: &str| std::fs::read(p).unwrap();
        (
            read(&f.ways),
            read(&f.way_nodes),
            read(&f.access),
            read(&f.from_restriction),
            read(&f.to_restriction),
            read(&f.linguistic_node),
        )
    };
    assert!(run(1) == run(4), "outputs differ between 1 and 4 threads");
}
