//! Port of `test/gurka/test_gtfs.cc`.
//!
//! The C++ tests run in order and hand their results to the next one through the file system and
//! a global map. Here each test first runs the stages it depends on once
//! ([`write_gtfs_stage`], [`make_proto_stage`], [`make_tile_stage`]).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::many_single_char_names
)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use baldr::datetime::{day_of_week_mask, days_from_pivot_date, get_formatted_date, pivot_date};
use baldr::graphconstants::{K_NO_ELEVATION_DATA, K_PEDESTRIAN_ACCESS};
use baldr::tile_hierarchy::TileHierarchy;
use baldr::transit::K_FREQUENCY_SCHEDULE;
use baldr::{NodeType, Traversability, Use};
use config::Config;
use graph_reader::GraphReader;
use gtfs_structures as gtfs;
use gurka::detail::map_to_coordinates;
use gurka::{Map, NodeLayout, Nodes, Relations, do_action, do_action_waypoints};
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use mjolnir::ingest_transit::{Feed, ingest_transit, read_pbf, stitch_transit};
use mjolnir::servicedays::{civil_from_days, days_from_civil};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;
use serde_json::Value;

// since writing GTFS feeds is sooo annoying, we'll have some var templates, e.g.
// sv1_id: service 1, ID
//
// a: agency
// b: block
// c: calendar
// e: egress
// f: feed
// p: platform
// sh: shape
// st: station
// sv: service
// t: trip

fn polygon_from_geojson(geojson: &str) -> Vec<PointLL> {
    let response: Value = serde_json::from_str(geojson).unwrap();
    let features = response.pointer("/features").unwrap().as_array().unwrap();
    for i in 0..features.len() {
        let ty = response
            .pointer(&format!("/features/{i}/geometry/type"))
            .unwrap()
            .as_str()
            .unwrap();
        if ty != "Point" {
            let geom = response
                .pointer(&format!(
                    "/features/{i}/geometry/coordinates{}",
                    if ty == "Polygon" { "/0" } else { "" }
                ))
                .unwrap()
                .as_array()
                .unwrap();
            return geom
                .iter()
                .map(|c| PointLL::new(c[0].as_f64().unwrap(), c[1].as_f64().unwrap()))
                .collect();
        }
    }
    Vec::new()
}

/// `boost::geometry::within(point, polygon)` for a single (outer) ring.
fn within(p: PointLL, ring: &[PointLL]) -> bool {
    let (x, y) = (p.lng(), p.lat());
    let mut inside = false;
    let n = ring.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi) = (ring[i].lng(), ring[i].lat());
        let (xj, yj) = (ring[j].lng(), ring[j].lat());
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn today_days() -> i64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    secs.div_euclid(86_400)
}

/// `get_date_time_formatted(offset_days)`: `%Y%m%d` of now + offset (UTC).
fn get_date_time_formatted(offset_days: i64) -> String {
    let (y, m, d) = civil_from_days(today_days() + offset_days);
    format!("{y:04}{m:02}{d:02}")
}

/// `parse_date_time_string(date_time) - DateTime::pivot_date_` in seconds.
fn pivot_secs(yyyymmdd: &str) -> i64 {
    let y: i32 = yyyymmdd[0..4].parse().unwrap();
    let m: u32 = yyyymmdd[4..6].parse().unwrap();
    let d: u32 = yyyymmdd[6..8].parse().unwrap();
    days_from_civil(y, m, d) * 86_400 - pivot_date()
}

// static ids of different feed items, shared amongst tests, we could do more
const A1_ID: &str = "TTC";
const A2_ID: &str = "TTC2";
const F1_NAME: &str = "toronto_1";
const F2_NAME: &str = "toronto_2";
const T1_ID: &str = "t1_id";
const T2_ID: &str = "t2_id";
const T3_ID: &str = "t3_id";
const T4_ID: &str = "t4_id";
const ST1_ID: &str = "st1_id";
const ST2_ID: &str = "st2_id";
const ST3_ID: &str = "st3_id";
const ST4_ID: &str = "st4_id";
const SH1_ID: &str = "sh1_id";
const SV1_ID: &str = "sv1_id";
const SV2_ID: &str = "sv2_id";
const SV3_ID: &str = "sv2_id";
const R1_ID: &str = "r1_id";
const R2_ID: &str = "r2_id";
const B1_ID: &str = "b1_id";
const B2_ID: &str = "b2_id";
const T1_HEADSECS: u32 = 1800; // 30 mins headway
const T2_HEADSECS: u32 = 300; // 5 mins headway

struct Dates {
    sv_start: String,
    sv_end: String,
    added_date: String,
    removed_date: String,
}

fn dates() -> &'static Dates {
    static DATES: OnceLock<Dates> = OnceLock::new();
    DATES.get_or_init(|| Dates {
        sv_start: get_date_time_formatted(0),
        sv_end: get_date_time_formatted(80),
        added_date: get_date_time_formatted(10),
        removed_date: get_date_time_formatted(20),
    })
}

// the transit shape uses * as separators rather than -/\|

