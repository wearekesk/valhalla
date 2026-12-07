//! Port of `valhalla/baldr/datetime.h` and `src/baldr/datetime.cc`.
//!
//! Upstream uses Howard Hinnant's `date` library over the IANA tzdata in `third_party/tz`.
//! Here the zone rules come from the `TZif` files bundled in `jiff-tzdb` (pinned to the same
//! tzdata release, see [`TZDATA_VERSION`]) and the zone/link tables of that release in
//! `tzdata.rs`. All calendar arithmetic follows `date`'s algorithms so that out-of-range
//! inputs (e.g. Feb 30, a 5th weekday that does not exist) behave like upstream.

use std::collections::HashMap;
use std::sync::OnceLock;

use jiff::tz::{AmbiguousOffset, TimeZone as JiffTimeZone};
use jiff::Timestamp;

pub use super::tzdata::TZDATA_VERSION;
use super::tzdata::{LINKS, TZ_NAME_TO_ID, ZONES};

const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const SECONDS_PER_DAY: i64 = 86400;
const SECONDS_PER_WEEK: i64 = 604_800;

// graphconstants.h (kept private here, see the wave1 report)
pub(crate) const K_DOW_NONE: u8 = 0;
pub(crate) const K_SUNDAY: u8 = 1;
pub(crate) const K_MONDAY: u8 = 2;
pub(crate) const K_TUESDAY: u8 = 4;
pub(crate) const K_WEDNESDAY: u8 = 8;
pub(crate) const K_THURSDAY: u8 = 16;
pub(crate) const K_FRIDAY: u8 = 32;
pub(crate) const K_SATURDAY: u8 = 64;
const K_PIVOT_DATE: &str = "2014-01-01";

// timedomain.h
const K_YMD: bool = false;
const K_NTH_DOW: bool = true;

/// Errors raised where the C++ code throws.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DateTimeError {
    /// `std::invalid_argument("Date string is invalid: " + date)`
    #[error("Date string is invalid: {0}")]
    InvalidDate(String),
    /// `std::runtime_error(zone + " can't be resolved to a non-deprecated time zone.")`
    #[error("{0} can't be resolved to a non-deprecated time zone.")]
    UnknownZone(String),
    /// `std::invalid_argument` thrown by `std::stoi` in `seconds_from_midnight`.
    #[error("stoi")]
    InvalidNumber(String),
}

/// A resolved IANA time zone (the target of any link), equivalent to `const date::time_zone*`.
#[derive(Debug)]
pub struct TimeZone {
    name: &'static str,
    tz: JiffTimeZone,
}

impl PartialEq for TimeZone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}
impl Eq for TimeZone {}

impl TimeZone {
    /// Canonical zone name, like `date::time_zone::name()`.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// UTC offset in seconds at a unix time.
    #[must_use]
    pub fn offset_at(&self, sys_seconds: i64) -> i32 {
        self.tz.to_offset(timestamp(sys_seconds)).seconds()
    }

    fn info_at(&self, sys_seconds: i64) -> (i32, String) {
        let info = self.tz.to_offset_info(timestamp(sys_seconds));
        (info.offset().seconds(), info.abbreviation().to_string())
    }

    /// Local seconds for a unix time (`make_zoned(tz, sys).get_local_time()`).
    #[must_use]
    pub fn to_local(&self, sys_seconds: i64) -> i64 {
        sys_seconds + i64::from(self.offset_at(sys_seconds))
    }

    /// Unix time for a local time with `date::choose::latest`: in a fold the later instant, in a gap
    /// the instant of the transition.
    #[must_use]
    pub fn to_sys_latest(&self, local_seconds: i64) -> i64 {
        let dt = jiff::tz::Offset::UTC.to_datetime(timestamp(local_seconds));
        match self.tz.to_ambiguous_timestamp(dt).offset() {
            AmbiguousOffset::Unambiguous { offset } => local_seconds - i64::from(offset.seconds()),
            AmbiguousOffset::Fold { after, .. } => local_seconds - i64::from(after.seconds()),
            AmbiguousOffset::Gap { before, after } => {
                // the gap spans [T + before, T + after) in local time, so T is the first
                // transition into `after` past local - after
                let lo = local_seconds - i64::from(after.seconds());
                let hi = local_seconds - i64::from(before.seconds());
                self.tz
                    .following(timestamp(lo))
                    .map(|t| t.timestamp().as_second())
                    .take_while(|&t| t <= hi)
                    .find(|&t| self.offset_at(t) == after.seconds())
                    .unwrap_or(hi)
            }
        }
    }

