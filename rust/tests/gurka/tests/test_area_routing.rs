//! Port of `test/gurka/test_area_routing.cc`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, MutexGuard};

use gurka::detail::map_to_coordinates_default;
use gurka::{
    BuildStage, Map, NodeLayout, Relation, RelationMember, Relations, Ways, buildtiles_stages,
    buildtiles_with, find_edge_by_nodes, find_way, find_way_nodes, way_member,
};
use midgard::pointll::PointLL;
use mjolnir::osmdata::OSMData;
use mjolnir::util::{BuildStats, Counter};
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

const AREA_OPTIONS: [(&str, &str); 2] = [
    ("mjolnir.concurrency", "1"),
    ("mjolnir.pedestrian_areas", "true"),
];

/// `build_stats` is process wide while cargo runs these tests in parallel, so builds that measure
/// it must not overlap other area builds.
fn lock() -> MutexGuard<'static, ()> {
    static STATS: Mutex<()> = Mutex::new(());
    STATS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(layout: &NodeLayout, ways: &Ways, relations: &Relations, workdir: &str) -> Map {
    buildtiles_with(
        layout,
        ways,
        &gurka::Nodes::new(),
        relations,
        workdir,
        AREA_OPTIONS,
    )
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "pedestrian",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    )
}

fn first_path(result: &proto::Api) -> Vec<String> {
    gurka::detail::get_paths(result).swap_remove(0)
}

fn leg_shape(result: &proto::Api) -> Vec<PointLL> {
    midgard::encoded::decode_default(&result.trip.as_ref().unwrap().routes[0].legs[0].shape)
        .unwrap()
}

/// No shape point falls strictly inside the box between L (bottom left) and J (top right).
fn expect_outside_hole(map: &Map, shape: &[PointLL], what: &str) {
    let (min_lng, max_lng) = (map.nodes["L"].lng(), map.nodes["J"].lng());
    let (min_lat, max_lat) = (map.nodes["L"].lat(), map.nodes["J"].lat());
    for p in shape {
        let inside_hole =
            p.lng() > min_lng && p.lng() < max_lng && p.lat() > min_lat && p.lat() < max_lat;
        assert!(
            !inside_hole,
            "route shape crosses the {what} at {},{}",
            p.lng(),
            p.lat()
        );
    }
}

fn relation(members: &[(&str, &str)]) -> Relation {
    Relation {
        members: members
            .iter()
            .map(|(way, role)| RelationMember::new(way_member, way, role))
            .collect(),
        tags: gurka::tags! {"type" => "multipolygon", "highway" => "pedestrian", "area" => "yes"},
    }
}