// each station is a number, 1 2 or 3. inside of each station located at the same spot we have
// an in/egress which connections to a station which connects to a platform
// from the platform we should have a connection to another platform at the next station
// it should look like:
//
// street node --> transit connect edge --> egress node --> egress connect edge --> station node -->
// platform connection edge --> platform node --> rail/bus --> platform node (at another station) -->
//
// from here down to station node and out through egress node to the street OR
// keep going on rail/bus/ferry edges to the next platform OR
// if you need to make a transfer you might go down to the station node and back up to an adjacent
// platform at the same station. we should test all of this stuff eventually

// loki::Search won't find osm <-> transit connection edges, so pad with extra edge on each end
// the map should be big enough so that there's one stop_pair with stops in different tiles.
const ASCII_MAP: &str = r"
        a******************************b********d
        *                              *        *
 A---B--1-------------C----------g--D--2---E    *
                                       *   |    *
                                       *   |    *
                                       *   |    *
                                       *   |    *
                                       *   4****e
                                       *   |
                                       c***3
                                           |
                                           F
                                           |
                                           h
                                           |
                                           G
    ";

fn ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "DE" => {"highway" => "primary"},
        "EF" => {"highway" => "primary"},
        "FG" => {"highway" => "primary"},
    }
}

fn get_config() -> Config {
    let r = test_utils::resolve;
    let feeds = r("test/data/transit_tests/gtfs_feeds");
    let transit = r("test/data/transit_tests/transit_tiles");
    let tz = r("test/data/tz.sqlite");
    let tiles = r("test/data/transit_tests/tiles");
    test_utils::make_config(
        "test/data/transit_tests",
        [
            ("mjolnir.transit_feeds_dir", feeds.as_str()),
            ("mjolnir.transit_dir", transit.as_str()),
            // so we create more than one file per tile
            ("mjolnir.transit_pbf_limit", "1"),
            ("mjolnir.hierarchy", "1"),
            ("mjolnir.timezone", tz.as_str()),
            ("mjolnir.tile_dir", tiles.as_str()),
            (
                "service_limits.pedestrian.max_multimodal_walking_distance",
                "100000",
            ),
        ],
        &HashSet::new(),
    )
}

// put the base in toronto for timezone stuff to work and put it on the edge of a level 2/3 tile
fn create_layout() -> NodeLayout {
    let gridsize_metres = 1000.0;
    map_to_coordinates(ASCII_MAP, gridsize_metres, PointLL::new(-79.249, 43.749))
}

fn write(dir: &Path, name: &str, rows: &[String]) {
    std::fs::write(dir.join(name), rows.join("\n") + "\n").unwrap();
}