    /// `sys_info` range `[begin, end)` around a unix time with its offset.
    fn sys_info(&self, sys_seconds: i64) -> SysInfo {
        let ts = timestamp(sys_seconds);
        let begin = self
            .tz
            .preceding(timestamp(sys_seconds.saturating_add(1)))
            .next()
            .map_or(i64::MIN, |t| t.timestamp().as_second());
        let end = self
            .tz
            .following(ts)
            .next()
            .map_or(i64::MAX, |t| t.timestamp().as_second());
        SysInfo {
            begin,
            end,
            offset: self.tz.to_offset(ts).seconds(),
        }
    }
}

fn timestamp(seconds: i64) -> Timestamp {
    let clamped = seconds.clamp(Timestamp::MIN.as_second(), Timestamp::MAX.as_second());
    Timestamp::from_second(clamped).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The zone/link names of the bundled tzdata release.
#[must_use]
pub fn tzdata_zone_names() -> &'static [&'static str] {
    ZONES
}

fn resolve_link(name: &str) -> &str {
    let mut current = name;
    // tzdata links never chain, but resolving iteratively costs nothing
    for _ in 0..8 {
        match LINKS.binary_search_by(|(link, _)| (*link).cmp(current)) {
            Ok(i) => current = LINKS[i].1,
            Err(_) => break,
        }
    }
    current
}

/// Returns the zone names of the tzdata release missing from the static index map, formatted like
/// upstream's `check_tz_map`; empty if the map is complete.
#[must_use]
pub fn check_tz_map() -> String {
    let missing: Vec<&str> = ZONES
        .iter()
        .copied()
        .filter(|z| !TZ_NAME_TO_ID.iter().any(|(n, _)| n == z))
        .collect();
    if missing.is_empty() {
        String::new()
    } else {
        format!(
            "\nNew timezones to be manually resolved: \n{}",
            missing.join("\n")
        )
    }
}

/// The timezone database (`DateTime::tz_db_t`).
#[derive(Debug)]
pub struct TzDb {
    zones: HashMap<usize, usize>,
    store: Vec<TimeZone>,
}

impl TzDb {
    fn new() -> Result<Self, String> {
        let msg = check_tz_map();
        if !msg.is_empty() {
            return Err(format!("Update timezone map at datetime.rs: {msg}"));
        }
        let mut store: Vec<TimeZone> = Vec::new();
        let mut by_name: HashMap<&'static str, usize> = HashMap::new();
        let mut zones = HashMap::with_capacity(TZ_NAME_TO_ID.len());
        for &(name, index) in TZ_NAME_TO_ID {
            let target = resolve_link(name);
            let pos = if let Some(&pos) = by_name.get(target) {
                pos
            } else {
                let (canonical, data) = jiff_tzdb::get(target)
                    .ok_or_else(|| format!("{target} missing from the bundled tzdb"))?;
                let tz = JiffTimeZone::tzif(canonical, data).map_err(|e| e.to_string())?;
                let canonical = ZONES
                    .iter()
                    .copied()
                    .find(|z| *z == target)
                    .unwrap_or(canonical);
                store.push(TimeZone {
                    name: canonical,
                    tz,
                });
                by_name.insert(canonical, store.len() - 1);
                store.len() - 1
            };
            zones.insert(index, pos);
        }
        Ok(Self { zones, store })
    }

    /// Our hard-coded tz index of a zone name (`tz_db_t::to_index`).
    ///
    /// # Errors
    /// The name is not in the index map.
    pub fn to_index(&self, zone: &str) -> Result<usize, DateTimeError> {
        TZ_NAME_TO_ID
            .iter()
            .find(|(n, _)| *n == zone)
            .map(|(_, i)| *i)
            .ok_or_else(|| DateTimeError::UnknownZone(zone.to_string()))
    }

    /// The zone for a tz index, resolved through links (`tz_db_t::from_index`).
    #[must_use]
    pub fn from_index(&self, index: usize) -> Option<&TimeZone> {
        self.zones.get(&index).map(|&pos| &self.store[pos])
    }
}

/// The timezone database singleton (`DateTime::get_tz_db`).
///
/// # Panics
/// If the static index map misses a zone of the bundled tzdata (upstream throws from the static
/// initializer); `tests/datetime.rs` guards this.
pub fn get_tz_db() -> &'static TzDb {
    static DB: OnceLock<TzDb> = OnceLock::new();
    DB.get_or_init(|| TzDb::new().unwrap_or_else(|e| panic!("{e}")))
}

