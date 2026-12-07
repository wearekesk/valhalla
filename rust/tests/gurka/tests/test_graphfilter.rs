//! Port of `test/gurka/test_graphfilter.cc`.

#![allow(clippy::too_many_lines)]

use std::panic::AssertUnwindSafe;
use std::sync::{Mutex, MutexGuard};

use baldr::GraphId;
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates;
use gurka::{
    Map, NodeLayout, Nodes, Relation, RelationMember, Relations, Ways, buildtiles_with, find_edge,
    find_edge_by_nodes, find_edge_with, find_node, node_member, way_member,
};
use midgard::pointll::PointLL;
use proto::options::Action;

const WORK_DIR: &str = "test/data/gurka_graphfilter";

// every test rebuilds the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    include_pedestrian: &str,
) -> Map {
    let admin = format!(
        "{}test/data/language_admin.sqlite",
        test_utils::source_dir()
    );
    buildtiles_with(
        layout,
        ways,
        nodes,
        relations,
        WORK_DIR,
        [
            ("mjolnir.admin", admin.as_str()),
            ("mjolnir.include_pedestrian", include_pedestrian),
        ],
    )
}

fn reader(map: &Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

fn route(map: &Map, waypoints: &[&str], costing: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn relation(members: &[(gurka::RelationMemberType, &str, &str)], tags: gurka::Tags) -> Relation {
    Relation {
        members: members
            .iter()
            .map(|(t, r, role)| RelationMember::new(*t, r, role))
            .collect(),
        tags,
    }
}

/// Both directions of the edge are missing (`EXPECT_EQ(edge, nullptr)`) or present.
fn expect_edges(found: &gurka::FoundEdge, present: bool) {
    assert_eq!(found.1.is_some(), present);
    assert_eq!(found.3.is_some(), present);
}

#[test]
fn standalone_simple_filter() {
    let _guard = lock();
    let gridsize_metres = 10.0;

    let ascii_map = r"

             M              P         R              W    Y
             |              |         |              |    |
             |              |         |              |    |
        A----B----C----D----E----F----G----H----I----J----K----L
                  |    |         |         |    |         |
                  |    |         Q----S----T    |         |
                  N    O              |         V         X
                                      |
                                      U
  ";

    let ways = gurka::ways! {
        "ABCDEFGHIJKL" => {"highway" => "residential", "osm_id" => "100", "name" => "East Fort Avenue"},
        "BM" => {"highway" => "residential", "osm_id" => "101", "name" => "Hull Street"},
        "CN" => {
            "highway" => "residential",
            "osm_id" => "102",
            "name" => "Latrobe Park Terrace",
            "oneway" => "yes",
        },
        "DO" => {"highway" => "footway", "osm_id" => "103", "foot" => "yes"},
        "EP" => {
            "highway" => "residential",
            "osm_id" => "104",
            "name" => "Cooksie Street",
            "oneway" => "yes",
        },
        "FQ" => {"highway" => "footway", "osm_id" => "105", "foot" => "yes"},
        "QST" => {"highway" => "footway", "osm_id" => "106", "foot" => "yes"},
        "SU" => {"highway" => "footway", "osm_id" => "107", "foot" => "yes"},
        "GR" => {"highway" => "residential", "osm_id" => "108", "name" => "Towson Street"},
        "HT" => {"highway" => "footway", "osm_id" => "109", "foot" => "yes"},
        "IV" => {"highway" => "footway", "osm_id" => "110", "foot" => "yes"},
        "JW" => {"highway" => "residential", "osm_id" => "111", "name" => "Richardson Street"},
        "YKX" => {"highway" => "residential", "osm_id" => "112", "name" => "Andre Street"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-76.59223, 39.26825),
    );
    let map = build(&layout, &ways, &Nodes::new(), &Relations::new(), "false");

    // all footways will be deleted.  check for DO
    {
        let graph_reader = reader(&map);
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "DO",
            "O",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, false);
    }

    let result = route(&map, &["A", "L"], "auto");
    gurka::assert::raw::expect_path(&result, &["East Fort Avenue"; 7], "");

    // reconvert again, but include pedestrian edges
    let map = build(&layout, &ways, &Nodes::new(), &Relations::new(), "true");

    // all footways will not be deleted
    {
        let graph_reader = reader(&map);
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "DO",
            "O",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, true);
    }

    // more edges will exist
    let result = route(&map, &["A", "L"], "auto");
    gurka::assert::raw::expect_path(&result, &["East Fort Avenue"; 11], "");
}

