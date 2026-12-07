//! Port of the graph-free parts of `test/gurka/test_time_tracking.cc` (`make`, `forward`,
//! `reverse`). `make` there runs on a graph without a timezone database, so every candidate edge
//! reports timezone 0; that is reproduced with `make_from_candidates`.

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

use baldr::wave1::datetime::{self as dt, TzSysInfoCache};
use baldr::wave1::time_info::{TimeInfo, K_INVALID_SECONDS_OF_WEEK};

const K_SECONDS_PER_WEEK: u64 = 604_800;

fn ti(valid: bool, tz: u64, unix: u64, sow: u64, sfn: u64, neg: bool) -> TimeInfo {
    TimeInfo::new(valid, tz, unix, sow, sfn, neg)
}

#[test]
fn time_tracking_make() {
    let basic_ti = ti(false, 0, 0, K_INVALID_SECONDS_OF_WEEK, 0, false);
    let candidates = [0];
    let db = dt::get_tz_db();

    // no time
    let mut date_time = String::new();
    let t = TimeInfo::make_from_candidates(&mut date_time, candidates, None);
    assert_eq!(t, basic_ti);
    assert!(date_time.is_empty());

    // bad timezone defaults to UTC
    let mut date_time = "2020-04-01T12:34".to_string();
    let mut t = TimeInfo::make_from_candidates(&mut date_time, candidates, Some(7777));
    t.unix_time = 0;
    t.second_of_week = 0;
    t.seconds_from_now = 0;
    t.negative_seconds_from_now = false;
    assert_eq!(t, ti(true, 291, 0, 0, 0, false));
    assert_eq!(date_time, "2020-04-01T12:34");

    // current time (technically we could fail if the minute changes between the next 3 lines)
    let mut date_time = "current".to_string();
    let t = TimeInfo::make_from_candidates(&mut date_time, candidates, None);
    let tz = db.from_index(291).unwrap();
    let now_str = dt::iso_date_time(Some(tz));
    let lt = dt::seconds_since_epoch(&now_str, Some(tz));
    let sec = dt::second_of_week(lt as u32, tz);
    assert_eq!(t, ti(true, 291, lt, u64::from(sec), 0, false));
    assert_eq!(date_time, now_str);

    // not current time but the same date time just set as a string
    let now_str = dt::iso_date_time(Some(tz));
    let mut date_time = now_str.clone();
    let t = TimeInfo::make_from_candidates(&mut date_time, candidates, None);
    let lt = dt::seconds_since_epoch(&now_str, db.from_index(1));
    let sec = dt::second_of_week(lt as u32, tz);
    assert_eq!(t, ti(true, 291, lt, u64::from(sec), 0, false));
    assert_eq!(date_time, now_str);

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
    let mut date_time = now_str.clone();
    let t = TimeInfo::make_from_candidates(&mut date_time, candidates, None);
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
    assert_eq!(date_time, now_str);

    // messed up date time
    let mut date_time = "4000BC".to_string();
    let t = TimeInfo::make_from_candidates(&mut date_time, candidates, None);
    assert_eq!(t, basic_ti);
    assert_eq!(date_time, "4000BC");

    // user specified date time
    let mut date_time = "2020-03-31T11:16".to_string();
    let ny = db.to_index("America/New_York").unwrap() as i32;
    let mut t = TimeInfo::make_from_candidates(&mut date_time, candidates, Some(ny));
    t.seconds_from_now = 0;
    t.negative_seconds_from_now = false;
    assert_eq!(t, ti(true, 110, 1_585_667_760, 213_360, 0, false));
    assert_eq!(date_time, "2020-03-31T11:16");
}

fn caches() -> [Option<TzSysInfoCache>; 2] {
    [None, Some(TzSysInfoCache::new())]
}

#[test]
fn time_tracking_forward() {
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
