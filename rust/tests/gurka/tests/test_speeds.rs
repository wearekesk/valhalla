//! Port of `test/gurka/test_speeds.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::clone_on_copy,
    clippy::trivially_copy_pass_by_ref,
    clippy::too_many_lines
)]

use std::sync::{Mutex, MutexGuard, OnceLock};

use baldr::K_MAX_ASSUMED_SPEED;
use baldr::time_domain::{K_NTH_DOW, TimeDomain};
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles, buildtiles_with, do_action_waypoints};
use proto::options::Action;
use proto::trip_leg::TimeDomain as TripLegTimeDomain;
use serde_json::{Value, json};
use sif::{CostingExt, OptionsExt};

// TopSpeedTest and TopSpeed.CurrentLayerIsIgnored build in the same work dir
static TOPSPEED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    TOPSPEED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn route(map: &Map, waypoints: &[&str], costing: &str, options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

/*************************************************************/
// top_speed costing option

/// `TopSpeedTest::SetUpTestSuite`.
fn speed_map() -> Map {
    let gridsize = 10.0;

    let ascii_map = r"
      B------C
      |      |
      |      |
      A      D
      |      |
      E------F
    ";

    let ways = gurka::ways! {
        "ABCD" => {"highway" => "residential", "maxspeed" => "45"},
        "AEFD" => {"highway" => "residential", "maxspeed" => "20"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/topspeed",
    )
}

fn get_duration(route: &proto::Api) -> f32 {
    route.directions.as_ref().unwrap().routes[0].legs[0]
        .summary
        .as_ref()
        .unwrap()
        .time as f32
}

fn do_tests(costing: &str, options: &[(&str, &str)]) {
    let _guard = lock();
    let speed_map = speed_map();

    let default_route = route(&speed_map, &["A", "D"], costing, &[]);
    let default_time = get_duration(&default_route);

    let capped_route = route(&speed_map, &["A", "D"], costing, options);
    let capped_time = get_duration(&capped_route);

    gurka::assert::raw::expect_path(&default_route, &["ABCD"], "");
    gurka::assert::raw::expect_path(&capped_route, &["AEFD"], "");
    gurka::assert::raw::expect_eta(&capped_route, 19.8, 0.001);
    assert!(capped_time > default_time);
}

#[test]
fn top_speed_test_auto_top_speed() {
    do_tests("auto", &[("/costing_options/auto/top_speed", "20")]);
}

#[test]
fn top_speed_test_truck_top_speed() {
    do_tests("truck", &[("/costing_options/truck/top_speed", "20")]);
}

#[test]
fn top_speed_test_scooter_top_speed() {
    do_tests(
        "motor_scooter",
        &[("/costing_options/motor_scooter/top_speed", "20")],
    );
}

#[test]
fn top_speed_test_motorcycle_top_speed() {
    do_tests(
        "motorcycle",
        &[("/costing_options/motorcycle/top_speed", "20")],
    );
}

#[test]
fn top_speed_test_bus_top_speed() {
    do_tests("bus", &[("/costing_options/bus/top_speed", "20")]);
}

#[test]
fn top_speed_test_taxi_top_speed() {
    do_tests("taxi", &[("/costing_options/taxi/top_speed", "20")]);
}

#[test]
fn top_speed_test_clamp_max_speed() {
    let mut api = proto::Api::default();
    let options = api.options.get_or_insert_with(Default::default);
    let dom = json!({"auto": {"top_speed": 500}});
    let mut co = proto::Costing::default();

    options.set_costing_type(proto::costing::Type::Auto);
    let info = api.info.get_or_insert_with(Default::default);
    sif::autocost::parse_auto_cost_options(&dom, "/auto", &mut co, &mut info.warnings);

    assert_eq!(co.options().top_speed(), f32::from(K_MAX_ASSUMED_SPEED));
    let warnings = &api.info.as_ref().unwrap().warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, 500);
    assert!(
        warnings[0].description.contains("top_speed"),
        "{}",
        warnings[0].description
    );
}

#[test]
fn top_speed_current_layer_is_ignored() {
    let _guard = lock();
    let gridsize = 10.0;

    let ascii_map = r"
      A---B----------C--D
          |          |
          E----------F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "maxspeed" => "20"},
        "CD" => {"highway" => "residential", "maxspeed" => "20"},
        "BC" => {"highway" => "residential", "maxspeed" => "70"},
        "BEFC" => {"highway" => "residential", "maxspeed" => "20"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let mut map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/topspeed",
    );

    map.config
        .put(
            "mjolnir.traffic_extract",
            &test_utils::resolve("test/data/topspeed/traffic.tar"),
        )
        .unwrap();

    // add live traffic
    test_utils::build_live_traffic_data_default(&map.config);
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
        traffic_speed.set_overall_encoded_speed(20 >> 1);
        traffic_speed.set_encoded_speed1(20 >> 1);
        traffic_speed.set_breakpoint1(255);
    });

    let default_route = route(
        &map,
        &["A", "D"],
        "auto",
        &[("/date_time/type", "0"), ("/date_time/value", "current")],
    );
    let capped_route = route(
        &map,
        &["A", "D"],
        "auto",
        &[
            ("/costing_options/auto/top_speed", "20"),
            ("/date_time/type", "0"),
            ("/date_time/value", "current"),
        ],
    );

    // for default route all edges has the same live speed so the shortest path is expected to be
    // returned(ABCD)
    gurka::assert::raw::expect_path(&default_route, &["AB", "BC", "CD"], "");
    // for capped route, the longest route is expected to be returned because for BC edge:
    //  top_speed=20kmh
    //  average_edge_speed=70kmh(current layer is ignored when top_speed option is active)
    // 70 kmh > 20 kmh so BC edge is penalized
    gurka::assert::raw::expect_path(&capped_route, &["AB", "BEFC", "CD"], "");
}