/// The feeds `WriteGtfs` writes.
fn write_feeds(gtfs_dir: &Path) {
    let d = dates();
    let layout = create_layout();
    let ll = |c: &str| layout[c];
    let f1 = gtfs_dir.join(F1_NAME);
    let f2 = gtfs_dir.join(F2_NAME);
    std::fs::create_dir_all(&f1).unwrap();
    std::fs::create_dir_all(&f2).unwrap();

    // write agency.txt
    let agency_header = "agency_id,agency_name,agency_url,agency_timezone".to_string();
    write(
        &f1,
        "agency.txt",
        &[
            agency_header.clone(),
            format!("{A1_ID},Toronto Commission,http://www.ttc.ca,America/Toronto"),
        ],
    );
    write(
        &f2,
        "agency.txt",
        &[
            agency_header,
            format!("{A2_ID},Toronto Commission Next Gen,http://www.ttc-next.ca,America/Toronto"),
        ],
    );

    // write stops.txt:
    // 1st has all stop objects, egress/station/platform
    // 2nd has only platform, station
    // 3rd has only platform
    let stop = |id: &str, name: &str, p: PointLL, parent: &str, loc: u8, tz: &str| {
        format!(
            "{id},{name},{:.9},{:.9},{parent},{loc},{tz},1",
            p.lat(),
            p.lng()
        )
    };
    let stop_header = "stop_id,stop_name,stop_lat,stop_lon,parent_station,location_type,stop_timezone,wheelchair_boarding".to_string();
    let st2 = stop(ST2_ID, "SECOND STATION", ll("2"), "", 1, "America/Toronto");
    let p2 = stop(
        &format!("{ST2_ID}_platform"),
        "SECOND STOP",
        ll("2"),
        ST2_ID,
        0,
        "America/Toronto",
    );
    write(
        &f1,
        "stops.txt",
        &[
            stop_header.clone(),
            stop(
                &format!("{ST1_ID}_egress"),
                "FIRST EGRESS",
                ll("1"),
                ST1_ID,
                2,
                "",
            ),
            stop(ST1_ID, "FIRST STATION", ll("1"), "", 1, ""),
            stop(
                &format!("{ST1_ID}_platform"),
                "FIRST STOP",
                ll("1"),
                ST1_ID,
                0,
                "",
            ),
            st2.clone(),
            p2.clone(),
            stop(ST3_ID, "THIRD STOP", ll("3"), "", 0, "America/Toronto"),
        ],
    );
    write(
        &f2,
        "stops.txt",
        &[
            stop_header,
            st2,
            p2,
            stop(ST4_ID, "FOURTH STOP", ll("4"), "", 0, "America/Toronto"),
        ],
    );

    // write routes.txt
    let route_header = "route_id,agency_id,route_short_name,route_long_name,route_desc,route_type,route_color,route_text_color".to_string();
    write(
        &f1,
        "routes.txt",
        &[
            route_header.clone(),
            format!("{R1_ID},{A1_ID},ba,bababa,this is the first route for TTC,1,ff0000,00ff00"),
        ],
    );
    write(
        &f2,
        "routes.txt",
        &[
            route_header,
            format!("{R2_ID},{A2_ID},ba2,bababa2,this is the first route for TTC2,1,0000ff,001100"),
        ],
    );

    // write trips.txt
    let trip_header = "route_id,service_id,trip_id,trip_headsign,block_id,shape_id,wheelchair_accessible,bikes_allowed".to_string();
    write(
        &f1,
        "trips.txt",
        &[
            trip_header.clone(),
            format!("{R1_ID},{SV1_ID},{T1_ID},hello,{B1_ID},{SH1_ID},1,2"),
            format!("{R1_ID},{SV2_ID},{T2_ID},bonjour,{B2_ID},,1,2"),
        ],
    );
    write(
        &f2,
        "trips.txt",
        &[
            trip_header,
            format!("{R2_ID},{SV3_ID},{T3_ID},grüß gott!,,,1,2"),
            format!("{R2_ID},{SV3_ID},{T4_ID},grüß gott!,,,1,2"),
        ],
    );

    // write stop_times.txt
    let st_header = "trip_id,arrival_time,departure_time,stop_id,stop_sequence,stop_headsign,shape_dist_traveled,timepoint".to_string();
    let st = |trip: &str, time: &str, stop: &str, seq: u32, hs: &str, dist: &str| {
        format!("{trip},{time},{time},{stop},{seq},{hs},{dist},1")
    };
    let p1_id = format!("{ST1_ID}_platform");
    let p2_id = format!("{ST2_ID}_platform");
    write(
        &f1,
        "stop_times.txt",
        &[
            st_header.clone(),
            st(T1_ID, "06:00:00", &p1_id, 0, "t1p1", "0"),
            st(T1_ID, "06:03:00", &p2_id, 1, "t1p2", "3"),
            st(T1_ID, "06:06:00", ST3_ID, 2, "t1p3", "6"),
            st(T2_ID, "10:00:00", &p1_id, 0, "t2p1", ""),
            st(T2_ID, "10:03:00", &p2_id, 1, "t2p2", ""),
            st(T2_ID, "10:06:00", ST3_ID, 2, "t2p3", ""),
        ],
    );
    // add one stop_pair which has the same
    write(
        &f2,
        "stop_times.txt",
        &[
            st_header,
            st(T3_ID, "10:03:00", &p2_id, 0, "t3p1", ""),
            st(T3_ID, "10:06:00", ST4_ID, 1, "t3p2", ""),
            st(T4_ID, "23:58:00", &p2_id, 0, "t3p3", ""),
            st(T4_ID, "24:02:00", ST4_ID, 1, "t3p4", ""),
        ],
    );

    // write calendar.txt
    // sv2 only runs on week days, sv3 not on sundays
    let cal_header =
        "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date"
            .to_string();
    let (s, e) = (&d.sv_start, &d.sv_end);
    write(
        &f1,
        "calendar.txt",
        &[
            cal_header.clone(),
            format!("{SV1_ID},1,1,1,1,1,1,1,{s},{e}"),
            format!("{SV2_ID},1,1,1,1,1,0,0,{s},{e}"),
        ],
    );
    write(
        &f2,
        "calendar.txt",
        &[cal_header, format!("{SV3_ID},1,1,1,1,1,1,0,{s},{e}")],
    );

    // write calendar_dates.txt
    write(
        &f1,
        "calendar_dates.txt",
        &[
            "service_id,date,exception_type".to_string(),
            format!("{SV1_ID},{},1", d.added_date),
            format!("{SV1_ID},{},2", d.removed_date),
        ],
    );

    // write shapes.txt
    let mut shapes = vec!["shape_id,shape_pt_lat,shape_pt_lon,shape_pt_sequence".to_string()];
    for (i, c) in ["1", "a", "b", "2", "c", "3"].into_iter().enumerate() {
        shapes.push(format!(
            "{SH1_ID},{:.9},{:.9},{i}",
            ll(c).lat(),
            ll(c).lng()
        ));
    }
    write(&f1, "shapes.txt", &shapes);

    // write frequencies.txt
    write(
        &f1,
        "frequencies.txt",
        &[
            "trip_id,start_time,end_time,headway_secs,exact_times".to_string(),
            format!("{T1_ID},06:00:00,22:00:00,{T1_HEADSECS},0"),
            format!("{T2_ID},10:00:00,22:00:00,{T2_HEADSECS},0"),
        ],
    );
}