/// `dt_info_t`
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DtInfo {
    pub date_time: String,
    pub time_zone_offset: String,
    pub time_zone_name: String,
}

// ---------------------------------------------------------------------------------------------
// civil calendar helpers, following date.h exactly (including out-of-range inputs)

/// `year_month_day::to_days()` with date.h's unsigned arithmetic.
pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y - i32::from(m <= 2);
    let era = (if y >= 0 { y } else { y - 399 }) / 400;
    let yoe = (y - era * 400) as u32;
    let mp = if m > 2 {
        m.wrapping_sub(3)
    } else {
        m.wrapping_add(9)
    };
    let doy = (153u32.wrapping_mul(mp).wrapping_add(2) / 5).wrapping_add(d.wrapping_sub(1));
    let doe = (yoe * 365 + yoe / 4 - yoe / 100).wrapping_add(doy);
    i64::from(era) * 146_097 + i64::from(doe as i32) - 719_468
}

/// `year_month_day(sys_days)`
pub(crate) fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = i64::from(yoe) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((y + i64::from(m <= 2)) as i32, m, d)
}

/// `weekday(sys_days)` 0 = Sunday
pub(crate) fn weekday_from_days(z: i64) -> u32 {
    let u = z as i32 as u32;
    if z >= -4 {
        u.wrapping_add(4) % 7
    } else {
        u % 7
    }
}

fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

fn is_leap(y: i32) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

/// `(year_month(y, m) / last).day()`
fn last_day_of_month(y: i32, m: u32) -> u32 {
    const DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if (m != 2 || !is_leap(y)) && (1..=12).contains(&m) {
        DAYS[(m - 1) as usize]
    } else {
        29
    }
}

/// `date::weekday(unsigned)` constructor
fn weekday_new(wd: u32) -> u32 {
    if wd == 7 {
        0
    } else {
        wd & 0xff
    }
}

/// `weekday - weekday` in days
fn weekday_diff(x: u32, y: u32) -> i64 {
    let wdu = i64::from(x) - i64::from(y);
    let wk = (if wdu >= 0 { wdu } else { wdu - 6 }) / 7;
    wdu - wk * 7
}

/// `date::year_month_weekday(y, m, weekday_indexed(weekday(wd), index))`
#[derive(Clone, Copy)]
struct YearMonthWeekday {
    y: i32,
    m: u32,
    wd: u32,
    index: u32,
}

impl YearMonthWeekday {
    fn new(y: i32, m: u32, wd: u32, index: u32) -> Self {
        // weekday_indexed stores weekday and index in 4 bits each
        Self {
            y,
            m: m & 0xff,
            wd: weekday_new(weekday_new(wd) & 0xf),
            index: index & 0xf,
        }
    }

    fn ok(&self) -> bool {
        let y_ok = (-32767..=32767).contains(&self.y);
        if !y_ok || !(1..=12).contains(&self.m) || self.wd > 6 || self.index < 1 {
            return false;
        }
        if self.index <= 4 {
            return true;
        }
        let first = days_from_civil(self.y, self.m, 1);
        let d2 =
            weekday_diff(self.wd, weekday_from_days(first)) + i64::from((self.index - 1) * 7 + 1);
        (d2 as u32) <= last_day_of_month(self.y, self.m)
    }

    fn to_days(self) -> i64 {
        let d = days_from_civil(self.y, self.m, 1);
        d + weekday_diff(self.wd, weekday_from_days(d)) + (i64::from(self.index) - 1) * 7
    }
}

fn local_to_local_roundtrip(tz: &TimeZone, local: i64) -> i64 {
    tz.to_local(tz.to_sys_latest(local))
}

// ---------------------------------------------------------------------------------------------
// date::parse("%FT%R") / date::parse("%F")

struct Cursor<'a> {
    s: &'a [u8],
    pos: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }
    fn read_unsigned(&mut self, min: u32, max: u32) -> Option<i32> {
        let mut x: i32 = 0;
        let mut count = 0;
        while let Some(c) = self.peek() {
            if !c.is_ascii_digit() {
                break;
            }
            self.pos += 1;
            count += 1;
            x = 10 * x + i32::from(c - b'0');
            if count == max {
                break;
            }
        }
        (count >= min).then_some(x)
    }
    fn read_signed(&mut self, min: u32, max: u32) -> Option<i32> {
        let c = self.peek()?;
        if !(c.is_ascii_digit() || c == b'-' || c == b'+') {
            return None;
        }
        let mut max = max;
        if c == b'-' || c == b'+' {
            self.pos += 1;
            max -= 1;
        }
        let x = self.read_unsigned(min.max(1), max)?;
        Some(if c == b'-' { -x } else { x })
    }
    fn expect(&mut self, ch: u8) -> Option<()> {
        (self.peek()? == ch).then(|| self.pos += 1)
    }
}

