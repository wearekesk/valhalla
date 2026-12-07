//! Port of `test/gurka/test_time_tracking.cc`.

// conversions are transcribed from the C++ test
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::assert_is_empty
)]

use std::sync::{Arc, Mutex, MutexGuard};

use baldr::GraphId;
use baldr::datetime::{self as dt, TzSysInfoCache};
use baldr::time_info::{K_INVALID_SECONDS_OF_WEEK, TimeInfo};
use graph_reader::{GraphReader, GraphTilePtr};
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use loki::pbf::latlng;
use loki::search::Search;
use midgard::pointll::PointLL;
use proto::Location;
use proto::costing::Type as CostingType;
use proto::options::Action;
use sif::costing::CostFactory;

const K_SECONDS_PER_WEEK: u64 = 604_800;

/// `make` and `routes` build into the same work dir.
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn ti(valid: bool, tz: u64, unix: u64, sow: u64, sfn: u64, neg: bool) -> TimeInfo {
    TimeInfo::new(valid, tz, unix, sow, sfn, neg)
}

/// `TimeInfo::make(location, reader, tz_cache, default_timezone_index)`: the timezone of the end
/// node of the first correlated edge that has one.
fn make(
    location: &mut Location,
    reader: &GraphReader,
    default_timezone_index: Option<i32>,
) -> TimeInfo {
    if location.date_time.is_empty() {
        return TimeInfo::invalid();
    }
    let edges: Vec<GraphId> = thor::pathalgorithm::correlated_edges(location)
        .iter()
        .map(|pe| GraphId::from_value(pe.graph_id))
        .collect();
    let timezones = edges.into_iter().map(|id| {
        let mut tile: Option<GraphTilePtr> = None;
        reader.directededge(id, &mut tile).map_or(0, |edge| {
            reader.get_timezone(edge.endnode(), &mut tile) as i32
        })
    });
    TimeInfo::make_from_candidates(&mut location.date_time, timezones, default_timezone_index)
}

fn caches() -> [Option<TzSysInfoCache>; 2] {
    [None, Some(TzSysInfoCache::new())]
}

#[test]
fn time_tracking_make() {
    let _guard = lock();
    // build a very simple graph
    let ascii_map = "A----B";
    let ways = gurka::ways! {"AB" => {"highway" => "trunk"}};
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &gurka::Relations::new(),
        "test/data/gurka_time_tracking_make",
        [("mjolnir.timezone", "/path/to/timezone.sqlite")],
    );

    // need to access the tiles
    let reader = Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap());

    // this is what the default should be, with constrained second of day
    let basic_ti = ti(false, 0, 0, K_INVALID_SECONDS_OF_WEEK, 0, false);
    let db = dt::get_tz_db();

    // once without tz cache and once with (`make` takes no cache here)
    for _cache in caches() {
        // get some loki results
        let costing = CostFactory::default()
            .create_type(CostingType::None)
            .unwrap();
        let mut search = Search::new(reader.clone());
        let first = map.nodes.values().next().unwrap();
        let mut locations = vec![Location {
            ll: Some(latlng(first)),
            ..Location::default()
        }];
        search.search(&mut locations, Some(&costing)).unwrap();
        search.clear();
        let loc = &mut locations[0];

        // no time
        let t = make(loc, &reader, None);
        assert_eq!(t, basic_ti);
        assert!(loc.date_time.is_empty());

        // bad timezone defaults to UTC
        loc.date_time = "2020-04-01T12:34".into();
        let mut t = make(loc, &reader, Some(7777));
        // zero out the part we dont care to test
        t.unix_time = 0;
        t.second_of_week = 0;
        t.seconds_from_now = 0;
        t.negative_seconds_from_now = false;
        assert_eq!(t, ti(true, 291, 0, 0, 0, false));
        assert_eq!(loc.date_time, "2020-04-01T12:34");

        // current time (technically we could fail if the minute changes between the next 3 lines)
        loc.date_time = "current".into();
        let t = make(loc, &reader, None);
        let tz = db.from_index(291).unwrap();
        let now_str = dt::iso_date_time(Some(tz));
        let lt = dt::seconds_since_epoch(&now_str, Some(tz));
        let sec = dt::second_of_week(lt as u32, tz);
        assert_eq!(t, ti(true, 291, lt, u64::from(sec), 0, false));
        assert_eq!(loc.date_time, now_str);

        // not current time but the same date time just set as a string
        let now_str = dt::iso_date_time(Some(tz));
        loc.date_time.clone_from(&now_str);
        let t = make(loc, &reader, None);
        let lt = dt::seconds_since_epoch(&now_str, db.from_index(1));
        let sec = dt::second_of_week(lt as u32, tz);
        assert_eq!(t, ti(true, 291, lt, u64::from(sec), 0, false));
        assert_eq!(loc.date_time, now_str);

        // offset the time from now a bit
        let now_str = dt::iso_date_time(Some(tz));
        let minutes: i32 = now_str[now_str.len() - 2..].parse().unwrap();
        let offset: i32 = if minutes > 52 { -7 } else { 7 };
        let now_str = format!(
            "{}{}{}",
            &now_str[..now_str.len() - 2],
            if minutes + offset < 10 { "0" } else { "" },
            minutes + offset
        );
        loc.date_time.clone_from(&now_str);
        let t = make(loc, &reader, None);
        let lt = dt::seconds_since_epoch(&now_str, Some(tz));
        let sec = dt::second_of_week(lt as u32, tz);
        assert_eq!(
            t,
            ti(
                true,
                291,
                lt,
                u64::from(sec),
                u64::from((offset * 60).unsigned_abs()),
                offset < 0
            )
        );
        assert_eq!(loc.date_time, now_str);

        // messed up date time
        loc.date_time = "4000BC".into();
        let t = make(loc, &reader, None);
        assert_eq!(t, basic_ti);
        assert_eq!(loc.date_time, "4000BC");

        // user specified date time
        loc.date_time = "2020-03-31T11:16".into();
        let ny = db.to_index("America/New_York").unwrap() as i32;
        let mut t = make(loc, &reader, Some(ny));
        // zero out the part we dont care to test
        t.seconds_from_now = 0;
        t.negative_seconds_from_now = false;
        assert_eq!(t, ti(true, 110, 1_585_667_760, 213_360, 0, false));
        assert_eq!(loc.date_time, "2020-03-31T11:16");
    }
}