/// `WriteGtfs`' setup: clean dirs and the written feeds.
fn write_gtfs_stage() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let pt = get_config();
        let gtfs_dir = PathBuf::from(pt.get::<String>("mjolnir.transit_feeds_dir").unwrap());
        for key in [
            "mjolnir.transit_feeds_dir",
            "mjolnir.tile_dir",
            "mjolnir.transit_dir",
        ] {
            let dir = pt.get::<String>(key).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
        }
        write_feeds(&gtfs_dir);
    });
}

/// `MakeProto`'s setup: ingest and stitch the feeds into transit pbfs.
fn make_proto_stage() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        write_gtfs_stage();
        let pt = get_config();
        // spawn threads to download all the tiles returning a list of
        // tiles that ended up having dangling stop pairs
        let dangling_tiles = ingest_transit(&pt).unwrap();
        // spawn threads to connect dangling stop pairs to adjacent tiles' stops
        stitch_transit(&pt, &dangling_tiles).unwrap();
    });
}

/// `MakeTile`'s setup: transit tiles, then the road graph connected to them.
fn make_tile_stage() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        make_proto_stage();
        let pt = get_config();
        // this creates routable transit tiles but doesnt connect them to the rest of the graph
        mjolnir::convert_transit::convert_transit(&pt).unwrap();
        // now we have to build the tiles again to get the transit tiles connected to the regular
        // graph
        gurka::buildtiles_config(
            &create_layout(),
            &ways(),
            &Nodes::new(),
            &Relations::new(),
            &pt,
            gurka::BuildStage::Initialize,
            gurka::BuildStage::Validate,
        )
    })
}

fn transit_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let p = entry.path();
        if p.is_dir() {
            transit_files(&p, out);
        } else {
            out.push(p);
        }
    }
}

// test to write gtfs files
#[test]
fn gtfs_example_write_gtfs() {
    write_gtfs_stage();
    let pt = get_config();
    let gtfs_dir = PathBuf::from(pt.get::<String>("mjolnir.transit_feeds_dir").unwrap());

    let f1_reader = Feed::read(&gtfs_dir.join(F1_NAME)).unwrap();
    let f2_reader = Feed::read(&gtfs_dir.join(F2_NAME)).unwrap();

    // make sure files are actually written

    // feed1
    let routes = f1_reader.get_routes();
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].id, R1_ID);

    let trips = f1_reader.get_trips();
    assert_eq!(trips.len(), 2);
    assert_eq!(trips[0].id, T1_ID);

    let stops = f1_reader.get_stops();
    assert_eq!(stops.len(), 6);
    assert_eq!(stops[0].id, ST1_ID);

    let shapes = f1_reader.get_shapes();
    assert_eq!(shapes.len(), 6);
    assert_eq!(shapes[0].id, SH1_ID);

    let calendar = f1_reader.get_calendar();
    assert_eq!(calendar.len(), 2);
    assert_eq!(calendar[0].id, SV1_ID);

    let calendar_exceptions = f1_reader.get_all_calendar_dates();
    assert_eq!(calendar_exceptions.len(), 2);
    assert_eq!(
        calendar_exceptions[0].exception_type,
        gtfs::Exception::Added
    ); // service added
    assert_eq!(
        calendar_exceptions[1].exception_type,
        gtfs::Exception::Deleted
    ); // service removed

    let frequencies = f1_reader.get_all_frequencies();
    assert_eq!(frequencies.len(), 2);
    assert_eq!(
        frequencies[0].exact_times,
        Some(gtfs::ExactTimes::FrequencyBased)
    );
    assert_eq!(
        frequencies[1].exact_times,
        Some(gtfs::ExactTimes::FrequencyBased)
    );

    // feed2
    let routes = f2_reader.get_routes();
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0].id, R2_ID);

    let trips = f2_reader.get_trips();
    assert_eq!(trips.len(), 2);
    assert_eq!(trips[0].id, T3_ID);

    let stops = f2_reader.get_stops();
    assert_eq!(stops.len(), 3);
    assert_eq!(stops[0].id, ST2_ID);

    assert_eq!(f2_reader.get_shapes().len(), 0);

    let calendar = f2_reader.get_calendar();
    assert_eq!(calendar.len(), 1);
    assert_eq!(calendar[0].id, SV2_ID);

    assert_eq!(f2_reader.get_all_calendar_dates().len(), 0);
    assert_eq!(f2_reader.get_all_frequencies().len(), 0);
}