#[allow(clippy::many_single_char_names)]
fn parse_local(date: &str, with_time: bool) -> Option<i64> {
    let mut c = Cursor {
        s: date.as_bytes(),
        pos: 0,
    };
    let y = c.read_signed(1, 4)?;
    c.expect(b'-')?;
    let m = c.read_unsigned(1, 2)?;
    c.expect(b'-')?;
    let d = c.read_unsigned(1, 2)?;
    let (mut h, mut mi) = (0, 0);
    if with_time {
        c.expect(b'T')?;
        h = c.read_unsigned(1, 2)?;
        c.expect(b':')?;
        mi = c.read_unsigned(1, 2)?;
    }
    let (m, d) = (m as u32, d as u32);
    if !(1..=12).contains(&m) || d < 1 || d > last_day_of_month(y, m) {
        return None;
    }
    if h >= 24 || mi >= 60 {
        return None;
    }
    Some(
        days_from_civil(y, m, d) * SECONDS_PER_DAY
            + i64::from(h) * SECONDS_PER_HOUR
            + i64::from(mi) * SECONDS_PER_MINUTE,
    )
}

/// Local seconds of a date in the format `2015-05-06T08:00` or `2015-05-06`
/// (`get_formatted_date(date, false)`): unparsable input yields the epoch.
#[must_use]
pub fn get_formatted_date(date: &str) -> i64 {
    try_get_formatted_date(date).unwrap_or(0)
}

/// `get_formatted_date(date, true)`
///
/// # Errors
/// The string is not a `%FT%R` or `%F` date.
pub fn try_get_formatted_date(date: &str) -> Result<i64, DateTimeError> {
    let parsed = if date.contains('T') {
        parse_local(date, true)
    } else if date.contains('-') {
        parse_local(date, false)
    } else {
        None
    };
    parsed.ok_or_else(|| DateTimeError::InvalidDate(date.to_string()))
}

/// `pivot_date_`: local seconds of `kPivotDate` at midnight.
#[must_use]
pub fn pivot_date() -> i64 {
    get_formatted_date(&format!("{K_PIVOT_DATE}T00:00"))
}

/// Unix time of a local time, `get_ldt(date, tz).get_sys_time()`; 0 without a zone.
#[must_use]
pub fn get_ldt(local_seconds: i64, time_zone: Option<&TimeZone>) -> i64 {
    time_zone.map_or(0, |tz| tz.to_sys_latest(local_seconds))
}

/// Number of days elapsed from the pivot date until the input local date.
#[must_use]
pub fn days_from_pivot_date(local_seconds: i64) -> u32 {
    let pivot = pivot_date();
    if local_seconds <= pivot {
        return 0;
    }
    floor_div(local_seconds - pivot, SECONDS_PER_DAY) as u32
}

/// `%FT%R` of local seconds.
pub(crate) fn format_date(local: i64) -> String {
    let days = floor_div(local, SECONDS_PER_DAY);
    let (y, m, d) = civil_from_days(days);
    let secs = local - days * SECONDS_PER_DAY;
    let year = if y < 0 {
        format!("-{:04}", -y)
    } else {
        format!("{y:04}")
    };
    format!(
        "{year}-{m:02}-{d:02}T{:02}:{:02}",
        secs / SECONDS_PER_HOUR,
        (secs / 60) % 60
    )
}

fn format_offset(offset: i32) -> String {
    let sign = if offset < 0 { '-' } else { '+' };
    let a = offset.unsigned_abs();
    format!("{sign}{:02}{:02}", a / 3600, (a / 60) % 60)
}

fn now_seconds() -> i64 {
    Timestamp::now().as_second()
}

/// Current local date and time in the zone, `%FT%R` (empty without a zone).
#[must_use]
pub fn iso_date_time(time_zone: Option<&TimeZone>) -> String {
    time_zone.map_or_else(String::new, |tz| format_date(tz.to_local(now_seconds())))
}

/// Unix time of a local `date_time` string in the zone (0 for empty input or no zone).
#[must_use]
pub fn seconds_since_epoch(date_time: &str, time_zone: Option<&TimeZone>) -> u64 {
    match time_zone {
        Some(tz) if !date_time.is_empty() => {
            get_ldt(get_formatted_date(date_time), Some(tz)) as u64
        }
        _ => 0,
    }
}