#[test]
fn standalone_simple_filter2() {
    let _guard = lock();
    let gridsize_metres = 10.0;

    let ascii_map = r"

        J----K----L----M----------------------N
        |    |    |    |                      |
        |    H    I    |                      |
        |    |    |    |                      |
        A----B----C----D----E------------F----G
        |              |     \          /     |
        |              |      \        /      |
        O              P       Q------R       S
  ";

    let ways = gurka::ways! {
        "JKLMN" => {
            "highway" => "secondary",
            "osm_id" => "100",
            "bicycle" => "no",
            "foot" => "no",
            "name" => "Vondellaan",
            "oneway" => "yes",
        },
        "ABCDEFG" => {"highway" => "cycleway", "osm_id" => "101", "oneway" => "yes"},
        "JAO" => {
            "highway" => "residential",
            "osm_id" => "102",
            "bicycle" => "no",
            "foot" => "no",
            "name" => "Croesestraat",
            "oneway" => "yes",
            "oneway:bicycle" => "no",
        },
        "BHK" => {"highway" => "cycleway", "osm_id" => "103", "oneway" => "yes"},
        "CIL" => {"highway" => "footway", "osm_id" => "104"},
        "MDP" => {"highway" => "service", "osm_id" => "105", "access" => "private"},
        "EQRF" => {"highway" => "service", "osm_id" => "106", "access" => "delivery", "oneway" => "yes"},
        "NG" => {"highway" => "unclassified", "osm_id" => "107", "name" => "Oosterkade"},
        "GS" => {"highway" => "cycleway", "osm_id" => "108"},
    };

    let nodes = gurka::nodes! {
        "H" => {"highway" => "traffic_signals"},
        "I" => {"highway" => "traffic_signals", "traffic_signals:direction" => "backward"},
    };

    let layout = map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(5.11668, 52.07826));
    let map = build(&layout, &ways, &nodes, &Relations::new(), "false");

    // CIL should be deleted
    {
        let graph_reader = reader(&map);
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "CIL",
            "L",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, false);
    }

    let result = route(&map, &["J", "N"], "auto");
    gurka::assert::raw::expect_path(&result, &["Vondellaan", "Vondellaan", "Vondellaan"], "");

    // reconvert again, but include pedestrian edges
    let map = build(&layout, &ways, &nodes, &Relations::new(), "true");
    let graph_reader = reader(&map);

    // CIL should not be deleted
    {
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "CIL",
            "L",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, true);
    }

    // should have an extra edge since CIL was not deleted
    let result = route(&map, &["J", "N"], "auto");
    gurka::assert::raw::expect_path(
        &result,
        &["Vondellaan", "Vondellaan", "Vondellaan", "Vondellaan"],
        "",
    );
}

#[test]
fn standalone_filter_test_complex_restrictions_signals() {
    let _guard = lock();
    let gridsize_metres = 10.0;

    let ascii_map = r"
                          L
                          |
                          |
                          M--N
                          |  |
                          |  |
       A------------------B--C----D-----------E
       |                  |  |
       F------------------G--H----I-----------J
                          |
                          |
                          K
  ";

    let ways = gurka::ways! {
        "ED" => {"highway" => "primary", "osm_id" => "100", "oneway" => "yes", "name" => "East Houston Street"},
        "DCB" => {"highway" => "primary", "osm_id" => "101", "oneway" => "yes", "name" => "East Houston Street"},
        "BA" => {"highway" => "primary", "osm_id" => "102", "oneway" => "yes", "name" => "East Houston Street"},
        "AF" => {"highway" => "tertiary", "osm_id" => "103"},
        "FG" => {"highway" => "primary", "osm_id" => "104", "oneway" => "yes", "name" => "East Houston Street"},
        "GHI" => {"highway" => "primary", "osm_id" => "105", "oneway" => "yes", "name" => "East Houston Street"},
        "IJ" => {"highway" => "primary", "osm_id" => "106", "oneway" => "yes", "name" => "East Houston Street"},
        "LMB" => {"highway" => "tertiary", "osm_id" => "107", "name" => "Avenue B"},
        "BG" => {"highway" => "tertiary", "osm_id" => "108", "name" => "Avenue B"},
        "GK" => {"highway" => "tertiary", "osm_id" => "109", "name" => "Avenue B"},
        "MN" => {"highway" => "footway", "osm_id" => "110", "foot" => "yes"},
        "NCH" => {"highway" => "footway", "osm_id" => "111", "foot" => "yes"},
    };

    let relations = vec![relation(
        &[
            (way_member, "DCB", "from"),
            (way_member, "BG", "via"),
            (way_member, "GHI", "to"),
        ],
        gurka::tags! {"type" => "restriction", "restriction" => "no_u_turn"},
    )];

    let nodes = gurka::nodes! {
        "M" => {"highway" => "traffic_signals"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.98311, 40.72122),
    );
    let map = build(&layout, &ways, &nodes, &relations, "false");
    let _graph_reader = reader(&map);

    // even though we filitered pedestrian edges, make sure the restriction is not deleted.
    let result = route(&map, &["E", "I"], "auto");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "East Houston Street",
            "East Houston Street",
            "East Houston Street",
            "East Houston Street",
            "AF",
            "East Houston Street",
            "East Houston Street",
            "East Houston Street",
        ],
        "",
    );

    // even though we filitered pedestrian edges, make sure we don't split at the traffic signal
    let result = route(&map, &["L", "K"], "auto");
    gurka::assert::raw::expect_path(&result, &["Avenue B"; 4], "");
}