#[test]
fn gtfs_example_make_proto() {
    make_proto_stage();
    let pt = get_config();
    let d = dates();

    // constants written in the last function
    let service_start_date = pivot_secs(&d.sv_start) as u32;
    let service_end_date = (pivot_secs(&d.sv_end) + 86_400 - 1) as u32;
    let added_date = pivot_secs(&d.added_date) as u32;
    let removed_date = pivot_secs(&d.removed_date) as u32;

    let mut stops = HashSet::new();
    let mut stop_pairs = HashSet::new();
    let mut routes = HashSet::new();
    let mut service_start_dates = HashSet::new();
    let mut service_end_dates = HashSet::new();
    let mut service_added_dates = HashSet::new();
    let mut service_except_dates = HashSet::new();
    let mut headway_seconds = HashSet::new();
    let mut first_origin_dist_traveled = Vec::new();
    let mut last_dest_dist_traveled = Vec::new();

    let mut shapes = 0usize;
    let mut files = Vec::new();
    transit_files(
        Path::new(&pt.get::<String>("mjolnir.transit_dir").unwrap()),
        &mut files,
    );
    // for each pbf.
    for fname in files {
        let transit = read_pbf(&fname).unwrap();

        if fname
            .to_string_lossy()
            .ends_with(|c: char| c.is_ascii_digit())
        {
            // we produce 2 pbf tiles on purpose, where the last one (xx.pbf.0) only has a bunch of
            // stop pairs
            assert_ne!(transit.stop_pairs.len(), 0);
        }

        shapes += transit.shapes.len();
        // stop(node) info
        for node in &transit.nodes {
            stops.insert(node.onestop_id().to_string());
            if node.r#type() == u32::from(NodeType::TransitEgress.0) {
                assert_ne!(node.traversability(), u32::from(Traversability::None.0));
            }
        }

        // routes info
        for route in &transit.routes {
            routes.insert(route.onestop_id().to_string());
        }

        // stop_pair info
        for stop_pair in &transit.stop_pairs {
            assert!(stop_pair.origin_graphid.is_some());
            assert!(stop_pair.destination_graphid.is_some());
        }

        // calendar information
        for stop_pair in &transit.stop_pairs {
            assert!(stop_pair.origin_graphid.is_some());
            assert!(stop_pair.destination_graphid.is_some());
            stop_pairs.insert(stop_pair.origin_onestop_id().to_string());
            stop_pairs.insert(stop_pair.destination_onestop_id().to_string());
            service_start_dates.insert(stop_pair.service_start_date());
            service_end_dates.insert(stop_pair.service_end_date());
            if stop_pair.frequency_headway_seconds.is_some() {
                headway_seconds.insert(stop_pair.frequency_headway_seconds());
            }
            service_added_dates.extend(stop_pair.service_added_dates.iter().copied());
            service_except_dates.extend(stop_pair.service_except_dates.iter().copied());

            // make sure:
            //   - the first stop pair has 0 as origin_dist_traveled
            //   - the last stop pair of tripOne has exactly 6.0f and tripTwo has the full shape
            //     length
            if stop_pair.origin_onestop_id() == format!("{F1_NAME}_{ST1_ID}_platform") {
                first_origin_dist_traveled.push(stop_pair.origin_dist_traveled());
            } else if stop_pair.destination_onestop_id() == format!("{F1_NAME}_{ST3_ID}") {
                last_dest_dist_traveled.push(stop_pair.destination_dist_traveled());
            }
        }
    }

    assert_eq!(shapes, 2);

    // routes
    assert!(routes.contains(&format!("{F1_NAME}_{R1_ID}")));
    assert!(routes.contains(&format!("{F2_NAME}_{R2_ID}")));
    assert_eq!(routes.len(), 2);

    // stops
    let stop_ids = [
        format!("{F1_NAME}_{ST1_ID}"),
        format!("{F1_NAME}_{ST2_ID}"),
        format!("{F1_NAME}_{ST3_ID}"),
        format!("{F2_NAME}_{ST4_ID}"),
    ];
    assert_eq!(stops.len(), 15);
    for stop_id in &stop_ids {
        assert!(stops.contains(stop_id), "{stop_id}");
    }

    // stop_pairs, we have 5 in total since one stop_pair is across 2 tiles
    let stop_pair_ids = [
        format!("{F1_NAME}_{ST1_ID}_platform"),
        format!("{F1_NAME}_{ST2_ID}_platform"),
        format!("{F1_NAME}_{ST3_ID}"),
        format!("{F2_NAME}_{ST4_ID}"),
    ];
    assert_eq!(stop_pairs.len(), 5);
    for stop_pair_id in &stop_pair_ids {
        assert!(stops.contains(stop_pair_id), "{stop_pair_id}");
    }
    // we have 4 here since we have the first stop_pair in two tiles on two trips
    assert_eq!(first_origin_dist_traveled.len(), 4);
    for dist in &first_origin_dist_traveled {
        assert_eq!(*dist, 0.0);
    }
    assert_eq!(last_dest_dist_traveled.len(), 2);
    // Only one shape was present, for the other one we have to generate
    // the edge's shapes from the the stop locations in convert_transit,
    // in the pbf the dist_traveled will be empty for that one though
    assert!(last_dest_dist_traveled.contains(&6.0));
    assert!(last_dest_dist_traveled.contains(&0.0));

    // service
    assert_eq!(service_start_dates.len(), 1);
    assert_eq!(
        *service_start_dates.iter().next().unwrap(),
        service_start_date
    );

    assert_eq!(service_end_dates.len(), 1);
    assert_eq!(*service_end_dates.iter().next().unwrap(), service_end_date);

    assert_eq!(service_added_dates.len(), 1);
    assert_eq!(*service_added_dates.iter().next().unwrap(), added_date);

    assert_eq!(service_except_dates.len(), 1);
    assert_eq!(*service_except_dates.iter().next().unwrap(), removed_date);

    assert_eq!(headway_seconds.len(), 2);
    assert!(headway_seconds.contains(&T1_HEADSECS));
    assert!(headway_seconds.contains(&T2_HEADSECS));
}

