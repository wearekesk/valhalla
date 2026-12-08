//! Port of `test/gurka/test_traffic_smoothing.cc`.

// casts mirror the C++ conversions of the original test
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use std::sync::OnceLock;

use baldr::graph_tile::GraphTile;
use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use baldr::{
    DirectedEdge, K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK,
    K_INVALID_SECONDS_OF_WEEK, K_PREDICTED_FLOW_MASK,
};
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles, buildtiles_with, do_action};
use proto::options::Action;

const CURRENT: u32 = 52;
const HISTORICAL_MAX: u32 = 31;
const CONSTRAINED: u32 = 40;
const FREEFLOW: u32 = 100;
const MAX_SPEED: u32 = 70;

fn put_traffic_extract(map: &mut Map) {
    let tile_dir: String = map.config.get("mjolnir.tile_dir").unwrap();
    map.config
        .put(
            "mjolnir.traffic_extract",
            &format!("{tile_dir}/traffic.tar"),
        )
        .unwrap();
}

fn set_traffic(map: &Map) {
    // add live traffic
    test_utils::build_live_traffic_data_default(&map.config);
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
        traffic_speed.set_overall_encoded_speed(52 >> 1);
        traffic_speed.set_encoded_speed1(52 >> 1);
        traffic_speed.set_breakpoint1(255);
    });

    test_utils::customize_historical_traffic(&map.config, |e: &mut DirectedEdge| {
        e.set_constrained_flow_speed(40);
        e.set_free_flow_speed(100);

        // speeds for every 5 min bucket of the week
        let mut historical = [10.0f32; K_BUCKETS_PER_WEEK as usize];
        for (i, h) in historical.iter_mut().enumerate() {
            let min_timestamp = (i % (24 * 12)) / 12;
            // speeds varies from 19 to 31 km/h.
            *h = if min_timestamp < 12 {
                (31 - min_timestamp) as f32
            } else {
                (19 + (min_timestamp - 12)) as f32
            };
        }
        Some(historical)
    });
}

fn small_route_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
      A----B
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "maxspeed" => MAX_SPEED.to_string()},
        };
        let layout = map_to_coordinates_default(ascii_map, 10000.0);
        let mut map = buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/speed_smoothing",
        );
        put_traffic_extract(&mut map);
        set_traffic(&map);
        map
    })
}

/// `GetSpeed(e, flow_mask, seconds, false, nullptr, seconds_from_now)`.
fn speed(tile: &GraphTile, e: &DirectedEdge, flow_mask: u8, seconds: u64, from_now: u64) -> u32 {
    tile.get_speed(e, flow_mask, seconds, false, None, from_now)
}

fn expect_near(actual: f64, expected: f64, margin: f64) {
    assert!(
        (actual - expected).abs() <= margin,
        "{actual} is not within {margin} of {expected}"
    );
}

fn for_each_edge(map: &Map, mut f: impl FnMut(&GraphTile, &DirectedEdge)) {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for e in tile.directed_edges() {
            f(&tile, e);
        }
    }
}

