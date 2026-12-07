//! Port of `test/gurka/test_destination_only.cc`.

use graph_reader::GraphReader;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{
    Map, NodeLayout, Nodes, Relations, Ways, assert, buildtiles, buildtiles_with, do_action_matrix,
    do_action_waypoints, find_edge,
};
use proto::options::Action;

const NO_OPTS: [(&str, &str); 0] = [];

fn route(map: &Map, from: &str, to: &str, costing: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        NO_OPTS,
        None,
        None,
        "break",
        None,
    )
}

fn matrix_distance(map: &Map, from: &str, to: &str, costing: &str) -> u32 {
    let result = do_action_matrix(
        Action::SourcesToTargets,
        map,
        &[from],
        &[to],
        costing,
        NO_OPTS,
        None,
        None,
        None,
    );
    result.matrix.as_ref().unwrap().distances[0]
}

/// `gurka::do_action` for a route that may throw.
fn try_route(map: &Map, from: &str, to: &str) -> Result<proto::Api, valhalla::actor::Error> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, &[from, to])],
        "auto",
        NO_OPTS,
        "break",
    );
    let reader =
        gurka::test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    actor.route(&request, None, Some(&mut api))?;
    Ok(api)
}

fn build(layout: &NodeLayout, ways: &Ways, workdir: &str) -> Map {
    buildtiles(layout, ways, &Nodes::new(), &Relations::new(), workdir)
}

fn build_driveways(layout: &NodeLayout, ways: &Ways, workdir: &str, include: &str) -> Map {
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.include_driveways", include)],
    )
}

const DEST_TAGS: [(&str, &str); 2] = [("access", "private"), ("motor_vehicle", "destination")];

#[test]
fn standalone_destination_only() {
    let ascii_map = r"
      A----B----C----D----E
           |         |    |
           |         |    |
           I----H----G----F
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "DG" => {"highway" => "residential", "motor_vehicle" => "destination"},
        "BI" => {"highway" => "residential", "access" => "private"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, "test/data/gurka_destination");

    let result = route(&map, "A", "I", "auto");
    assert::raw::expect_path(
        &result,
        &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"],
        "",
    );
}

#[test]
fn standalone_destination_only_hgv() {
    let ascii_map = r"
      A----B----C----D----E
           |         |    |
           |         |    |
           I----H----G----F
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"},
        "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"},
        "DE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
        "FG" => {"highway" => "unclassified"},
        "GH" => {"highway" => "unclassified"},
        "HI" => {"highway" => "unclassified"},
        "DG" => {"highway" => "unclassified", "hgv" => "destination"},
        "BI" => {"highway" => "unclassified", "access" => "private"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, "test/data/gurka_destination_hgv");

    // hgv route
    let result = route(&map, "A", "I", "truck");
    assert::raw::expect_path(
        &result,
        &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"],
        "",
    );
    // hgv matrix
    assert_eq!(matrix_distance(&map, "A", "I", "truck"), 3800);

    // car route - doesn't take the hgv=destination road
    let result = route(&map, "A", "I", "auto");
    assert::raw::expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI"], "");
    // car matrix - doesn't take the hgv=destination road
    assert_eq!(matrix_distance(&map, "A", "I", "auto"), 2800);
}

#[test]
fn standalone_destination_only_service_uses_hgv() {
    let ascii_map = r"
      A----B--------------------C
           |                    |
           D--------------------E
  ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let build_map = |service: &str| {
        let mut ways = gurka::ways! {
            "AB" => {"highway" => "unclassified"}, "BC" => {"highway" => "unclassified"},
            "CE" => {"highway" => "unclassified"}, "ED" => {"highway" => "unclassified"},
            "BD" => {"highway" => "service"},
        };
        if !service.is_empty() {
            ways.get_mut("BD")
                .unwrap()
                .insert("service".to_owned(), service.to_owned());
        }
        build(
            &layout,
            &ways,
            &format!("test/data/gurka_destination_only_service_hgv_{service}"),
        )
    };

    // a plain service road is a fine shortcut for both
    let plain_map = build_map("");
    for costing in ["auto", "truck"] {
        let result = route(&plain_map, "A", "D", costing);
        assert::raw::expect_path(&result, &["AB", "BD"], costing);
    }

    // service=driveway, parking_aisle and drive-through are destination only without any access
    // tag, which has to apply to trucks just as it does to cars
    for service in ["driveway", "parking_aisle", "drive-through"] {
        let map = build_map(service);

        let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
        for end_node in ["B", "D"] {
            let edge = find_edge(&reader, &layout, "BD", end_node).1.unwrap();
            assert!(edge.destonly(), "{service}");
            assert!(edge.destonly_hgv(), "{service}");
        }

        for costing in ["auto", "truck"] {
            let result = route(&map, "A", "D", costing);
            assert::raw::expect_path(
                &result,
                &["AB", "BC", "CE", "ED"],
                &format!("{service} {costing}"),
            );

            assert_eq!(
                matrix_distance(&map, "A", "D", costing),
                4900,
                "{service} {costing}"
            );
        }
    }
}