/*************************************************************/
// conditional speed limits (maxspeed:conditional)

fn from_proto(proto: &TripLegTimeDomain) -> TimeDomain {
    let mut td = TimeDomain::default();
    td.set_type(proto.day_dow_type != 0);
    td.set_dow(proto.dow_mask as u8).unwrap();
    td.set_begin_hrs(proto.begin_hrs as u8).unwrap();
    td.set_begin_mins(proto.begin_mins as u8).unwrap();
    td.set_begin_month(proto.begin_month as u8).unwrap();
    td.set_begin_day_dow(proto.begin_day_dow as u8).unwrap();
    td.set_begin_week(proto.begin_week as u8).unwrap();
    td.set_end_hrs(proto.end_hrs as u8).unwrap();
    td.set_end_mins(proto.end_mins as u8).unwrap();
    td.set_end_month(proto.end_month as u8).unwrap();
    td.set_end_day_dow(proto.end_day_dow as u8).unwrap();
    td.set_end_week(proto.end_week as u8).unwrap();
    td
}

/// `operator==(TripLeg_TimeDomain, TimeDomain)`.
fn expect_condition(proto: &TripLegTimeDomain, td: &TimeDomain) {
    let actual = from_proto(proto);
    assert_eq!(td.td_value(), actual.td_value(), "{actual} != {td}");
}

fn conditional_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let grid_size_meters = 100.0;

        let ascii_map = r"
               M
              /|\
             / 3 2
            /  |  \
    A------B-------C---1--D
    E------F-------G------H
            \  |  /
             \ | /
              \|/
               N
               |
               4
               |
               O--5--P-6-R
                         |
                         7
                         |
                         Q
    ";

        let ways = gurka::ways! {
            "DCBA" => {
                "ref" => "A20",
                "highway" => "motorway",
                "oneway" => "yes",
                "maxspeed" => "100",
                "maxspeed:conditional" => "120 @ (19:00-06:00)",
            },
            "EFGH" => {
                "ref" => "A20",
                "highway" => "motorway",
                "oneway" => "yes",
                "maxspeed" => "100",
                "maxspeed:conditional" => "120 @ (19:00-06:00)",
            },

            "MB" => {"highway" => "motorway_link", "oneway" => "yes", "maxspeed" => "100"},
            "CM" => {"highway" => "motorway_link", "oneway" => "yes", "maxspeed" => "100"},
            "NG" => {"highway" => "motorway_link", "oneway" => "yes", "maxspeed" => "100"},
            "FN" => {"highway" => "motorway_link", "oneway" => "yes", "maxspeed" => "100"},

            "MNO" => {
                "highway" => "secondary",
                "maxspeed" => "80",
                "maxspeed:conditional" => "70 @ (Jun-Aug Sa,Su 08:00-20:00)",
            },

            "OP" => {"highway" => "tertiary", "maxspeed" => "50"},
            "PR" => {
                "highway" => "tertiary",
                "maxspeed" => "50",
                "maxspeed:conditional" => "30 @ (Mo-Fr 07:00-16:00; Sa 09:00-16:00; Su 09:00-16:00)",
            },
            "RQ" => {
                "highway" => "tertiary",
                "maxspeed" => "50",
                "maxspeed:conditional" => "20 @ (Dec Fr[-1]-Jan Mo[2])",
            },
        };

        let layout = map_to_coordinates_default(ascii_map, grid_size_meters);
        let tz = test_utils::resolve("test/data/tz.sqlite");
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/conditional_speedlimits",
            [("mjolnir.timezone", tz.as_str())],
        )
    })
}

