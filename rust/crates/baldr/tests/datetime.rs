//! Port of `test/datetime.cc`.

// literals and conversions are transcribed from the C++ test
#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::doc_markdown,
    clippy::format_collect,
    clippy::if_not_else,
    clippy::map_unwrap_or,
    clippy::trivially_copy_pass_by_ref
)]

use std::collections::HashSet;

use baldr::datetime::{self as dt, TimeZone, TzSysInfoCache};
use baldr::time_domain::{ConditionalEvaluator, TimeDomain, TzConditionalEvaluator};

const K_DOW_NONE: u8 = 0;
const K_SUNDAY: u8 = 1;
const K_MONDAY: u8 = 2;
const K_TUESDAY: u8 = 4;
const K_WEDNESDAY: u8 = 8;
const K_THURSDAY: u8 = 16;
const K_FRIDAY: u8 = 32;
const K_SATURDAY: u8 = 64;

const K_SECONDS_PER_DAY: u32 = 86400;
const K_SECONDS_PER_HOUR: u32 = 3600;
const K_SECONDS_PER_MINUTE: u32 = 60;

fn tz(name: &str) -> &'static TimeZone {
    let db = dt::get_tz_db();
    db.from_index(db.to_index(name).unwrap()).unwrap()
}

// Get the iso date and time from a DOW mask and time.
fn test_iso_date_time(dow_mask: u32, time: &str, time_zone: Option<&TimeZone>) -> String {
    let Some(time_zone) = time_zone else {
        return String::new();
    };
    if time.is_empty() || !time.contains(':') {
        return String::new();
    }
    let dow: i64 = match u8::try_from(dow_mask).unwrap_or(0) {
        K_SUNDAY => 0,
        K_MONDAY => 1,
        K_TUESDAY => 2,
        K_WEDNESDAY => 3,
        K_THURSDAY => 4,
        K_FRIDAY => 5,
        K_SATURDAY => 6,
        _ => return String::new(),
    };

    let mut now = time_zone.to_local(jiff::Timestamp::now().as_second());
    let mut date = now.div_euclid(86400);
    let since_midnight = now - date * 86400;
    let current_tod = since_midnight / 3600 * 60 + (since_midnight / 60) % 60;
    let h: i64 = time[0..2].parse().unwrap();
    let m: i64 = time[3..5].parse().unwrap();
    let desired_tod = h * 60 + m;

    let weekday = |days: i64| (days + 4).rem_euclid(7);
    if weekday(date) == dow {
        if desired_tod < current_tod {
            now += 7 * 86400;
        }
    } else {
        while weekday(date) == dow {
            now += 86400;
            date = now.div_euclid(86400);
        }
    }
    let formatted = dt::seconds_to_date_utc(u64::try_from(now).unwrap());
    format!("{}T{time}", &formatted[..10])
}

fn try_get_days_from_pivot_date(date_time: &str, expected_days: u32) {
    assert_eq!(
        dt::days_from_pivot_date(dt::get_formatted_date(date_time)),
        expected_days,
        "Incorrect number of days from {date_time}"
    );
}

fn try_get_dow(date_time: &str, expected_dow: u32) {
    assert_eq!(
        dt::day_of_week_mask(date_time),
        expected_dow,
        "Incorrect dow {date_time}"
    );
}

fn try_get_duration(date_time: &str, seconds: u32, expected_date_time: &str) {
    let tz = tz("America/New_York");
    assert_eq!(
        dt::get_duration(date_time, seconds, tz),
        expected_date_time,
        "Incorrect duration"
    );
}

fn try_get_seconds_from_midnight(date_time: &str, expected_seconds: u32) {
    let secs = dt::seconds_from_midnight(date_time).unwrap();
    assert_eq!(
        secs, expected_seconds,
        "Incorrect number of seconds from {date_time}"
    );
}

fn try_iso_date_time() {
    for name in ["America/New_York", "America/Chicago", "Africa/Lagos"] {
        let tz = tz(name);
        let current_date_time = dt::iso_date_time(Some(tz));
        let time = current_date_time
            .find('T')
            .map(|i| &current_date_time[i + 1..])
            .unwrap_or("");
        assert_eq!(
            test_iso_date_time(dt::day_of_week_mask(&current_date_time), time, Some(tz)),
            current_date_time,
            "Iso date time failed {current_date_time}"
        );
    }
}

fn try_test_is_valid(date: &str, return_value: bool) {
    assert_eq!(
        dt::is_iso_valid(date),
        return_value,
        "Test is_iso_valid failed: {date}"
    );
}

fn try_test_dst(origin_seconds: u64, dest_seconds: u64, o_value: &str, d_value: &str) {
    let tz = tz("America/New_York");
    let (mut iso_origin, mut iso_dest) = (String::new(), String::new());
    dt::seconds_to_date_pair(
        origin_seconds,
        dest_seconds,
        Some(tz),
        Some(tz),
        &mut iso_origin,
        &mut iso_dest,
    );
    assert_eq!(iso_origin, o_value, "Test origin DST failed.");
    assert_eq!(iso_dest, d_value, "Test destination DST failed.");
}

