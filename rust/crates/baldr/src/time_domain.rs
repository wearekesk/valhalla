//! The 64-bit `TimeDomain` layout of `valhalla/baldr/timedomain.h` (stored in access
//! restriction values and conditional speed limits), and the conditional-time evaluation
//! interface used by costing.

use crate::bitfield;

pub const K_YMD: u32 = 0;
pub const K_NTH_DOW: u32 = 1;
pub const K_MAX_DATE_RANGE_WEEK: u32 = 5;
pub const K_MAX_DATE_RANGE_DOW_MASK: u32 = 127;
pub const K_MAX_DATE_RANGE_HRS: u32 = 23;
pub const K_MAX_DATE_RANGE_MINS: u32 = 59;
pub const K_MAX_DATE_RANGE_MONTH: u32 = 12;
pub const K_MAX_DATE_RANGE_DAY: u32 = 31;
pub const K_MAX_DATE_RANGE_DOW: u32 = 7;

/// A conditional time range (`TimeDomain::DateRange`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TimeDomain {
    value: u64,
}

bitfield! { TimeDomain {
    value: u64 {
        pub dt_type -> u8, set_dt_type: 1,
        pub dow -> u8, set_dow: 7,
        pub begin_hrs -> u8, set_begin_hrs: 5,
        pub begin_mins -> u8, set_begin_mins: 6,
        pub begin_month -> u8, set_begin_month: 4,
        pub begin_day_dow -> u8, set_begin_day_dow: 5,
        pub begin_week -> u8, set_begin_week: 3,
        pub end_hrs -> u8, set_end_hrs: 5,
        pub end_mins -> u8, set_end_mins: 6,
        pub end_month -> u8, set_end_month: 4,
        pub end_day_dow -> u8, set_end_day_dow: 5,
        pub end_week -> u8, set_end_week: 3,
        spare -> u64, set_spare: 10,
    }
}}

impl TimeDomain {
    #[must_use]
    pub const fn from_value(value: u64) -> Self {
        Self { value }
    }

    #[must_use]
    pub const fn td_value(&self) -> u64 {
        self.value
    }

    /// The parameters `DateTime::is_conditional_active` takes.
    #[must_use]
    pub fn conditional(&self) -> ConditionalTime {
        ConditionalTime {
            dt_type: self.dt_type() != 0,
            begin_hrs: self.begin_hrs(),
            begin_mins: self.begin_mins(),
            end_hrs: self.end_hrs(),
            end_mins: self.end_mins(),
            dow: self.dow(),
            begin_week: self.begin_week(),
            begin_month: self.begin_month(),
            begin_day_dow: self.begin_day_dow(),
            end_week: self.end_week(),
            end_month: self.end_month(),
            end_day_dow: self.end_day_dow(),
        }
    }
}

/// Arguments of `DateTime::is_conditional_active` other than the time and timezone.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct ConditionalTime {
    /// false: begin/end day is a day of month (YMD); true: nth day of week.
    pub dt_type: bool,
    pub begin_hrs: u8,
    pub begin_mins: u8,
    pub end_hrs: u8,
    pub end_mins: u8,
    pub dow: u8,
    pub begin_week: u8,
    pub begin_month: u8,
    pub begin_day_dow: u8,
    pub end_week: u8,
    pub end_month: u8,
    pub end_day_dow: u8,
}

/// Evaluates whether a conditional time range is active at a moment in a timezone
/// (`DateTime::is_conditional_active` with the timezone looked up by index). Implemented on top
/// of the timezone database; tests can supply fixed answers.
pub trait ConditionalEvaluator: Send + Sync {
    /// `current_time` is seconds since the epoch, `tz_index` an index into the timezone database.
    fn is_conditional_active(&self, condition: &ConditionalTime, current_time: u64, tz_index: u32) -> bool;
}