#[test]
fn time_tracking_forward() {
    // once without tz cache and once with
    for mut cache in caches() {
        // invalid should stay that way
        let t = ti(false, 0, 0, 0, 0, false).forward(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(false, 0, 0, 0, 0, false));

        // change in timezone should result in some offset (LA to NY)
        let t = ti(true, 94, 123_456_789, 0, 0, false).forward(10.0, 110, cache.as_mut());
        assert_eq!(
            t,
            ti(true, 110, 123_456_789 + 10, 10 + 60 * 60 * 3, 10, false)
        );

        // change in timezone should result in some offset (NY to LA) wrap around backwards
        let t = ti(true, 110, 123_456_789, 0, 0, false).forward(10.0, 94, cache.as_mut());
        assert_eq!(
            t,
            ti(
                true,
                94,
                123_456_789 + 10,
                K_SECONDS_PER_WEEK + 10 - 60 * 60 * 3,
                10,
                false
            )
        );

        // wrap around second of week
        let t = ti(true, 1, 2, K_SECONDS_PER_WEEK - 5, 0, false).forward(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 12, 5, 10, false));

        // cross now time
        let t = ti(true, 1, 2, 0, 5, true).forward(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 12, 10, 5, false));

        // dont cross now time
        let t = ti(true, 1, 2, 0, 5, true).forward(2.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 4, 2, 3, true));
    }
}

