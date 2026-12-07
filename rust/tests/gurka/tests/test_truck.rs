//! Port of `test/gurka/test_truck.cc`.

use std::sync::{Mutex, OnceLock};

use baldr::GraphId;
use baldr::traffic_tile::UNKNOWN_TRAFFIC_SPEED_RAW;
use graph_reader::GraphReader;
use gurka::assert::raw::expect_path;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{
    Map, Nodes, Relations, buildtiles, do_action_waypoints, find_edge_by_nodes, find_edge_with,
};
use proto::options::Action;
use valhalla::worker::Error;

/// `MaxTruckSpeed` and `TopSpeed` share a work dir.
static TRUCKSPEED_DIR: Mutex<()> = Mutex::new(());

#[allow(clippy::cast_possible_truncation)]
fn get_duration(route: &proto::Api) -> f32 {
    route.directions.as_ref().unwrap().routes[0].legs[0]
        .summary
        .as_ref()
        .unwrap()
        .time as f32
}

fn route<K: AsRef<str>, V: AsRef<str>>(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options,
        None,
        None,
        "break",
        None,
    )
}

const NO_OPTIONS: [(&str, &str); 0] = [];

/// The C++ `try { do_action(...); FAIL() } catch (const valhalla_exception_t& err) { EXPECT_EQ(
/// err.code, 442); } catch (...) { FAIL() }`.
fn expect_no_path_442<K: AsRef<str>, V: AsRef<str>>(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
) {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        options,
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    match actor.route(&request, None, Some(&mut api)) {
        Ok(_) => panic!("Expected no path to be found"),
        Err(Error::Valhalla(err)) => assert_eq!(err.code, 442),
        Err(Error::Std(what)) => panic!("Expected valhalla_exception_t. Got: {what}"),
    }
}

fn truck_restriction_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;

        let ascii_map = r"
      A---B---C---D
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            // all restrictions should be higher than our defaults, so we can actually see the
            // impact of any single one
            "BC" => {
                "highway" => "residential",
                "maxheight" => "5",
                "maxlength" => "25",
                "maxwidth" => "3",
                "hazmat" => "destination",
                "maxaxles" => "8",
                "maxaxleload" => "10",
            },
            "CD" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/truck_restrictions",
        )
    })
}

#[test]
fn truck_restriction_test_not_allowed() {
    // INSTANTIATE_TEST_SUITE_P(TruckRestrictions, ...)
    for (option, v) in [
        ("height", "6"),
        ("width", "4"),
        ("length", "30"),
        ("hazmat", "1"),
        ("axle_load", "11"),
        ("axle_count", "10"),
    ] {
        // "no path could be found for input" should be raised if we exceed this costing option
        expect_no_path_442(
            truck_restriction_map(),
            &["A", "D"],
            "truck",
            [(format!("/costing_options/truck/{option}"), v)],
        );
    }
}

#[test]
fn truck_restriction_test_allowed() {
    // without setting a costing option, we should get a path
    let res = route(truck_restriction_map(), &["A", "D"], "truck", NO_OPTIONS);
    expect_path(&res, &["AB", "BC", "CD"], "");
}

/// Sets AB's live speed to `speed` and every other edge's to unknown.
fn set_ab_live_speed(map: &Map, speed: u32) {
    test_utils::customize_live_traffic_data(
        &map.config,
        |reader: &GraphReader, header, index, traffic_speed| {
            let tile_id = GraphId::from_value(header.tile_id);
            let ab = find_edge_with(reader, &map.nodes, "AB", "B", tile_id, 0, false);

            if ab.1.is_some() && ab.0.id() == index {
                traffic_speed.set_overall_encoded_speed(speed >> 1);
                traffic_speed.set_breakpoint1(255);
                traffic_speed.set_encoded_speed1(speed >> 1);
            } else {
                traffic_speed.set_overall_encoded_speed(UNKNOWN_TRAFFIC_SPEED_RAW - 1);
            }
        },
    );
}

