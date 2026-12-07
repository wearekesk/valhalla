//! Port of `test/gurka/test_ramps_tc.cc`.

#![allow(clippy::too_many_lines)]

use baldr::{RoadClass, Use};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{
    NodeLayout, Nodes, Relation, RelationMember, Relations, buildtiles, buildtiles_with,
    do_action_waypoints, find_edge_by_nodes, node_member, way_member,
};
use proto::options::Action;
use proto::trip_leg::Use as TripLegUse;

fn route(map: &gurka::Map, from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        std::iter::empty::<(&str, &str)>(),
        None,
        None,
        "break",
        None,
    )
}

fn legs(result: &proto::Api) -> &[proto::TripLeg] {
    &result.trip.as_ref().unwrap().routes[0].legs
}

fn edge(leg: &proto::TripLeg, i: usize) -> &proto::trip_leg::Edge {
    leg.node[i].edge.as_ref().unwrap()
}

fn reader(map: &gurka::Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

fn check_edge_classification(
    graph_reader: &GraphReader,
    nodes: &NodeLayout,
    b: &str,
    e: &str,
    rc: RoadClass,
) {
    let edge = find_edge_by_nodes(graph_reader, nodes, b, e).1;
    assert_eq!(edge.classification(), rc, "{b}{e}");
}

fn check_edge_use(graph_reader: &GraphReader, nodes: &NodeLayout, b: &str, e: &str, tc: Use) {
    let edge = find_edge_by_nodes(graph_reader, nodes, b, e).1;
    assert_eq!(edge.use_type(), tc, "{b}{e}");
}

#[test]
fn ramps_t_cs_test_tc_no_infer() {
    let gridsize_metres = 100.0;

    let ascii_map = r"
            E D
            | |
            Q P
           /| |\
          / | | \
      L--R--F-C--O--K
            | |
      I-----G-B--N--J
            | | /
            | |/
            | M
            | |
            H A
";

    let ways = gurka::ways! {
        "AM" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "5",
            "turn:lanes" => "through|through|right",
        },
        "MB" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "5",
            "internal_intersection" => "true",
            "turn:lanes" => "left|through|through",
        },
        "MN" => {
            "highway" => "primary_link",
            "oneway" => "yes",
            "internal_intersection" => "true",
            "turn_channel" => "true",
        },
        "OP" => {
            "highway" => "primary",
            "oneway" => "yes",
            "internal_intersection" => "true",
            "turn_channel" => "true",
        },
        "QR" => {
            "highway" => "primary_link",
            "oneway" => "yes",
            "internal_intersection" => "false",
            "turn_channel" => "false",
        },
        "EQ" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "4",
            "turn:lanes" => "reverse|left|through|right",
        },
        "QF" => {
            "highway" => "primary",
            "oneway" => "yes",
            "lanes" => "4",
            "turn:lanes" => "reverse|left|through|right",
        },
        "BC" => {"highway" => "primary", "oneway" => "yes", "internal_intersection" => "true"},
        "CP" => {"highway" => "primary", "oneway" => "yes"},
        "PD" => {"highway" => "primary", "oneway" => "yes"},
        "FG" => {"highway" => "primary", "oneway" => "yes", "internal_intersection" => "true"},
        "GH" => {"highway" => "primary", "oneway" => "yes"},
        "IG" => {"highway" => "primary", "oneway" => "yes"},
        "GB" => {"highway" => "primary", "oneway" => "yes", "internal_intersection" => "true"},
        "BN" => {"highway" => "primary", "oneway" => "yes", "internal_intersection" => "true"},
        "NJ" => {"highway" => "primary", "oneway" => "yes"},
        "KO" => {"highway" => "primary", "oneway" => "yes"},
        "OC" => {"highway" => "primary", "oneway" => "yes"},
        "CF" => {"highway" => "primary", "oneway" => "yes", "internal_intersection" => "true"},
        "FR" => {"highway" => "primary", "oneway" => "yes"},
        "RL" => {"highway" => "primary", "oneway" => "yes"},
    };

    let relations: Relations = vec![
        Relation {
            members: vec![
                RelationMember::new(way_member, "MB", "from"),
                RelationMember::new(way_member, "BN", "to"),
                RelationMember::new(node_member, "B", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "no_right_turn"},
        },
        Relation {
            members: vec![
                RelationMember::new(way_member, "BC", "from"),
                RelationMember::new(way_member, "CF", "to"),
                RelationMember::new(node_member, "C", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
        },
    ];

    let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/gurka_ramps_tc_no_infer",
        [
            (
                "mjolnir.data_processing.infer_internal_intersections",
                "false",
            ),
            ("mjolnir.data_processing.infer_turn_channels", "false"),
            ("mjolnir.reclassify_links", "false"),
        ],
    );

    let result = route(&map, "A", "J");
    assert_eq!(legs(&result).len(), 1);
    let leg = &legs(&result)[0];
    gurka::assert::raw::expect_path(&result, &["AM", "MN", "NJ"], "");
    assert_eq!(edge(leg, 1).r#use(), TripLegUse::KRampUse);
    assert!(!edge(leg, 1).internal_intersection);

    let result = route(&map, "K", "D");
    assert_eq!(legs(&result).len(), 1);
    let leg = &legs(&result)[0];
    gurka::assert::raw::expect_path(&result, &["KO", "OP", "PD"], "");
    assert_eq!(edge(leg, 1).r#use(), TripLegUse::KTurnChannelUse);
    assert!(!edge(leg, 1).internal_intersection);

    let result = route(&map, "E", "L");
    assert_eq!(legs(&result).len(), 1);
    let leg = &legs(&result)[0];
    gurka::assert::raw::expect_path(&result, &["EQ", "QR", "RL"], "");
    assert_eq!(edge(leg, 1).r#use(), TripLegUse::KRampUse);
    assert!(!edge(leg, 1).internal_intersection);

    let result = route(&map, "A", "D");
    assert_eq!(legs(&result).len(), 1);
    let leg = &legs(&result)[0];
    gurka::assert::raw::expect_path(&result, &["AM", "MB", "BC", "CP", "PD"], "");
    assert_eq!(edge(leg, 1).r#use(), TripLegUse::KRoadUse);
    assert!(edge(leg, 1).internal_intersection);
}

const INFER_MAP: &str = r"

      A---B-------------------------------C------D
           \                             /
            \            F J            /
             \           | |           /
              \          | |          /
               \         | |         /
                \        | |        /
                 --E-----G-K-----N--
                    \    | |    /
                     \   | |   /
                      \  | |  /
                       \ | | /
                         H L
                         | |
                         | |
                         | |
                         I M


";

fn infer_ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {"highway" => "motorway", "oneway" => "yes"},
        "BC" => {"highway" => "motorway", "oneway" => "yes"},
        "CD" => {"highway" => "motorway", "oneway" => "yes"},

        "BE" => {"highway" => "motorway_link", "oneway" => "yes"},
        "EG" => {"highway" => "motorway_link", "oneway" => "yes"},
        "EH" => {"highway" => "motorway_link", "oneway" => "yes"},
        "GK" => {"highway" => "motorway_link", "oneway" => "yes"},
        "FG" => {"highway" => "primary", "oneway" => "yes"},
        "GH" => {"highway" => "primary", "oneway" => "yes"},
        "HI" => {"highway" => "primary", "oneway" => "yes"},
        "ML" => {"highway" => "primary", "oneway" => "yes"},
        "LK" => {"highway" => "primary", "oneway" => "yes"},
        "KJ" => {"highway" => "primary", "oneway" => "yes"},
        "KN" => {"highway" => "motorway_link", "oneway" => "yes"},
        "LN" => {"highway" => "motorway_link", "oneway" => "yes"},
        "NC" => {"highway" => "motorway_link", "oneway" => "yes"},
    }
}

fn check_infer_route(map: &gurka::Map) {
    let result = route(map, "A", "J");
    assert_eq!(legs(&result).len(), 1);
    let leg = &legs(&result)[0];
    gurka::assert::raw::expect_path(&result, &["AB", "BE", "EG", "GK", "KJ"], "");

    assert_eq!(edge(leg, 0).r#use(), TripLegUse::KRoadUse);
    assert!(!edge(leg, 0).internal_intersection);

    assert_eq!(edge(leg, 1).r#use(), TripLegUse::KRampUse);
    assert!(!edge(leg, 1).internal_intersection);

    assert_eq!(edge(leg, 2).r#use(), TripLegUse::KRampUse);
    assert!(!edge(leg, 2).internal_intersection);

    assert_eq!(edge(leg, 3).r#use(), TripLegUse::KTurnChannelUse);
    assert!(edge(leg, 3).internal_intersection);

    assert_eq!(edge(leg, 4).r#use(), TripLegUse::KRoadUse);
    assert!(!edge(leg, 4).internal_intersection);

    gurka::assert::raw::expect_maneuver_begin_path_indexes(&result, &[0, 1, 4, 5]);

    // Verify that we are marking the internal edge.  If not, there will be a continue instruction
    let maneuver_index = 2;
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left onto KJ.",
        "Turn left. Then You will arrive at your destination.",
        "Turn left onto KJ.",
        "Turn left onto KJ. Then You will arrive at your destination.",
        "Continue for 50 meters.",
    );
}

#[test]
fn ramps_t_cs_test_tc_infer() {
    let gridsize_metres = 10.0;
    // the C++ test declares these junction tags but builds without them
    let _nodes = gurka::nodes! {"B" => {"highway" => "motorway_junction", "ref" => "4"}};

    let layout = map_to_coordinates_default(INFER_MAP, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &infer_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_tc_infer",
        [
            (
                "mjolnir.data_processing.infer_internal_intersections",
                "true",
            ),
            ("mjolnir.data_processing.infer_turn_channels", "true"),
            ("mjolnir.reclassify_links", "true"),
        ],
    );

    check_infer_route(&map);
}

#[test]
fn ramps_no_reclass_test_tc_infer() {
    let gridsize_metres = 10.0;
    // the C++ test declares these junction tags but builds without them
    let _nodes = gurka::nodes! {"B" => {"highway" => "motorway_junction", "ref" => "4"}};

    let layout = map_to_coordinates_default(INFER_MAP, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &infer_ways(),
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_tc_infer_no_reclass",
        [
            (
                "mjolnir.data_processing.infer_internal_intersections",
                "true",
            ),
            ("mjolnir.data_processing.infer_turn_channels", "true"),
            ("mjolnir.reclassify_links", "false"),
        ],
    );

    // check that motorway links were not reclassified
    let graph_reader = reader(&map);
    for (b, e) in [
        ("B", "E"),
        ("E", "G"),
        ("E", "H"),
        ("G", "K"),
        ("K", "N"),
        ("L", "N"),
        ("N", "C"),
    ] {
        check_edge_classification(&graph_reader, &layout, b, e, RoadClass::Motorway);
    }

    check_edge_use(&graph_reader, &layout, "G", "K", Use::TurnChannel);

    check_infer_route(&map);
}

const REFS_MAP: &str = r"
  A------------B-------------C-----------D
                \     G     /
                 \    |    K----------L
     I------------J   |   /
                   \  |  /
                    \ | /
                     \|/
                      F
                      |
                      |
                      E
  ";

fn check_refs_classification(map: &gurka::Map, layout: &NodeLayout) {
    let graph_reader = reader(map);

    // check that ramp classification from M1 to M2 wasn't confused by the tertiary road
    check_edge_classification(&graph_reader, layout, "B", "J", RoadClass::Trunk);
    check_edge_classification(&graph_reader, layout, "J", "F", RoadClass::Trunk);

    // check that ramp classification from M2 to M1 wasn't confused by the tertiary road
    check_edge_classification(&graph_reader, layout, "F", "K", RoadClass::Trunk);
    check_edge_classification(&graph_reader, layout, "K", "C", RoadClass::Trunk);
}

#[test]
fn link_reclassification_test_use_refs() {
    // Check that linkreclassification algorithm takes into account 'ref' tag
    let gridsize_metres = 10.0;

    let ways = gurka::ways! {
        // motorway road M1
        "ABCD" => {"highway" => "motorway", "ref" => "M1"},
        // trunk road M2
        "EFG" => {"highway" => "trunk", "ref" => "M2"},
        // link from M1 to M2
        "BJF" => {"highway" => "motorway_link", "ref" => "M2", "oneway" => "yes"},
        // some tertiary road
        "IJ" => {"highway" => "tertiary"},
        // link from M2 to M1
        "FKC" => {"highway" => "motorway_link", "ref" => "M2", "oneway" => "yes"},
        // some tertiary road
        "KL" => {"highway" => "tertiary"},
    };

    let layout = map_to_coordinates_default(REFS_MAP, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_use_refs",
        [("mjolnir.reclassify_links", "true")],
    );
    check_refs_classification(&map, &layout);
}

#[test]
fn link_reclassification_test_use_dest_refs() {
    // Check that linkreclassification algorithm takes into account 'destination:ref' tag
    let gridsize_metres = 10.0;

    let ways = gurka::ways! {
        // motorway road M1
        "ABCD" => {"highway" => "motorway", "ref" => "M1"},
        // trunk road M2
        "EFG" => {"highway" => "trunk", "ref" => "M2"},
        // link from M1 to M2
        "BJF" => {"highway" => "motorway_link", "destination:ref" => "M2", "oneway" => "yes"},
        // some tertiary road
        "IJ" => {"highway" => "tertiary"},
        // link from M2 to M1
        "FKC" => {"highway" => "motorway_link", "destination:ref" => "M1", "oneway" => "yes"},
        // some tertiary road
        "KL" => {"highway" => "tertiary"},
    };

    let layout = map_to_coordinates_default(REFS_MAP, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_use_dest_refs",
        [("mjolnir.reclassify_links", "true")],
    );
    check_refs_classification(&map, &layout);
}

#[test]
fn link_reclassification_test_hierarchical_reclass() {
    // Check that final road classes of links will be higher or equal to the classes of their
    // children
    let gridsize_metres = 10.0;

    let ascii_map = r"
  A--------B-------------------------------------C
            \                             D
             \                            |
              G-------------H-------------E
              |             |             |
          I---J---K         |             F
                        L---M---N
  ";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "motorway"},
        "DEF" => {"highway" => "trunk"},
        "BGHE" => {"highway" => "motorway_link", "oneway" => "yes"},
        "GJ" => {"highway" => "motorway_link", "oneway" => "yes"},
        "HM" => {"highway" => "motorway_link", "oneway" => "yes"},
        "IJK" => {"highway" => "secondary"},
        "LMN" => {"highway" => "tertiary"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_hierarchical_reclass",
        [("mjolnir.reclassify_links", "true")],
    );
    let graph_reader = reader(&map);

    // BG leads to 3 roads, make sure that the best classification was chosen
    check_edge_classification(&graph_reader, &layout, "B", "G", RoadClass::Trunk);
    // GJ leads to only one secondary road
    check_edge_classification(&graph_reader, &layout, "G", "J", RoadClass::Secondary);
    // GH lead to 2 road, make sure that the best classification was chosen
    check_edge_classification(&graph_reader, &layout, "G", "H", RoadClass::Trunk);
    // HM leads to only one tertiary road
    check_edge_classification(&graph_reader, &layout, "H", "M", RoadClass::Tertiary);
    // HE leads to only one trunk road
    check_edge_classification(&graph_reader, &layout, "H", "E", RoadClass::Trunk);
}

#[test]
fn link_reclassification_test_acyclic_graph() {
    // Check that all links will be reclassified correctly in case when some nodes have several
    // inbound links and some nodes have several outbound links (when link graph is an acyclic graph
    // that is not a tree)
    let gridsize_metres = 10.0;

    let ascii_map = r"
                                         A------B-----C
                                                |         D
                   G                M           |         |
                   |               / \          J---------E
                   |              /   \        /          |
                   H-----N-------L-----K-------           F
                   |     |
                   |   O-P-R
                   I
  ";

    let ways = gurka::ways! {
        "GHI" => {"highway" => "motorway"},
        "ABC" => {"highway" => "primary"},
        "DEF" => {"highway" => "secondary"},
        "OPR" => {"highway" => "tertiary"},

        "BJ" => {"highway" => "motorway_link", "oneway" => "yes"},
        "EJ" => {"highway" => "motorway_link", "oneway" => "yes"},
        "JK" => {"highway" => "motorway_link", "oneway" => "yes"},
        "KL" => {"highway" => "motorway_link", "oneway" => "yes"},
        "KM" => {"highway" => "motorway_link", "oneway" => "yes"},
        "ML" => {"highway" => "motorway_link", "oneway" => "yes"},
        "LN" => {"highway" => "motorway_link", "oneway" => "yes"},
        "NH" => {"highway" => "motorway_link", "oneway" => "yes"},
        "NP" => {"highway" => "motorway_link", "oneway" => "yes"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramps_acyclic_graph",
        [("mjolnir.reclassify_links", "true")],
    );
    let graph_reader = reader(&map);

    check_edge_classification(&graph_reader, &layout, "B", "J", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "J", "K", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "K", "L", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "K", "M", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "M", "L", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "L", "N", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "N", "H", RoadClass::Primary);
    check_edge_classification(&graph_reader, &layout, "N", "P", RoadClass::Tertiary);
    check_edge_classification(&graph_reader, &layout, "E", "J", RoadClass::Secondary);
}

#[test]
fn ramps_t_cs_slip_lane() {
    // slip lane logic applies if link is long enough(> 200m at the moment) so gridsize should be
    // super small
    let gridsize_metres = 100.0;
    let ascii_map = r"
                Z
                |
  K__M_____W____C____D___E____N
      \         |        /
        \__Y    |      ^
            \   B     /
            |   |   F
            |   | /
             \  A
              \ |
                X
    ";

    let ways = gurka::ways! {
        "XABCZ" => {"highway" => "primary", "name" => "M1"},
        "KMWCDEN" => {"highway" => "primary", "name" => "M2"},
        "AFE" => {"highway" => "primary_link", "oneway" => "yes"},
        "XYM" => {"highway" => "primary_link", "oneway" => "yes"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize_metres);

    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_ramp_vs_turn_channel_slip_lane",
    );

    let graph_reader = reader(&map);
    check_edge_use(&graph_reader, &layout, "A", "E", Use::TurnChannel);
    check_edge_use(&graph_reader, &layout, "X", "M", Use::TurnChannel);
}