#[test]
fn gtfs_example_make_tile() {
    make_tile_stage();
    let pt = get_config();

    let layout = create_layout();

    // Tuesday, only to get the dow for getting the departures from tiles
    // it's fine to hard-code, would be more hassle to dynamically allocate
    // as we'd need to make sure we're not falling on a weekend (no service2)
    let dt = "2023-03-28";
    let dt_date = get_formatted_date(dt);
    let dt_date_days = days_from_pivot_date(dt_date);
    let dt_dow = day_of_week_mask(dt);

    let reader = GraphReader::new(&pt.get_child("mjolnir").unwrap()).unwrap();
    let tileids = reader.get_tile_set();
    let mut transit_nodes = 0u32;
    let mut uses: HashMap<Use, usize> = HashMap::new();
    let mut routes_colors = HashSet::new();
    let mut routes_onestopids = HashSet::new();
    let mut deps_route_oid = HashSet::new();

    for tileid in tileids {
        let tile = reader.get_graph_tile(tileid).unwrap();

        let date_created = tile.header().date_created();
        let date_before_tile = dt_date_days < date_created;
        let dt_day = if date_before_tile {
            0
        } else {
            dt_date_days - date_created
        };
        for edge in tile.directed_edges() {
            *uses.entry(edge.use_type()).or_default() += 1;
            // nothing here was built with elevation, so every edge has to carry the no-data
            // sentinel
            assert_eq!(
                tile.edgeinfo(edge).unwrap().mean_elevation(),
                K_NO_ELEVATION_DATA
            );
            if edge.use_type() == Use::TransitConnection {
                assert!(
                    (edge.forwardaccess() & u32::from(K_PEDESTRIAN_ACCESS)) != 0
                        || (edge.reverseaccess() & u32::from(K_PEDESTRIAN_ACCESS)) != 0
                );
            } else if edge.use_type() == Use::Rail || edge.use_type() == Use::Bus {
                let dep = tile
                    .get_next_departure(
                        edge.lineid(),
                        21600, // 06:00 am
                        dt_day,
                        dt_dow,
                        date_before_tile,
                        false,
                        false,
                    )
                    .unwrap()
                    .unwrap();
                assert_eq!(dep.elapsed_time(), 180);
                let shape = tile.edgeinfo(edge).unwrap().encoded_shape();
                assert_ne!(shape.len(), 0);
            }
        }

        if tileid.level() != u32::from(TileHierarchy::get_transit_level().level) {
            continue;
        }

        transit_nodes += tile.header().nodecount();
        let node_types = [
            NodeType::MultiUseTransitPlatform,
            NodeType::TransitStation,
            NodeType::TransitEgress,
        ];
        let station_coords = [layout["1"], layout["2"], layout["3"], layout["4"]];
        for node in tile.nodes() {
            assert!(node_types.contains(&node.node_type()));
            let node_ll = node.latlng(tile.header().base_ll());
            let coordinates_found = station_coords
                .iter()
                .any(|c| node_ll.approximately_equal(c));
            assert!(coordinates_found);
            // some GTFS stops don't define a timezone, but we fall back to our own
            assert_eq!(node.timezone(), 145); // America/Toronto
        }

        for route_idx in [0, 1] {
            // swallow errors for out-of-bounds
            match tile.get_transit_route(route_idx) {
                Ok(None) => break,
                Ok(Some(route)) => {
                    routes_colors.insert(route.route_color());
                    routes_onestopids.insert(tile.get_name(route.one_stop_offset()).unwrap());
                }
                Err(_) => {}
            }
        }

        for departure in tile.transit_departures() {
            let transit_route = tile
                .get_transit_route(departure.routeindex())
                .unwrap()
                .unwrap();
            deps_route_oid.insert(tile.get_name(transit_route.one_stop_offset()).unwrap());
        }

        for tile_schedule in tile.transit_schedules() {
            // we either remove a date or we don't allow weekends, so it's neither all days, nor
            // no days
            assert_ne!(tile_schedule.days(), (1u64 << 60) - 1);
            assert_ne!(tile_schedule.days(), 0);
            assert_eq!(tile_schedule.end_day(), 59);
        }
    }

    // test route onestop ids, also in the departures
    for oid in [format!("{F1_NAME}_{R1_ID}"), format!("{F2_NAME}_{R2_ID}")] {
        assert!(routes_onestopids.contains(&oid), "{oid}");
        assert!(deps_route_oid.contains(&oid), "{oid}");
    }
    // test route colors
    for c in ["0000ff", "ff0000"] {
        assert!(routes_colors.contains(&u32::from_str_radix(c, 16).unwrap()));
    }

    let count = |u: Use| uses.get(&u).copied().unwrap_or(0);
    assert_eq!(transit_nodes, 15);
    assert_eq!(count(Use::Road), 14); // + 2 shortcuts
    assert_eq!(count(Use::TransitConnection), 20);
    assert_eq!(count(Use::PlatformConnection), 10);
    assert_eq!(count(Use::EgressConnection), 10);
    // this is the only time in the graph that we dont have opposing directed edges
    assert_eq!(count(Use::Rail), 3);
}