/// A cached `sys_info`: offset valid in `[begin, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysInfo {
    pub begin: i64,
    pub end: i64,
    pub offset: i32,
}

/// `tz_sys_info_cache_t`, keyed by canonical zone name.
pub type TzSysInfoCache = HashMap<&'static str, Vec<SysInfo>>;

fn from_cache(sys: i64, tz: &TimeZone, cache: &mut TzSysInfoCache) -> i32 {
    if let Some(infos) = cache.get(tz.name) {
        if let Some(info) = infos.iter().find(|i| i.begin <= sys && sys < i.end) {
            return info.offset;
        }
    }
    let info = tz.sys_info(sys);
    cache.entry(tz.name).or_default().push(info);
    info.offset
}

/// Offset difference in seconds `dest - origin` at a unix time (0 if either zone is missing or
/// they are the same).
#[must_use]
pub fn timezone_diff(
    seconds: u64,
    origin_tz: Option<&TimeZone>,
    dest_tz: Option<&TimeZone>,
    cache: Option<&mut TzSysInfoCache>,
) -> i32 {
    let (Some(origin), Some(dest)) = (origin_tz, dest_tz) else {
        return 0;
    };
    if origin == dest {
        return 0;
    }
    let sys = seconds as i64;
    let (o, d) = match cache {
        Some(cache) => {
            let o = from_cache(sys, origin, cache);
            (o, from_cache(sys, dest, cache))
        }
        None => (origin.offset_at(sys), dest.offset_at(sys)),
    };
    d - o
}

/// ISO date time of a unix time in the zone: `%FT%R%z` with a `:` in the offset, or `%FT%R`.
/// Empty for 0 seconds or no zone.
#[must_use]
pub fn seconds_to_date(seconds: u64, time_zone: Option<&TimeZone>, tz_format: bool) -> String {
    let Some(tz) = time_zone else {
        return String::new();
    };
    if seconds == 0 {
        return String::new();
    }
    let sys = seconds as i64;
    let offset = tz.offset_at(sys);
    let mut iso = format_date(sys + i64::from(offset));
    if tz_format {
        iso.push_str(&format_offset(offset));
        iso.insert(19, ':');
    }
    iso
}

/// Origin/destination variant of [`seconds_to_date`]; leaves the outputs untouched if a zone is
/// missing.
pub fn seconds_to_date_pair(
    origin_seconds: u64,
    dest_seconds: u64,
    origin_tz: Option<&TimeZone>,
    dest_tz: Option<&TimeZone>,
    iso_origin: &mut String,
    iso_dest: &mut String,
) {
    if origin_tz.is_none() || dest_tz.is_none() {
        return;
    }
    *iso_origin = seconds_to_date(origin_seconds, origin_tz, true);
    *iso_dest = seconds_to_date(dest_seconds, dest_tz, true);
}

/// UTC timestamp `2020-08-12T14:17:09Z`.
#[must_use]
pub fn seconds_to_date_utc(seconds: u64) -> String {
    let s = seconds as i64;
    let days = floor_div(s, SECONDS_PER_DAY);
    let rem = s - days * SECONDS_PER_DAY;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem / 60) % 60,
        rem % 60
    )
}

fn dow_mask(wd: u32) -> u8 {
    match wd {
        0 => K_SUNDAY,
        1 => K_MONDAY,
        2 => K_TUESDAY,
        3 => K_WEDNESDAY,
        4 => K_THURSDAY,
        5 => K_FRIDAY,
        6 => K_SATURDAY,
        _ => K_DOW_NONE,
    }
}

/// Day of week mask of a `2015-05-06T08:00` / `2015-05-06` date, `kDOWNone` before the pivot date.
#[must_use]
pub fn day_of_week_mask(date_time: &str) -> u32 {
    let date = get_formatted_date(date_time);
    if date < pivot_date() {
        return u32::from(K_DOW_NONE);
    }
    u32::from(dow_mask(weekday_from_days(floor_div(
        date,
        SECONDS_PER_DAY,
    ))))
}

/// Add seconds to a local date time and format as `%FT%R%z %Z` (with `:` in the offset); empty
/// before the pivot date.
#[must_use]
pub fn get_duration(date_time: &str, seconds: u32, time_zone: &TimeZone) -> String {
    let date = get_formatted_date(date_time);
    if date < pivot_date() {
        return String::new();
    }
    let sys = seconds_since_epoch(date_time, Some(time_zone)).wrapping_add(u64::from(seconds));
    let (offset, abbrev) = time_zone.info_at(sys as i64);
    let mut iso = format_date(sys as i64 + i64::from(offset));
    iso.push_str(&format_offset(offset));
    iso.push(' ');
    iso.push_str(&abbrev);
    iso.insert(19, ':');
    iso
}