#[test]
fn standalone_filter_test_simple_restrictions() {
    let _guard = lock();
    let gridsize_metres = 10.0;

    let ascii_map = "


     H----------D----------I
               / \\
              /   \\
     J-------E-----C-------K
            /\t    \\
           F\t     B
           |         |
           |         |
           |         |
           G         A
  ";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "primary", "osm_id" => "100", "oneway" => "yes", "name" => "Washington Avenue"},
        "DEFG" => {"highway" => "primary", "osm_id" => "101", "oneway" => "yes", "name" => "Washington Avenue"},
        "HD" => {"highway" => "tertiary", "osm_id" => "102", "name" => "State Street"},
        "DI" => {"highway" => "tertiary", "osm_id" => "103", "name" => "T Street"},
        "JECK" => {"highway" => "footway", "osm_id" => "104", "foot" => "yes"},
    };

    let relations = vec![relation(
        &[
            (way_member, "ABCD", "from"),
            (node_member, "D", "via"),
            (way_member, "DEFG", "to"),
        ],
        gurka::tags! {"type" => "restriction", "restriction" => "no_u_turn"},
    )];

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.94913, 42.81490),
    );
    let map = build(&layout, &ways, &Nodes::new(), &relations, "false");
    let graph_reader = reader(&map);

    // even though we filitered pedestrian edges, make sure the simple restriction is not deleted.
    // We make a uturn at the H node
    let result = route(&map, &["A", "G"], "auto");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Washington Avenue",
            "Washington Avenue",
            "State Street",
            "State Street",
            "Washington Avenue",
        ],
        "",
    );

    // JECK should be deleted
    {
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "JECK",
            "K",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, false);
    }
}

#[test]
fn standalone_filter_test_node_type_signals() {
    let _guard = lock();
    let gridsize_metres = 10.0;

    let ascii_map = r"

                F
                |
                G--H
                |  |
                |  |
     A----------B--C-------D
                |
                |
                E

  ";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "secondary", "osm_id" => "100"},
        "FGBE" => {"highway" => "secondary", "osm_id" => "101"},
        "GHC" => {"highway" => "footway", "osm_id" => "102", "foot" => "yes"},
    };

    let nodes = gurka::nodes! {
        "C" => {"highway" => "traffic_signals"},
        "G" => {"barrier" => "gate"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.94913, 42.81490),
    );
    let map = build(&layout, &ways, &nodes, &Relations::new(), "false");
    let graph_reader = reader(&map);

    // even though we filitered pedestrian edges there should be 3 edges as ABCD has a signal set on
    // the edge
    let result = route(&map, &["A", "D"], "auto");
    gurka::assert::raw::expect_path(&result, &["ABCD", "ABCD", "ABCD"], "");

    // even though we filitered pedestrian edges there should be 3 edges as G is a gate
    let result = route(&map, &["F", "E"], "auto");
    gurka::assert::raw::expect_path(&result, &["FGBE", "FGBE", "FGBE"], "");

    // GHC should be deleted
    {
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "GHC",
            "C",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&found, false);
    }
}

/// `tile->edgeinfo(edge).wayid()` with the tile of the edge's end node, as the C++ test reads it.
fn wayid_via_endnode_tile(graph_reader: &GraphReader, edge: &gurka::TileEdge) -> u64 {
    let tile = graph_reader.get_graph_tile(edge.endnode()).unwrap();
    tile.edgeinfo(edge).unwrap().wayid()
}