fn try_is_restricted(td: &TimeDomain, date: &str, expected_value: bool) {
    let tz = tz("America/New_York");
    assert_eq!(
        dt::is_conditional_active(
            td.type_() != 0,
            td.begin_hrs(),
            td.begin_mins(),
            td.end_hrs(),
            td.end_mins(),
            td.dow(),
            td.begin_week(),
            td.begin_month(),
            td.begin_day_dow(),
            td.end_week(),
            td.end_month(),
            td.end_day_dow(),
            dt::seconds_since_epoch(date, Some(tz)),
            Some(tz),
        ),
        expected_value,
        "Is Restricted {date} test failed.  Expected: {expected_value}"
    );
    let now = dt::seconds_since_epoch(date, Some(tz));
    assert_eq!(td.is_active(now, Some(tz)), expected_value, "TimeDomain::is_active {date}");
    let tz_index = dt::get_tz_db().to_index("America/New_York").unwrap() as u32;
    assert_eq!(
        TzConditionalEvaluator.is_conditional_active(&td.conditional(), now, tz_index),
        expected_value,
        "TzConditionalEvaluator {date}"
    );
}

fn try_test_timezone_diff(
    date_time: u64,
    expected1: &str,
    expected2: &str,
    time_zone1: &str,
    time_zone2: &str,
) {
    let tz1 = tz(time_zone1);
    let tz2 = tz(time_zone2);
    let diff = dt::timezone_diff(date_time, Some(tz1), Some(tz2), None);
    let dt_ = date_time.wrapping_add_signed(i64::from(diff));
    assert_eq!(
        dt::seconds_to_date(dt_, Some(tz1), true),
        expected1,
        "Timezone Diff test #1: {date_time}"
    );
    assert_eq!(
        dt::seconds_to_date(dt_, Some(tz2), true),
        expected2,
        "Timezone Diff test #2: {date_time}"
    );
}

#[test]
fn date_time_test_iso_date_time() {
    try_iso_date_time();
}

#[test]
fn date_time_test_day_of_week() {
    assert_eq!(
        dt::day_of_week("2018-07-22T10:00"),
        0,
        "DateTime::day_of_week failed: 0 expected"
    );
    assert_eq!(
        dt::day_of_week("2018-07-26T10:00"),
        4,
        "DateTime::day_of_week failed: 4 expected"
    );
    assert_eq!(
        dt::day_of_week("2019-11-06T17:15"),
        3,
        "DateTime::day_of_week failed: 3 expected"
    );
}

#[test]
fn date_time_timezone_aliases() {
    let db = dt::get_tz_db();
    // old deprecated timezone name (pre-2023) or renamed timezones (after 2023)
    let pairs = [
        ("America/Godthab", "America/Nuuk"),
        ("Pacific/Enderbury", "Pacific/Kanton"),
        ("Europe/Kiev", "Europe/Kyiv"),
    ];
    for (alias, target) in pairs {
        let alias_tz = db.from_index(db.to_index(alias).unwrap());
        assert_eq!(alias_tz, db.from_index(db.to_index(target).unwrap()));
        assert!(alias_tz.is_some());
    }
}

#[test]
fn date_time_timezone_indices() {
    let db = dt::get_tz_db();
    let pairs = [
        (1, "Africa/Abidjan"),
        (82, "America/Indiana/Tell_City"),
        (323, "Europe/Samara"),
        // (387, "WET"), aliased to Europe/Lisbon
        (629, "America/Ciudad_Juarez"), // new timezone since 2023c update
        (726, "Asia/Qostanay"),         // new timezone since 2023c update
    ];
    for (index, name) in pairs {
        assert_eq!(index, db.to_index(name).unwrap());
        assert_eq!(name, db.from_index(index).unwrap().name());
    }
}

#[test]
fn date_time_test_second_of_week() {
    let tz = tz("America/New_York");
    // 2019-11-06T17:15
    let a = dt::second_of_week(1_573_078_500, tz);
    let e = 3 * K_SECONDS_PER_DAY + 17 * K_SECONDS_PER_HOUR + 15 * K_SECONDS_PER_MINUTE;
    assert_eq!(a, e, "Wrong second of week");

    // 1982-12-08T06:07:42
    let a = dt::second_of_week(408_193_662, tz);
    let e = 3 * K_SECONDS_PER_DAY + 6 * K_SECONDS_PER_HOUR + 7 * K_SECONDS_PER_MINUTE + 42;
    assert_eq!(a, e, "Wrong second of week");

    // 2077-02-14T11:11:11
    let a = dt::second_of_week(3_380_544_671, tz);
    let e = 11 * K_SECONDS_PER_HOUR + 11 * K_SECONDS_PER_MINUTE + 11;
    assert_eq!(a, e, "Wrong second of week");
}