#[test]
fn small_route_speed_test_current_traffic() {
    let map = small_route_map();
    for_each_edge(map, |tile, e| {
        {
            // default seconds_from_now value is 0, live traffic is used
            let flow_mask = K_CURRENT_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, 0, 0), CURRENT);
            assert_eq!(speed(tile, e, flow_mask, 10000, 0), CURRENT);
            // the same when it is set manually
            assert_eq!(speed(tile, e, flow_mask, 0, 0), CURRENT);
        }
        {
            // mix of live traffic and default edge speed
            let flow_mask = K_CURRENT_FLOW_MASK;
            // 6 minutes
            expect_near(
                f64::from(speed(tile, e, flow_mask, 0, 360)),
                f64::from(MAX_SPEED) * 0.1 + f64::from(CURRENT) * 0.9,
                1.0,
            );
            // 40 minutes
            expect_near(
                f64::from(speed(tile, e, flow_mask, 0, 2400)),
                f64::from(MAX_SPEED) * 0.666 + f64::from(CURRENT) * 0.333,
                1.0,
            );
            // 1 hour, no live traffic is used
            assert_eq!(speed(tile, e, flow_mask, 0, 3600), MAX_SPEED);
        }
        {
            // mix of live traffic and predicted
            let flow_mask = K_CURRENT_FLOW_MASK | K_PREDICTED_FLOW_MASK;
            // live traffic only is used for current time
            assert_eq!(speed(tile, e, flow_mask, 0, 0), CURRENT);
            assert_eq!(speed(tile, e, flow_mask, 1000, 0), CURRENT);
            // 6 minutes
            expect_near(
                f64::from(speed(tile, e, flow_mask, 0, 360)),
                f64::from(HISTORICAL_MAX) * 0.1 + f64::from(CURRENT) * 0.9,
                1.0,
            );
            // 40 minutes
            expect_near(
                f64::from(speed(tile, e, flow_mask, 0, 2400)),
                f64::from(HISTORICAL_MAX) * 0.666 + f64::from(CURRENT) * 0.333 + 0.1,
                1.0,
            );
            // 1 hour
            assert_eq!(speed(tile, e, flow_mask, 0, 3600), HISTORICAL_MAX);
        }
        {
            // current and constrained mix
            let flow_mask = K_CURRENT_FLOW_MASK | K_CONSTRAINED_FLOW_MASK;
            expect_near(
                f64::from(speed(tile, e, flow_mask, 60 * 60 * 12, 360)),
                f64::from(CONSTRAINED) * 0.1 + f64::from(CURRENT) * 0.9,
                1.0,
            );
            // current and freeflow mix
            let flow_mask = K_CURRENT_FLOW_MASK | K_FREE_FLOW_MASK;
            expect_near(
                f64::from(speed(tile, e, flow_mask, 60 * 60 * 19, 360)),
                f64::from(FREEFLOW) * 0.1 + f64::from(CURRENT) * 0.9,
                1.0,
            );
            // current flow is not allowed, predicted traffic is used for current time instead
            assert_eq!(speed(tile, e, K_PREDICTED_FLOW_MASK, 0, 0), HISTORICAL_MAX);
        }
    });
}

#[test]
fn small_route_speed_test_predicted_traffic() {
    let map = small_route_map();
    for_each_edge(map, |tile, e| {
        {
            // historical speed changes over time
            let flow_mask = K_PREDICTED_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, 100, 0), HISTORICAL_MAX);
            assert_eq!(
                speed(tile, e, flow_mask, 3 * 24 * 60 * 60, 0),
                HISTORICAL_MAX
            ); // Wednesday 12pm
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 5, 0), 26); // Monday 5am
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 7, 0), 24); // Monday 7am
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 13, 0), 20); // Monday 1pm
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 19, 0), 26); // Monday 7pm
        }
        {
            // mix of predicted and live speeds
            let (evening_time, evening_speed) = (19 * 60 * 60, 26u32);
            let flow_mask = K_PREDICTED_FLOW_MASK | K_CURRENT_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, evening_time, 0), CURRENT);
            // 7 pm is in more than 1 hour
            assert_eq!(speed(tile, e, flow_mask, evening_time, 3700), evening_speed);
            // 7 pm is in 6 minutes
            expect_near(
                f64::from(speed(tile, e, flow_mask, evening_time, 360)),
                f64::from(evening_speed) * 0.1 + f64::from(CURRENT) * 0.9,
                1.0,
            );
        }
        {
            // predicted flow is not set, predicted speed is not used
            assert_eq!(tile.get_speed_default(e), CONSTRAINED);
            assert_eq!(
                speed(
                    tile,
                    e,
                    K_CONSTRAINED_FLOW_MASK,
                    K_INVALID_SECONDS_OF_WEEK,
                    0
                ),
                CONSTRAINED
            );
            assert_eq!(
                speed(tile, e, K_FREE_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK, 0),
                FREEFLOW
            );
        }
    });
}