#[test]
fn standalone_destination_only_driveways_mid_no_alternatives() {
    let ascii_map = r"
      A----B----C----D----E
  ";

    for (k, v) in DEST_TAGS {
        let mut ways = gurka::ways! {
            "AB" => {"highway" => "service"},
            "BC" => {"highway" => "service"},
            "CD" => {"highway" => "service", "service" => "driveway"},
            "DE" => {"highway" => "service"},
        };
        ways.get_mut("CD")
            .unwrap()
            .insert(k.to_owned(), v.to_owned());
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        // Building tiles with the option mjolnir.include_driveways setting to true.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_mid_no_alternatives_1",
                "true",
            );
            let result = route(&map, "A", "E", "auto");
            assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE"], "");
        }
        // Building tiles with the option mjolnir.include_driveways setting to false.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_mid_no_alternatives_2",
                "false",
            );
            assert!(matches!(
                try_route(&map, "A", "E"),
                Err(valhalla::actor::Error::Valhalla(_))
            ));
        }
    }
}

#[test]
fn standalone_destination_only_driveways_mid_with_alternatives() {
    let ascii_map = r"
      A----B----C----D----E
           |         |
           |         |
           I---------F
  ";

    for (k, v) in DEST_TAGS {
        let mut ways = gurka::ways! {
            "AB" => {"highway" => "service"},
            "BC" => {"highway" => "service"},
            "CD" => {"highway" => "service", "service" => "driveway"},
            "DE" => {"highway" => "service"},
            "BI" => {"highway" => "service"},
            "IF" => {"highway" => "service"},
            "FD" => {"highway" => "service"},
        };
        ways.get_mut("CD")
            .unwrap()
            .insert(k.to_owned(), v.to_owned());
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        // Building tiles with the option mjolnir.include_driveways setting to true.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_mid_with_alternatives_1",
                "true",
            );
            let result = route(&map, "A", "E", "auto");
            assert::raw::expect_path(&result, &["AB", "BI", "IF", "FD", "DE"], "");
        }
        // Building tiles with the option mjolnir.include_driveways setting to false.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_mid_with_alternatives_2",
                "false",
            );
            let result = route(&map, "A", "E", "auto");
            assert::raw::expect_path(&result, &["AB", "BI", "IF", "FD", "DE"], "");
        }
    }
}

#[test]
fn standalone_destination_only_driveways_begin_end() {
    let ascii_map = r"
      A----B----C----D----E
  ";

    for (k, v) in DEST_TAGS {
        let mut ways = gurka::ways! {
            "AB" => {"highway" => "service", "service" => "driveway"},
            "BC" => {"highway" => "service"},
            "CD" => {"highway" => "service"},
            "DE" => {"highway" => "service", "service" => "driveway"},
        };
        for way in ["AB", "DE"] {
            ways.get_mut(way)
                .unwrap()
                .insert(k.to_owned(), v.to_owned());
        }
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        // Building tiles with the option mjolnir.include_driveways setting to true.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_begin_end_1",
                "true",
            );
            let result = route(&map, "A", "E", "auto");
            assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE"], "");
        }
        // Building tiles with the option mjolnir.include_driveways setting to false.
        {
            let map = build_driveways(
                &layout,
                &ways,
                "test/data/gurka_destination_only_driveways_begin_end_2",
                "false",
            );
            let result = route(&map, "A", "E", "auto");
            assert::raw::expect_path(&result, &["BC", "CD"], "");
        }
    }
}