#[test]
fn standalone_filter_test_multiple_edges() {
    let _guard = lock();
    let gridsize_metres = 50.0;

    let ascii_map = r"

     A---B---C---D---E---F---G---H---I
         |   |   |   |   |   |   |
         |   |   |   |   |   |   |
         J   K   L   M   N   O   P
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary", "osm_id" => "100"},
        "BC" => {"highway" => "secondary", "osm_id" => "101"},
        "CD" => {"highway" => "secondary", "osm_id" => "102"},
        "DE" => {"highway" => "secondary", "osm_id" => "103"},
        "EF" => {"highway" => "secondary", "osm_id" => "104"},
        // note these next 2 have same way id
        "FG" => {"highway" => "secondary", "osm_id" => "105"},
        "GH" => {"highway" => "secondary", "osm_id" => "105"},
        "HI" => {"highway" => "secondary", "osm_id" => "106"},
        "BJ" => {"highway" => "residential", "osm_id" => "107"},
        "CK" => {"highway" => "residential", "osm_id" => "108"},
        "DL" => {"highway" => "footway", "osm_id" => "109", "foot" => "yes"},
        "EM" => {"highway" => "residential", "osm_id" => "110"},
        "FN" => {"highway" => "residential", "osm_id" => "111"},
        "GO" => {"highway" => "footway", "osm_id" => "112", "foot" => "yes"},
        "HP" => {"highway" => "residential", "osm_id" => "113"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.94913, 42.81490),
    );
    let map = build(&layout, &ways, &Nodes::new(), &Relations::new(), "false");

    // there should be 7 edges from A to I as even though DJ is a footway, CD and DE have different
    // way ids FG and GH will be aggregated as they have the same way id and are separated by a
    // footway.
    let result = route(&map, &["A", "I"], "auto");
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE", "EF", "GH", "HI"], "");

    {
        let graph_reader = reader(&map);
        let find = |name: &str, end: &str| {
            find_edge_with(
                &graph_reader,
                &map.nodes,
                name,
                end,
                GraphId::INVALID,
                0,
                false,
            )
        };

        // DL should be deleted
        expect_edges(&find("DL", "L"), false);

        // GO should be deleted
        expect_edges(&find("GO", "O"), false);

        // FG should be deleted as it was aggregated
        expect_edges(&find("FG", "G"), false);

        // FG should be deleted as it was aggregated
        expect_edges(&find("FG", "H"), false);

        // FH is the new aggregated edge.  Make sure is equal to wayid 105
        let found = find_edge_with(
            &graph_reader,
            &map.nodes,
            "GH",
            "H",
            GraphId::INVALID,
            105,
            false,
        );
        expect_edges(&found, true);

        let fh = find_edge_by_nodes(&graph_reader, &layout, "F", "H");
        assert_eq!(wayid_via_endnode_tile(&graph_reader, &fh.1), 105);
    }

    // save and check later
    let shape = result.trip.as_ref().unwrap().routes[0].legs[0]
        .shape
        .clone();

    // Now run again with include_pedestrian = true.  all footways should be back.
    let map = build(&layout, &ways, &Nodes::new(), &Relations::new(), "true");

    let result = {
        let graph_reader = reader(&map);
        let find = |name: &str, end: &str| {
            find_edge_with(
                &graph_reader,
                &map.nodes,
                name,
                end,
                GraphId::INVALID,
                0,
                false,
            )
        };

        // there should be 8 edges from A to I
        let result = route(&map, &["A", "I"], "auto");
        gurka::assert::raw::expect_path(
            &result,
            &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"],
            "",
        );
        // DL should not be deleted
        expect_edges(&find("DL", "L"), true);

        // GO should not be deleted
        expect_edges(&find("GO", "O"), true);

        // FG should not be deleted
        let fg = find("FG", "G");
        expect_edges(&fg, true);
        assert_eq!(
            wayid_via_endnode_tile(&graph_reader, fg.1.as_ref().unwrap()),
            105
        );
        assert_eq!(
            wayid_via_endnode_tile(&graph_reader, fg.3.as_ref().unwrap()),
            105
        );

        // GH should not be deleted
        let gh = find("GH", "H");
        expect_edges(&gh, true);
        assert_eq!(
            wayid_via_endnode_tile(&graph_reader, gh.1.as_ref().unwrap()),
            105
        );
        assert_eq!(
            wayid_via_endnode_tile(&graph_reader, gh.3.as_ref().unwrap()),
            105
        );

        // FH should not exist
        let fh = std::panic::catch_unwind(AssertUnwindSafe(|| {
            find_edge_by_nodes(&graph_reader, &layout, "F", "H")
        }));
        assert!(fh.is_err());
        result
    };
    // the shape between including the pedestrian edges or not, should match
    assert_eq!(shape, result.trip.as_ref().unwrap().routes[0].legs[0].shape);
}