#[test]
fn small_route_speed_test_constrained_and_free_flow_traffic() {
    let map = small_route_map();
    for_each_edge(map, |tile, e| {
        {
            // basic constrained
            let flow_mask = K_CONSTRAINED_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 12, 0), CONSTRAINED);
            assert_eq!(speed(tile, e, flow_mask, 0, 0), MAX_SPEED);

            // basic freeflow
            let flow_mask = K_FREE_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 12, 0), MAX_SPEED);
            assert_eq!(speed(tile, e, flow_mask, 0, 0), FREEFLOW);
        }
        {
            // both constrained and freeflow allowed
            let flow_mask = K_CONSTRAINED_FLOW_MASK | K_FREE_FLOW_MASK;
            assert_eq!(speed(tile, e, flow_mask, 60 * 60 * 12, 0), CONSTRAINED);
            assert_eq!(speed(tile, e, flow_mask, 0, 0), FREEFLOW);
        }
        {
            // constrained and freeflow are not set
            assert_ne!(speed(tile, e, K_CURRENT_FLOW_MASK, 0, 0), CONSTRAINED);
            assert_ne!(speed(tile, e, K_CURRENT_FLOW_MASK, 0, 0), FREEFLOW);
            assert_ne!(speed(tile, e, K_PREDICTED_FLOW_MASK, 0, 0), CONSTRAINED);
            assert_ne!(speed(tile, e, K_PREDICTED_FLOW_MASK, 0, 0), FREEFLOW);
        }
    });
}

/// `date::civil_from_days`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The UTC time `minutes` from now as `%FT%R`.
fn date_time_in_n_minutes(minutes: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let total_minutes = (now.as_secs() as i64 + minutes * 60).div_euclid(60);
    let days = total_minutes.div_euclid(24 * 60);
    let minute_of_day = total_minutes.rem_euclid(24 * 60);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}",
        minute_of_day / 60,
        minute_of_day % 60
    )
}

fn calculate_eta(result: &proto::Api) -> f64 {
    assert_eq!(result.trip.as_ref().unwrap().routes.len(), 1);
    result.directions.as_ref().unwrap().routes[0]
        .legs
        .iter()
        .map(|leg| leg.summary.as_ref().map_or(0.0, |s| s.time))
        .sum()
}

fn algorithm(result: &proto::Api) -> &str {
    &result.trip.as_ref().unwrap().routes[0].legs[0].algorithms[0]
}

fn make_route_request(
    map: &Map,
    from: &str,
    to: &str,
    speed_types: &str,
    prioritize_bidirectional: bool,
    date_time_type: i32,
    date_time_value: &str,
) -> String {
    let (a, b) = (map.nodes[from], map.nodes[to]);
    format!(
        r#"{{
      "locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],
      "costing": "auto",
      "costing_options":{{"auto":{{"speed_types":[{speed_types}]}}}},
      "prioritize_bidirectional":{prioritize_bidirectional},
      "date_time": {{ "type": "{date_time_type}", "value": "{date_time_value}" }}
    }}"#,
        a.lat(),
        a.lng(),
        b.lat(),
        b.lng()
    )
}

fn route(map: &Map, request: &str) -> proto::Api {
    do_action(Action::Route, map, request, None, None)
}

fn route_with_traffic_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
      A----B-----C-----D
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "CD" => {"highway" => "primary"},
        };
        let layout = map_to_coordinates_default(ascii_map, 10000.0);
        let mut map = buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/route_traffic_depends_on_time",
        );
        put_traffic_extract(&mut map);
        set_traffic(&map);
        map
    })
}