#[test]
fn date_time_diff_caching() {
    let db = dt::get_tz_db();
    // no cache NY to LA
    let diff = dt::timezone_diff(1_586_660_072, db.from_index(110), db.from_index(94), None);
    assert_eq!(diff, -3 * 60 * 60);

    // with cache NY to LA
    let mut cache = TzSysInfoCache::new();
    let diff = dt::timezone_diff(
        1_586_660_072,
        db.from_index(110),
        db.from_index(94),
        Some(&mut cache),
    );
    assert_eq!(diff, -3 * 60 * 60);

    // number of calls, origin tz index, destination tz index
    let test_cases: [(u64, usize, usize); 62] = [
        (6452, 335, 162),
        (3645, 335, 168),
        (5069, 335, 172),
        (10504, 335, 178),
        (1018, 335, 183),
        (2135, 335, 185),
        (12963, 335, 19),
        (11185, 335, 192),
        (3111, 335, 206),
        (1376, 335, 215),
        (879, 335, 224),
        (15, 335, 225),
        (6, 335, 282),
        (2, 335, 283),
        (42752, 335, 292),
        (721, 335, 293),
        (316, 335, 294),
        (24172, 335, 295),
        (40214, 335, 296),
        (222_265, 335, 297),
        (34260, 335, 298),
        (31236, 335, 299),
        (41881, 335, 3),
        (22906, 335, 300),
        (3801, 335, 301),
        (12679, 335, 302),
        (10275, 335, 303),
        (124, 335, 304),
        (15081, 335, 305),
        (70057, 335, 306),
        (2644, 335, 307),
        (25880, 335, 308),
        (63690, 335, 310),
        (236_131, 335, 311),
        (5204, 335, 312),
        (198_463, 335, 313),
        (1734, 335, 314),
        (24245, 335, 315),
        (327, 335, 316),
        (52221, 335, 317),
        (47325, 335, 318),
        (294_048, 335, 319),
        (31134, 335, 320),
        (6659, 335, 321),
        (162_188, 335, 322),
        (1293, 335, 324),
        (1810, 335, 325),
        (7024, 335, 326),
        (22842, 335, 327),
        (3140, 335, 328),
        (3130, 335, 329),
        (16, 335, 330),
        (832, 335, 331),
        (45630, 335, 332),
        (14803, 335, 333),
        (1678, 335, 334),
        (952, 335, 336),
        (26620, 335, 337),
        (12772, 335, 5),
        (20213, 335, 6),
        (123, 335, 7),
        (2, 335, 8),
    ];

    // some of the above tz indices point to the same tz bcs of deprecations
    let mut unique_tzs: HashSet<&str> = HashSet::new();
    let mut total_offset: u64 = 0;
    for (calls, origin, dest) in test_cases {
        for i in 0..calls {
            let o = db.from_index(origin);
            let d = db.from_index(dest);
            unique_tzs.insert(o.unwrap().name());
            unique_tzs.insert(d.unwrap().name());
            let diff = dt::timezone_diff(1_586_579_654 + i * 15, o, d, Some(&mut cache));
            // C++ accumulates into a uint64_t, wrapping negative diffs
            total_offset = total_offset.wrapping_add_signed(i64::from(diff));
        }
    }
    assert_ne!(total_offset, 0);
    assert!(cache.len() >= unique_tzs.len());
}

// Rust-only guards for the tz database (upstream checks these at static init / via CMake).

#[test]
fn tzdata_version_matches_upstream_submodule() {
    // third_party/tz is pinned to 2026f upstream (#6454)
    assert_eq!(dt::TZDATA_VERSION, "2026f");
    assert_eq!(jiff_tzdb::VERSION, dt::TZDATA_VERSION);
}

#[test]
fn tz_map_covers_every_zone() {
    assert_eq!(dt::check_tz_map(), "");
    // every zone of the release must load from the bundled tzdb
    for zone in dt::tzdata_zone_names() {
        assert!(
            jiff_tzdb::get(zone).is_some(),
            "{zone} missing from jiff-tzdb"
        );
    }
}

#[test]
fn date_time_test_get_days_from_pivot_date() {
    try_get_days_from_pivot_date("2014-01-01T07:01", 0);
    try_get_days_from_pivot_date("2014-01-02T15:00", 1);
    try_get_days_from_pivot_date("1999-01-01-T:00:00", 0);
    try_get_days_from_pivot_date("2015-05-06T08:00", 490);
}

#[test]
fn date_time_test_dow() {
    try_get_dow("2014-01-01T07:01", u32::from(K_WEDNESDAY));
    try_get_dow("2014-01-02T15:00", u32::from(K_THURSDAY));
    try_get_dow("1999-01-01T:00:00", u32::from(K_DOW_NONE));
    try_get_dow("2015-05-09T08:00", u32::from(K_SATURDAY));
}

#[test]
fn date_time_test_duration() {
    try_get_duration("2014-01-01T00:00", 30, "2014-01-01T00:00-05:00 EST");
    try_get_duration("2014-01-02T00:00", 60, "2014-01-02T00:01-05:00 EST");
    try_get_duration("1999-01-01T00:00", 89, "");
    try_get_duration("2014-01-01T07:01", 61, "2014-01-01T07:02-05:00 EST");
    try_get_duration("2014-01-02T15:00", 61, "2014-01-02T15:01-05:00 EST");
    try_get_duration("2014-01-02T15:00", 86400, "2014-01-03T15:00-05:00 EST");
    try_get_duration("2016-07-14T00:00", 60, "2016-07-14T00:01-04:00 EDT");
}

