//! Port of `valhalla/baldr/time_info.h` (including d1a1876: seconds-from-now is computed between
//! local times, never through the UTC clock).
//!
//! The C++ struct carries a raw pointer to the tz offset cache; here the cache is passed to
//! [`TimeInfo::forward`]/[`TimeInfo::reverse`] explicitly. The bitfield widths are kept: values are
//! truncated on construction exactly like the C++ bitfield assignments.

use crate::datetime::{self as dt, TzSysInfoCache};

const SECONDS_PER_DAY: u32 = 86400;
const SECONDS_PER_WEEK: i32 = 604_800;

/// `kInvalidSecondsOfWeek`
pub use crate::graphconstants::K_INVALID_SECONDS_OF_WEEK;

const TZ_BITS: u64 = (1 << 9) - 1;
const UNIX_TIME_BITS: u64 = (1 << 54) - 1;
const SOW_BITS: u64 = (1 << 20) - 1;
const SFN_BITS: u64 = (1 << 43) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeInfo {
    /// whether or not the provided location had valid time information
    pub valid: bool,
    /// index into the timezone database (9 bits)
    pub timezone_index: u64,
    /// unix time of this timeinfo, progresses forward/reverse (54 bits)
    pub unix_time: u64,
    /// second of the week used for historical traffic (20 bits)
    pub second_of_week: u64,
    /// distance in seconds from now (43 bits)
    pub seconds_from_now: u64,
    /// sign of `seconds_from_now`
    pub negative_seconds_from_now: bool,
}

impl Default for TimeInfo {
    fn default() -> Self {
        Self::invalid()
    }
}

fn etc_utc_index() -> i32 {
    dt::get_tz_db().to_index("Etc/UTC").map_or(0, |i| i as i32)
}

impl TimeInfo {
    /// Aggregate initialization `TimeInfo{valid, tz, unix_time, sow, sfn, negative}` with bitfield truncation.
    #[must_use]
    pub const fn new(valid: bool, tz: u64, unix: u64, sow: u64, sfn: u64, neg: bool) -> Self {
        Self {
            valid,
            timezone_index: tz & TZ_BITS,
            unix_time: unix & UNIX_TIME_BITS,
            second_of_week: sow & SOW_BITS,
            seconds_from_now: sfn & SFN_BITS,
            negative_seconds_from_now: neg,
        }
    }

    #[must_use]
    pub const fn invalid() -> Self {
        Self::new(false, 0, 0, K_INVALID_SECONDS_OF_WEEK, 0, false)
    }

    /// Initialize from the timezones of a location's correlated edges (the end node timezone of
    /// each candidate, in candidate order): the first non-zero one wins. This is the part of
    /// `TimeInfo::make(Location&, GraphReader&, ...)` that does not touch the graph.
    pub fn make_from_candidates<I: IntoIterator<Item = i32>>(
        date_time: &mut String,
        candidate_timezones: I,
        default_timezone_index: Option<i32>,
    ) -> Self {
        if date_time.is_empty() {
            return Self::invalid();
        }
        let tz = candidate_timezones
            .into_iter()
            .find(|&tz| tz != 0)
            .unwrap_or(0);
        Self::make(date_time, tz, default_timezone_index)
    }

    /// `TimeInfo::make(date_time, timezone_index, tz_cache, default_timezone_index)`.
    /// `date_time == "current"` is replaced by the current local time (minute resolution).
    pub fn make(
        date_time: &mut String,
        timezone_index: i32,
        default_timezone_index: Option<i32>,
    ) -> Self {
        Self::make_at(
            date_time,
            timezone_index,
            default_timezone_index,
            jiff::Timestamp::now().as_second(),
        )
    }