#[test]
fn standalone_filter_test_restrictions() {
    let _guard = lock();
    let gridsize_metres = 50.0;

    let ascii_map = r"
          B
          |
          |
          |
   A------C------D
         /|\
        / | \
       /  |  \
      E   F   G
  ";

    let ways = gurka::ways! {
        "AC" => {"highway" => "secondary", "osm_id" => "100"},
        "CB" => {"highway" => "secondary", "osm_id" => "101"},
        "CD" => {"highway" => "secondary", "osm_id" => "102"},
        "CG" => {"highway" => "footway", "osm_id" => "103"},
        "CF" => {"highway" => "cycleway", "osm_id" => "104"},
        "CE" => {"highway" => "cycleway", "osm_id" => "105"},
    };

    let restriction = || gurka::tags! {"type" => "restriction", "restriction" => "no_right_turn"};
    let relations = vec![
        relation(
            &[
                (way_member, "AC", "from"),
                (way_member, "CG", "to"),
                (node_member, "C", "via"),
            ],
            restriction(),
        ),
        relation(
            &[
                (way_member, "AC", "from"),
                (way_member, "CE", "to"),
                (node_member, "C", "via"),
            ],
            restriction(),
        ),
    ];

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.94913, 42.81490),
    );
    let map = build(&layout, &ways, &Nodes::new(), &relations, "false");

    // After the CG edge is tossed, we should be able to route from AC to CF.  In other words,
    // the indexes should be updated and there should not be a restriction on AC to CF due to
    // the removal of CG
    let result = route(&map, &["A", "F"], "bicycle");
    gurka::assert::raw::expect_path(&result, &["AC", "CF"], "");

    {
        let graph_reader = reader(&map);

        let found = find_edge(&graph_reader, &map.nodes, "AC", "C");
        expect_edges(&found, true);
        let ac_edge = found.1.unwrap();

        let node_id = find_node(&graph_reader, &layout, "C");
        let node = graph_reader.nodeinfo(node_id, &mut None).unwrap();

        let ntrans = node.local_edge_count();
        for k in 0..ntrans {
            if ac_edge.restrictions() & (1 << k) != 0 {
                assert_eq!(ac_edge.restrictions() & (1 << k), 16);
            }
        }
    }
}

#[test]
fn standalone_filter_test_consistency_tt_headings_driveability() {
    let _guard = lock();
    let gridsize_metres = 50.0;

    let ascii_map = r"
            B
            |
            |
            |
     A------C------D
           /|\
          / | \
         /  |  \
        E   F   G
    ";

    let ways = gurka::ways! {
        "AC" => {"highway" => "secondary", "osm_id" => "100", "name" => "ABC Road"},
        "CB" => {"highway" => "secondary", "osm_id" => "101"},
        "CD" => {"highway" => "footway", "osm_id" => "102"},
        "CG" => {"highway" => "footway", "osm_id" => "103", "name" => "ABC Road"},
        "CF" => {"highway" => "secondary", "osm_id" => "104", "name" => "Test Road", "oneway" => "yes"},
        "CE" => {"highway" => "secondary", "osm_id" => "105"},
    };

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(-73.94913, 42.81490),
    );
    let map = build(&layout, &ways, &Nodes::new(), &Relations::new(), "false");
    {
        let graph_reader = reader(&map);

        let ac = find_edge_with(
            &graph_reader,
            &map.nodes,
            "",
            "C",
            GraphId::INVALID,
            100,
            false,
        );
        expect_edges(&ac, true);

        let cf = find_edge_with(
            &graph_reader,
            &map.nodes,
            "Test Road",
            "F",
            GraphId::INVALID,
            0,
            false,
        );
        expect_edges(&cf, true);

        let ac_edge = ac.1.unwrap();
        let cf_edge = cf.1.unwrap();
        let node = graph_reader.nodeinfo(ac_edge.endnode(), &mut None).unwrap();
        assert_eq!(cf_edge.name_consistency(), 4); // consistency exists
        assert_eq!(node.local_driveability(cf_edge.localedgeidx()).0, 1); // kForward
        assert_eq!(node.heading(cf_edge.localedgeidx()), 180);
        assert_eq!(cf_edge.turntype(ac_edge.localedgeidx()).0, 2); // right
    }
}