#[test]
fn area_routing_square_skipped_routes_around_and_statsd() {
    let ascii_map = r"
    F--------G
    |        |
    A----B   |
    |    |   |
    D----C   |
         |   |
         E---H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {"highway" => "pedestrian", "area" => "yes", "name" => "square"},
        "FG" => {"highway" => "footway", "name" => "top"},
        "GH" => {"highway" => "footway", "name" => "right"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "CE" => {"highway" => "footway", "name" => "exit"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    // build_stats is a process-global singleton with no reset, so measure the delta
    // this build contributes rather than an absolute value
    let guard = lock();
    let stats = BuildStats::get();
    let areas_before = stats.count(Counter::CountPedestrianAreas);
    let edges_before = stats.count(Counter::CountPedestrianAreaEdges);
    let failed_before = stats.count(Counter::FailedPedestrianAreas);

    let map = build(
        &layout,
        &ways,
        &Relations::new(),
        "test/data/gurka_area_square",
    );

    // the square generates one traversal, so at least one area and one edge are counted,
    // and a well-formed area is never reported as failed
    assert!(stats.count(Counter::CountPedestrianAreas) - areas_before >= 1);
    assert!(stats.count(Counter::CountPedestrianAreaEdges) - edges_before >= 1);
    assert_eq!(
        stats.count(Counter::FailedPedestrianAreas) - failed_before,
        0
    );
    drop(guard);

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    // we don't want to route the perimeter of an area, so if it is a pedestrian area, do not make
    // edges
    for (from, to) in [("A", "B"), ("B", "C"), ("C", "D"), ("D", "A")] {
        assert!(
            catch_unwind(AssertUnwindSafe(|| find_edge_by_nodes(
                &reader, &map.nodes, from, to
            )))
            .is_err(),
            "found an edge {from}{to}"
        );
    }

    // the route crosses the square through the generated traversal
    let result = route(&map, "F", "E");
    let names = first_path(&result);
    assert_ne!(names, Vec::<String>::new());
    assert_eq!(names.first().unwrap(), "entry");
    assert_eq!(names.last().unwrap(), "exit");
    for n in &names {
        assert_ne!(n, "top");
        assert_ne!(n, "right");
        assert_ne!(n, "bottom");
    }
}

#[test]
fn area_routing_area_bit_is_set() {
    let ascii_map = r"
    A----B
    |    |
    D----C
  ";
    let ways = gurka::ways! {
        "ABCDA" => {"highway" => "pedestrian", "area" => "yes"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);

    // build with pedestrian_areas enabled, stop after parsing ways
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_area_bit_on",
        AREA_OPTIONS,
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    let way = find_way(&map, "ABCDA");
    // we expect the area_bit to be true
    assert!(way.area());
}

#[test]
fn area_routing_area_member_ways_collected() {
    let ascii_map = r"
    A----B
    |    |
    D----C
  ";

    // the member way has no routable tags, so lua discards it during ParseWays
    let ways = gurka::ways! {"ABCDA" => {}};

    // the relation carries the area tags
    let relations = vec![relation(&[("ABCDA", "outer")])];

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let workdir = "test/data/gurka_area_members";

    // run up to ParseRelations, the member way was discarded by lua
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        workdir,
        AREA_OPTIONS,
        BuildStage::Initialize,
        BuildStage::ParseRelations,
    );

    assert!(catch_unwind(AssertUnwindSafe(|| find_way(&map, "ABCDA"))).is_err());

    // run the new stage on top of the partial build
    buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        workdir,
        AREA_OPTIONS,
        BuildStage::ParseAreaWays,
        BuildStage::ParseAreaWays,
    );

    // now the member way was collected with the area bit set
    let way = find_way(&map, "ABCDA");
    assert!(way.area());

    // its geometry was collected too. Coords aren't yet since ParseNodes runs after ParseAreaWays
    let b_nodes = find_way_nodes(&map, "B");
    assert_ne!(b_nodes.len(), 0);
    assert!(!b_nodes[0].node.latlng().is_valid());
}

#[test]
fn area_routing_area_relations_collected() {
    let ascii_map = r"
    A----B
    |    |
    D----C
  ";

    // the member way has no routable tags, so lua discards it during ParseWays
    let ways = gurka::ways! {"ABCDA" => {}};

    // the relation carries the area tags
    let relations = vec![relation(&[("ABCDA", "outer")])];

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let workdir = "test/data/gurka_area_relations";

    // run up to ParseRelations so area_relations is filled and written to temp files
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        workdir,
        AREA_OPTIONS,
        BuildStage::Initialize,
        BuildStage::ParseRelations,
    );

    // load the OSMData from the temp files and check the area relation members
    let tile_dir: String = map.config.get("mjolnir.tile_dir").unwrap();
    let mut osmdata = OSMData::new();
    osmdata.read_from_temp_files(&tile_dir).unwrap();

    // the area relation collected its member way as an outer
    assert_ne!(osmdata.area_relations.len(), 0);
    let way_id = map.way_osm_ids["ABCDA"];
    let found_outer = osmdata
        .area_relations
        .iter()
        .any(|(_, member)| member.way_id == way_id && member.is_outer != 0);
    assert!(found_outer);
}

