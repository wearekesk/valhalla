//! Port of `test/gurka/test_ferry_connections.cc`.

use std::sync::{Mutex, MutexGuard, OnceLock};

use baldr::RoadClass;
use baldr::tile_hierarchy::TileHierarchy;
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Tags, Ways, buildtiles, find_edge, find_edge_by_nodes};
use midgard::constants::K_HOUR_PER_SEC;
use proto::options::Action;
use proto::trip_leg::Use as TripLegUse;

fn level_0() -> u8 {
    TileHierarchy::get_level(RoadClass::Primary)
}

// several tests rebuild the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn reader(map: &Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

fn build(layout: &gurka::NodeLayout, ways: &Ways, workdir: &str) -> Map {
    buildtiles(layout, ways, &Nodes::new(), &Relations::new(), workdir)
}

fn try_route(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(String, String)],
) -> Result<proto::Api, errors::ValhallaError> {
    gurka::try_do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options.iter().cloned(),
        None,
        None,
        "break",
        None,
    )
}

fn route(map: &Map, waypoints: &[&str], costing: &str) -> proto::Api {
    try_route(map, waypoints, costing, &[]).unwrap_or_else(|e| panic!("{e}"))
}

fn opts(kvs: &[(&str, &str)]) -> Vec<(String, String)> {
    kvs.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn ferry_tags() -> Tags {
    gurka::tags! {
        "motor_vehicle" => "yes",
        "motorcar" => "yes",
        "bicycle" => "yes",
        "moped" => "yes",
        "bus" => "yes",
        "hov" => "yes",
        "taxi" => "yes",
        "motorcycle" => "yes",
        "route" => "ferry",
    }
}

/// `FerryTest::edges_were_reclassified`.
fn edges_were_reclassified(custom_tags: &Tags, allowed: &str) -> bool {
    let gridsize_metres = 1000.0;

    let ascii_map = r"
          A--B--b--C-----D--E--e
          F--G--g--H-----I--J--j
    ";

    // only allow the passed profile on the roads
    let mut way_props = gurka::tags! {
        "motorcar" => "no",
        "motorcycle" => "no",
        "moped" => "no",
        "hgv" => "no",
        "taxi" => "no",
        "bus" => "no",
    };
    way_props.insert(allowed.to_owned(), "yes".to_owned());
    for (k, v) in custom_tags {
        way_props.entry(k.clone()).or_insert_with(|| v.clone());
    }

    let mut ways = gurka::ways! {
        "AB" => {"highway" => "trunk"},
        "CD" => {
            "motorcar" => "yes",
            "motorcycle" => "yes",
            "moped" => "yes",
            "hgv" => "yes",
            "taxi" => "yes",
            "bus" => "yes",
            "route" => "ferry",
        },
        "FG" => {"highway" => "trunk"},
        "HI" => {
            "motorcar" => "yes",
            "motorcycle" => "yes",
            "moped" => "yes",
            "hgv" => "yes",
            "taxi" => "yes",
            "bus" => "yes",
            "route" => "shuttle_train",
        },
        "Ee" => {"highway" => "trunk"},
        "Jj" => {"highway" => "trunk"},
    };
    for name in ["Bb", "bC", "DE", "Gg", "gH", "IJ"] {
        ways.insert(name.to_owned(), way_props.clone());
    }

    let layout = map_to_coordinates_default(ascii_map, gridsize_metres);

    eprintln!("Model {allowed}");

    let map = build(
        &layout,
        &ways,
        "test/data/gurka_reclassify_ferry_connections",
    );
    let graph_reader = reader(&map);

    let node_pairs = [["B", "b"], ["G", "g"], ["D", "E"], ["I", "J"]];
    for [from, to] in node_pairs {
        let edge_id = find_edge_by_nodes(&graph_reader, &layout, from, to).0;
        if edge_id.level() != u32::from(level_0()) {
            return false;
        }
    }

    true
}

#[test]
fn standalone_short_ferry() {
    let _guard = lock();
    let ascii_map = r"
          A--B--C--F--D--E--G
                   |
                   N
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "trunk"},
        "BC" => {"highway" => "service"},
        "CF" => {
            "motor_vehicle" => "yes",
            "motorcar" => "yes",
            "bicycle" => "yes",
            "foot" => "no",
            "duration" => "35",
            "route" => "shuttle_train",
            "name" => "Eurotunnel Shuttle",
        },
        "FD" => {
            "motor_vehicle" => "yes",
            "motorcar" => "yes",
            "bicycle" => "yes",
            "foot" => "no",
            "duration" => "35",
            "route" => "shuttle_train",
            "name" => "Eurotunnel Shuttle",
        },
        "DE" => {"highway" => "service"},
        "EG" => {"highway" => "trunk"},
        "FN" => {"highway" => "service"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let map = build(
        &layout,
        &ways,
        "test/data/gurka_reclassify_ferry_connections",
    );
    let graph_reader = reader(&map);

    let (bc_edge_id, bc_edge) = find_edge_by_nodes(&graph_reader, &layout, "B", "C");
    let (de_edge_id, de_edge) = find_edge_by_nodes(&graph_reader, &layout, "D", "E");

    assert_eq!(bc_edge_id.level(), u32::from(level_0()));
    assert_eq!(de_edge_id.level(), u32::from(level_0()));
    assert_eq!(bc_edge.classification(), RoadClass::ServiceOther);
    assert_eq!(de_edge.classification(), RoadClass::ServiceOther);
}

#[test]
fn standalone_truck_ferry_duration() {
    // corresponds to 21.4 m/sec (~77 km/h) in the below map
    let ferry_secs: u32 = 14;

    let ascii_map = r"
          A--B--C--D
          |        |
          |        |
          |        |
          |        |
          E--------F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {
            "motor_vehicle" => "yes",
            "motorcar" => "yes",
            "bicycle" => "yes",
            "hgv" => "yes",
            "duration" => format!("00:00:0{ferry_secs}"),
            "route" => "ferry",
            "name" => "Random ferry",
        },
        "CD" => {"highway" => "secondary"},
        "AEFD" => {"highway" => "secondary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let map = build(&layout, &ways, "test/data/gurka_ferry_duration");

    let fastest = try_route(
        &map,
        &["A", "D"],
        "truck",
        &opts(&[
            ("/costing_options/truck/use_ferry", "1"),
            ("/costing_options/truck/ferry_cost", "0"),
        ]),
    )
    .unwrap_or_else(|e| panic!("{e}"));

    // verify we took the ferry edge and the duration tag was respected
    let ferry_edge = fastest.trip.as_ref().unwrap().routes[0].legs[0].node[1]
        .edge
        .clone()
        .unwrap_or_default();
    assert_eq!(ferry_edge.r#use(), TripLegUse::KFerryUse);
    let expected_speed =
        f64::from(ferry_edge.length_km) / (f64::from(ferry_secs) * f64::from(K_HOUR_PER_SEC));
    assert!((f64::from(ferry_edge.speed) - expected_speed).abs() <= 0.2);
    let time = |api: &proto::Api| {
        api.directions.as_ref().unwrap().routes[0].legs[0]
            .summary
            .as_ref()
            .unwrap()
            .time
    };
    assert!((time(&fastest) - 50.0).abs() <= 0.1);

    // pass a higher ferry cost and make sure it's added to the time
    let higher_ferry_cost = try_route(
        &map,
        &["A", "D"],
        "truck",
        &opts(&[
            ("/costing_options/truck/use_ferry", "1"),
            ("/costing_options/truck/ferry_cost", "10"),
        ]),
    )
    .unwrap_or_else(|e| panic!("{e}"));

    assert!((time(&higher_ferry_cost) - 60.0).abs() <= 0.1);
}

#[test]
fn ferry_test_do_not_reclassify_ferry_connection() {
    let _guard = lock();
    // roads with these values of 'highway' tag do not participate in search for ferry connection
    // so edge class remains low
    let not_reclassifiable_ways = ["track", "living_street"];
    for cls in not_reclassifiable_ways {
        assert!(!edges_were_reclassified(
            &gurka::tags! {"highway" => cls},
            "motorcar"
        ));
    }

    // roads with these values of 'service' tag do not participate in search for ferry connection
    // so edge class remains low
    let not_reclassifiable_use = [
        "parking_aisle",
        "driveway",
        "alley",
        "emergency_access",
        "drive-through",
    ];
    for use_ in not_reclassifiable_use {
        let desc = gurka::tags! {"highway" => "service", "service" => use_};
        assert!(!edges_were_reclassified(&desc, "motorcar"));
    }
}

#[test]
fn standalone_reclassify_ferry_connection_route_modes() {
    let _guard = lock();
    let ascii_map = r"
    A--B--C--D------E--G--H--I
  ";

    let no_hgv_car = gurka::tags! {"highway" => "secondary", "moped" => "no", "hgv" => "no"};

    let mut ways = gurka::ways! {
        "AB" => {"highway" => "trunk"},
        "DE" => {
            "motor_vehicle" => "yes",
            "motorcar" => "yes",
            "bicycle" => "yes",
            "moped" => "yes",
            "bus" => "yes",
            "hov" => "yes",
            "taxi" => "yes",
            "motorcycle" => "yes",
            "route" => "ferry",
        },
    };
    for name in ["BC", "CD", "EG", "GH", "HI"] {
        ways.insert(name.to_owned(), no_hgv_car.clone());
    }

    let layout = map_to_coordinates_default(ascii_map, 1000.0);
    let map = build(
        &layout,
        &ways,
        "test/data/gurka_reclassify_ferry_connections",
    );

    // working modes
    for mode in ["auto", "motorcycle", "taxi", "bus", "hov"] {
        route(&map, &["A", "I"], mode);
    }

    // non-working modes
    for mode in ["motor_scooter", "truck"] {
        if let Err(err) = try_route(&map, &["A", "I"], mode, &[]) {
            assert_eq!(err.code, 442);
        }
    }
}

#[test]
fn ferry_test_reclassify_ferry_connection_per_mode() {
    let _guard = lock();
    // INSTANTIATE_TEST_SUITE_P(FerryConnectionTest, FerryTest, ...)
    for param in ["motorcar", "hgv", "moped", "motorcycle", "taxi", "bus"] {
        // for these values of 'highway' tag edge class is upgraded in order to connect ferry to a
        // high-class road
        let reclassifiable_ways = ["secondary", "unclassified", "service", "secondary_link"];
        for cls in reclassifiable_ways {
            assert!(
                edges_were_reclassified(&gurka::tags! {"highway" => cls}, param),
                "FerryConnectionTest/{param} highway={cls}"
            );
        }
    }
}

#[test]
fn standalone_ferry_itself_access_customers_not_dest_only() {
    let ascii_map = r"
    A--B--C--D
  ";

    let trunk = gurka::tags! {"highway" => "trunk"};

    let mut ferry = ferry_tags();
    ferry.insert("access".into(), "customers".into());
    let mut ways = Ways::new();
    ways.insert("AB".into(), trunk.clone());
    ways.insert("BC".into(), ferry);
    ways.insert("CD".into(), trunk);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_ferry_access_customers");
    let reader = reader(&map);

    let edge = find_edge(&reader, &layout, "BC", "C");
    assert!(!edge.1.unwrap().destonly(), "Edge BC shouldn't be destonly");
}

#[test]
fn standalone_reclassify_ferry_untag_dest_only() {
    // access=customers should be untagged if it's present on connecting edge(s)
    // see https://github.com/valhalla/valhalla/issues/3941#issuecomment-1407713742
    // CD is destonly -> should untag BC, CD and take the faster path
    // EF is not destonly -> shouldn't untag FG and take the detour
    let ascii_map = r"
    A--B--C--D------E--F---G--H--M
       |  |            |   |
       I--J            K---L
  ";

    let trunk = gurka::tags! {"highway" => "trunk"};
    let destonly = gurka::tags! {"highway" => "residential", "access" => "customers"};
    let not_destonly = gurka::tags! {"highway" => "residential"};

    let mut ways = Ways::new();
    ways.insert("AB".into(), trunk.clone());
    // destonly should be removed when building the graph
    ways.insert("BC".into(), destonly.clone());
    ways.insert("BIJC".into(), not_destonly.clone());
    ways.insert("CD".into(), destonly.clone());
    ways.insert("DE".into(), ferry_tags());
    ways.insert("EF".into(), not_destonly.clone());
    // should stay destonly and low-class bcs connecting edge isn't and this will be penalized
    ways.insert("FG".into(), destonly);
    ways.insert("FKLG".into(), not_destonly.clone());
    ways.insert("GH".into(), not_destonly);
    ways.insert("HM".into(), trunk);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_destonly");
    let reader = reader(&map);

    // see if BC was untagged and upclassed
    let tagged = find_edge(&reader, &layout, "BC", "C");
    assert!(
        !tagged.1.unwrap().destonly(),
        "Edge BC shouldn't be destonly"
    );
    assert_eq!(tagged.0.level(), u32::from(level_0()));

    // see if FX & XG are still tagged and low class
    let untagged = find_edge(&reader, &layout, "FG", "G");
    assert!(untagged.1.unwrap().destonly(), "Edge FG should be destonly");
    assert_ne!(untagged.0.level(), u32::from(level_0()));

    // see if FKLG is upclassed
    let upclassed = find_edge(&reader, &layout, "FKLG", "G");
    assert_eq!(upclassed.0.level(), u32::from(level_0()));

    // we expect to take the shorter route on the left and the detour on the right
    let modes = ["auto", "motorcycle", "taxi", "bus", "hov", "truck"];
    for mode in modes {
        let res = route(&map, &["A", "M"], mode);
        gurka::assert::raw::expect_path(
            &res,
            &["AB", "BC", "CD", "DE", "EF", "FKLG", "GH", "HM"],
            &format!("{mode} failed."),
        );
    }
}

#[test]
fn standalone_reclassify_ferry_node_pair() {
    // Test to validate that the shortest path between 2 edges between a node
    // pair takes the shorter, higher class road (not the longer, lower class)

    let ascii_map = r"
    A--B--C--D------E
       |  |
       I--J
  ";

    let mut ways = gurka::ways! {
        "AB" => {"highway" => "trunk"},
        "BC" => {"highway" => "secondary"},
        "BIJC" => {"highway" => "residential"},
        "CD" => {"highway" => "secondary"},
    };
    ways.insert("DE".into(), ferry_tags());

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_nodepair");
    let reader = reader(&map);

    // make sure BC and CD are upclassed
    let upclassed = find_edge(&reader, &layout, "BC", "C");
    assert_eq!(upclassed.0.level(), u32::from(level_0()));
    let upclassed2 = find_edge(&reader, &layout, "CD", "D");
    assert_eq!(upclassed2.0.level(), u32::from(level_0()));

    // make sure edge BIJC is not upclassed
    let not_upclassed = find_edge(&reader, &layout, "BIJC", "C");
    assert_eq!(not_upclassed.0.level(), 2);
}

#[test]
fn standalone_reclassify_correct_path() {
    // Test to validate that the shortest path between 2 edges between a node
    // pair takes the shorter, higher class road (not the longer, lower class)

    let ascii_map = r"
    A--Z--B--C--D------E
          |  |
       F--G  J--K
          |  |
       I--H  L--M
  ";

    let trunk = gurka::tags! {"highway" => "trunk"};
    let secondary = gurka::tags! {"highway" => "secondary"};
    let residential = gurka::tags! {"highway" => "residential"};
    let driveway = gurka::tags! {"highway" => "service", "service" => "driveway"};

    let mut ways = Ways::new();
    ways.insert("AZ".into(), trunk);
    for name in ["ZB", "BC", "CD"] {
        ways.insert(name.into(), secondary.clone());
    }
    for name in ["BG", "GH", "CJ", "JL"] {
        ways.insert(name.into(), residential.clone());
    }
    for name in ["GF", "HI", "JK", "LM"] {
        ways.insert(name.into(), driveway.clone());
    }
    ways.insert("DE".into(), ferry_tags());

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_correct_path");
    let reader = reader(&map);

    // make sure ZB, BC and CD are upclassed
    for (name, end) in [("ZB", "B"), ("BC", "C"), ("CD", "D")] {
        let upclassed = find_edge(&reader, &layout, name, end);
        assert_eq!(upclassed.0.level(), u32::from(level_0()), "{name}");
    }

    // make sure other edges are not upclassed
    for (name, end) in [
        ("BG", "G"),
        ("GH", "H"),
        ("CJ", "J"),
        ("JL", "L"),
        ("GF", "F"),
        ("HI", "I"),
        ("JK", "K"),
        ("LM", "M"),
    ] {
        let not_upclassed = find_edge(&reader, &layout, name, end);
        assert_eq!(not_upclassed.0.level(), 2, "{name}");
    }
}

fn oneway_primary_and_service() -> (Tags, Tags) {
    (
        gurka::tags! {"highway" => "primary", "oneway" => "yes"},
        gurka::tags! {"highway" => "service", "oneway" => "yes"},
    )
}

#[test]
fn standalone_reclassify_separate_inbound_and_outbound() {
    // Sometimes ferry path is connected to the separate inbound and outbound pathways.
    // Both of them should be reclassified if both of them lead to the high road class.

    let ascii_map = r"
            A
            |
            |
            B
           / \
          /   \
         C     D
        /      |
    E--F---------------G
    H-----I------------J
           \  /
            --
  ";

    let (primary, service) = oneway_primary_and_service();

    let mut ways = Ways::new();
    ways.insert("AB".into(), ferry_tags());
    ways.insert("BCF".into(), service.clone());
    ways.insert("IDB".into(), service);
    ways.insert("EFG".into(), primary.clone());
    ways.insert("JIH".into(), primary);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(
        &layout,
        &ways,
        "test/data/gurka_reclassify_inbound_outbound",
    );
    let reader = reader(&map);

    // make sure that both service roads get reclassified
    let outbound_service = find_edge(&reader, &layout, "BCF", "F");
    assert_eq!(outbound_service.0.level(), u32::from(level_0()));
    let inbound_service = find_edge(&reader, &layout, "IDB", "B");
    assert_eq!(inbound_service.0.level(), u32::from(level_0()));
}

#[test]
fn standalone_reclassify_inbound_only() {
    let ascii_map = r"
            A
            |
            |
            B
           /
          /
         C
        /
    E--F---------------G
    H-----I------------J
  ";

    let (primary, service) = oneway_primary_and_service();

    let mut ways = Ways::new();
    ways.insert("AB".into(), ferry_tags());
    ways.insert("BCF".into(), service);
    ways.insert("EFG".into(), primary.clone());
    ways.insert("JIH".into(), primary);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_outbound_only");
    let reader = reader(&map);

    let outbound_service = find_edge(&reader, &layout, "BCF", "F");
    assert_eq!(outbound_service.0.level(), u32::from(level_0()));
}

#[test]
fn standalone_reclassify_outbound_only() {
    let ascii_map = r"
            A
            |
            |
            B
             \
              \
               D
               |
    E--F---------------G
    H-----I------------J
           \  /
            --
  ";

    let (primary, service) = oneway_primary_and_service();

    let mut ways = Ways::new();
    ways.insert("AB".into(), ferry_tags());
    ways.insert("IDB".into(), service);
    ways.insert("EFG".into(), primary.clone());
    ways.insert("JIH".into(), primary);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_inbound_only");
    let reader = reader(&map);

    let inbound_service = find_edge(&reader, &layout, "IDB", "B");
    assert_eq!(inbound_service.0.level(), u32::from(level_0()));
}

#[test]
fn standalone_consider_blocked_roads() {
    // Nodes that block the path should be considered when the fastest way from ferry to high class
    // road is evaluated, as otherwise found shortest path might be not traversable

    let ascii_map = r"
    A-------B   M
            |   |
            |   |
        D---C-1-N
       /        |
      E         |
       \        |
        F-------O
                |
                P

  ";

    let mut ways = gurka::ways! {
        // shorter road that is blocked by block
        "C1N" => {"highway" => "service"},

        // longer unblocked road
        "BC" => {"highway" => "service"},
        "CD" => {"highway" => "service"},
        "DE" => {"highway" => "service"},
        "EF" => {"highway" => "service"},
        "FO" => {"highway" => "service"},

        "MNOP" => {"highway" => "primary"},
    };
    ways.insert("AB".into(), ferry_tags());

    let nodes = gurka::nodes! {
        "1" => {"barrier" => "block", "motor_vehicle" => "no"},
    };

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/gurka_reclassify_block",
    );

    // sanity check that the longer route is taken
    let result = route(&map, &["A", "M"], "auto");
    gurka::assert::raw::expect_path(
        &result,
        &["AB", "BC", "CD", "DE", "EF", "FO", "MNOP", "MNOP"],
        "",
    );

    let reader = reader(&map);

    // long not blocked road should be reclassified
    for name in ["BC", "CD", "DE", "EF", "FO"] {
        let way = find_edge(&reader, &layout, name, &name[1..]);
        assert_eq!(way.0.level(), u32::from(level_0()), "{name}");
    }

    // short blocked route is not reclassified
    let blocked = find_edge(&reader, &layout, "C1N", "N");
    assert_eq!(blocked.1.unwrap().classification(), RoadClass::ServiceOther);
}

#[test]
fn standalone_multi_modal_reclassify() {
    // Sometimes ferries are connected by dedicated roads for different modes of transport.
    // Reclassification should reclassify as much roads as needed to cover all modes of transport.

    let ascii_map = r"
      A=====X
      |
      |
      B   I---M==N
     /|   |\
    / |   | \
   E  |   |  K
   |  |   |  |
   F  |   |  J
    \ |   | /
     \|   |/
      C   H
      |   |
      D---G
  ";

    let service = gurka::tags! {"highway" => "service"};
    let non_hgv = gurka::tags! {
        "highway" => "service",
        "access" => "no",
        "hgv" => "no",
        "motor_vehicle" => "permissive",
        "toll" => "yes",
    };
    let hgv_only = gurka::tags! {
        "highway" => "service",
        "access" => "no",
        "hgv" => "permissive",
        "toll" => "yes",
    };

    let mut ways = gurka::ways! {
        "AX" => {
            "name" => "Le Shuttle",
            "route" => "shuttle_train",
            "service" => "car_shuttle",
            "bicycle" => "yes",
            "bus" => "yes",
            "foot" => "no",
            "hgv" => "yes",
            "motorcar" => "yes",
            "motorcycle" => "yes",
            "tunnel" => "yes",
            "duration" => "35",
        },
        "MN" => {"highway" => "primary"},
    };
    ways.insert("AB".into(), service.clone());
    ways.insert("BEFC".into(), non_hgv.clone());
    ways.insert("BC".into(), hgv_only.clone());
    ways.insert("CDGH".into(), service.clone());
    ways.insert("HJKI".into(), hgv_only);
    ways.insert("HI".into(), non_hgv);
    ways.insert("IM".into(), service);

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_multimodal");
    let reader = reader(&map);

    for way in ["AB", "BEFC", "BC", "CDGH", "HJKI", "HI", "IM"] {
        let edge = find_edge(&reader, &layout, way, &way[way.len() - 1..]);
        assert_eq!(edge.0.level(), u32::from(level_0()), "{way}");
    }
}

#[test]
fn standalone_reclassify_nothing_reclassified() {
    // Test to validate that if no edges are found with the target classification
    // nothing gets reclassified.

    let ascii_map = r"
    A--B--C--D------E
  ";

    let mut ways = gurka::ways! {
        "AB" => {"highway" => "secondary"},
        "BC" => {"highway" => "secondary"},
        "CD" => {"highway" => "tertiary"},
    };
    ways.insert("DE".into(), ferry_tags());

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_reclassify_nothing");
    let reader = reader(&map);

    // make sure no edges are upclassed
    for (name, end) in [("AB", "B"), ("BC", "C"), ("CD", "D")] {
        let not_upclassed = find_edge(&reader, &layout, name, end);
        assert_eq!(not_upclassed.0.level(), 1, "{name}");
    }
}

fn exclude_ferry_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A----1---B----C--D------E
  ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "secondary"},
            "BC" => {"route" => "ferry"},
            "CD" => {"highway" => "secondary"},
            "DE" => {"highway" => "secondary"},
        };

        let layout = map_to_coordinates_default(ascii_map, 500.0);

        let map = build(&layout, &ways, "test/data/exclude_ferry");
        let _graph_reader = reader(&map);
        map
    })
}

#[test]
fn exclude_ferry_test_exclude_ferry() {
    let map = exclude_ferry_map();
    // INSTANTIATE_TEST_SUITE_P(ExcludeFerry, ExcludeFerryTest, ...)
    for param in [
        "auto",
        "truck",
        "motor_scooter",
        "pedestrian",
        "bicycle",
        "motorcycle",
        "taxi",
        "bus",
    ] {
        let default_result = route(map, &["1", "D"], param);
        gurka::assert::raw::expect_path(&default_result, &["AB", "BC", "CD"], param);

        let key = format!("/costing_options/{param}/exclude_ferries");
        match try_route(map, &["1", "D"], param, &opts(&[(key.as_str(), "1")])) {
            Ok(_) => panic!("ExcludeFerry/{param}: Expected no path to be found"),
            Err(e) => assert_eq!(e.code, 442, "ExcludeFerry/{param}"),
        }
    }
}
