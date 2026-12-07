//! Port of the ingestion half of `test/gurka/test_gtfs.cc` (`WriteGtfs`, `MakeProto`).
//!
//! `MakeTile`, `FrequencyDepartureBeforeEndTime`, `bicycle_locate`, `route_trip1` and the other
//! routing tests need `convert_transit` (`GraphTileBuilder`) and the gurka framework.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use baldr::datetime::{get_formatted_date, pivot_date};
use baldr::{NodeType, Traversability};
use config::Config;
use gtfs_structures as gtfs;
use midgard::PointLL;
use midgard::constants::{K_DEG_PER_RAD_D, K_PI_D, K_RAD_EARTH_METERS_D};
use mjolnir::ingest_transit::{Feed, ingest_transit, read_pbf, stitch_transit};
use mjolnir::servicedays::{civil_from_days, days_from_civil};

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
const T1_HEADSECS: u32 = 1800;
const T2_HEADSECS: u32 = 300;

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

/// `gurka::detail::map_to_coordinates`.
fn map_to_coordinates(map: &str, gridsize_metres: f64, topleft: PointLL) -> BTreeMap<char, PointLL> {
    let y2lat_m =
        |y: f64| (2.0 * (y / K_RAD_EARTH_METERS_D).exp().atan() - K_PI_D / 2.0) * K_DEG_PER_RAD_D;
    let x2lon_m = |x: f64| (x / K_RAD_EARTH_METERS_D) * K_DEG_PER_RAD_D;
    let mut lines: Vec<&str> = map.split('\n').collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    let min_ws = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    let mut result = BTreeMap::new();
    for (y, line) in lines.iter().enumerate() {
        let line = line.get(min_ws..).unwrap_or(line);
        for (x, ch) in line.chars().enumerate() {
            if ch.is_ascii_alphanumeric() {
                let lon = topleft.lng() + x2lon_m(x as f64 * gridsize_metres);
                let lat = topleft.lat() - y2lat_m(y as f64 * gridsize_metres);
                assert!(result.insert(ch, PointLL::new(lon, lat)).is_none());
            }
        }
    }
    result
}

fn create_layout() -> BTreeMap<char, PointLL> {
    map_to_coordinates(ASCII_MAP, 1000.0, PointLL::new(-79.249, 43.749))
}

fn today_days() -> i64 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
    secs.div_euclid(86_400)
}

/// `get_date_time_formatted(offset_days)`: `%Y%m%d` of now + offset (UTC).
fn date_formatted(today: i64, offset_days: i64) -> String {
    let (y, m, d) = civil_from_days(today + offset_days);
    format!("{y:04}{m:02}{d:02}")
}

fn pivot_secs(yyyymmdd: &str) -> i64 {
    let y: i32 = yyyymmdd[0..4].parse().unwrap();
    let m: u32 = yyyymmdd[4..6].parse().unwrap();
    let d: u32 = yyyymmdd[6..8].parse().unwrap();
    days_from_civil(y, m, d) * 86_400 - pivot_date()
}

struct Dates {
    sv_start: String,
    sv_end: String,
    added_date: String,
    removed_date: String,
}

fn dates() -> Dates {
    let today = today_days();
    Dates {
        sv_start: date_formatted(today, 0),
        sv_end: date_formatted(today, 80),
        added_date: date_formatted(today, 10),
        removed_date: date_formatted(today, 20),
    }
}

fn write(dir: &Path, name: &str, rows: &[String]) {
    std::fs::write(dir.join(name), rows.join("\n") + "\n").unwrap();
}

