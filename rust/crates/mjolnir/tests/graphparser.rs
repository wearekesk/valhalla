//! Port of `test/graphparser.cc`: runs the three parser passes over the committed PBFs and checks
//! the `.bin` outputs and `OSMData`.

// OSM ids are written as in the C++ test
#![allow(clippy::unreadable_literal)]

use std::path::PathBuf;

use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_LCN, K_MCN,
    K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_RCN, K_TAXI_ACCESS, K_TRUCK_ACCESS,
    K_WHEELCHAIR_ACCESS, NodeType, RestrictionType,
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
    PBFGraphParser::parse_relations(
        &pt,
        &input,
        &f.from_restriction,
        &f.to_restriction,
        &mut osmdata,
    )
    .unwrap();
    PBFGraphParser::parse_nodes(
        &pt,
        &input,
        &f.way_nodes,
        &f.bss_nodes,
        &f.linguistic_node,
        &mut osmdata,
    )
    .unwrap();
    osmdata
}

fn way_nodes_by_id(f: &Files) -> Sequence<OSMWayNode> {
    let mut way_nodes: Sequence<OSMWayNode> = Sequence::open(&f.way_nodes, false).unwrap();
    way_nodes
        .sort(
            |a, b| a.node.osmid_ < b.node.osmid_,
            2,
            Sequence::<OSMWayNode>::default_sort_buffer_size(),
        )
        .unwrap();
    way_nodes
}

fn ways_by_id(f: &Files) -> Sequence<OSMWay> {
    let mut ways: Sequence<OSMWay> = Sequence::open(&f.ways, false).unwrap();
    ways.sort(
        |a, b| a.way_id() < b.way_id(),
        2,
        Sequence::<OSMWay>::default_sort_buffer_size(),
    )
    .unwrap();
    ways
}

fn get_node(node_id: u64, way_nodes: &mut Sequence<OSMWayNode>) -> OSMNode {
    let target = OSMWayNode {
        node: OSMNode::new(node_id),
        ..OSMWayNode::default()
    };
    let found = way_nodes
        .find(&target, |a, b| a.node.osmid_ < b.node.osmid_)
        .unwrap();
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
#[allow(clippy::too_many_lines)]
fn graph_parser_test_bollards_gates_and_access() {
    let f = Files::new();
    let osmdata = parse(&conf(), "liechtenstein-latest.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);
    let mut ways = ways_by_id(&f);

    // bus access tests.
    let w = get_way(85744121, &mut ways);
    access!(
        w,
        auto_forward = false,
        moped_forward = false,
        bike_forward = true,
        bus_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        moped_backward = false,
        bike_backward = false,
        bus_backward = false
    );

    for id in [86260080u64, 161683833] {
        let w = get_way(id, &mut ways);
        access!(
            w,
            auto_forward = true,
            bike_forward = true,
            bus_forward = true,
            moped_forward = true,
            pedestrian_forward = true,
            pedestrian_backward = true,
            auto_backward = true,
            bike_backward = true,
            bus_backward = true,
            moped_backward = true
        );
    }

    // We split set the uses at bollards and gates.
    assert!(
        get_node(392700757, &mut way_nodes).intersection(),
        "Bollard not marked as intersection."
    );
    assert!(
        get_node(376947468, &mut way_nodes).intersection(),
        "Gate not marked as intersection."
    );

    // Is a gate with foot and bike flags set; however, access is private.
    let node = get_node(2949666866, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Gate);
    assert_eq!(node.access(), ALL_ACCESS);

    // block
    let node = get_node(1819036441, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Bollard);
    assert_eq!(
        node.access(),
        u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS)
    );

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
    assert_eq!(
        node.access(),
        u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS)
    );

    // Is a bollard=block with foot flag set.
    let node = get_node(1819036441, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(node.type_(), NodeType::Bollard);
    assert_eq!(
        node.access(),
        u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS)
    );

    let way_25452580 = get_way(25452580, &mut ways);
    assert_eq!(
        bike_network_of(&osmdata, 25452580, false),
        u32::from(K_RCN),
        "rcn not marked on way 25452580."
    );
    assert_eq!(
        way_25452580.bike_network(),
        0,
        "rcn not marked on way 25452580."
    );

    let way_74584853 = get_way(74584853, &mut ways);
    let bn = bike_network_of(&osmdata, 74584853, true);
    assert!(
        bn & u32::from(K_MCN) != 0
            && bn & u32::from(K_LCN) != 0
            && way_74584853.bike_network() == 0,
        "lcn and mtb not marked on way 74584853."
    );

    let way_75786176 = get_way(75786176, &mut ways);
    let bn = bike_network_of(&osmdata, 75786176, true);
    assert!(
        bn & u32::from(K_MCN) != 0
            && bn & u32::from(K_RCN) != 0
            && way_75786176.bike_network() == 0,
        "rcn and mtb not marked on way 75786176."
    );
}