/// Whether a conditional restriction (decoded `TimeDomain` fields) is active at a unix time in the
/// zone. See `DateTime::is_conditional_active`.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools
)]
#[must_use]
pub fn is_conditional_active(
    type_: bool,
    begin_hrs: u8,
    begin_mins: u8,
    end_hrs: u8,
    end_mins: u8,
    dow: u8,
    begin_week: u8,
    begin_month: u8,
    begin_day_dow: u8,
    end_week: u8,
    end_month: u8,
    end_day_dow: u8,
    current_time: u64,
    time_zone: Option<&TimeZone>,
) -> bool {
    let Some(tz) = time_zone else {
        return false;
    };

    let mut dow_in_range = true;
    let mut dt_in_range;

    // minutes of the day
    let mut b_td: i64 = 0;
    let mut e_td: i64 = 23 * 60 + 59;

    let local = tz.to_local(current_time as i64);
    let date = floor_div(local, SECONDS_PER_DAY);
    let (dy, dm, dd) = civil_from_days(date);
    let since_midnight = local - date * SECONDS_PER_DAY;
    let td = since_midnight / 3600 * 60 + (since_midnight / 60) % 60;

    let (mut b_year, mut e_year): (u32, u32);
    let begin_date: (i32, u32, u32);
    let end_date: (i32, u32, u32);

    if dow != 0 {
        let local_dow = dow_mask(weekday_from_days(date));
        dow_in_range = (dow & local_dow) != 0;
    }

    let mut b_month = begin_month;
    let mut e_month = end_month;
    let mut b_day_dow = begin_day_dow;
    let mut e_day_dow = end_day_dow;
    let mut b_week = begin_week;
    let mut e_week = end_week;

    if type_ == K_NTH_DOW && begin_week != 0 && begin_day_dow == 0 && begin_month == 0 {
        b_month = dm as u8;
    }
    if type_ == K_NTH_DOW && end_week != 0 && end_day_dow == 0 && end_month == 0 {
        e_month = dm as u8;
    }

    if type_ == K_NTH_DOW
        && begin_week != 0
        && begin_day_dow == 0
        && begin_month == 0
        && end_week == 0
        && end_day_dow == 0
        && end_month == 0
    {
        e_month = b_month;
        b_day_dow = dow;
        e_day_dow = dow;
        e_week = b_week;
    } else if type_ == K_YMD && (b_month != 0 && e_month != 0) && (b_day_dow == 0 && e_day_dow == 0)
    {
        b_day_dow = 1;
        e_day_dow = last_day_of_month(dy, u32::from(e_month)) as u8;
    }

    let mut edge_case = false;
    if type_ == K_YMD
        && (b_month != 0 && e_month != 0)
        && (b_day_dow == 0 && e_day_dow == 0 && b_week == 0 && e_week == 0)
        && b_month == e_month
    {
        dt_in_range = u32::from(b_month) <= dm && dm <= u32::from(e_month);
        if begin_hrs != 0 || begin_mins != 0 || end_hrs != 0 || end_mins != 0 {
            b_td = i64::from(begin_hrs) * 60 + i64::from(begin_mins);
            e_td = i64::from(end_hrs) * 60 + i64::from(end_mins);
        }
        dt_in_range = dt_in_range && (b_td <= td && td <= e_td);
        return dow_in_range && dt_in_range;
    } else if type_ == K_YMD && b_month != 0 && b_day_dow != 0 {
        e_year = dy as u32;
        b_year = dy as u32;
        if b_month == e_month {
            if b_day_dow > e_day_dow {
                edge_case = true;
            }
        } else if b_month > e_month {
            if u32::from(b_month) > dm {
                b_year = (dy - 1) as u32;
            } else {
                e_year = (dy + 1) as u32;
            }
        }
        begin_date = (b_year as i32, u32::from(b_month), u32::from(b_day_dow));
        end_date = (e_year as i32, u32::from(e_month), u32::from(e_day_dow));
    } else if type_ == K_NTH_DOW && b_month != 0 && b_day_dow != 0 && e_month != 0 && e_day_dow != 0
    {
        e_year = dy as u32;
        b_year = dy as u32;
        if b_month == e_month {
            if b_day_dow > e_day_dow {
                edge_case = true;
            }
        } else if b_month > e_month {
            if u32::from(b_month) > dm {
                b_year = (dy - 1) as u32;
            } else {
                e_year = (dy + 1) as u32;
            }
        }

        if b_week != 0 && b_week <= 5 {
            let wd = u32::from(b_day_dow.wrapping_sub(1));
            let mut ymwd =
                YearMonthWeekday::new(b_year as i32, u32::from(b_month), wd, u32::from(b_week));
            if b_week == 5 && !ymwd.ok() {
                b_week -= 1;
                ymwd =
                    YearMonthWeekday::new(b_year as i32, u32::from(b_month), wd, u32::from(b_week));
            }
            begin_date = civil_from_days(ymwd.to_days());
        } else {
            begin_date = (b_year as i32, u32::from(b_month), u32::from(b_day_dow));
        }

        if e_week != 0 && e_week <= 5 {
            let wd = u32::from(e_day_dow.wrapping_sub(1));
            let ymwd =
                YearMonthWeekday::new(e_year as i32, u32::from(e_month), wd, u32::from(e_week));
            // upstream decrements e_week here but never uses the recomputed value
            end_date = civil_from_days(ymwd.to_days());
        } else {
            end_date = (e_year as i32, u32::from(e_month), u32::from(e_day_dow));
        }
    } else {
        dt_in_range = true;
        if begin_hrs != 0 || begin_mins != 0 || end_hrs != 0 || end_mins != 0 {
            b_td = i64::from(begin_hrs) * 60 + i64::from(begin_mins);
            e_td = i64::from(end_hrs) * 60 + i64::from(end_mins);
            dt_in_range = if begin_hrs > end_hrs {
                !(e_td <= td && td <= b_td)
            } else {
                b_td <= td && td <= e_td
            };
        }
        return dow_in_range && dt_in_range;
    }

    if begin_hrs != 0 || begin_mins != 0 || end_hrs != 0 || end_mins != 0 {
        b_td = i64::from(begin_hrs) * 60 + i64::from(begin_mins);
        e_td = i64::from(end_hrs) * 60 + i64::from(end_mins);
    }

    let local_midnight = |(y, m, d): (i32, u32, u32)| {
        local_to_local_roundtrip(tz, days_from_civil(y, m, d) * SECONDS_PER_DAY)
    };
    let b_local = local_midnight(begin_date);
    let local_dt = local_midnight((dy, dm, dd));
    let e_local = local_midnight(end_date);

    if edge_case {
        let new_e_local = local_midnight((b_year as i32, 12, 31));
        let new_b_local = local_midnight((b_year as i32, 1, 1));
        dt_in_range = (b_local <= local_dt && local_dt <= new_e_local)
            || (new_b_local <= local_dt && local_dt <= e_local);
    } else {
        dt_in_range = b_local <= local_dt && local_dt <= e_local;
    }

    let time_in_range = if begin_hrs > end_hrs {
        !(e_td <= td && td <= b_td)
    } else {
        b_td <= td && td <= e_td
    };

    dt_in_range = dt_in_range && time_in_range;
    let _ = (b_week, e_week);
    dow_in_range && dt_in_range
}