#[test]
fn conditional_speedlimit_route_api_proto() {
    let map = conditional_map();
    let result = route(
        map,
        &["D", "Q"],
        "auto",
        &[("/date_time/value", "2024-08-15T21:00")],
    );
    let trip = result.trip.as_ref().unwrap();
    assert_eq!(trip.routes.len(), 1);
    assert_eq!(trip.routes[0].legs.len(), 1);
    let leg = &trip.routes[0].legs[0];
    assert_eq!(leg.node.len(), 8);

    gurka::assert::raw::expect_path(
        &result,
        &["A20/DCBA", "CM", "MNO", "MNO", "OP", "PR", "RQ"],
        "",
    );
    let edge = |i: usize| leg.node[i].edge.clone().unwrap_or_default();
    // Regular speed limit are not affected, even if date was passed
    assert_eq!(edge(0).speed_limit, 100); // DC
    assert_eq!(edge(1).speed_limit, 100); // CM
    assert_eq!(edge(2).speed_limit, 80); // MN
    assert_eq!(edge(3).speed_limit, 80); // NO
    assert_eq!(edge(4).speed_limit, 50); // OP
    assert_eq!(edge(5).speed_limit, 50); // PR
    assert_eq!(edge(6).speed_limit, 50); // RQ
    assert_eq!(edge(7).speed_limit, 0); // the end

    let condition = |e: &proto::trip_leg::Edge, i: usize| {
        e.conditional_speed_limits[i]
            .condition
            .clone()
            .unwrap_or_default()
    };

    // Now check conditional speed limits
    // 120 @ (19:00-06:00)
    assert_eq!(edge(0).conditional_speed_limits.len(), 1); // one condition on DC
    assert_eq!(edge(0).conditional_speed_limits[0].speed_limit, 120);
    {
        let mut c = TimeDomain::default();
        c.set_begin_hrs(19).unwrap();
        c.set_end_hrs(6).unwrap();
        expect_condition(&condition(&edge(0), 0), &c);
    }

    assert_eq!(edge(1).conditional_speed_limits.len(), 0);

    // 90 @ (Jun-Aug Sa,Su 08:00-20:00)
    {
        let mut c = TimeDomain::default();
        c.set_begin_month(6).unwrap();
        c.set_end_month(8).unwrap();
        c.set_dow(0b100_0001).unwrap(); // Week starts from kSunday
        c.set_begin_hrs(8).unwrap();
        c.set_end_hrs(20).unwrap();

        assert_eq!(edge(2).conditional_speed_limits.len(), 1);
        assert_eq!(edge(2).conditional_speed_limits[0].speed_limit, 70);
        expect_condition(&condition(&edge(2), 0), &c);

        assert_eq!(edge(3).conditional_speed_limits.len(), 1);
        assert_eq!(edge(3).conditional_speed_limits[0].speed_limit, 70);
        expect_condition(&condition(&edge(3), 0), &c);
    }

    assert_eq!(edge(4).conditional_speed_limits.len(), 0);

    // "30 @ (Mo-Fr 07:00-16:00; Sa 09:00-16:00; Su 09:00-16:00)"}
    assert_eq!(edge(5).conditional_speed_limits.len(), 3); // three time ranges on PR
    let mut condtitions: Vec<TripLegTimeDomain> = Vec::new();
    for conditional_speed_limit in &edge(5).conditional_speed_limits {
        assert_eq!(conditional_speed_limit.speed_limit, 30);
        condtitions.push(
            conditional_speed_limit
                .condition
                .clone()
                .unwrap_or_default(),
        );
    }
    // Conditions are stored unsorted, so let's sort them for comparison
    condtitions.sort_by(|lha, rha| {
        (lha.dow_mask, lha.begin_hrs, lha.end_hrs).cmp(&(rha.dow_mask, rha.begin_hrs, rha.end_hrs))
    });

    {
        // Su 09:00-16:00
        let mut c = TimeDomain::default();
        c.set_dow(0b000_0001).unwrap(); // Week starts from kSunday
        c.set_begin_hrs(9).unwrap();
        c.set_end_hrs(16).unwrap();
        expect_condition(&condtitions[0], &c);
    }
    {
        // Mo-Fr 07:00-16:00
        let mut c = TimeDomain::default();
        c.set_dow(0b011_1110).unwrap(); // Week starts from kSunday
        c.set_begin_hrs(7).unwrap();
        c.set_end_hrs(16).unwrap();
        expect_condition(&condtitions[1], &c);
    }
    {
        // Sa 09:00-16:00
        let mut c = TimeDomain::default();
        c.set_dow(0b100_0000).unwrap(); // Week starts from kSunday
        c.set_begin_hrs(9).unwrap();
        c.set_end_hrs(16).unwrap();
        expect_condition(&condtitions[2], &c);
    }

    assert_eq!(edge(6).conditional_speed_limits.len(), 1);
    assert_eq!(edge(6).conditional_speed_limits[0].speed_limit, 20);
    {
        // Dec Fr[-1]-Jan Mo[2]
        let mut c = TimeDomain::default();
        c.set_type(K_NTH_DOW != 0);
        c.set_dow(0b111_1111).unwrap(); // Magic mask that means every day, don't ask why it is not 0
        c.set_begin_month(12).unwrap(); // Dec
        c.set_begin_day_dow(6).unwrap(); // Fr
        c.set_begin_week(5).unwrap(); // [-1]
        c.set_end_month(1).unwrap(); // Jan
        c.set_end_day_dow(2).unwrap(); // Mo
        c.set_end_week(2).unwrap(); // [2]
        expect_condition(&condition(&edge(6), 0), &c);
    }

    assert_eq!(edge(7).conditional_speed_limits.len(), 0);
}

