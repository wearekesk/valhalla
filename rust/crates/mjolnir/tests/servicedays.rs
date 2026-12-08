//! Port of `test/servicedays.cc`.
#![allow(clippy::unreadable_literal)]

use baldr::datetime::{days_from_pivot_date, get_formatted_date, get_tz_db, iso_date_time};
use baldr::{
    K_DOW_NONE, K_FRIDAY, K_MONDAY, K_SATURDAY, K_SUNDAY, K_THURSDAY, K_TUESDAY, K_WEDNESDAY,
};
use mjolnir::servicedays::{
    SysDays, add_service_day, floor_days, get_service_days, pivot_days, remove_service_day,
    to_iso_extended_string,
};

fn day_of(date: &str) -> (u32, SysDays) {
    let b = days_from_pivot_date(get_formatted_date(date));
    (b, pivot_days() + i64::from(b))
}

fn try_get_service_days(begin_date: &str, end_date: &str, dow_mask: u32, value: u64) {
    let (b, mut b_d) = day_of(begin_date);
    let (_, mut e_d) = day_of(end_date);
    let days = get_service_days(&mut b_d, &mut e_d, b, dow_mask);
    assert_eq!(
        value, days,
        "Invalid bits set for service days. {begin_date} {end_date} {days}"
    );
}

fn try_get_service_days_tile(
    tile_date: &str,
    begin_date: &str,
    end_date: &str,
    dow_mask: u32,
    value: u64,
) {
    let (_, mut b_d) = day_of(begin_date);
    let (_, mut e_d) = day_of(end_date);
    let t = days_from_pivot_date(get_formatted_date(tile_date));
    let days = get_service_days(&mut b_d, &mut e_d, t, dow_mask);
    assert_eq!(
        value, days,
        "Invalid bits set for service days. {begin_date} {end_date} {days}"
    );
}

fn try_to_iso_extended_string(date: &str) {
    let (_, the_d) = day_of(date);
    assert_eq!(date, to_iso_extended_string(the_d));
}

fn try_is_service_days_using_shift(
    begin_date: &str,
    date: &str,
    end_date: &str,
    days: u64,
    value: bool,
) {
    let b = days_from_pivot_date(get_formatted_date(begin_date));
    let d = days_from_pivot_date(get_formatted_date(date));
    let e = days_from_pivot_date(get_formatted_date(end_date));
    let day = u64::from(d.wrapping_sub(b));
    let mut answer = false;
    if day <= u64::from(e.wrapping_sub(b)) && days & (1u64 << day) != 0 {
        answer = true;
    }
    assert_eq!(
        value, answer,
        "Invalid bits set for service days using shift.  {begin_date} {end_date} {days}"
    );
}

fn today_tile_date() -> u32 {
    let db = get_tz_db();
    let tz = db.from_index(db.to_index("America/New_York").unwrap());
    days_from_pivot_date(get_formatted_date(&iso_date_time(tz)))
}

fn try_get_service_days_check(
    check_b_date: bool,
    begin_date: SysDays,
    date: SysDays,
    end_date: SysDays,
    dow_mask: u32,
    value: u64,
) {
    let mut edate = end_date;
    let mut bdate = begin_date;
    let days = get_service_days(&mut bdate, &mut edate, today_tile_date(), dow_mask);
    if check_b_date {
        assert!(
            !(value != days && begin_date != date && end_date != edate),
            "Invalid bits set for service days. Begin date != date. {days}"
        );
    } else {
        assert!(
            !(value != days && begin_date != bdate && end_date != date),
            "Invalid bits set for service days. End date != date. {days}"
        );
    }
}

fn try_reject_feed(begin_date: &str, end_date: &str, dow_mask: u32, value: u64) {
    let (_, mut b_d) = day_of(begin_date);
    let (_, mut e_d) = day_of(end_date);
    let days = get_service_days(&mut b_d, &mut e_d, today_tile_date(), dow_mask);
    assert_eq!(
        value, days,
        "Feed should of been rejected. {begin_date} {end_date} {days}"
    );
}

fn try_add_service_days(days: u64, begin_date: &str, end_date: &str, added: &str, value: u64) {
    let (b, _) = day_of(begin_date);
    let (_, e_d) = day_of(end_date);
    let (_, a_d) = day_of(added);
    assert_eq!(
        value,
        add_service_day(days, e_d, b, a_d),
        "Invalid bits set for added service day. {added}"
    );
}

fn try_remove_service_days(days: u64, begin_date: &str, end_date: &str, removed: &str, value: u64) {
    let (b, _) = day_of(begin_date);
    let (_, e_d) = day_of(end_date);
    let (_, r_d) = day_of(removed);
    assert_eq!(
        value,
        remove_service_day(days, e_d, b, r_d),
        "Invalid bits set for added service day. {removed}"
    );
}

fn try_test_service_end_date(begin_date: &str, end_date: &str, new_end_date: &str, dow_mask: u32) {
    let (b, mut b_d) = day_of(begin_date);
    let (_, mut e_d) = day_of(end_date);
    let (_, n_d) = day_of(new_end_date);
    get_service_days(&mut b_d, &mut e_d, b, dow_mask);
    assert_eq!(e_d, n_d, "End date not cut off at 60 days.");
}

