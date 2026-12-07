// Time tracking information for time-dependent routing.
//
// Ported from `valhalla/baldr/time_info.h`.
// Stores timezone offsets and daylight saving time information for a given
// wall-clock time, used during time-dependent graph traversal.

/// Timezone and DST information for a specific point in time.
#[derive(Clone, Copy, Debug, Default)]
pub struct TimeInfo {
    /// Timezone offset in seconds from UTC.
    pub tz_offset: i32,
    /// Daylight saving time offset in seconds.
    pub dst_offset: i32,
    /// System time corresponding to the wall-clock time.
    pub sys_time: u32,
    /// Wall-clock time in seconds since midnight.
    pub wall_time: u32,
    /// Day of week (0 = Sunday).
    pub dow: u32,
    /// Day of year.
    pub doy: u32,
    /// Month (1-12).
    pub month: u32,
    /// Day of month (1-31).
    pub day: u32,
    /// Hour (0-23).
    pub hour: u32,
    /// Minute (0-59).
    pub minute: u32,
    /// Second (0-59).
    pub second: u32,
}

impl TimeInfo {
    /// Invalid TimeInfo used when timezone info is not available.
    pub const fn invalid() -> Self {
        Self {
            tz_offset: 0,
            dst_offset: 0,
            sys_time: 0,
            wall_time: 0,
            dow: 0,
            doy: 0,
            month: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
        }
    }

    /// Check if this TimeInfo is valid (has valid timezone info).
    pub fn is_valid(&self) -> bool {
        self.tz_offset != 0 || self.dst_offset != 0
    }
}

/// DateTime utility functions.
pub mod datetime {
    /// Cache for timezone system info lookups.
    #[derive(Clone, Debug, Default)]
    pub struct SysInfoCache {
        entries: Vec<super::TimeInfo>,
    }

    impl SysInfoCache {
        pub fn new() -> Self {
            Self {
                entries: Vec::new(),
            }
        }

        pub fn clear(&mut self) {
            self.entries.clear();
        }
    }
}

pub use datetime::SysInfoCache;