#[test]
fn graph_parser_test_removable_bollards() {
    let f = Files::new();
    parse(&conf(), "rome.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);

    // Is a bollard=rising is saved as a gate...with foot flag and bike set.
    let node = get_node(2425784125, &mut way_nodes);
    assert!(
        node.intersection(),
        "Rising Bollard not marked as intersection."
    );
    assert_eq!(node.type_(), NodeType::Gate);
    assert_eq!(node.access(), ALL_ACCESS);
}

#[test]
fn graph_parser_test_bicycle_traffic_signals() {
    let f = Files::new();
    parse(&conf(), "nyc.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);
    let node = get_node(42439096, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.traffic_signal());
}

#[test]
fn graph_parser_test_exits() {
    let f = Files::new();
    let osmdata = parse(&conf(), "harrisburg.osm.pbf", &f);
    let mut way_nodes = way_nodes_by_id(&f);

    let node = get_node(33698177, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.has_ref());
    assert_eq!(
        osmdata.node_names.name(node.ref_index()),
        "51A-B",
        "Ref not set correctly ."
    );

    let node = get_node(1901353894, &mut way_nodes);
    assert!(node.intersection());
    assert!(node.has_ref());
    assert_eq!(
        osmdata.node_names.name(node.name_index()),
        "Harrisburg East",
        "node name not set correctly ."
    );

    let node = get_node(462240654, &mut way_nodes);
    assert!(node.intersection());
    assert_eq!(
        osmdata.node_names.name(node.exit_to_index()),
        "PA441",
        "node exit_to not set correctly ."
    );
}

#[test]
fn graph_parser_test_baltimore_area() {
    let f = Files::new();
    let osmdata = parse(&conf(), "baltimore.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(216240466, &mut ways);
    access!(
        w,
        auto_forward = false,
        bus_forward = false,
        moped_forward = false,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        bus_backward = false,
        moped_backward = false,
        bike_backward = true
    );

    let w = get_way(138388359, &mut ways);
    access!(
        w,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = true,
        bus_backward = true,
        moped_backward = true,
        bike_backward = true
    );

    let w = get_way(133689121, &mut ways);
    access!(
        w,
        auto_forward = false,
        bus_forward = false,
        moped_forward = false,
        bike_forward = false,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        bus_backward = false,
        moped_backward = false,
        bike_backward = false
    );

    let w = get_way(49641455, &mut ways);
    access!(
        w,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        bus_backward = false,
        moped_backward = false,
        bike_backward = false
    );

    let w = get_way(192573108, &mut ways);
    access!(
        w,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = true,
        bus_backward = true,
        moped_backward = true,
        bike_backward = true
    );

    let mut way_nodes = way_nodes_by_id(&f);
    let node = get_node(49473254, &mut way_nodes);
    assert!(node.intersection(), "Toll Booth 49473254");
    assert_eq!(node.type_(), NodeType::TollBooth, "Toll Booth 49473254");

    let res = osmdata.restrictions.equal_range(98040438);
    assert!(!res.is_empty(), "Failed to find 98040438 restriction.");
    for r in res {
        if r.to() == 6003340 {
            assert_eq!(
                r.via(),
                2123388822,
                "98040438 restriction test failed for to: 6003340"
            );
            assert_eq!(r.type_(), RestrictionType::NoLeftTurn);
        } else if r.to() == 98040438 {
            assert_eq!(
                r.via(),
                2123388822,
                "98040438 restriction test failed for to: 98040438"
            );
            assert_eq!(r.type_(), RestrictionType::NoUTurn);
        } else {
            panic!("98040438 restriction test failed.");
        }
    }
}

#[test]
fn graph_parser_test_bike() {
    let f = Files::new();
    parse(&conf(), "bike.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(6885577, &mut ways);
    access!(
        w,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = false,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = true,
        bus_backward = true,
        moped_backward = true,
        bike_backward = true
    );

    let w = get_way(156539494, &mut ways);
    access!(
        w,
        auto_forward = false,
        bus_forward = false,
        moped_forward = false,
        bike_forward = true,
        pedestrian_forward = false,
        pedestrian_backward = false,
        auto_backward = false,
        bus_backward = false,
        moped_backward = false,
        bike_backward = false
    );

    let w = get_way(6885404, &mut ways);
    access!(
        w,
        auto_forward = false,
        bus_forward = false,
        moped_forward = false,
        bike_forward = true,
        pedestrian_forward = false,
        pedestrian_backward = false,
        auto_backward = false,
        bus_backward = false,
        moped_backward = false,
        bike_backward = true
    );

    let w2 = get_way(156539492, &mut ways);
    access!(
        w2,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = false,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = true,
        bus_backward = true,
        moped_backward = true,
        bike_backward = false
    );

    // (the C++ checks way_156539492's pedestrian flags inside the 156539491 block too)
    let w = get_way(156539491, &mut ways);
    access!(
        w,
        auto_forward = true,
        bus_forward = true,
        moped_forward = true,
        bike_forward = true
    );
    access!(w2, pedestrian_forward = true, pedestrian_backward = true);
    access!(
        w,
        auto_backward = true,
        bus_backward = true,
        moped_forward = true,
        bike_backward = true
    );
}

#[test]
fn graph_parser_test_bus() {
    let f = Files::new();
    parse(&conf(), "bus.osm.pbf", &f);
    let mut ways = ways_by_id(&f);

    let w = get_way(14327599, &mut ways);
    access!(
        w,
        auto_forward = false,
        moped_forward = false,
        bus_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        moped_backward = false,
        bus_backward = false,
        bike_backward = true
    );

    let w = get_way(87358588, &mut ways);
    access!(
        w,
        auto_forward = false,
        moped_forward = false,
        bus_forward = false,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        moped_backward = false,
        bus_backward = false,
        bike_backward = true
    );

    let w = get_way(49771553, &mut ways);
    access!(
        w,
        auto_forward = true,
        moped_forward = true,
        bus_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = true,
        moped_backward = true,
        bus_backward = true,
        bike_backward = true
    );

    let w = get_way(225895737, &mut ways);
    access!(
        w,
        auto_forward = true,
        moped_forward = true,
        bus_forward = true,
        bike_forward = true,
        pedestrian_forward = true,
        pedestrian_backward = true,
        auto_backward = false,
        moped_backward = false,
        bus_backward = false,
        bike_backward = false
    );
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
#[allow(clippy::too_many_lines)]
fn graph_parser_test_import_bss_node() {
    use baldr::graphconstants::{CycleLane, RoadClass, Surface, TaggedValue, Use};
    let f = Files::new();
    let tile_dir = tempfile::tempdir().unwrap();
    let mut c = Config::from_value(serde_json::json!({
        "mjolnir": { "id_table_size": 1000, "tile_dir": tile_dir.path().to_str().unwrap() }
    }))
    .unwrap();
    c.put("mjolnir.import_bike_share_stations", &true).unwrap();
    let osmdata = parse(&c, "rome.osm.pbf", &f);
    let p = |s: &String| PathBuf::from(s);
    let extra = |n: &str| tile_dir.path().join(n);
    let tiles = mjolnir::graphbuilder::build_edges(
        &c,
        &p(&f.ways),
        &p(&f.way_nodes),
        &extra("nodes.bin"),
        &extra("edges.bin"),
    )
    .unwrap();
    mjolnir::graphbuilder::build(
        &c,
        &osmdata,
        &p(&f.ways),
        &p(&f.way_nodes),
        &extra("nodes.bin"),
        &extra("edges.bin"),
        &extra("edge_shapes.bin"),
        &extra("edge_node_ids.bin"),
        &p(&f.from_restriction),
        &p(&f.to_restriction),
        &p(&f.linguistic_node),
        &tiles,
    )
    .unwrap();
    mjolnir::bssbuilder::build(&c, &osmdata, &p(&f.bss_nodes)).unwrap();

    let level = u32::from(baldr::TileHierarchy::levels().last().unwrap().level);
    let tile = mjolnir::graphtilebuilder::read_tile(
        tile_dir.path(),
        baldr::GraphId::new(759649, level, 0),
    )
    .unwrap()
    .unwrap();
    let count = tile.header().nodecount() as usize;
    let node = tile.node(count - 1).unwrap();
    assert_eq!(
        node.node_type(),
        NodeType::BikeShare,
        "The added node is not bike share"
    );
    assert_eq!(
        node.edge_count(),
        4,
        "The bike share node must have 4 outbound edges"
    );

    let ped = u32::from(K_PEDESTRIAN_ACCESS);
    let bike = u32::from(K_BICYCLE_ACCESS);
    let check = |idx: usize, fwd: u32, rev: u32| {
        let e = tile.directededge(idx).unwrap();
        assert!(
            e.bss_connection(),
            "The bike share node's edges is not a bss connection"
        );
        assert!(
            e.forwardaccess() & fwd != 0,
            "The edge's forwardaccess is incorrect"
        );
        assert!(
            e.reverseaccess() & rev != 0,
            "The edge's reverseaccess is incorrect"
        );
        assert_eq!(e.surface(), Surface::PavedRough);
        assert_eq!(e.cyclelane(), CycleLane::None);
        assert_eq!(e.classification(), RoadClass::Residential);
        assert_eq!(e.use_type(), Use::Road);
        let tags = tile.edgeinfo(e).unwrap().get_tags().unwrap();
        let info = tags
            .iter()
            .find(|(t, _)| *t == TaggedValue::BssInfo)
            .expect("BSS Tag TaggedValue::kBssInfo not found in EdgeInfo");
        let info = proto::BikeShareStationInfo::decode(info.1.as_slice()).unwrap();
        assert_eq!(info.r#ref, "2");
        assert_eq!(info.network, "Atac Bikesharing");
        assert_eq!(info.capacity, 13);
        assert_eq!(info.operator, "ATAC");
    };
    let bss = node.edge_index() as usize;
    check(bss, ped, ped);
    check(bss + 1, ped, ped);
    check(bss + 2, ped, bike);
    check(bss + 3, bike, ped);

    let end1 = tile
        .node_by_id(tile.directededge(bss).unwrap().endnode())
        .unwrap();
    let (c1, i1) = (end1.edge_count() as usize, end1.edge_index() as usize);
    check(i1 + c1 - 1, ped, ped);
    check(i1 + c1 - 2, bike, ped);
    let end2 = tile
        .node_by_id(tile.directededge(bss + 1).unwrap().endnode())
        .unwrap();
    let (c2, i2) = (end2.edge_count() as usize, end2.edge_index() as usize);
    check(i2 + c2 - 1, ped, ped);
    check(i2 + c2 - 2, ped, bike);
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