#[test]
fn time_tracking_reverse() {
    // once without tz cache and once with
    for mut cache in caches() {
        // invalid should stay that way
        let t = ti(false, 0, 0, 0, 0, false).reverse(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(false, 0, 0, 0, 0, false));

        // change in timezone should result in some offset (NY to LA)
        let t = ti(true, 110, 123_456_789, 0, 0, false).reverse(10.0, 94, cache.as_mut());
        assert_eq!(
            t,
            ti(
                true,
                94,
                123_456_789 - 10,
                K_SECONDS_PER_WEEK - 10 - 60 * 60 * 3,
                10,
                true
            )
        );

        // change in timezone should result in some offset (LA to NY)
        let t = ti(true, 94, 123_456_789, K_SECONDS_PER_WEEK - 1, 0, false).reverse(
            10.0,
            110,
            cache.as_mut(),
        );
        // -1 - 10 + 60 * 60 * 3
        assert_eq!(
            t,
            ti(true, 110, 123_456_789 - 10, 60 * 60 * 3 - 1 - 10, 10, true)
        );

        // wrap around second of week
        let t = ti(true, 1, 22, 5, 0, false).reverse(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 12, K_SECONDS_PER_WEEK - 5, 10, true));

        // cross now time
        let t = ti(true, 1, 22, K_SECONDS_PER_WEEK - 1, 5, false).reverse(10.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 12, K_SECONDS_PER_WEEK - 11, 5, true));

        // dont cross now time
        let t = ti(true, 1, 22, K_SECONDS_PER_WEEK - 1, 5, false).reverse(2.0, 1, cache.as_mut());
        assert_eq!(t, ti(true, 1, 20, K_SECONDS_PER_WEEK - 3, 3, false));
    }
}

fn elapsed_times(result: &proto::Api) -> Vec<f64> {
    let mut times = Vec::new();
    for route in result.trip.iter().flat_map(|t| &t.routes) {
        for leg in &route.legs {
            for node in &leg.node {
                times.push(
                    node.cost
                        .as_ref()
                        .and_then(|c| c.elapsed_cost.as_ref())
                        .map_or(0.0, |c| c.seconds),
                );
            }
        }
    }
    times
}

#[test]
fn time_tracking_routes() {
    let _guard = lock();
    // build a very simple graph
    let ascii_map = r"A----B----C----D---I
                                                  |   |
                                                  1   |
                                                  |   |
                                   H----G----F----E---J";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"}, "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"}, "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "primary"},     "FG" => {"highway" => "primary"},
        "GH" => {"highway" => "primary"},     "DI" => {"highway" => "residential"},
        "IJ" => {"highway" => "primary"},     "JE" => {"highway" => "primary"},
    };
    let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(5.107_937_4, 52.088_717_4));
    let map = gurka::buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &gurka::Relations::new(),
        "test/data/gurka_time_tracking_make",
        [("mjlonir.timezone", "test/data/tz.sqlite")],
    );

    let expected = [
        0.0, 31.5771, 63.1543, 94.7314, 120.052, 0.0, 91.6466, 105.024, 144.325, 159.079, 173.815,
        188.551,
    ];

    let test_result = |actual_times: &[f64], request: &proto::Api| {
        assert_eq!(actual_times.len(), expected.len(), "{actual_times:?}");
        for (a, e) in actual_times.iter().zip(&expected) {
            assert!((a - e).abs() <= 0.001, "{actual_times:?} != {expected:?}");
        }
        // first location has a waiting_time, second not since it was "through"
        let locations = &request.options.as_ref().unwrap().locations;
        assert_eq!(locations[1].waiting_secs, 600.0);
        assert_eq!(locations[2].waiting_secs, 0.0);
        assert_eq!(request.info.as_ref().unwrap().warnings[0].code, 203);
    };

    let route = |extra: &[(&str, &str)]| {
        let mut options = vec![
            ("/locations/1/waiting", "600"),
            ("/locations/2/type", "through"),
            ("/locations/2/waiting", "600"),
        ];
        options.splice(0..0, extra.iter().copied());
        gurka::do_action_waypoints(
            Action::Route,
            &map,
            &["A", "I", "1", "H"],
            "auto",
            options,
            None,
            None,
            "break",
            None,
        )
    };

    let result = route(&[("/date_time/type", "0")]);
    test_result(&elapsed_times(&result), &result);

    // route between them with a depart_at
    let result = route(&[
        ("/date_time/type", "1"),
        ("/date_time/value", "1982-12-08T17:17"),
    ]);
    test_result(&elapsed_times(&result), &result);

    // route between them with a arrive_by
    let result = route(&[
        ("/date_time/type", "2"),
        ("/date_time/value", "1982-12-08T17:17"),
    ]);
    test_result(&elapsed_times(&result), &result);
}

#[test]
fn time_tracking_dst() {
    // BST and GMT ambiguity where we gain an hour due to DST
    let mut date_time = "2020-10-25T01:57".to_string();
    let tz_idx = dt::get_tz_db().to_index("Europe/London").unwrap() as i32;
    // could not apply timezone to local time
    let _ = TimeInfo::make(&mut date_time, tz_idx, None);
}