/// The `WriteGtfs` feeds.
fn write_gtfs(gtfs_dir: &Path, dates: &Dates) {
    let layout = create_layout();
    let ll = |c: char| layout[&c];
    let f1 = gtfs_dir.join(F1_NAME);
    let f2 = gtfs_dir.join(F2_NAME);
    std::fs::create_dir_all(&f1).unwrap();
    std::fs::create_dir_all(&f2).unwrap();

    let agency_header = "agency_id,agency_name,agency_url,agency_timezone".to_string();
    write(&f1, "agency.txt", &[
        agency_header.clone(),
        format!("{A1_ID},Toronto Commission,http://www.ttc.ca,America/Toronto"),
    ]);
    write(&f2, "agency.txt", &[
        agency_header,
        format!("{A2_ID},Toronto Commission Next Gen,http://www.ttc-next.ca,America/Toronto"),
    ]);

    let stop = |id: &str, name: &str, p: PointLL, parent: &str, loc: u8, tz: &str| {
        format!(
            "{id},{name},{:.9},{:.9},{parent},{loc},{tz},1",
            p.lat(),
            p.lng()
        )
    };
    let stop_header =
        "stop_id,stop_name,stop_lat,stop_lon,parent_station,location_type,stop_timezone,wheelchair_boarding"
            .to_string();
    let st2 = stop(ST2_ID, "SECOND STATION", ll('2'), "", 1, "America/Toronto");
    let p2 = stop(
        &format!("{ST2_ID}_platform"),
        "SECOND STOP",
        ll('2'),
        ST2_ID,
        0,
        "America/Toronto",
    );
    write(&f1, "stops.txt", &[
        stop_header.clone(),
        stop(&format!("{ST1_ID}_egress"), "FIRST EGRESS", ll('1'), ST1_ID, 2, ""),
        stop(ST1_ID, "FIRST STATION", ll('1'), "", 1, ""),
        stop(&format!("{ST1_ID}_platform"), "FIRST STOP", ll('1'), ST1_ID, 0, ""),
        st2.clone(),
        p2.clone(),
        stop(ST3_ID, "THIRD STOP", ll('3'), "", 0, "America/Toronto"),
    ]);
    write(&f2, "stops.txt", &[
        stop_header,
        st2,
        p2,
        stop(ST4_ID, "FOURTH STOP", ll('4'), "", 0, "America/Toronto"),
    ]);

    let route_header =
        "route_id,agency_id,route_short_name,route_long_name,route_desc,route_type,route_color,route_text_color"
            .to_string();
    write(&f1, "routes.txt", &[
        route_header.clone(),
        format!("{R1_ID},{A1_ID},ba,bababa,this is the first route for TTC,1,ff0000,00ff00"),
    ]);
    write(&f2, "routes.txt", &[
        route_header,
        format!("{R2_ID},{A2_ID},ba2,bababa2,this is the first route for TTC2,1,0000ff,001100"),
    ]);

    let trip_header =
        "route_id,service_id,trip_id,trip_headsign,block_id,shape_id,wheelchair_accessible,bikes_allowed"
            .to_string();
    write(&f1, "trips.txt", &[
        trip_header.clone(),
        format!("{R1_ID},{SV1_ID},{T1_ID},hello,{B1_ID},{SH1_ID},1,2"),
        format!("{R1_ID},{SV2_ID},{T2_ID},bonjour,{B2_ID},,1,2"),
    ]);
    write(&f2, "trips.txt", &[
        trip_header,
        format!("{R2_ID},{SV3_ID},{T3_ID},grüß gott!,,,1,2"),
        format!("{R2_ID},{SV3_ID},{T4_ID},grüß gott!,,,1,2"),
    ]);

    let st_header =
        "trip_id,arrival_time,departure_time,stop_id,stop_sequence,stop_headsign,shape_dist_traveled,timepoint"
            .to_string();
    let st = |trip: &str, time: &str, stop: &str, seq: u32, hs: &str, dist: &str| {
        format!("{trip},{time},{time},{stop},{seq},{hs},{dist},1")
    };
    let p1_id = format!("{ST1_ID}_platform");
    let p2_id = format!("{ST2_ID}_platform");
    write(&f1, "stop_times.txt", &[
        st_header.clone(),
        st(T1_ID, "06:00:00", &p1_id, 0, "t1p1", "0"),
        st(T1_ID, "06:03:00", &p2_id, 1, "t1p2", "3"),
        st(T1_ID, "06:06:00", ST3_ID, 2, "t1p3", "6"),
        st(T2_ID, "10:00:00", &p1_id, 0, "t2p1", ""),
        st(T2_ID, "10:03:00", &p2_id, 1, "t2p2", ""),
        st(T2_ID, "10:06:00", ST3_ID, 2, "t2p3", ""),
    ]);
    write(&f2, "stop_times.txt", &[
        st_header,
        st(T3_ID, "10:03:00", &p2_id, 0, "t3p1", ""),
        st(T3_ID, "10:06:00", ST4_ID, 1, "t3p2", ""),
        st(T4_ID, "23:58:00", &p2_id, 0, "t3p3", ""),
        st(T4_ID, "24:02:00", ST4_ID, 1, "t3p4", ""),
    ]);

    let cal_header =
        "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date"
            .to_string();
    let (s, e) = (&dates.sv_start, &dates.sv_end);
    write(&f1, "calendar.txt", &[
        cal_header.clone(),
        format!("{SV1_ID},1,1,1,1,1,1,1,{s},{e}"),
        format!("{SV2_ID},1,1,1,1,1,0,0,{s},{e}"),
    ]);
    write(&f2, "calendar.txt", &[
        cal_header,
        format!("{SV3_ID},1,1,1,1,1,1,0,{s},{e}"),
    ]);

    write(&f1, "calendar_dates.txt", &[
        "service_id,date,exception_type".to_string(),
        format!("{SV1_ID},{},1", dates.added_date),
        format!("{SV1_ID},{},2", dates.removed_date),
    ]);

    let mut shapes = vec!["shape_id,shape_pt_lat,shape_pt_lon,shape_pt_sequence".to_string()];
    for (i, c) in ['1', 'a', 'b', '2', 'c', '3'].into_iter().enumerate() {
        shapes.push(format!("{SH1_ID},{:.9},{:.9},{i}", ll(c).lat(), ll(c).lng()));
    }
    write(&f1, "shapes.txt", &shapes);

    write(&f1, "frequencies.txt", &[
        "trip_id,start_time,end_time,headway_secs,exact_times".to_string(),
        format!("{T1_ID},06:00:00,22:00:00,{T1_HEADSECS},0"),
        format!("{T2_ID},10:00:00,22:00:00,{T2_HEADSECS},0"),
    ]);
}