#[test]
fn area_routing_relation_routes_through() {
    let ascii_map = r"
    W---------X------Y---------Z
    |         |      |         |
    A---------B      M---------N
    |         |      |         |
    |  E---F  |      |  Q---R  |
    |  |   |  |      |  |   |  |
    |  G---H  |      |  S---T  |
    |         |      |         |
    D---------C      P---------O
  ";

    let ways = gurka::ways! {
        "ABCDA" => {},
        "EFHGE" => {},
        "MNO" => {},
        "OPM" => {},
        "QRTSQ" => {},
        "WX" => {"highway" => "footway", "name" => "wx"},
        "XY" => {"highway" => "footway", "name" => "xy"},
        "YZ" => {"highway" => "footway", "name" => "yz"},
        "WA" => {"highway" => "footway", "name" => "wa"},
        "XB" => {"highway" => "footway", "name" => "xb"},
        "YM" => {"highway" => "footway", "name" => "ym"},
        "ZN" => {"highway" => "footway", "name" => "zn"},
    };

    let relations = vec![relation(&[
        ("ABCDA", "outer"),
        ("EFHGE", "inner"),
        ("MNO", "outer"),
        ("OPM", "outer"),
        ("QRTSQ", "inner"),
    ])];

    let layout = map_to_coordinates_default(ascii_map, 10.0);

    let guard = lock();
    let map = build(
        &layout,
        &ways,
        &relations,
        "test/data/gurka_area_relation_route",
    );
    drop(guard);

    let _reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    // a route from one entrance of the left plaza to the other should cross it
    // through the traversal instead of going around via the top street if it is shorter
    let result = route(&map, "A", "B");
    let names = first_path(&result);
    assert_ne!(names, Vec::<String>::new());
    for n in &names {
        assert_ne!(n, "wx");
        assert_ne!(n, "xy");
        assert_ne!(n, "yz");
        assert_ne!(n, "wa");
        assert_ne!(n, "xb");
    }
}

#[test]
fn area_routing_hole_is_avoided() {
    let ascii_map = r"
    F------------G
    |            |
    A------------B
    |            |
    |   I----J   |
    |   |    |   |
    |   L----K   |
    |            |
    D------------C
    |            |
    E------------H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {},
        "IJKLI" => {},
        "FG" => {"highway" => "footway", "name" => "top"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "DE" => {"highway" => "footway", "name" => "exit"},
    };

    let relations = vec![relation(&[("ABCDA", "outer"), ("IJKLI", "inner")])];

    let layout = map_to_coordinates_default(ascii_map, 20.0);

    let guard = lock();
    let map = build(&layout, &ways, &relations, "test/data/gurka_area_hole");
    drop(guard);

    // the route crosses the square but the shape must go around the fountain,
    // never through it: no shape point may fall inside the inner ring
    let result = route(&map, "F", "E");
    expect_outside_hole(&map, &leg_shape(&result), "fountain");
}

#[test]
fn area_routing_tiny_area_keeps_perimeter() {
    let ascii_map = r"
    F---G
    A-B |
    | | |
    D-C |
    E---H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {"highway" => "pedestrian", "area" => "yes", "name" => "tiny"},
        "FG" => {"highway" => "footway", "name" => "top"},
        "GH" => {"highway" => "footway", "name" => "right"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "CE" => {"highway" => "footway", "name" => "exit"},
    };

    // grid size below the 100 m2 threshold
    let layout = map_to_coordinates_default(ascii_map, 2.0);

    let guard = lock();
    let map = build(
        &layout,
        &ways,
        &Relations::new(),
        "test/data/gurka_area_tiny",
    );
    drop(guard);

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    // too small for a traversal, so the perimeter must be routable again: the area
    // bit was cleared and the perimeter generates edges between the entrances
    // (A and C are the graph nodes; B and D are just shape points of those edges)
    find_edge_by_nodes(&reader, &map.nodes, "A", "C");
    // and a route between the entrances uses the perimeter instead of a traversal
    let result = route(&map, "A", "C");
    for n in first_path(&result) {
        assert_eq!(n, "tiny");
    }
}