#[test]
fn date_time_test_get_seconds_from_midnight() {
    try_get_seconds_from_midnight("00:00:00", 0);
    try_get_seconds_from_midnight("01:00:00", 3600);
    try_get_seconds_from_midnight("05:34:34", 20074);
    try_get_seconds_from_midnight("26:16:01", 94561);
    try_get_seconds_from_midnight("36:16:01", 130561);
    try_get_seconds_from_midnight("24:01:01", 86461);

    try_get_seconds_from_midnight("2015-05-06T00:00:00", 0);
    try_get_seconds_from_midnight("2015-05-06T01:00", 3600);
    try_get_seconds_from_midnight("2015-05-06T05:34:34", 20074);
    try_get_seconds_from_midnight("2015-05-06T26:16", 94560);
    try_get_seconds_from_midnight("2015-05-06T36:16", 130560);
    try_get_seconds_from_midnight("2015-05-06T24:01:01", 86461);
}

#[test]
fn date_time_test_is_valid() {
    try_test_is_valid("2015-05-06T01:00", true);
    try_test_is_valid("2015/05-06T01:00", false);
    try_test_is_valid("2015-05/06T01:00", false);
    try_test_is_valid("2015-05-06X01:00", false);
    try_test_is_valid("2015-05-06T01-00", false);
    try_test_is_valid("AAAa-05-06T01:00", false);
    try_test_is_valid("2015-05-06T24:00", false);

    try_test_is_valid("1983-02-30T24:01", false);
    try_test_is_valid("2015-13-06T24:01", false);
    try_test_is_valid("2015-05-06T25:59", false);
    try_test_is_valid("2015-05-06T23:60", false);
    try_test_is_valid("2015-05-06T26:02", false);
    try_test_is_valid("2015-05-06T23:59", true);
    try_test_is_valid("2015-05-06T-3:-9", false);

    // TODO: This test fails on OSX - says it is a valid ISO time?
    //  try_test_is_valid("2015-05-06T01:0A", false);

    try_test_is_valid("2015-05-06T01", false);
    try_test_is_valid("01:00", false);
    try_test_is_valid("aefopijafepij", false);

    try_test_is_valid("ABCDEFG", false);
    try_test_is_valid("2018--26T10:00", false);
    try_test_is_valid("11800--26T10:00", false);
    try_test_is_valid("2018-25-26T10:00", false);
    try_test_is_valid("2018:25:26T10:00", false);
    try_test_is_valid("2018-1-26M10:00", false);
    try_test_is_valid("2018-1-26T1000:00", false);
    try_test_is_valid("2018-1-26T:01:1000", false);
    try_test_is_valid("2018-1-26T:00", false);
    try_test_is_valid("2018-07-22T10:89", false);
}