/// Second of the week (Sunday 00:00 based) in local time for a unix time.
#[must_use]
pub fn second_of_week(epoch_time: u32, time_zone: &TimeZone) -> u32 {
    let local = time_zone.to_local(i64::from(epoch_time));
    let days = floor_div(local, SECONDS_PER_DAY);
    let day = weekday_from_days(days);
    let since_midnight = local - days * SECONDS_PER_DAY;
    (i64::from(day) * SECONDS_PER_DAY + since_midnight) as u32
}

/// Offset a local date time by `offset` seconds, translating from `in_tz` to `out_tz`.
#[must_use]
pub fn offset_date(in_dt: &str, in_tz: u32, out_tz: u32, offset: f32) -> DtInfo {
    if in_dt.is_empty() {
        return DtInfo::default();
    }
    let db = get_tz_db();
    let iepoch = seconds_since_epoch(in_dt, db.from_index(in_tz as usize));
    let oepoch = (iepoch as f64 + f64::from(offset + 0.5f32)) as u64;
    let tz = db.from_index(out_tz as usize);
    let dt = seconds_to_date(oepoch, tz, true);
    match tz {
        Some(tz) if !dt.is_empty() => DtInfo {
            date_time: dt[..16].to_string(),
            time_zone_offset: dt[16..].to_string(),
            time_zone_name: tz.name().to_string(),
        },
        _ => DtInfo::default(),
    }
}