#[test]
fn gtfs_example_frequency_departure_before_end_time() {
    make_tile_stage();
    let pt = get_config();
    let reader = GraphReader::new(&pt.get_child("mjolnir").unwrap()).unwrap();

    // Tuesday, so both frequency trips run
    let dt = "2023-03-28";
    let dt_date_days = days_from_pivot_date(get_formatted_date(dt));
    let dt_dow = day_of_week_mask(dt);

    // t1 runs every 30 minutes until 22:00
    let current_time = 78300; // 21:45, no next departure on this day
    let mut frequency_deps = 0;
    for tileid in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tileid).unwrap();
        let date_created = tile.header().date_created();
        let date_before_tile = dt_date_days < date_created;
        let dt_day = if date_before_tile {
            0
        } else {
            dt_date_days - date_created
        };

        for edge in tile.directed_edges() {
            if !edge.is_transit_line() {
                continue;
            }
            let dep = tile
                .get_next_departure(
                    edge.lineid(),
                    current_time,
                    dt_day,
                    dt_dow,
                    date_before_tile,
                    false,
                    false,
                )
                .unwrap();
            let Some(dep) = dep.filter(|d| d.departure_type() == K_FREQUENCY_SCHEDULE) else {
                continue;
            };
            frequency_deps += 1;
            assert!(dep.departure_time() >= current_time);
            assert!(dep.departure_time() < dep.end_time());
            assert_eq!(dep.frequency(), T2_HEADSECS);
        }
    }
    assert_eq!(frequency_deps, 2);
}

#[test]
fn gtfs_example_bicycle_locate() {
    let map = make_tile_stage();
    let mut response = String::new();
    do_action_waypoints(
        Action::Locate,
        map,
        &["1"],
        "bicycle",
        [] as [(&str, &str); 0],
        None,
        Some(&mut response),
        "",
        None,
    );

    let json: Value = serde_json::from_str(&response).unwrap();
    assert!(json.is_array());
    assert_eq!(json.as_array().unwrap().len(), 1);
}

fn transit_stop(info: &proto::TransitRouteInfo, i: usize) -> &proto::TransitPlatformInfo {
    &info.transit_stops[i]
}