#[test]
fn route_with_traffic_one_edge_current_time() {
    let map = route_with_traffic_map();
    let speeds = r#""freeflow","constrained","predicted","current""#;

    let mut results = vec![
        // invariant
        route(
            map,
            &make_route_request(map, "A", "B", speeds, false, 3, "current"),
        ),
        route(
            map,
            &make_route_request(map, "A", "B", speeds, true, 3, "current"),
        ),
        // depart_at = now
        route(
            map,
            &make_route_request(map, "A", "B", speeds, false, 0, "current"),
        ),
        route(
            map,
            &make_route_request(map, "A", "B", speeds, true, 0, "current"),
        ),
        // additional check, date_time_value should be ignored when type=0 (current)
        route(
            map,
            &make_route_request(map, "A", "B", speeds, false, 0, "2021-11-08T00:00"),
        ),
    ];
    // depart_at = current_date_time
    let date_time = date_time_in_n_minutes(0);
    results.push(route(
        map,
        &make_route_request(map, "A", "B", speeds, false, 1, &date_time),
    ));
    results.push(route(
        map,
        &make_route_request(map, "A", "B", speeds, true, 1, &date_time),
    ));

    // arrive_by = current_date_time
    results.push(route(
        map,
        &make_route_request(map, "A", "B", speeds, false, 2, &date_time),
    ));
    results.push(route(
        map,
        &make_route_request(map, "A", "B", speeds, true, 2, &date_time),
    ));
    for result in &results {
        gurka::assert::raw::expect_path_length(result, 50.0, 1.0);
        // live traffic is used whenever current time is specified
        // error margin is set to 70, because live speed can be mixed with predicted
        // when a new minute starts, in this case edge speed can become 51 instead of 52.
        gurka::assert::raw::expect_eta(result, 3461.0, 70.0);
    }
}

#[test]
fn route_with_traffic_reverse_astar_has_time_dependent_traffic() {
    let map = route_with_traffic_map();
    let speeds = r#""freeflow","constrained","predicted","current""#;

    for prioritize_bidirectional in [true, false] {
        let result = route(
            map,
            &make_route_request(
                map,
                "A",
                "D",
                speeds,
                prioritize_bidirectional,
                2,
                "2021-11-08T00:00",
            ),
        );
        assert_eq!(algorithm(&result), "time_dependent_reverse_a*");
        // the last edge has speed of 31, next has speed 28 km/h, the first edge - 26km/h
        gurka::assert::raw::expect_eta(&result, 21605.0, 30.0);
    }
}

#[test]
fn route_with_traffic_algo_prioritization_with_depart_at() {
    let map = route_with_traffic_map();
    let speeds = r#""predicted","current""#;

    let result = route(
        map,
        &make_route_request(map, "A", "D", speeds, false, 1, "2021-11-08T00:00"),
    );
    assert_eq!(algorithm(&result), "time_dependent_forward_a*");
    let time_dependent_eta = calculate_eta(&result);

    let result = route(
        map,
        &make_route_request(map, "A", "D", speeds, true, 1, "2021-11-08T00:00"),
    );
    assert_eq!(algorithm(&result), "bidirectional_a*");
    let bidirectional_eta = calculate_eta(&result);

    // ETAs calculated by two algos should be equal
    expect_near(time_dependent_eta, bidirectional_eta, 0.1);

    // live is not used. One edge should have predicted speed 31, the second has predicted speed 30
    // km/h, the last edge's speed is 28.
    expect_near(bidirectional_eta, 20720.0, 1.0);
}

#[test]
fn route_with_traffic_invariant_stays_invariant() {
    let map = route_with_traffic_map();
    let speeds = r#""predicted""#;

    {
        let prioritize_bidirectional = true;
        let result = route(
            map,
            &make_route_request(
                map,
                "A",
                "D",
                speeds,
                prioritize_bidirectional,
                1,
                "2021-11-08T00:00",
            ),
        );
        assert_eq!(algorithm(&result), "bidirectional_a*");
        // one should have predicted speed 31, the second has predicted speed 30, next speed is 28.
        gurka::assert::raw::expect_eta(&result, 20720.0, 30.0);
    }

    {
        // invariant time
        let result = route(
            map,
            &make_route_request(map, "A", "D", speeds, true, 3, "2021-11-08T00:00"),
        );
        assert_eq!(algorithm(&result), "bidirectional_a*");
        // all edges have current speed - 31
        gurka::assert::raw::expect_eta(&result, 19741.0, 10.0);
    }
}