#[test]
fn date_time_test_dst() {
    // bunch of tests for the start and end of dst using startat and arriveby

    try_test_dst(
        1457845200,
        1457858104,
        "2016-03-13T00:00-05:00",
        "2016-03-13T04:35-04:00",
    );
    try_test_dst(
        1457848800,
        1457860508,
        "2016-03-13T01:00-05:00",
        "2016-03-13T05:15-04:00",
    );
    try_test_dst(
        1457852100,
        1457853188,
        "2016-03-13T01:55-05:00",
        "2016-03-13T03:13-04:00",
    );
    try_test_dst(
        1457852400,
        1457853488,
        "2016-03-13T03:00-04:00",
        "2016-03-13T03:18-04:00",
    );
    try_test_dst(
        1457854200,
        1457859493,
        "2016-03-13T03:30-04:00",
        "2016-03-13T04:58-04:00",
    );
    try_test_dst(
        1457855700,
        1457856788,
        "2016-03-13T03:55-04:00",
        "2016-03-13T04:13-04:00",
    );
    try_test_dst(
        1457852400,
        1457853488,
        "2016-03-13T03:00-04:00",
        "2016-03-13T03:18-04:00",
    );
    try_test_dst(
        1457853300,
        1457854388,
        "2016-03-13T03:15-04:00",
        "2016-03-13T03:33-04:00",
    );

    try_test_dst(
        1478406600,
        1478407484,
        "2016-11-06T00:30-04:00",
        "2016-11-06T00:44-04:00",
    );
    try_test_dst(
        1478408340,
        1478409215,
        "2016-11-06T00:59-04:00",
        "2016-11-06T01:13-04:00",
    );
    try_test_dst(
        1478408340,
        1478413633,
        "2016-11-06T00:59-04:00",
        "2016-11-06T01:27-05:00",
    );
    try_test_dst(
        1478413800,
        1478414684,
        "2016-11-06T01:30-05:00",
        "2016-11-06T01:44-05:00",
    );
    try_test_dst(
        1478413800,
        1478418104,
        "2016-11-06T01:30-05:00",
        "2016-11-06T02:41-05:00",
    );
    try_test_dst(
        1478415600,
        1478420893,
        "2016-11-06T02:00-05:00",
        "2016-11-06T03:28-05:00",
    );
    try_test_dst(
        1478412000,
        1478417293,
        "2016-11-06T01:00-05:00",
        "2016-11-06T02:28-05:00",
    );
    try_test_dst(
        1478419200,
        1478424493,
        "2016-11-06T03:00-05:00",
        "2016-11-06T04:28-05:00",
    );
    try_test_dst(
        1478408340,
        1478420602,
        "2016-11-06T00:59-04:00",
        "2016-11-06T03:23-05:00",
    );
    try_test_dst(
        1479016740,
        1479029002,
        "2016-11-13T00:59-05:00",
        "2016-11-13T04:23-05:00",
    );

    try_test_dst(
        1457847695,
        1457848800,
        "2016-03-13T00:41-05:00",
        "2016-03-13T01:00-05:00",
    );
    try_test_dst(
        1457851295,
        1457852400,
        "2016-03-13T01:41-05:00",
        "2016-03-13T03:00-04:00",
    );
    try_test_dst(
        1457853095,
        1457854200,
        "2016-03-13T03:11-04:00",
        "2016-03-13T03:30-04:00",
    );
    try_test_dst(
        1457851595,
        1457852700,
        "2016-03-13T01:46-05:00",
        "2016-03-13T03:05-04:00",
    );
    try_test_dst(
        1457851595,
        1457852700,
        "2016-03-13T01:46-05:00",
        "2016-03-13T03:05-04:00",
    );
    try_test_dst(
        1457846553,
        1457852400,
        "2016-03-13T00:22-05:00",
        "2016-03-13T03:00-04:00",
    );
    try_test_dst(
        1457847453,
        1457852700,
        "2016-03-13T00:37-05:00",
        "2016-03-13T03:05-04:00",
    );
    try_test_dst(
        1457933853,
        1457939100,
        "2016-03-14T01:37-04:00",
        "2016-03-14T03:05-04:00",
    );
    try_test_dst(
        1457848559,
        1457856300,
        "2016-03-13T00:55-05:00",
        "2016-03-13T04:05-04:00",
    );
    try_test_dst(
        1457847978,
        1457856000,
        "2016-03-13T00:46-05:00",
        "2016-03-13T04:00-04:00",
    );
    try_test_dst(
        1457934378,
        1457942400,
        "2016-03-14T01:46-04:00",
        "2016-03-14T04:00-04:00",
    );

    try_test_dst(
        1478406871,
        1478415600,
        "2016-11-06T00:34-04:00",
        "2016-11-06T02:00-05:00",
    );
    try_test_dst(
        1478493271,
        1478502000,
        "2016-11-06T23:34-05:00",
        "2016-11-07T02:00-05:00",
    );
    try_test_dst(
        1478410471,
        1478419200,
        "2016-11-06T01:34-04:00",
        "2016-11-06T03:00-05:00",
    );
    try_test_dst(
        1478496871,
        1478505600,
        "2016-11-07T00:34-05:00",
        "2016-11-07T03:00-05:00",
    );
    try_test_dst(
        1478414071,
        1478422800,
        "2016-11-06T01:34-05:00",
        "2016-11-06T04:00-05:00",
    );
    try_test_dst(
        1478500471,
        1478509200,
        "2016-11-07T01:34-05:00",
        "2016-11-07T04:00-05:00",
    );
    try_test_dst(
        1478410406,
        1478422800,
        "2016-11-06T01:33-04:00",
        "2016-11-06T04:00-05:00",
    );
    try_test_dst(
        1478496806,
        1478509200,
        "2016-11-07T00:33-05:00",
        "2016-11-07T04:00-05:00",
    );
    try_test_dst(
        1478406806,
        1478419200,
        "2016-11-06T00:33-04:00",
        "2016-11-06T03:00-05:00",
    );
    try_test_dst(
        1478493206,
        1478505600,
        "2016-11-06T23:33-05:00",
        "2016-11-07T03:00-05:00",
    );
    try_test_dst(
        1478403206,
        1478415600,
        "2016-11-05T23:33-04:00",
        "2016-11-06T02:00-05:00",
    );
    try_test_dst(
        1478489606,
        1478502000,
        "2016-11-06T22:33-05:00",
        "2016-11-07T02:00-05:00",
    );
    try_test_dst(
        1478399606,
        1478412000,
        "2016-11-05T22:33-04:00",
        "2016-11-06T01:00-05:00",
    );
    try_test_dst(
        1478486006,
        1478498400,
        "2016-11-06T21:33-05:00",
        "2016-11-07T01:00-05:00",
    );
    try_test_dst(
        1478409968,
        1478412000,
        "2016-11-06T01:26-04:00",
        "2016-11-06T01:00-05:00",
    );
    try_test_dst(
        1478410268,
        1478412300,
        "2016-11-06T01:31-04:00",
        "2016-11-06T01:05-05:00",
    );
    try_test_dst(
        1478413868,
        1478415900,
        "2016-11-06T01:31-05:00",
        "2016-11-06T02:05-05:00",
    );
    try_test_dst(
        1478417468,
        1478419500,
        "2016-11-06T02:31-05:00",
        "2016-11-06T03:05-05:00",
    );
}

