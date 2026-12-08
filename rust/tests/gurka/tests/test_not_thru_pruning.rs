//! Port of `test/gurka/test_not_thru_pruning.cc`.

use baldr::GraphId;
use gurka::assert::raw;
use gurka::detail::map_to_coordinates;
use gurka::{
    Map, Nodes, Relation, RelationMember, buildtiles_with, do_action_waypoints, find_edge_by_nodes,
    node_member, way_member,
};
use midgard::pointll::PointLL;
use proto::options::Action;

fn route(map: &Map, waypoints: &[&str], options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn standalone_not_thru_pruning() {
    let gridsize_metres = 100.0;

    let ascii_map = r"
            A
            |
            |
            |
        B---C---D
        |       |
        |       |
        |   7   |                                      E
        F-------G                                       \
        |       |                                        \1
        H-------I---J                                     \
        |       |                                          \
        |       |                                           \3
        K-------L                                            \
        |                          M                          \
        |                          |                           \
        N----O                     |                            \
        |                          P              Q              |
        |                           \             |              |
        R                            \            |              |
         \      4                    |            |              |
          S-----------T------2-------U------------V--------------W--------X
           \         /
            \       /
             \--Y--/6
               /
     Z---------
          5
    ";

    let ways = gurka::ways! {
        "AC" => {"highway" => "service"},
        "BCD" => {"highway" => "service"},
        "DG" => {"highway" => "service"},
        "FG" => {"highway" => "service"},
        "FB" => {"highway" => "service"},
        "FH" => {"highway" => "service"},
        "HIJ" => {"highway" => "service"},
        "IG" => {"highway" => "service"},
        "KL" => {"highway" => "service"},
        "LI" => {"highway" => "footway"},
        "HKNR" => {"highway" => "residential"},
        "NO" => {"highway" => "service", "access" => "private"},
        "RS" => {"highway" => "residential"},
        "TS" => {"highway" => "residential", "oneway" => "yes"},
        "SYT" => {"highway" => "residential", "oneway" => "yes"},
        "YZ" => {"highway" => "residential"},
        "WVU" => {"highway" => "residential"},
        "UT" => {"highway" => "residential"},
        "WE" => {"highway" => "tertiary"},
        "XW" => {"highway" => "tertiary"},
        "UPM" => {"highway" => "residential"},
        "VQ" => {"highway" => "residential"},
    };

    let relations = vec![
        Relation {
            members: vec![
                RelationMember::new(way_member, "TS", "from"),
                RelationMember::new(way_member, "RS", "to"),
                RelationMember::new(node_member, "S", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "only_straight_on"},
        },
        Relation {
            members: vec![
                RelationMember::new(way_member, "SYT", "from"),
                RelationMember::new(way_member, "UT", "to"),
                RelationMember::new(node_member, "T", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "only_straight_on"},
        },
    ];

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    let admin = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        "test/data/gurka_not_thru_pruning",
        [("mjolnir.admin", admin.as_str())],
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let edge_id = |from: &str, to: &str| find_edge_by_nodes(&reader, &layout, from, to).0;

    // mark these edges with not_thru true...make the test look like real world data
    let not_thru_edgeids: Vec<GraphId> =
        vec![edge_id("S", "R"), edge_id("R", "N"), edge_id("N", "K")];

    test_utils::customize_edges(&map.config, |edgeid, edge| {
        if not_thru_edgeids.contains(&edgeid) {
            edge.set_not_thru(true);
        }
    });

    // mark these edges with not_thru false...make the test look like real world data
    let not_thru_edgeids: Vec<GraphId> = vec![
        edge_id("R", "S"),
        edge_id("N", "R"),
        edge_id("K", "N"),
        edge_id("U", "T"),
        edge_id("T", "U"),
    ];

    test_utils::customize_edges(&map.config, |edgeid, edge| {
        if not_thru_edgeids.contains(&edgeid) {
            edge.set_not_thru(false);
        }
    });

    // trivial path test.  uses time dep forward A*
    let result = route(&map, &["4", "6"], &[]);
    raw::expect_path(
        &result,
        &[
            "TS", "RS", "HKNR", "HKNR", "HKNR", "FH", "FG", "IG", "HIJ", "HKNR", "HKNR", "HKNR",
            "RS", "SYT", "SYT",
        ],
        "",
    );

    // multi-waypoint test.  uses bidir A*
    let result = route(
        &map,
        &["1", "2", "3"],
        &[("/locations/1/type", "break_through")],
    );
    raw::expect_path(
        &result,
        &[
            "WE", "WVU", "WVU", "UT", "UT", "TS", "RS", "HKNR", "HKNR", "HKNR", "FH", "FG", "IG",
            "HIJ", "HKNR", "HKNR", "HKNR", "RS", "SYT", "SYT", "UT", "WVU", "WVU", "WE",
        ],
        "",
    );

    // dest on not_thru edge test.  uses bidir A*
    let result = route(&map, &["2", "5"], &[]);
    raw::expect_path(
        &result,
        &[
            "UT", "TS", "RS", "HKNR", "HKNR", "HKNR", "FH", "FG", "IG", "HIJ", "HKNR", "HKNR",
            "HKNR", "RS", "SYT", "YZ",
        ],
        "",
    );

    // dest at not_thru area test.  uses bidir A*
    let result = route(&map, &["2", "7"], &[]);
    raw::expect_path(
        &result,
        &["UT", "TS", "RS", "HKNR", "HKNR", "HKNR", "FH", "FG"],
        "",
    );

    // dest at not_thru area test.  uses bidir A*
    let result = route(&map, &["1", "7"], &[]);
    raw::expect_path(
        &result,
        &[
            "WE", "WVU", "WVU", "UT", "TS", "RS", "HKNR", "HKNR", "HKNR", "FH", "FG",
        ],
        "",
    );
}