#[test]
fn route_with_traffic_live_on_but_not_used() {
    let map = route_with_traffic_map();
    let minutes_from_now = [
        -60 * 24 * 7, // week before
        -60 * 7,      // 7 hours before
        70,           // 1 hr 10 minutes
        2 * 60,       // in 2 hours
        60 * 24 * 3,  // in 3 days
    ];

    for minute in minutes_from_now {
        let date_time = date_time_in_n_minutes(minute);
        let speed_sets = [r#""predicted""#, r#""predicted","current""#];
        let mut etas = Vec::new();
        for speeds in speed_sets {
            for prioritize_bidirectional in [true, false] {
                let result = route(
                    map,
                    &make_route_request(
                        map,
                        "A",
                        "D",
                        speeds,
                        prioritize_bidirectional,
                        1,
                        &date_time,
                    ),
                );
                if prioritize_bidirectional {
                    assert_eq!(algorithm(&result), "bidirectional_a*");
                } else {
                    assert_eq!(algorithm(&result), "time_dependent_forward_a*");
                }
                etas.push(calculate_eta(&result));
            }
        }
        for w in etas.windows(2) {
            // Live traffic is not used, algos should return the same ETA.
            assert_eq!(w[0], w[1], "minute {minute}: {etas:?}");
        }
    }
}

#[test]
fn route_with_traffic_invariant_live_on_but_not_used() {
    let map = route_with_traffic_map();
    let speeds = r#""freeflow","constrained","predicted","current""#;

    let result = route(
        map,
        &make_route_request(map, "A", "D", speeds, false, 3, "2021-11-08T00:00"),
    );
    assert_eq!(algorithm(&result), "bidirectional_a*");
    gurka::assert::raw::expect_path_length(&result, 170.0, 0.1);
    // live is not used. predicted speed 31 km/h everywhere.
    gurka::assert::raw::expect_eta(&result, 19741.0, 1.0);
}

#[test]
fn route_with_traffic_live_traffic_used_inthe_nearest_hour() {
    let map = route_with_traffic_map();
    // live traffic is used, even when time is not exactly current
    let date_times = [
        date_time_in_n_minutes(6), // 6 minutes from now, ~90% of the first edge has live speed.
        date_time_in_n_minutes(-90), // 90 minutes ago, second edge is affected by current speed.
    ];

    for date_time in &date_times {
        for date_time_type in [1, 3] {
            for prioritize_bidirectional in [true, false] {
                let mut speeds = r#""predicted""#.to_owned();
                let predicted_result = route(
                    map,
                    &make_route_request(
                        map,
                        "A",
                        "D",
                        &speeds,
                        prioritize_bidirectional,
                        date_time_type,
                        date_time,
                    ),
                );
                let predicted_eta = calculate_eta(&predicted_result);

                speeds += r#","current""#;
                let live_result = route(
                    map,
                    &make_route_request(
                        map,
                        "A",
                        "D",
                        &speeds,
                        prioritize_bidirectional,
                        date_time_type,
                        date_time,
                    ),
                );
                let live_eta = calculate_eta(&live_result);

                // live traffic is used, it is much faster then predicted
                assert!(live_eta <= predicted_eta, "{live_eta} > {predicted_eta}");
            }
        }
    }
}

#[test]
fn route_with_traffic_predicted_traffic_changes_over_time() {
    let map = route_with_traffic_map();
    let speeds = r#""predicted""#;

    for prioritize_bidirectional in [
        true,  // bidirectional part, recosting
        false, // time dependent algo
    ] {
        let result = route(
            map,
            &make_route_request(
                map,
                "A",
                "D",
                speeds,
                prioritize_bidirectional,
                1,
                "2021-11-08T00:00",
            ),
        );
        // one should have predicted speed 31, the second has predicted speed 30, next speed is 28.
        gurka::assert::raw::expect_eta(&result, 20720.0, 1.0);
    }

    let time_to_eta = [
        ("2021-11-08T00:00", 20720.0),
        ("2021-11-08T12:00", 28759.0),
        ("2021-11-08T18:00", 22948.0),
    ];
    for (date_time, eta) in time_to_eta {
        for prioritize_bidirectional in [true, false] {
            let result = route(
                map,
                &make_route_request(
                    map,
                    "A",
                    "D",
                    speeds,
                    prioritize_bidirectional,
                    1,
                    date_time,
                ),
            );
            gurka::assert::raw::expect_eta(&result, eta, 1.0);
        }
    }
}

#[test]
fn route_with_traffic_live_and_predicted_used_at_current_time() {
    let map = route_with_traffic_map();
    let speeds = r#""predicted","current""#;

    for date_time_type in [0, 1, 2] {
        for prioritize_bidirectional in [true, false] {
            let result = route(
                map,
                &make_route_request(
                    map,
                    "A",
                    "D",
                    speeds,
                    prioritize_bidirectional,
                    date_time_type,
                    "current",
                ),
            );
            // the first edge has live speed (52), second has a mix of live (52) and predicted
            // traffic (smth between 19 and 31), last has only predicted traffic (smth between 19
            // and 31).
            gurka::assert::raw::expect_eta(&result, 21211.0, 5500.0);
        }
    }

    {
        // invariant time
        let result = route(
            map,
            &make_route_request(map, "A", "D", speeds, true, 3, "current"),
        );
        // all edges have current live speed - 52
        gurka::assert::raw::expect_eta(&result, 11769.0, 10.0);
    }
}

#[test]
fn route_with_traffic_constrained_and_freeflow_traffic() {
    let map = route_with_traffic_map();
    let speeds = r#""freeflow","constrained""#;

    let time_to_eta_with_recosting = [
        ("2021-11-08T00:00", 6120.0),  // freeflow
        ("2021-11-08T12:00", 15300.0), // constrained
        ("2021-11-08T06:00", 9360.0),  // mixed, 2 freeflow (night), 1 constrained (day)
        ("2021-11-08T18:30", 8820.0),  // mixed, 1 constrained (day), 2 freeflow (night)
        ("2021-11-08T17:00", 12060.0), // mixed, 2 constrained (day), 1 freeflow (night)
    ];
    for (date_time, eta) in time_to_eta_with_recosting {
        let result = route(
            map,
            &make_route_request(map, "A", "D", speeds, true, 1, date_time),
        );
        gurka::assert::raw::expect_eta(&result, eta, 1.0);
    }

    let time_to_eta_invariant = [
        ("2021-11-08T06:00", 6120.0),  // no recosting -> freeflow everywhere
        ("2021-11-08T18:30", 15300.0), // no recosting -> constrained everywhere
        ("2021-11-08T17:00", 15300.0), // no recosting -> constrained everywhere
    ];
    for (date_time, eta) in time_to_eta_invariant {
        let result = route(
            map,
            &make_route_request(map, "A", "D", speeds, true, 3, date_time),
        );
        gurka::assert::raw::expect_eta(&result, eta, 1.0);
    }
}

fn make_mapmatch_request(
    map: &Map,
    from: &str,
    to: &str,
    speed_types: &str,
    date_time_value: &str,
) -> String {
    let (a, b) = (map.nodes[from], map.nodes[to]);
    format!(
        r#"{{
      "shape":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],
      "costing": "auto",
      "costing_options":{{"auto":{{"speed_types":[{speed_types}]}}}},
      "date_time":{{"value":"{date_time_value}","type":"1"}}
    }}"#,
        a.lat(),
        a.lng(),
        b.lat(),
        b.lng()
    )
}