#[test]
fn gtfs_example_route_trip1() {
    let map = make_tile_stage();
    // here we request with tmrw 05:50 am
    let (y, m, d) = civil_from_days(today_days() + 1);
    let mut req_time = format!("{y:04}-{m:02}-{d:02}T05:50");

    let mut res_json = String::new();
    let res = do_action_waypoints(
        Action::Route,
        map,
        &["A", "G"],
        "multimodal",
        [
            ("/date_time/type", "1"),
            ("/date_time/value", req_time.as_str()),
            (
                "/costing_options/pedestrian/transit_start_end_max_distance",
                "20000",
            ),
        ],
        None,
        Some(&mut res_json),
        "",
        None,
    );

    // test the PBF output
    let directions = res.directions.as_ref().unwrap();
    assert_eq!(directions.routes.len(), 1);
    assert_eq!(directions.routes[0].legs.len(), 1);

    let leg = &directions.routes[0].legs[0];
    let length = leg.summary.as_ref().unwrap().length;
    assert!((f64::from(length) - 41.036).abs() <= 0.001, "{length}");
    assert_eq!(leg.maneuver[0].r#type(), ManeuverType::KStart);
    assert_eq!(
        leg.maneuver[1].r#type(),
        ManeuverType::KTransitConnectionStart
    );
    assert_eq!(leg.maneuver[2].r#type(), ManeuverType::KTransit);
    assert_eq!(leg.maneuver[2].transit_type(), proto::TransitType::KMetro);

    let transit_info = leg.maneuver[2].transit_info.as_ref().unwrap();
    assert_eq!(transit_info.onestop_id, format!("{F1_NAME}_{R1_ID}"));
    assert_eq!(transit_info.headsign, "hello");
    assert_eq!(transit_info.transit_stops.len(), 3);
    assert_eq!(
        transit_stop(transit_info, 0).r#type(),
        proto::transit_platform_info::Type::KStation
    );

    assert_eq!(transit_stop(transit_info, 0).arrival_date_time, "");
    assert_eq!(transit_stop(transit_info, 2).departure_date_time, "");

    // test the JSON output
    let res_doc: Value = serde_json::from_str(&res_json).unwrap();
    assert_eq!(res_doc["trip"]["legs"].as_array().unwrap().len(), 1);

    let leg_json = &res_doc["trip"]["legs"][0];
    let time = leg_json["summary"]["time"].as_f64().unwrap();
    assert!((time - 8797.470).abs() <= 0.001, "{time}");
    let length = leg_json["summary"]["length"].as_f64().unwrap();
    assert!((length - 41.036).abs() <= 0.001, "{length}");
    assert_eq!(
        leg_json["maneuvers"][0]["type"].as_u64().unwrap(),
        ManeuverType::KStart as u64
    );
    assert_eq!(
        leg_json["maneuvers"][1]["type"].as_u64().unwrap(),
        ManeuverType::KTransitConnectionStart as u64
    );
    assert_eq!(
        leg_json["maneuvers"][2]["type"].as_u64().unwrap(),
        ManeuverType::KTransit as u64
    );
    assert_eq!(leg_json["maneuvers"][2]["travel_type"], "metro");

    let ti_json = &leg_json["maneuvers"][2]["transit_info"];
    assert_eq!(ti_json["onestop_id"], format!("{F1_NAME}_{R1_ID}").as_str());
    assert_eq!(ti_json["headsign"], "hello");
    assert_eq!(ti_json["transit_stops"].as_array().unwrap().len(), 3);
    assert_eq!(ti_json["transit_stops"][0]["type"], "station");
    assert!(
        ti_json["transit_stops"][0]
            .get("arrival_date_time")
            .is_none()
    );
    assert!(
        ti_json["transit_stops"][2]
            .get("departure_date_time")
            .is_none()
    );

    // determine the right departure datetimes, keep the timezone "+"
    let t = req_time.find('T').unwrap() + 1;
    req_time.replace_range(t..t + 5, "07:00-");

    let truncate_after_tz_sign = |s: &str| {
        let cut = s.rfind('-').map_or(0, |i| i + 1);
        s[..cut].to_string()
    };
    let dep_time = truncate_after_tz_sign(&transit_stop(transit_info, 0).departure_date_time);
    let dep_time_json = truncate_after_tz_sign(
        ti_json["transit_stops"][0]["departure_date_time"]
            .as_str()
            .unwrap(),
    );

    assert_eq!(dep_time, req_time);
    assert_eq!(dep_time_json, req_time);

    // determine the right arrival datetimes, keep the timezone "+"
    let t = req_time.find('T').unwrap() + 1;
    req_time.replace_range(t..t + 6, "07:06-");

    let arr_time = truncate_after_tz_sign(&transit_stop(transit_info, 2).arrival_date_time);
    let arr_time_json = truncate_after_tz_sign(
        ti_json["transit_stops"][2]["arrival_date_time"]
            .as_str()
            .unwrap(),
    );

    assert_eq!(arr_time_json, req_time);
    assert_eq!(arr_time, req_time);
}

#[test]
fn gtfs_example_route_trip4() {
    let map = make_tile_stage();
    let mut res_json = String::new();
    let res = do_action_waypoints(
        Action::Route,
        map,
        &["g", "h"],
        "multimodal",
        [
            ("/date_time/type", "1"),
            ("/date_time/value", "2023-02-27T22:50"),
            (
                "/costing_options/pedestrian/transit_start_end_max_distance",
                "20000",
            ),
        ],
        None,
        Some(&mut res_json),
        "",
        None,
    );

    // test the PBF output
    let leg = &res.directions.as_ref().unwrap().routes[0].legs[0];
    let summary = leg.summary.as_ref().unwrap();
    assert!((summary.time - 8557.445).abs() <= 0.001, "{}", summary.time);
    assert!(
        (f64::from(summary.length) - 16.115).abs() <= 0.001,
        "{}",
        summary.length
    );

    let transit_info = leg.maneuver[2].transit_info.as_ref().unwrap();
    assert_eq!(
        transit_stop(transit_info, 0).departure_date_time,
        "2023-02-27T23:58-05:00"
    );
    assert_eq!(
        transit_stop(transit_info, 1).arrival_date_time,
        "2023-02-28T00:02-05:00"
    );
    assert_eq!(transit_info.headsign, "grüß gott!");
    assert_eq!(transit_info.onestop_id, format!("{F2_NAME}_{R2_ID}"));
}

#[test]
fn gtfs_example_isochrones() {
    let map = make_tile_stage();
    let mut res_string = String::new();
    do_action_waypoints(
        Action::Isochrone,
        map,
        &["g"],
        "multimodal",
        [
            ("/date_time/type", "1"),
            ("/date_time/value", "2023-02-27T04:58"),
            ("/contours/0/time", "120"),
            (
                "/costing_options/pedestrian/transit_start_end_max_distance",
                "20000",
            ),
        ],
        None,
        Some(&mut res_string),
        "",
        None,
    );

    let polygon = polygon_from_geojson(&res_string);

    assert!(within(map.nodes["D"], &polygon));
    assert!(within(map.nodes["2"], &polygon));
    assert!(within(map.nodes["E"], &polygon));
    assert!(within(map.nodes["4"], &polygon));
    assert!(within(map.nodes["F"], &polygon));
    assert!(!within(map.nodes["1"], &polygon));
}

#[test]
fn gtfs_example_status() {
    let map = make_tile_stage();
    let req = r#"{"verbose": true}"#;
    let mut res_string = String::new();
    do_action(Action::Status, map, req, None, Some(&mut res_string));
    assert!(res_string.contains(r#""has_transit_tiles":true"#));
}
