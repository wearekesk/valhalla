//! Port of `test/gurka/test_parse_osm.cc`.

use baldr::{NodeType, RoadClass, Surface, Use};
use gurka::detail::map_to_coordinates_default;
use gurka::{BuildStage, Relations, buildtiles_stages, find_way, find_way_nodes};

fn concurrency() -> [(&'static str, &'static str); 1] {
    [("mjolnir.concurrency", "1")]
}

#[test]
fn parse_ways_osm_way_marshalling() {
    let ascii_map = r"A----B----C----D----E----F";
    let ways = gurka::ways! {
        "AB" => {
            "highway" => "residential",
            "maxspeed" => "120",
            "lanes" => "4",
            "surface" => "gravel",
            "tunnel" => "yes",
        },
        "BC" => {"highway" => "motorway", "maxspeed" => "141"},
        "CD" => {"highway" => "motorway", "maxspeed" => "254"},
        "DE" => {"highway" => "motorway", "maxspeed" => "5"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);

    // stop after parsing ways so we can assert on the raw OSMWay structs
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_parse_ways",
        concurrency(),
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    let way = find_way(&map, "AB");
    assert_eq!(way.road_class(), RoadClass::Residential);
    assert_eq!(way.speed_limit(), 120);
    assert_eq!(way.speed(), 120);
    assert_eq!(way.lanes(), 4);
    assert_eq!(way.surface(), Surface::Gravel);
    assert!(way.tunnel());

    // speeds above kMaxOSMSpeed are clamped by OSMWay::set_speed/set_speed_limit
    let clamped = find_way(&map, "BC");
    assert_eq!(clamped.speed_limit(), 140);
    assert_eq!(clamped.speed(), 140);

    let clamped_high = find_way(&map, "CD");
    assert_eq!(clamped_high.speed_limit(), 140);
    assert_eq!(clamped_high.speed(), 140);

    // lua's normalize_speed tosses speeds below 10 kph before they reach C++
    let tossed = find_way(&map, "DE");
    assert_eq!(tossed.speed_limit(), 0);
}

#[test]
fn parse_ways_surface_laterite_and_clay() {
    let ascii_map = r"A----B----C----D";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "surface" => "laterite"},
        "BC" => {"highway" => "residential", "surface" => "clay"},
        "CD" => {"highway" => "residential", "surface" => "mud"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);

    // stop after parsing ways so we can assert on the raw OSMWay structs
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_parse_ways_surface",
        concurrency(),
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    // laterite and clay should fall into the same bucket as mud/dirt/earth/ground
    // rather than being left unclassified (has_surface_ == false)
    assert_eq!(find_way(&map, "AB").surface(), Surface::Dirt);
    assert_eq!(find_way(&map, "BC").surface(), Surface::Dirt);
    assert_eq!(find_way(&map, "CD").surface(), Surface::Dirt);
}

#[test]
fn parse_ways_surface_synthetic_and_natural() {
    let ascii_map = r"A----B----C----D----E----F----G----H";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "surface" => "rubber"},
        "BC" => {"highway" => "residential", "surface" => "acrylic"},
        "CD" => {"highway" => "residential", "surface" => "plastic"},
        "DE" => {"highway" => "residential", "surface" => "stone"},
        "EF" => {"highway" => "residential", "surface" => "soil"},
        "FG" => {"highway" => "residential", "surface" => "rock"},
        "GH" => {"highway" => "residential", "surface" => "artificial_turf"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_parse_ways_surface_2",
        concurrency(),
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    assert_eq!(find_way(&map, "AB").surface(), Surface::Paved);
    assert_eq!(find_way(&map, "BC").surface(), Surface::Paved);
    assert_eq!(find_way(&map, "CD").surface(), Surface::Paved);
    assert_eq!(find_way(&map, "DE").surface(), Surface::PavedRough);
    assert_eq!(find_way(&map, "EF").surface(), Surface::Dirt);
    assert_eq!(find_way(&map, "FG").surface(), Surface::Path);
    assert_eq!(find_way(&map, "GH").surface(), Surface::Path);
}

#[test]
fn parse_nodes_two_phase_way_nodes_fill() {
    let ascii_map = r"
    A----B----C
         |
         D
  ";
    let ways = gurka::ways! {
        "ABC" => {"highway" => "residential"},
        "BD" => {"highway" => "residential"},
    };
    let nodes = gurka::nodes! {
        "A" => {"osm_id" => "10"},
        "B" => {"barrier" => "gate"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let workdir = "test/data/gurka_parse_way_nodes";

    let map = buildtiles_stages(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        workdir,
        concurrency(),
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    // after parsing ways the way nodes only carry the node id, the position within the way and
    // whether the node is a way endpoint - the node pass hasn't seen coords or node tags yet
    {
        let b_nodes = find_way_nodes(&map, "B");
        assert_eq!(b_nodes.len(), 2);
        for way_node in &b_nodes {
            assert!(!way_node.node.latlng().is_valid());
            assert_ne!(way_node.node.type_(), NodeType::Gate);
            // endpoint of BD but interior shape point of ABC
            assert_eq!(
                way_node.node.intersection(),
                way_node.way_shape_node_index == 0
            );
        }
    }

    // run only the node parsing stage on top of the partial build
    buildtiles_stages(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        workdir,
        concurrency(),
        BuildStage::ParseNodes,
        BuildStage::ParseNodes,
    );

    // now both copies of B have coords, the gate type and are flagged as an intersection since
    // two ways reference the node
    {
        let b_nodes = find_way_nodes(&map, "B");
        assert_eq!(b_nodes.len(), 2);
        for way_node in &b_nodes {
            assert!((way_node.node.latlng().lat() - map.nodes["B"].lat()).abs() <= 1e-6);
            assert!((way_node.node.latlng().lng() - map.nodes["B"].lng()).abs() <= 1e-6);
            assert_eq!(way_node.node.type_(), NodeType::Gate);
            assert!(way_node.node.intersection());
        }

        // dead ends stay flagged as intersections
        let a_nodes = find_way_nodes(&map, "A");
        assert_eq!(a_nodes.len(), 1);
        assert!(a_nodes[0].node.intersection());
        assert!(a_nodes[0].node.latlng().is_valid());
    }
}

#[test]
fn parse_ways_conflicting_handlers_follow_lua_assignment_order() {
    let ascii_map = r"A----B----C";
    let ways = gurka::ways! {
        // graph.lua overwrites the user's road_class in place and assigns use after it, so the
        // use=platform handler's kServiceOther wins
        "AB" => {"highway" => "platform", "road_class" => "0"},
        // the user's internal_intersection precedes the lua-derived tagged_internal_intersection
        "BC" => {
            "highway" => "primary",
            "internal_intersection" => "false",
            "junction" => "intersection",
        },
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_stages(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_parse_ways_handler_order",
        [
            ("mjolnir.concurrency", "1"),
            ("mjolnir.include_platforms", "true"),
            (
                "mjolnir.data_processing.infer_internal_intersections",
                "false",
            ),
        ],
        BuildStage::Initialize,
        BuildStage::ParseWays,
    );

    let platform = find_way(&map, "AB");
    assert_eq!(platform.use_(), Use::Platform);
    assert_eq!(platform.road_class(), RoadClass::ServiceOther);

    assert!(find_way(&map, "BC").internal());
}