#[test]
fn service_days_test_service_days() {
    let mut dow_mask = u32::from(K_DOW_NONE);

    // Test just the weekend for 4 days.
    dow_mask |= u32::from(K_SATURDAY);
    dow_mask |= u32::from(K_SUNDAY);
    try_get_service_days("2015-09-25", "2015-09-28", dow_mask, 6);

    // Test just the weekend and Friday for 4 days.
    dow_mask |= u32::from(K_FRIDAY);
    try_get_service_days("2015-09-25", "2015-09-28", dow_mask, 7);

    // Test just the weekend and Friday and Monday for 4 days.
    dow_mask |= u32::from(K_MONDAY);
    try_get_service_days("2015-09-25", "2015-09-28", dow_mask, 15);

    // Add Tuesday; however, result should be still 15 as we are only testing 4 days.
    dow_mask |= u32::from(K_TUESDAY);
    try_get_service_days("2015-09-25", "2015-09-28", dow_mask, 15);

    // Test everyday for 60 days.
    dow_mask |= u32::from(K_WEDNESDAY);
    dow_mask |= u32::from(K_THURSDAY);
    try_get_service_days("2015-09-25", "2017-09-28", dow_mask, 1152921504606846975);

    // Test using a date far in the past.  Feed will be rejected.
    try_reject_feed("2014-09-25", "2014-09-28", dow_mask, 0);
    let db = get_tz_db();
    let tz = db.from_index(db.to_index("America/New_York").unwrap());
    let today = get_formatted_date(&iso_date_time(tz));

    let d = floor_days(today);
    let startdate = d + 30;
    let enddate = d + 59;

    // Test getting the service days from today - 30 days.  Start date should change to today's date.
    try_get_service_days_check(true, startdate, d, enddate, dow_mask, 1152921504606846975);

    let startdate = d;
    let enddate = d + 100;
    // Test getting the service days from today.  end date should change to today's date + 59.
    try_get_service_days_check(
        false,
        startdate,
        d + 59,
        enddate,
        dow_mask,
        1152921504606846975,
    );

    // Test weekends for 60 days.
    dow_mask = u32::from(K_DOW_NONE);
    dow_mask |= u32::from(K_SATURDAY);
    dow_mask |= u32::from(K_SUNDAY);
    try_get_service_days("2015-09-25", "2017-09-28", dow_mask, 435749860008887046);

    // Test weekends for 60 days plus Columbus Day
    try_add_service_days(
        435749860008887046,
        "2015-09-25",
        "2017-09-28",
        "2015-10-12",
        435749860009018118,
    );

    // Test adding 1 day where 21 and 24 already active.
    try_add_service_days(9, "2017-02-21", "2017-02-24", "2017-02-22", 11);

    // Test adding 1 day before start day where 21 and 24 already active.
    try_add_service_days(9, "2017-02-21", "2017-02-24", "2017-02-20", 9);

    // Test adding 1 day after end day where 21 and 24 already active.
    try_add_service_days(9, "2017-02-21", "2017-02-24", "2017-02-25", 9);

    // Test adding 1 day where 21 and 24 already active...should be no change as 21 already active.
    try_add_service_days(9, "2017-02-21", "2017-02-24", "2017-02-21", 9);

    // Test removing 1 day where 21, 22, and 24 is active.
    try_remove_service_days(11, "2017-02-21", "2017-02-24", "2017-02-22", 9);

    // Test removing 1 day before start day where 21, 22, and 24 is active.
    try_remove_service_days(11, "2017-02-21", "2017-02-24", "2017-02-20", 11);

    // Test removing 1 day after end where 21, 22, and 24 is active.
    try_remove_service_days(11, "2017-02-21", "2017-02-24", "2017-02-25", 11);

    // Try to add a date out of the date range
    try_add_service_days(
        435749860008887046,
        "2015-09-25",
        "2017-09-28",
        "2018-10-12",
        435749860008887046,
    );

    // Test weekends for 60 days remove Columbus Day
    try_remove_service_days(
        435749860009018118,
        "2015-09-25",
        "2017-09-28",
        "2015-10-12",
        435749860008887046,
    );

    // Try to remove a date out of the date range
    try_remove_service_days(
        435749860009018118,
        "2015-09-25",
        "2017-09-28",
        "2018-10-12",
        435749860009018118,
    );

    // Test weekdays for 60 days.
    dow_mask = u32::from(K_DOW_NONE);
    dow_mask |= u32::from(K_MONDAY);
    dow_mask |= u32::from(K_TUESDAY);
    dow_mask |= u32::from(K_WEDNESDAY);
    dow_mask |= u32::from(K_THURSDAY);
    dow_mask |= u32::from(K_FRIDAY);
    try_get_service_days("2015-09-25", "2017-09-28", dow_mask, 717171644597959929);

    // Test to confirm that enddate is cut off at 60 days
    try_test_service_end_date("2015-09-25", "2017-09-28", "2015-11-23", dow_mask);

    // Start date is after the tile date but before end date.
    try_get_service_days_tile(
        "2016-08-03",
        "2016-09-01",
        "2016-10-28",
        dow_mask,
        562843568692002816,
    );

    // Start date before tile date.
    try_get_service_days_tile(
        "2016-08-03",
        "2016-07-05",
        "2016-08-31",
        dow_mask,
        486142951,
    );

    // Start date is in the future.
    try_get_service_days_tile("2016-08-03", "2016-10-28", "2016-12-28", dow_mask, 0);
}

#[test]
fn service_days_test_iso_string() {
    try_to_iso_extended_string("2015-11-11");
    try_to_iso_extended_string("2018-09-13");
}

#[test]
fn service_days_test_is_service_available() {
    try_is_service_days_using_shift(
        "2015-11-11",
        "2016-01-09",
        "2016-01-09",
        580999813345182728,
        true,
    );
    try_is_service_days_using_shift(
        "2015-11-11",
        "2016-01-10",
        "2016-01-09",
        580999813345182728,
        false,
    );
}