fn make_config(root: &Path, concurrency: u32) -> Config {
    let v = serde_json::json!({
        "mjolnir": {
            "transit_feeds_dir": root.join("gtfs_feeds").to_string_lossy(),
            "transit_dir": root.join("transit_tiles").to_string_lossy(),
            "transit_pbf_limit": "1",
            "concurrency": concurrency,
        }
    });
    Config::from_value(v).unwrap()
}

#[test]
fn gtfs_example_write_gtfs() {
    let tmp = tempfile::tempdir().unwrap();
    let gtfs_dir = tmp.path().join("gtfs_feeds");
    write_gtfs(&gtfs_dir, &dates());

    let f1 = Feed::read(&gtfs_dir.join(F1_NAME)).unwrap();
    let f2 = Feed::read(&gtfs_dir.join(F2_NAME)).unwrap();

    // feed1
    assert_eq!(f1.get_routes().len(), 1);
    assert_eq!(f1.get_routes()[0].id, R1_ID);
    assert_eq!(f1.get_trips().len(), 2);
    assert_eq!(f1.get_trips()[0].id, T1_ID);
    assert_eq!(f1.get_stops().len(), 6);
    assert_eq!(f1.get_stops()[0].id, ST1_ID);
    assert_eq!(f1.get_shapes().len(), 6);
    assert_eq!(f1.get_shapes()[0].id, SH1_ID);
    assert_eq!(f1.get_calendar().len(), 2);
    assert_eq!(f1.get_calendar()[0].id, SV1_ID);
    let exceptions = f1.get_all_calendar_dates();
    assert_eq!(exceptions.len(), 2);
    assert_eq!(exceptions[0].exception_type, gtfs::Exception::Added);
    assert_eq!(exceptions[1].exception_type, gtfs::Exception::Deleted);
    let frequencies = f1.get_all_frequencies();
    assert_eq!(frequencies.len(), 2);
    assert!(frequencies.iter().all(|f| f.exact_times == Some(gtfs::ExactTimes::FrequencyBased)));

    // feed2
    assert_eq!(f2.get_routes().len(), 1);
    assert_eq!(f2.get_routes()[0].id, R2_ID);
    assert_eq!(f2.get_trips().len(), 2);
    assert_eq!(f2.get_trips()[0].id, T3_ID);
    assert_eq!(f2.get_stops().len(), 3);
    assert_eq!(f2.get_stops()[0].id, ST2_ID);
    assert_eq!(f2.get_shapes().len(), 0);
    assert_eq!(f2.get_calendar().len(), 1);
    assert_eq!(f2.get_calendar()[0].id, SV2_ID);
    assert_eq!(f2.get_all_calendar_dates().len(), 0);
    assert_eq!(f2.get_all_frequencies().len(), 0);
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
    out.sort();
}

fn ingest_and_stitch(root: &Path, dates: &Dates, concurrency: u32) -> Config {
    write_gtfs(&root.join("gtfs_feeds"), dates);
    let config = make_config(root, concurrency);
    let dangling = ingest_transit(&config).unwrap();
    stitch_transit(&config, &dangling).unwrap();
    config
}