#[test]
fn truck_speed_max_truck_speed() {
    let _dir = TRUCKSPEED_DIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let gridsize = 500.0;

    let ascii_map = r"
      A----------B
    ";

    let ways = gurka::ways! {"AB" => {"highway" => "motorway"}};

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let mut map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/truckspeed",
    );

    let traffic_extract = test_utils::resolve("test/data/truckspeed/traffic.tar");
    map.config
        .put("mjolnir.traffic_extract", traffic_extract.as_str())
        .unwrap();

    test_utils::build_live_traffic_data_default(&map.config);

    let default_route = route(&map, &["A", "B"], "truck", NO_OPTIONS);

    // should be clamped to edge speed
    let clamped_top_speed_route = route(
        &map,
        &["A", "B"],
        "truck",
        [
            ("/costing_options/truck/top_speed", "115"),
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
        ],
    );

    let low_top_speed_route = route(
        &map,
        &["A", "B"],
        "truck",
        [
            ("/costing_options/truck/top_speed", "70"),
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
        ],
    );

    set_ab_live_speed(&map, 140);

    let modified_traffic_route = route(
        &map,
        &["A", "B"],
        "truck",
        [
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
            ("/costing_options/truck/speed_types/0", "current"),
        ],
    );

    set_ab_live_speed(&map, 50);

    let modified_traffic_low_speed_route = route(
        &map,
        &["A", "B"],
        "truck",
        [
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
            ("/costing_options/truck/speed_types/0", "current"),
        ],
    );

    expect_path(&default_route, &["AB"], "");

    let default_time = get_duration(&default_route);
    let clamped_top_speed_time = get_duration(&clamped_top_speed_route);
    let low_top_speed_time = get_duration(&low_top_speed_route);
    let traffic_time = get_duration(&modified_traffic_route);
    let traffic_low_speed_time = get_duration(&modified_traffic_low_speed_route);

    // both default and set top_speeds exceeds edge speed, so use edge speed in both cases
    assert_eq!(default_time, clamped_top_speed_time);

    // expect a trip to take longer when a low top speed is set
    assert!(default_time < low_top_speed_time);

    // was clamped to 120 KPH, traffic speed was set to 140
    assert_eq!(5500.0 / (120.0 / 3.6), f64::from(traffic_time));

    // expect lower traffic speeds to lead to a lower duration
    assert!(traffic_time < traffic_low_speed_time);
}

#[test]
fn truck_speed_top_speed() {
    let _dir = TRUCKSPEED_DIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let gridsize = 500.0;

    let ascii_map = r"
      A----B
    ";

    let ways = gurka::ways! {"AB" => {"highway" => "motorway", "maxspeed" => "120"}};

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/truckspeed",
    );

    let default_route = route(&map, &["A", "B"], "truck", NO_OPTIONS);

    let top_speed_route = route(
        &map,
        &["A", "B"],
        "truck",
        [("/costing_options/truck/top_speed", "110")],
    );

    let default_top_speed_route = route(
        &map,
        &["A", "B"],
        "truck",
        [("/costing_options/truck/top_speed", "120")],
    );

    let default_dur = get_duration(&default_route);
    let top_speed_dur = get_duration(&top_speed_route);
    let default_top_speed_dur = get_duration(&default_top_speed_route);

    assert!(default_dur < top_speed_dur);
    assert_eq!(default_dur, default_top_speed_dur);
}

/// test forward/backward only access restrictions
#[test]
fn truck_asymmetric_access_restrictions_forward_backward() {
    let ascii_map = r"
      A---B---C---D
    ";

    // tag name, tag value, costing opt name, costing opt value, forward
    // INSTANTIATE_TEST_SUITE_P(TruckAsymmetricAccessRestrictionsTest, ...)
    let params = [
        ("maxheight", "4", "/costing_options/truck/height", "7", true),
        (
            "maxheight",
            "4",
            "/costing_options/truck/height",
            "7",
            false,
        ),
        ("maxlength", "4", "/costing_options/truck/length", "5", true),
        (
            "maxlength",
            "4",
            "/costing_options/truck/length",
            "5",
            false,
        ),
        ("maxwidth", "2", "/costing_options/truck/length", "3", true),
        ("maxwidth", "2", "/costing_options/truck/length", "3", false),
        ("hazmat", "no", "/costing_options/truck/hazmat", "1", true),
    ];

    for (tag_name, tag_value, co_opt, co_value, forward) in params {
        let tag_name_full = format!(
            "{tag_name}{}",
            if forward { ":forward" } else { ":backward" }
        );

        // middle edge has a forward/backward only access restriction
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BC" => {"highway" => "residential", tag_name_full => tag_value},
            "CD" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, 10.0);
        let map = buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/truck_directed_access_restrictions",
        );

        // we test a route in the direction of the access restriction, should fail...
        let mut locations_fail = vec!["A", "D"];
        // ...but should work in the other direction...
        let mut locations_success = vec!["D", "A"];
        // ...and this should be the succeeding route's path
        let mut expected_path_success = vec!["CD", "BC", "AB"];

        // reverse case if backward
        if !forward {
            locations_fail = vec!["D", "A"];
            locations_success = vec!["A", "D"];
            expected_path_success = vec!["AB", "BC", "CD"];
        }

        let costing_opts = [(co_opt, co_value)];
        expect_no_path_442(&map, &locations_fail, "truck", costing_opts);

        // other direction should work
        let success_route = route(&map, &locations_success, "truck", costing_opts);
        expect_path(&success_route, &expected_path_success, "");
    }
}