#[test]
fn area_routing_mapped_paths_inside_skip_generation() {
    let ascii_map = r"
    F--------G
    |        |
    A----B   |
    | \  |   |
    |  M |   |
    |   \|   |
    D----C   |
         |   |
         E---H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {"highway" => "pedestrian", "area" => "yes", "name" => "square"},
        // a footway already mapped across the square, entering at A and leaving at C
        "AMC" => {"highway" => "footway", "name" => "shortcut"},
        "FG" => {"highway" => "footway", "name" => "top"},
        "GH" => {"highway" => "footway", "name" => "right"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "CE" => {"highway" => "footway", "name" => "exit"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let guard = lock();
    let map = build(
        &layout,
        &ways,
        &Relations::new(),
        "test/data/gurka_area_mapped_paths",
    );
    drop(guard);

    // the existing shortcut is used, no traversal was generated on top of it
    let result = route(&map, "F", "E");
    let used_shortcut = first_path(&result).iter().any(|n| n == "shortcut");
    assert!(used_shortcut);
}

#[test]
fn area_routing_synthetic_node_ids_are_not_stored() {
    const K_MAX_REAL_NODE_ID: u64 = 1008;
    let ascii_map = r"
    F--------G
    |        |
    A----B   |
    |    |   |
    D----C   |
         |   |
         E---H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {"highway" => "pedestrian", "area" => "yes", "name" => "square"},
        "FG" => {"highway" => "footway", "name" => "top"},
        "GH" => {"highway" => "footway", "name" => "right"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "CE" => {"highway" => "footway", "name" => "exit"},
    };

    // pinned so that the highest real id is known, the traversal's own nodes are numbered above it
    let max_real = K_MAX_REAL_NODE_ID.to_string();
    let nodes = gurka::nodes! {
        "A" => {"osm_id" => "1001"}, "B" => {"osm_id" => "1002"},
        "C" => {"osm_id" => "1003"}, "D" => {"osm_id" => "1004"},
        "E" => {"osm_id" => "1005"}, "F" => {"osm_id" => "1006"},
        "G" => {"osm_id" => "1007"}, "H" => {"osm_id" => max_real},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let guard = lock();
    let map = buildtiles_with(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/gurka_area_synthetic_node_ids",
        [
            ("mjolnir.concurrency", "1"),
            ("mjolnir.pedestrian_areas", "true"),
            ("mjolnir.keep_all_osm_node_ids", "true"),
        ],
    );
    drop(guard);

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

    // the generated traversal has more shape points than it has real OSM nodes
    let mut found_traversal = false;
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for edge in tile.directed_edges() {
            let info = tile.edgeinfo(edge).unwrap();
            let ids = info.osm_node_ids().unwrap();
            for &id in &ids {
                assert!(
                    id <= K_MAX_REAL_NODE_ID,
                    "synthetic node id {id} leaked into EdgeInfo"
                );
                assert_ne!(
                    id, 0,
                    "the marker for a synthetic node leaked into EdgeInfo"
                );
            }
            found_traversal = found_traversal || ids.len() < info.shape().unwrap().len();
        }
    }
    assert!(found_traversal);
}

#[test]
fn area_routing_way_shared_by_relations() {
    let ascii_map = r"
    F------------G
    |            |
    A------------B
    |            |
    |   I----J   |
    |   |    |   |
    |   L----K   |
    |            |
    D------------C
    |            |
    E------------H
  ";

    let ways = gurka::ways! {
        "ABCDA" => {},
        "IJKLI" => {},
        "FG" => {"highway" => "footway", "name" => "top"},
        "EH" => {"highway" => "footway", "name" => "bottom"},
        "FA" => {"highway" => "footway", "name" => "entry"},
        "DE" => {"highway" => "footway", "name" => "exit"},
        "IJ" => {"highway" => "footway", "name" => "inner_entry"},
    };

    let relations = vec![
        relation(&[("ABCDA", "outer"), ("IJKLI", "inner")]),
        relation(&[("IJKLI", "outer")]),
    ];

    let layout = map_to_coordinates_default(ascii_map, 20.0);

    let guard = lock();
    let stats = BuildStats::get();
    let areas_before = stats.count(Counter::CountPedestrianAreas);
    let failed_before = stats.count(Counter::FailedPedestrianAreas);

    let map = build(
        &layout,
        &ways,
        &relations,
        "test/data/gurka_area_shared_way",
    );

    assert_eq!(stats.count(Counter::CountPedestrianAreas) - areas_before, 2);
    assert_eq!(
        stats.count(Counter::FailedPedestrianAreas) - failed_before,
        0
    );
    drop(guard);

    let result = route(&map, "F", "E");
    expect_outside_hole(&map, &leg_shape(&result), "inner ring");
}
