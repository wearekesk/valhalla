//! The data part of `valhalla/baldr/time_info.h`. Construction from a date string and the
//! timezone-aware `forward`/`reverse` steps need the timezone database and are ported with it.

use crate::graphconstants::K_INVALID_SECONDS_OF_WEEK;

pub const K_SECONDS_PER_DAY: u32 = 86_400;

/// Time context of a time-dependent search at some point of the expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeInfo {
    pub valid: bool,
    /// 9 bits in C++.
    pub timezone_index: u32,
    /// 54 bits in C++.
    pub unix_time: u64,
    /// 20 bits in C++.
    pub second_of_week: u32,
    /// 43 bits in C++.
    pub seconds_from_now: u64,
    pub negative_seconds_from_now: bool,
}

impl Default for TimeInfo {
    fn default() -> Self {
        Self::invalid()
    }
}

impl TimeInfo {
    #[must_use]
    pub const fn invalid() -> Self {
        Self {
            valid: false,
            timezone_index: 0,
            unix_time: 0,
            second_of_week: K_INVALID_SECONDS_OF_WEEK as u32,
            seconds_from_now: 0,
            negative_seconds_from_now: false,
        }
    }

    #[must_use]
    pub const fn day_seconds(&self) -> u32 {
        self.second_of_week % K_SECONDS_PER_DAY
    }
}