#[test]
fn standalone_truck_speeds() {
    let gridsize = 500.0;

    let ascii_map = r"
      A---B---C---D---E
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "maxspeed:hgv:forward" => "15"},
        "BC" => {"highway" => "residential", "maxspeed:hgv:backward" => "15"},
        // truck_speed > truck_speed_forward
        "CD" => {"highway" => "residential", "maxspeed:hgv" => "20", "maxspeed:hgv:forward" => "15"},
        // truck_speed < truck_speed_forward
        "DE" => {"highway" => "residential", "maxspeed:hgv" => "15", "maxspeed:hgv:forward" => "20"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/truck_speed",
    );

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let (_, de_fwd) = find_edge_by_nodes(&reader, &layout, "A", "B");
    let (_, de_rev) = find_edge_by_nodes(&reader, &layout, "C", "B");
    let (_, de_both_1) = find_edge_by_nodes(&reader, &layout, "C", "D");
    let (_, de_both_2) = find_edge_by_nodes(&reader, &layout, "D", "E");
    assert_eq!(de_fwd.truck_speed(), 15);
    assert_eq!(de_rev.truck_speed(), 15);
    assert_eq!(de_both_1.truck_speed(), 15);
    assert_eq!(de_both_2.truck_speed(), 15);
}

#[test]
fn standalone_use_truck_route() {
    let gridsize = 500.0;

    let ascii_map = r"
      A------B
      |      |
      |      |
      |      |
      |      |
      |      C
      |      |
      E------D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "AE" => {"highway" => "residential", "hgv" => "designated"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "ED" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/use_truck_route",
    );

    let options = [("/costing_options/truck/use_truck_route", "1")];

    let default_route = route(&map, &["A", "C"], "truck", NO_OPTIONS);

    let use_truck_route = route(&map, &["A", "C"], "truck", options);

    expect_path(&default_route, &["AB", "BC"], "");
    expect_path(&use_truck_route, &["AE", "ED", "CD"], "");
}

#[test]
fn standalone_low_road_class_penalty_1() {
    let gridsize = 100.0;

    // start and end of route on tertiary,
    // the route via unclassified roads is much
    // shorter. Make sure the unclassified path is chosen
    // despite low_class_penalty.
    let ascii_map = r"

      A1B-G-H-I-J-K2L
      |             |
      |             |
      |             |
      |             |
      |             |
      |             |
      |             |
      |             |
      E-------------F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "IJ" => {"highway" => "residential"},
        "JK" => {"highway" => "residential"},
        "KL" => {"highway" => "residential"},
        "LF" => {"highway" => "unclassified"},
        "AE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/low_class_penalty_1",
    );

    let route = route(&map, &["1", "2"], "truck", NO_OPTIONS);

    expect_path(&route, &["AB", "BG", "GH", "HI", "IJ", "JK", "KL"], "");
}

/// Similar to the first example, but make the detour shorter and therefore more favorable.
#[test]
fn standalone_low_road_class_penalty_2() {
    let gridsize = 100.0;

    let ascii_map = r"

      A-B-G-H-I-J-K-L
      1             2
      C             D
      |             |
      |             |
      |             |
      E-------------F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "IJ" => {"highway" => "residential"},
        "JK" => {"highway" => "residential"},
        "KL" => {"highway" => "residential"},
        "LD" => {"highway" => "unclassified"},
        "AC" => {"highway" => "unclassified"},
        "CE" => {"highway" => "unclassified"},
        "DF" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/low_class_penalty_2",
    );

    let route = route(&map, &["1", "2"], "truck", NO_OPTIONS);

    // should avoid the residential path here
    expect_path(&route, &["AC", "CE", "EF", "DF", "LD"], "");
}