fn map_match_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
      A----B-----C-------D
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "CD" => {"highway" => "primary"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let tz = test_utils::resolve("test/data/tz.sqlite");
        let mut map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/mapmatch_traffic_depends_on_time",
            [("mjolnir.timezone", tz.as_str())],
        );
        put_traffic_extract(&mut map);
        test_utils::build_live_traffic_data_default(&map.config);
        test_utils::customize_live_traffic_data(&map.config, |_, _, _, traffic_speed| {
            traffic_speed.set_overall_encoded_speed(2 >> 1);
            traffic_speed.set_encoded_speed1(2 >> 1);
            traffic_speed.set_breakpoint1(255);
        });

        test_utils::customize_historical_traffic(&map.config, |_| {
            // speeds for every 5 min bucket of the week
            Some([6.0f32; K_BUCKETS_PER_WEEK as usize])
        });
        map
    })
}

fn trace_route(map: &Map, request: &str) -> proto::Api {
    do_action(Action::TraceRoute, map, request, None, None)
}

#[test]
fn map_match_with_traffic_one_edge_live_traffic_eta() {
    let map = map_match_map();
    let speeds = r#""predicted","current""#;
    let result = trace_route(
        map,
        &make_mapmatch_request(map, "A", "B", speeds, "current"),
    );
    gurka::assert::raw::expect_path_length(&result, 0.5, 0.1);
    // live traffic only is used (2km/h)
    gurka::assert::raw::expect_eta(&result, 900.0, 0.01);
}