#[test]
fn date_time_test_is_restricted() {
    let mut td = TimeDomain::from_value(23622321788); // Mo-Fr 06:00-11:00
    try_is_restricted(&td, "2018-04-17T05:00", false);
    try_is_restricted(&td, "2018-04-17T06:00", true);
    try_is_restricted(&td, "2018-04-17T10:00", true);
    try_is_restricted(&td, "2018-04-17T11:00", true);
    try_is_restricted(&td, "2018-04-17T11:11", false);

    td = TimeDomain::from_value(40802435968); // Sa 03:30-19:00
    try_is_restricted(&td, "2018-04-17T11:11", false);
    try_is_restricted(&td, "2018-04-21T03:00", false);
    try_is_restricted(&td, "2018-04-21T11:11", true);

    td = TimeDomain::from_value(36507225218); // Sa-Su 12:00-17:00
    try_is_restricted(&td, "2018-04-27T13:00", false);
    try_is_restricted(&td, "2018-04-21T13:00", true);

    td = TimeDomain::from_value(39610337986940); // Apr-Sep Mo-Fr 09:00-13:00
    try_is_restricted(&td, "2018-04-27T13:00", true);
    try_is_restricted(&td, "2018-02-27T12:00", false);
    try_is_restricted(&td, "2018-09-30T13:00", false);
    try_is_restricted(&td, "2018-09-26T13:00", true);

    td = TimeDomain::from_value(1106007905274112); // Oct 16-Nov 15: 09:00-17:30
    try_is_restricted(&td, "2018-10-10T11:00", false);
    try_is_restricted(&td, "2018-10-16T11:00", true);

    td = TimeDomain::from_value(23622321664); // 06:00-11:00 - Everyday
    try_is_restricted(&td, "2018-10-10T11:00", true);
    try_is_restricted(&td, "2018-10-16T11:00", true);
    try_is_restricted(&td, "2018-10-16T05:59", false);
    try_is_restricted(&td, "2018-10-16T06:04", true);
    try_is_restricted(&td, "2018-10-16T11:01", false);

    // Oct Su[-1]-Mar th[4] Su 09:00-16:00
    // Every Sunday 9 to 16 starting from last Sunday in Oct to 4th thurs in Oct
    td = TimeDomain::from_value(9372272830712067);
    try_is_restricted(&td, "2018-10-21T09:01", false);
    try_is_restricted(&td, "2018-10-28T09:01", true);
    try_is_restricted(&td, "2019-01-20T16:00", true);
    try_is_restricted(&td, "2019-01-20T16:01", false);
    try_is_restricted(&td, "2019-03-28T11:00", false);
    try_is_restricted(&td, "2019-03-29T11:00", false);

    // Sun 09:00-16:00
    td = TimeDomain::from_value(34359740674);
    try_is_restricted(&td, "2018-10-21T09:01", true);
    try_is_restricted(&td, "2018-10-28T09:01", true);
    try_is_restricted(&td, "2018-10-29T09:01", false);
    try_is_restricted(&td, "2019-01-20T16:00", true);
    try_is_restricted(&td, "2019-01-20T16:01", false);
    try_is_restricted(&td, "2019-03-28T11:00", false);
    try_is_restricted(&td, "2019-03-29T11:00", false);

    // Su[1]
    td = TimeDomain::from_value(268435459);
    try_is_restricted(&td, "2018-10-07T09:01", true);
    try_is_restricted(&td, "2018-10-14T09:01", false);
    try_is_restricted(&td, "2018-11-04T09:01", true);
    try_is_restricted(&td, "2019-01-06T16:00", true);
    try_is_restricted(&td, "2019-01-13T16:01", false);

    // Dec
    td = TimeDomain::from_value(52776564424704);
    try_is_restricted(&td, "2018-12-12T16:01", true);
    try_is_restricted(&td, "2019-12-12T16:01", true);
    try_is_restricted(&td, "2019-11-12T16:01", false);
    try_is_restricted(&td, "2019-01-12T16:01", false);

    // Dec Su[-1] 15:00-17:00
    td = TimeDomain::from_value(11311813490642943);
    try_is_restricted(&td, "2018-12-30T15:01", true);
    try_is_restricted(&td, "2018-12-30T14:01", false);
    try_is_restricted(&td, "2018-12-23T14:01", false);
    try_is_restricted(&td, "2019-12-29T14:01", false);
    try_is_restricted(&td, "2019-12-29T15:01", true);

    // Nov 16-Feb 15: 09:00-16:30
    td = TimeDomain::from_value(1066423339714816);
    try_is_restricted(&td, "2018-11-15T09:01", false);
    try_is_restricted(&td, "2018-11-16T09:01", true);
    try_is_restricted(&td, "2019-02-16T09:01", false);
    try_is_restricted(&td, "2019-02-15T09:01", true);
    try_is_restricted(&td, "2019-02-15T16:31", false);
    try_is_restricted(&td, "2019-02-15T16:30", true);
    try_is_restricted(&td, "2019-07-04T16:30", false);

    // May 15 09:00-11:30
    td = TimeDomain::from_value(1079606730295552);
    try_is_restricted(&td, "2018-05-15T09:01", true);
    try_is_restricted(&td, "2018-05-15T12:00", false);

    // Sep-Jun We 08:15-08:45
    td = TimeDomain::from_value(29497840232464);
    try_is_restricted(&td, "2019-01-01T08:30", false);
    try_is_restricted(&td, "2019-01-02T08:30", true);
    try_is_restricted(&td, "2019-07-03T08:30", false);
    try_is_restricted(&td, "2019-06-30T09:30", false);
    try_is_restricted(&td, "2019-06-26T08:30", true);

    // Dec Su[-1]-Mar 3 Sat
    td = TimeDomain::from_value(224301728923777);
    try_is_restricted(&td, "2018-12-31T08:30", false);
    try_is_restricted(&td, "2019-01-05T08:30", true);
    try_is_restricted(&td, "2019-01-06T08:30", false);
    try_is_restricted(&td, "2019-03-02T08:30", true);
    try_is_restricted(&td, "2019-03-03T08:30", false);

    // (Jan 04-Jan 01 Mo-Sa 22:00-24:00)
    td = TimeDomain::from_value(74766824773372);
    try_is_restricted(&td, "2020-01-03T22:21", false);
    try_is_restricted(&td, "2020-01-03T21:21", false);

    try_is_restricted(&td, "2020-01-05T22:21", false);
    try_is_restricted(&td, "2020-01-05T21:21", false);

    try_is_restricted(&td, "2020-01-06T22:21", true);
    try_is_restricted(&td, "2020-01-06T21:21", false);

    try_is_restricted(&td, "2020-01-01T22:21", true);
    try_is_restricted(&td, "2020-01-01T21:21", false);

    try_is_restricted(&td, "2020-01-04T22:21", true);
    try_is_restricted(&td, "2020-01-04T21:21", false);

    try_is_restricted(&td, "2020-03-01T22:21", false);
    try_is_restricted(&td, "2020-03-01T21:21", false);

    try_is_restricted(&td, "2020-03-02T22:21", true);
    try_is_restricted(&td, "2020-03-02T21:21", false);

    td = TimeDomain::from_value(74766824767740); // Jan 04-Jan 01 Mo-Sa
                                          // Jan 03
    try_is_restricted(&td, "2020-01-03T22:21", false);
    try_is_restricted(&td, "2021-01-03T21:21", false);
    // sundays
    try_is_restricted(&td, "2020-01-05T23:00", false);
    try_is_restricted(&td, "2020-01-05T20:00", false);
    try_is_restricted(&td, "2020-03-01T23:00", false);

    try_is_restricted(&td, "2020-01-06T21:21", true);
    try_is_restricted(&td, "2020-01-01T22:21", true);
    try_is_restricted(&td, "2020-01-04T20:00", true);
    try_is_restricted(&td, "2020-03-02T16:00", true);

    td = TimeDomain::from_value(74766824773120); // Jan 04-Jan 01 22:00-24:00
                                          // Jan 03
    try_is_restricted(&td, "2020-01-03T22:21", false);
    try_is_restricted(&td, "2021-01-03T21:21", false);

    try_is_restricted(&td, "2020-01-05T22:30", true);
    try_is_restricted(&td, "2020-01-05T16:00", false);

    try_is_restricted(&td, "2020-01-01T22:21", true);
    try_is_restricted(&td, "2020-01-01T21:21", false);

    try_is_restricted(&td, "2020-03-01T22:21", true);
    try_is_restricted(&td, "2020-03-01T21:21", false);

    td = TimeDomain::from_value(74766824767488); // Jan 04-Jan 01
                                          // Jan 03
    try_is_restricted(&td, "2020-01-03T22:21", false);
    try_is_restricted(&td, "2020-01-03T21:21", false);

    try_is_restricted(&td, "2020-01-05T23:59", true);
    try_is_restricted(&td, "2020-01-05T08:00", true);
    try_is_restricted(&td, "2021-01-01T00:00", true);
    try_is_restricted(&td, "2022-01-01T22:00", true);
    try_is_restricted(&td, "2020-03-10T22:00", true);
    try_is_restricted(&td, "2020-06-20T16:30", true);

    td = TimeDomain::from_value(124); // Mo-Fr
    try_is_restricted(&td, "2021-04-22T05:00", true);
    try_is_restricted(&td, "2021-04-22T23:58", true);
    try_is_restricted(&td, "2021-04-23T10:00", true);
    try_is_restricted(&td, "2021-04-24T11:00", false);
    try_is_restricted(&td, "2021-04-26T01:11", true);

    td = TimeDomain::from_value(20); // Mo,We
    try_is_restricted(&td, "2021-04-21T08:00", true);
    try_is_restricted(&td, "2021-04-20T08:00", false);
    try_is_restricted(&td, "2021-04-18T16:00", false);
    try_is_restricted(&td, "2021-04-26T18:00", true);

    td = TimeDomain::from_value(21990234128384); // March-May
    try_is_restricted(&td, "2021-04-03T08:00", true);
    try_is_restricted(&td, "2020-03-15T23:59", true);
    try_is_restricted(&td, "2022-05-10T16:00", true);
    try_is_restricted(&td, "2021-02-18T16:00", false);
    try_is_restricted(&td, "2021-06-26T19:00", false);

    td = TimeDomain::from_value(2128654663942144); // March 18-April 30
    try_is_restricted(&td, "2021-04-03T08:00", true);
    try_is_restricted(&td, "2021-03-21T20:00", true);
    try_is_restricted(&td, "2021-04-30T23:59", true);
    try_is_restricted(&td, "2020-03-15T16:00", false);
    try_is_restricted(&td, "2022-05-10T16:00", false);
    try_is_restricted(&td, "2021-02-18T16:00", false);
    try_is_restricted(&td, "2021-06-26T16:00", false);

    td = TimeDomain::from_value(35184375234560); // "Jun-Aug"
    try_is_restricted(&td, "2024-04-03T08:00", false);
    try_is_restricted(&td, "2024-05-31T21:00", false);
    try_is_restricted(&td, "2024-06-01T00:01", true);
    try_is_restricted(&td, "2024-06-15T16:00", true);
    try_is_restricted(&td, "2024-07-10T16:00", true);
    try_is_restricted(&td, "2024-08-18T16:00", true);
    try_is_restricted(&td, "2024-08-31T23:59", true);
    try_is_restricted(&td, "2024-09-01T00:01", false);
}

