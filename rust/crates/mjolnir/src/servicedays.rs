//! Port of `valhalla/mjolnir/servicedays.h` / `src/mjolnir/servicedays.cc`: the 60-day service
//! bitmask of transit schedules.
//!
//! `date::sys_days` is represented as [`SysDays`], days since 1970-01-01.

use baldr::datetime;

/// Days since the Unix epoch (`date::sys_days`).
pub type SysDays = i64;

const SECONDS_PER_DAY: i64 = 86_400;

/// Days since the epoch of a civil date (Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> SysDays {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date of days since the epoch (`civil_from_days`).
pub fn civil_from_days(z: SysDays) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((y + i64::from(m <= 2)) as i32, m, d)
}

/// `date::weekday(d) - date::Sunday`: 0 = Sunday ... 6 = Saturday.
pub fn weekday(d: SysDays) -> u8 {
    (d + 4).rem_euclid(7) as u8
}

/// `date::floor<date::days>(DateTime::pivot_date_)`.
pub fn pivot_days() -> SysDays {
    datetime::pivot_date().div_euclid(SECONDS_PER_DAY)
}

/// `date::floor<date::days>(local_seconds)`.
pub fn floor_days(local_seconds: i64) -> SysDays {
    local_seconds.div_euclid(SECONDS_PER_DAY)
}

/// `%F` of a day.
pub fn to_iso_extended_string(d: SysDays) -> String {
    let (y, m, day) = civil_from_days(d);
    format!("{y:04}-{m:02}-{day:02}")
}

// Rotate dow_mask to align tile_header_date's day
fn align_week_mask(dow_mask: u32, start_weekday: u8) -> u8 {
    let start_weekday = start_weekday % 7;
    if start_weekday == 0 {
        return dow_mask as u8;
    }
    (((dow_mask >> start_weekday) | (dow_mask << (7 - start_weekday))) & 0x7F) as u8
}

/// Get a formatted testing date: the next Tuesday (America/New_York) at midnight, `%FT%R`.
pub fn get_testing_date_time() -> String {
    let db = datetime::get_tz_db();
    let tz = db
        .to_index("America/New_York")
        .ok()
        .and_then(|i| db.from_index(i));
    let date = datetime::iso_date_time(tz);
    let mut tp = if date.contains('T') || date.contains('-') {
        floor_days(datetime::get_formatted_date(&date))
    } else {
        0
    };
    while weekday(tp) != 2 {
        tp += 1;
    }
    format!("{}T00:00", to_iso_extended_string(tp))
}

/// Get the days that this transit service is running in 60 days or less. `start_date` and
/// `end_date` are clamped in place like the C++ reference parameters.
pub fn get_service_days(
    start_date: &mut SysDays,
    end_date: &mut SysDays,
    tile_date: u32,
    dow_mask: u32,
) -> u64 {
    let tile_header_date = pivot_days() + i64::from(tile_date);

    // if our start date is more than 60 days out, reject.
    if *start_date > tile_header_date + 59 {
        return 0;
    }

    if *start_date <= tile_header_date && tile_header_date <= *end_date {
        *start_date = tile_header_date;
    } else if tile_header_date > *end_date {
        return 0;
    }

    // only support 60 days out.  (59 days and include the end_date = 60)
    let enddate = tile_header_date + 59;
    if enddate <= *end_date {
        *end_date = enddate;
    }

    let start_weekday = weekday(tile_header_date);
    let rotated = align_week_mask(dow_mask, start_weekday);
    let mut bit_set: u64 = 0;
    let mut week: u8 = 0;
    let total_days = (*end_date - tile_header_date) as u32;

    // Build bit_set by repeating 7-bit weekly pattern
    while u32::from(week) * 7 <= total_days {
        bit_set |= u64::from(rotated).wrapping_shl(u32::from(week) * 7);
        week = week.wrapping_add(1);
    }
    // removes days after the end
    bit_set &= 1u64.wrapping_shl(total_days + 1).wrapping_sub(1);
    let days_before = (*start_date - tile_header_date) as u8;
    // removes days before it started
    if days_before > 0 {
        bit_set &= !(1u64.wrapping_shl(u32::from(days_before)).wrapping_sub(1));
    }
    bit_set
}

fn service_window(end_date: SysDays, tile_date: u32) -> (SysDays, SysDays) {
    let start_date = pivot_days() + i64::from(tile_date);
    let enddate = (start_date + 59).min(end_date);
    (start_date, enddate)
}

/// Adds a service day to the days (only within the tile date + 59 days and the end date).
pub fn add_service_day(days: u64, end_date: SysDays, tile_date: u32, added_date: SysDays) -> u64 {
    let (start_date, enddate) = service_window(end_date, tile_date);
    if start_date <= added_date && added_date <= enddate {
        let length = (added_date - start_date) as u32;
        return days | 1u64.wrapping_shl(length);
    }
    days
}

/// Removes a service day from the days (only within the tile date + 59 days and the end date).
pub fn remove_service_day(
    days: u64,
    end_date: SysDays,
    tile_date: u32,
    removed_date: SysDays,
) -> u64 {
    let (start_date, enddate) = service_window(end_date, tile_date);
    if start_date <= removed_date && removed_date <= enddate {
        let length = (removed_date - start_date) as u32;
        return days & !1u64.wrapping_shl(length);
    }
    days
}

/// Shift all days by one into the future, Friday 11th -> Saturday 12th.
pub fn shift_service_day(days: u64) -> u64 {
    let new_days = days << 1;
    // remove the day after the last day
    !((!new_days) | (1u64 << 60))
}