/// `std::tm`-like fields of an ISO `YYYY-mm-ddTHH:MM` string.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tm {
    /// years since 1900
    pub tm_year: i32,
    /// 0-11
    pub tm_mon: i32,
    pub tm_mday: i32,
    pub tm_hour: i32,
    pub tm_min: i32,
}

fn two_digits(b: &[u8]) -> Option<i32> {
    (b.len() == 2 && b.iter().all(u8::is_ascii_digit))
        .then(|| i32::from(b[0] - b'0') * 10 + i32::from(b[1] - b'0'))
}

/// `iso_to_tm`: all zero if the string is not a valid `YYYY-mm-ddTHH:MM`.
#[must_use]
pub fn iso_to_tm(iso: &str) -> Tm {
    let b = iso.as_bytes();
    if b.len() != 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' {
        return Tm::default();
    }
    let year = &b[0..4];
    if !year.iter().all(u8::is_ascii_digit) {
        return Tm::default();
    }
    let y = year
        .iter()
        .fold(0i32, |acc, c| acc * 10 + i32::from(c - b'0'));
    let fields = (
        two_digits(&b[5..7]),
        two_digits(&b[8..10]),
        two_digits(&b[11..13]),
        two_digits(&b[14..16]),
    );
    let (Some(mon), Some(mday), Some(hour), Some(min)) = fields else {
        return Tm::default();
    };
    if !(1..=12).contains(&mon) || !(1..=31).contains(&mday) || hour > 23 || min > 59 {
        return Tm::default();
    }
    Tm {
        tm_year: y - 1900,
        tm_mon: mon - 1,
        tm_mday: mday,
        tm_hour: hour,
        tm_min: min,
    }
}

/// Whether a string is a valid `%Y-%m-%dT%H:%M`.
#[must_use]
pub fn is_iso_valid(date_time: &str) -> bool {
    iso_to_tm(date_time).tm_year > 0
}

/// Day of the week (0 = Sunday) of a `YYYY-mm-ddTHH:MM` string, normalized like `mktime`.
#[must_use]
pub fn day_of_week(dt: &str) -> u32 {
    let t = iso_to_tm(dt);
    let y = t.tm_year + 1900;
    let days = days_from_civil(y, (t.tm_mon + 1) as u32, 1) + i64::from(t.tm_mday) - 1;
    weekday_from_days(days)
}

/// `std::stoi`: leading whitespace, optional sign, digits; ignores trailing characters.
#[allow(clippy::many_single_char_names)]
fn stoi(s: &str) -> Result<i32, DateTimeError> {
    let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let b = t.as_bytes();
    let mut i = 0;
    let neg = match b.first() {
        Some(b'-') => {
            i = 1;
            true
        }
        Some(b'+') => {
            i = 1;
            false
        }
        _ => false,
    };
    let start = i;
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v * 10 + i64::from(b[i] - b'0');
        if v > i64::from(i32::MAX) + 1 {
            return Err(DateTimeError::InvalidNumber(s.to_string()));
        }
        i += 1;
    }
    if i == start {
        return Err(DateTimeError::InvalidNumber(s.to_string()));
    }
    let v = if neg { -v } else { v };
    i32::try_from(v).map_err(|_| DateTimeError::InvalidNumber(s.to_string()))
}

/// Seconds from midnight of `HH:MM:SS`, `HH:MM` or `YYYY-MM-DDTHH:MM`; hours may exceed 24 (GTFS).
///
/// # Errors
/// A component is not a number (upstream: `std::stoi` throws).
pub fn seconds_from_midnight(date_time: &str) -> Result<u32, DateTimeError> {
    let s = date_time
        .find('T')
        .map_or(date_time, |i| &date_time[i + 1..]);
    let mut secs: i32 = 0;
    let mut multiplier: i32 = SECONDS_PER_HOUR as i32;
    let mut items: Vec<&str> = s.split(':').collect();
    // std::getline does not produce a trailing empty item
    if items.last() == Some(&"") {
        items.pop();
    }
    for item in items {
        secs = secs.wrapping_add(stoi(item)?.wrapping_mul(multiplier));
        multiplier = if multiplier == SECONDS_PER_HOUR as i32 {
            SECONDS_PER_MINUTE as i32
        } else {
            1
        };
    }
    Ok(secs as u32)
}

/// Seconds of the week normalized into `[0, kSecondsPerWeek]`.
#[must_use]
pub fn normalize_seconds_of_week(secs: i32) -> i32 {
    let week = SECONDS_PER_WEEK as i32;
    if secs < 0 {
        secs + week
    } else if secs > week {
        secs - week
    } else {
        secs
    }
}