#[test]
fn date_time_test_timezone_diff() {
    // dst tests
    try_test_timezone_diff(
        1478493271,
        "2016-11-06T23:34-05:00",
        "2016-11-06T23:34-05:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1478410471,
        "2016-11-06T01:34-04:00",
        "2016-11-06T01:34-04:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1478419200,
        "2016-11-06T03:00-05:00",
        "2016-11-06T03:00-05:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1457847695,
        "2016-03-13T00:41-05:00",
        "2016-03-13T00:41-05:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1457848800,
        "2016-03-13T01:00-05:00",
        "2016-03-13T01:00-05:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1457851295,
        "2016-03-13T01:41-05:00",
        "2016-03-13T01:41-05:00",
        "America/New_York",
        "America/New_York",
    );
    try_test_timezone_diff(
        1457852400,
        "2016-03-13T03:00-04:00",
        "2016-03-13T03:00-04:00",
        "America/New_York",
        "America/New_York",
    );

    // crossing tz
    // 2018-04-25T21:09-06:00 = 1524712192
    // if you are in mtn tz and go to la tz, subtract one hour
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T20:09-06:00",
        "2018-04-25T19:09-07:00",
        "America/Denver",
        "America/Los_Angeles",
    );
    // 2018-04-25T20:09-07:00 = 1524712192
    // if you are in la tz and go to mtn tz, add one hour
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T21:09-07:00",
        "2018-04-25T22:09-06:00",
        "America/Los_Angeles",
        "America/Denver",
    );

    // 2018-04-25T21:09-06:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T20:09-06:00",
        "2018-04-25T19:09-07:00",
        "America/Denver",
        "America/Los_Angeles",
    );
    // 2018-04-25T20:09-07:00 = 1524712192
    // if you are in la tz and go to mtn tz, add one hour
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T21:09-07:00",
        "2018-04-25T22:09-06:00",
        "America/Los_Angeles",
        "America/Denver",
    );

    // 2018-04-25T23:09-04:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T20:09-04:00",
        "2018-04-25T17:09-07:00",
        "America/New_York",
        "America/Los_Angeles",
    );
    // 2018-04-25T20:09-07:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T23:09-07:00",
        "2018-04-26T02:09-04:00",
        "America/Los_Angeles",
        "America/New_York",
    );

    // 2018-04-25T23:09-04:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T20:09-04:00",
        "2018-04-25T17:09-07:00",
        "America/New_York",
        "America/Los_Angeles",
    );
    // 2018-04-25T20:09-07:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T23:09-07:00",
        "2018-04-26T02:09-04:00",
        "America/Los_Angeles",
        "America/New_York",
    );

    // 2018-04-25T23:09-04:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-26T05:09-04:00",
        "2018-04-26T11:09+02:00",
        "America/New_York",
        "Europe/Berlin",
    );
    // 2018-04-26T05:09+02:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T23:09+02:00",
        "2018-04-25T17:09-04:00",
        "Europe/Berlin",
        "America/New_York",
    );

    // 2018-04-25T23:09-04:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-26T05:09-04:00",
        "2018-04-26T11:09+02:00",
        "America/New_York",
        "Europe/Berlin",
    );
    // 2018-04-26T05:09+02:00 = 1524712192
    try_test_timezone_diff(
        1524712192,
        "2018-04-25T23:09+02:00",
        "2018-04-25T17:09-04:00",
        "Europe/Berlin",
        "America/New_York",
    );
}