#[test]
fn map_match_with_traffic_live_mixed_with_predicted_on_the_first_edge() {
    let map = map_match_map();
    let speeds = r#""predicted","current""#;
    let date_time = date_time_in_n_minutes(40);
    let result = trace_route(
        map,
        &make_mapmatch_request(map, "A", "B", speeds, &date_time),
    );
    gurka::assert::raw::expect_path_length(&result, 0.5, 0.1);
    // 66% of predicted, 33% of live traffic
    gurka::assert::raw::expect_eta(&result, 450.0, 0.01);
}

#[test]
fn map_match_with_traffic_predicted_used_after_a_long_time_of_the_route() {
    let map = map_match_map();
    let speeds = r#""predicted","current""#;
    let result = trace_route(
        map,
        &make_mapmatch_request(map, "A", "D", speeds, "current"),
    );
    gurka::assert::raw::expect_path_length(&result, 1.9, 0.01);
    // live traffic is mixed with predicted on the last edges
    gurka::assert::raw::expect_eta(&result, 2340.0, 1.0);
}

#[test]
fn map_match_with_traffic_predicted_used_in10_hours() {
    let map = map_match_map();
    let speeds = r#""predicted","current""#;
    let date_time = date_time_in_n_minutes(60 * 10);
    let result = trace_route(
        map,
        &make_mapmatch_request(map, "A", "D", speeds, &date_time),
    );
    // predicted only is used (6km/h)
    gurka::assert::raw::expect_eta(&result, 1140.0, 1.0);
}

#[test]
fn map_match_with_traffic_date_time_snap() {
    let map = map_match_map();
    let speeds = r#""predicted","current""#;
    // live traffic is used in different proportions on the edges, because of time
    {
        let date_time = date_time_in_n_minutes(30);
        let result = trace_route(
            map,
            &make_mapmatch_request(map, "A", "D", speeds, &date_time),
        );
        gurka::assert::raw::expect_eta(&result, 1566.0, 1.0);
    }
    {
        let date_time = date_time_in_n_minutes(-30);
        let result = trace_route(
            map,
            &make_mapmatch_request(map, "A", "D", speeds, &date_time),
        );
        // live traffic is used more often (2 km/h instead of 6km/h for predicted)
        gurka::assert::raw::expect_eta(&result, 2610.0, 1.0);
    }
}