/// rapidjson's `value == int`: numbers compare by value whatever their representation.
fn expect_number(v: &Value, expected: f64) {
    assert_eq!(v.as_f64(), Some(expected), "{v} != {expected}");
}

#[test]
fn conditional_speedlimit_locate_api_json() {
    let map = conditional_map();
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut json = String::new();
    do_action_waypoints(
        Action::Locate,
        map,
        &["1", "2", "3", "4", "5", "6", "7"],
        "auto",
        [] as [(&str, &str); 0],
        Some(reader),
        Some(&mut json),
        "break",
        None,
    );

    let root: Value = serde_json::from_str(&json).unwrap_or_else(|e| panic!("{e}: {json}"));
    assert_eq!(root.as_array().unwrap().len(), 7);

    let edge_info = |i: usize| root.pointer(&format!("/{i}/edges/0/edge_info")).unwrap();
    let conditions = |v: &Value| v["conditional_speed_limits"].as_object().unwrap().clone();

    let edge_info_0 = edge_info(0);
    expect_number(&edge_info_0["speed_limit"], 100.0);
    assert!(edge_info_0.get("conditional_speed_limits").is_some());
    for (k, v) in conditions(edge_info_0) {
        assert_eq!(k, "19:00-06:00");
        expect_number(&v, 120.0);
    }

    let edge_info_1 = edge_info(1);
    expect_number(&edge_info_1["speed_limit"], 100.0);
    assert!(edge_info_1.get("conditional_speed_limits").is_none());

    let edge_info_2 = edge_info(2);
    expect_number(&edge_info_2["speed_limit"], 80.0);
    assert!(edge_info_2.get("conditional_speed_limits").is_some());
    for (k, v) in conditions(edge_info_2) {
        assert_eq!(k, "Jun-Aug Su,Sa 08:00-20:00");
        expect_number(&v, 70.0);
    }

    let edge_info_3 = edge_info(3);
    expect_number(&edge_info_3["speed_limit"], 80.0);
    assert!(edge_info_3.get("conditional_speed_limits").is_some());
    for (k, v) in conditions(edge_info_3) {
        assert_eq!(k, "Jun-Aug Su,Sa 08:00-20:00");
        expect_number(&v, 70.0);
    }

    let edge_info_4 = edge_info(4);
    expect_number(&edge_info_4["speed_limit"], 50.0);
    assert!(edge_info_4.get("conditional_speed_limits").is_none());

    let edge_info_5 = edge_info(5);
    expect_number(&edge_info_5["speed_limit"], 50.0);
    assert!(edge_info_5.get("conditional_speed_limits").is_some());

    // Conditions might be in different order, let's sort them and then check
    let mut conditions_str = Vec::new();
    for (name, value) in conditions(edge_info_5) {
        conditions_str.push(name);
        expect_number(&value, 30.0);
    }
    conditions_str.sort();
    assert_eq!(conditions_str.len(), 3);
    assert_eq!(conditions_str[0], "Mo-Fr 07:00-16:00");
    assert_eq!(conditions_str[1], "Sa 09:00-16:00");
    assert_eq!(conditions_str[2], "Su 09:00-16:00");

    let edge_info_6 = edge_info(6);
    expect_number(&edge_info_6["speed_limit"], 50.0);
    assert!(edge_info_6.get("conditional_speed_limits").is_some());
    for (k, v) in conditions(edge_info_6) {
        assert_eq!(k, "Dec Fr[-1]-Jan Mo[2]");
        expect_number(&v, 20.0);
    }
}

#[test]
fn maxspeed_walk_speed_limit_is_five() {
    let ascii_map = r"
    A----B----C
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "maxspeed" => "walk"},
        "BC" => {"highway" => "residential", "maxspeed" => "30"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/maxspeed_walk",
    );
    let result = route(&map, &["A", "C"], "auto", &[]);
    let leg = &result.trip.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.node[0].edge.as_ref().unwrap().speed_limit, 5); // AB: maxspeed=walk
    assert_eq!(leg.node[1].edge.as_ref().unwrap().speed_limit, 30); // BC: maxspeed=30
}