#[test]
fn gtfs_example_make_proto() {
    let tmp = tempfile::tempdir().unwrap();
    let d = dates();
    let config = ingest_and_stitch(tmp.path(), &d, 1);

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
    transit_files(Path::new(&config.get::<String>("mjolnir.transit_dir").unwrap()), &mut files);
    for fname in files {
        let transit = read_pbf(&fname).unwrap();
        if fname.to_string_lossy().ends_with(|c: char| c.is_ascii_digit()) {
            // the chunks after the first one only have stop pairs
            assert_ne!(transit.stop_pairs.len(), 0);
        }
        shapes += transit.shapes.len();
        for node in &transit.nodes {
            stops.insert(node.onestop_id().to_string());
            if node.r#type() == u32::from(NodeType::TransitEgress.0) {
                assert_ne!(node.traversability(), u32::from(Traversability::None.0));
            }
        }
        for route in &transit.routes {
            routes.insert(route.onestop_id().to_string());
        }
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

            if stop_pair.origin_onestop_id() == format!("{F1_NAME}_{ST1_ID}_platform") {
                first_origin_dist_traveled.push(stop_pair.origin_dist_traveled());
            } else if stop_pair.destination_onestop_id() == format!("{F1_NAME}_{ST3_ID}") {
                last_dest_dist_traveled.push(stop_pair.destination_dist_traveled());
            }
        }
    }

    assert_eq!(shapes, 2);

    assert!(routes.contains(&format!("{F1_NAME}_{R1_ID}")));
    assert!(routes.contains(&format!("{F2_NAME}_{R2_ID}")));
    assert_eq!(routes.len(), 2);

    assert_eq!(stops.len(), 15);
    for stop_id in [
        format!("{F1_NAME}_{ST1_ID}"),
        format!("{F1_NAME}_{ST2_ID}"),
        format!("{F1_NAME}_{ST3_ID}"),
        format!("{F2_NAME}_{ST4_ID}"),
    ] {
        assert!(stops.contains(&stop_id), "{stop_id}");
    }

    // stop_pairs, we have 5 in total since one stop_pair is across 2 tiles
    assert_eq!(stop_pairs.len(), 5);
    for stop_pair_id in [
        format!("{F1_NAME}_{ST1_ID}_platform"),
        format!("{F1_NAME}_{ST2_ID}_platform"),
        format!("{F1_NAME}_{ST3_ID}"),
        format!("{F2_NAME}_{ST4_ID}"),
    ] {
        assert!(stops.contains(&stop_pair_id), "{stop_pair_id}");
    }
    // the first stop_pair is in two tiles on two trips
    assert_eq!(first_origin_dist_traveled.len(), 4);
    for dist in &first_origin_dist_traveled {
        assert_eq!(*dist, 0.0);
    }
    assert_eq!(last_dest_dist_traveled.len(), 2);
    assert!(last_dest_dist_traveled.contains(&6.0));
    assert!(last_dest_dist_traveled.contains(&0.0));

    assert_eq!(service_start_dates.len(), 1);
    assert_eq!(*service_start_dates.iter().next().unwrap(), service_start_date);
    assert_eq!(service_end_dates.len(), 1);
    assert_eq!(*service_end_dates.iter().next().unwrap(), service_end_date);
    assert_eq!(service_added_dates.len(), 1);
    assert_eq!(*service_added_dates.iter().next().unwrap(), added_date);
    assert_eq!(service_except_dates.len(), 1);
    assert_eq!(*service_except_dates.iter().next().unwrap(), removed_date);

    assert_eq!(headway_seconds.len(), 2);
    assert!(headway_seconds.contains(&T1_HEADSECS));
    assert!(headway_seconds.contains(&T2_HEADSECS));

    // the C++ local date parse agrees with ours
    assert_eq!(
        get_formatted_date(&format!(
            "{}-{}-{}",
            &d.sv_start[0..4],
            &d.sv_start[4..6],
            &d.sv_start[6..8]
        )) - pivot_date(),
        i64::from(service_start_date)
    );
}

#[test]
fn ingest_is_deterministic_across_thread_counts() {
    let d = dates();
    let one = tempfile::tempdir().unwrap();
    let many = tempfile::tempdir().unwrap();
    ingest_and_stitch(one.path(), &d, 1);
    ingest_and_stitch(many.path(), &d, 8);

    let (mut a, mut b) = (Vec::new(), Vec::new());
    transit_files(&one.path().join("transit_tiles"), &mut a);
    transit_files(&many.path().join("transit_tiles"), &mut b);
    assert_ne!(a.len(), 0);
    assert_eq!(a.len(), b.len());
    for (fa, fb) in a.iter().zip(&b) {
        assert_eq!(
            fa.strip_prefix(one.path()).unwrap(),
            fb.strip_prefix(many.path()).unwrap()
        );
        assert_eq!(std::fs::read(fa).unwrap(), std::fs::read(fb).unwrap(), "{}", fa.display());
    }
}