    /// [`TimeInfo::make`] with an explicit "now" (unix seconds).
    #[must_use]
    pub fn make_at(
        date_time: &mut String,
        timezone_index: i32,
        default_timezone_index: Option<i32>,
        now_unix: i64,
    ) -> Self {
        if date_time.is_empty() {
            return Self::invalid();
        }
        let db = dt::get_tz_db();
        let mut timezone_index = timezone_index;
        if timezone_index == 0 {
            let mut default_index = default_timezone_index.unwrap_or_else(etc_utc_index);
            if usize::try_from(default_index)
                .ok()
                .and_then(|i| db.from_index(i))
                .is_none()
            {
                default_index = etc_utc_index();
            }
            tracing::warn!("No timezone for location using default");
            timezone_index = default_index;
        }
        let Some(tz) = usize::try_from(timezone_index)
            .ok()
            .and_then(|i| db.from_index(i))
        else {
            // upstream dereferences a null zone here
            return Self::invalid();
        };

        // now at minute resolution, as local time in the zone
        let now_sys = now_unix.div_euclid(60) * 60;
        let now_local = tz.to_local(now_sys);
        if date_time == "current" {
            *date_time = dt::format_date(now_local);
        }

        let Ok(parsed) = dt::try_get_formatted_date(date_time) else {
            tracing::error!(
                "{}",
                format!("Could not parse provided date_time: {date_time}")
            );
            return Self::invalid();
        };
        let then_sys = tz.to_sys_latest(parsed);
        let then_local = tz.to_local(then_sys);
        let then_unix_time = then_sys as u64;

        let second_of_week = dt::second_of_week(then_unix_time as u32, tz);
        let seconds_from_now = then_local - now_local;

        Self::new(
            true,
            timezone_index as u64,
            then_unix_time,
            u64::from(second_of_week),
            seconds_from_now.unsigned_abs(),
            seconds_from_now < 0,
        )
    }

    fn wrap_week(sw: i32) -> i32 {
        if sw < 0 {
            sw + SECONDS_PER_WEEK
        } else if sw > SECONDS_PER_WEEK {
            sw - SECONDS_PER_WEEK
        } else {
            sw
        }
    }

    fn tz_diff(&self, lt: u64, next_tz_index: i32, cache: Option<&mut TzSysInfoCache>) -> i32 {
        let db = dt::get_tz_db();
        dt::timezone_diff(
            lt,
            db.from_index(self.timezone_index as usize),
            db.from_index(next_tz_index as usize),
            cache,
        )
    }

    /// Offset the time info forward by `seconds_offset` into the timezone `next_tz_index`.
    #[must_use]
    pub fn forward(
        &self,
        seconds_offset: f32,
        next_tz_index: i32,
        cache: Option<&mut TzSysInfoCache>,
    ) -> Self {
        if !self.valid {
            return *self;
        }
        let lt = self.unix_time.wrapping_add(seconds_offset as u64);
        let mut sw = (self.second_of_week as f32 + seconds_offset) as i32;
        if next_tz_index as u64 != self.timezone_index {
            sw += self.tz_diff(lt, next_tz_index, cache);
        }
        let sw = Self::wrap_week(sw);
        let sign = i64::from(self.negative_seconds_from_now) * -2 + 1;
        let sfn = (self.seconds_from_now as i64) * sign + seconds_offset as i64;
        Self::new(
            self.valid,
            next_tz_index as u64,
            lt,
            u64::from(sw as u32),
            sfn.unsigned_abs(),
            sfn < 0,
        )
    }

    /// Offset the time info backward by `seconds_offset` into the timezone `next_tz_index`.
    #[must_use]
    pub fn reverse(
        &self,
        seconds_offset: f32,
        next_tz_index: i32,
        cache: Option<&mut TzSysInfoCache>,
    ) -> Self {
        if !self.valid {
            return *self;
        }
        let lt = self.unix_time.wrapping_sub(seconds_offset as u64);
        let mut sw = (self.second_of_week as i32).wrapping_sub(seconds_offset as i32);
        if next_tz_index as u64 != self.timezone_index {
            sw += self.tz_diff(lt, next_tz_index, cache);
        }
        let sw = Self::wrap_week(sw);
        let sign = i64::from(self.negative_seconds_from_now) * -2 + 1;
        let sfn = (self.seconds_from_now as i64) * sign - seconds_offset as i64;
        Self::new(
            self.valid,
            next_tz_index as u64,
            lt,
            u64::from(sw as u32),
            sfn.unsigned_abs(),
            sfn < 0,
        )
    }

    /// Local time as `%FT%R`.
    #[must_use]
    pub fn date_time(&self) -> String {
        dt::seconds_to_date(
            self.unix_time,
            dt::get_tz_db().from_index(self.timezone_index as usize),
            false,
        )
    }

    #[must_use]
    pub fn day_seconds(&self) -> u32 {
        (self.second_of_week as u32) % SECONDS_PER_DAY
    }
}

impl std::fmt::Display for TimeInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{{valid: {}, timezone_index: {}, unix_time: {}, second_of_week: {}, seconds_from_now: {}, \
             negative_seconds_from_now: {}}}",
            u8::from(self.valid),
            self.timezone_index,
            self.unix_time,
            self.second_of_week,
            self.seconds_from_now,
            u8::from(self.negative_seconds_from_now)
        )
    }
}
