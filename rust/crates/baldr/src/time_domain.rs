//! Port of `valhalla/baldr/timedomain.h` / `src/baldr/timedomain.cc`: the 64-bit date/time range
//! stored in access restriction values and conditional speed limits, plus the conditional-time
//! evaluation interface used by costing.

use std::fmt::Write as _;

use crate::bitfield;
use crate::datetime::{self, TimeZone};

pub const K_YMD: u32 = 0;
pub const K_NTH_DOW: u32 = 1;
pub const K_MAX_DATE_RANGE_WEEK: u32 = 5;
pub const K_MAX_DATE_RANGE_DOW_MASK: u32 = 127;
pub const K_MAX_DATE_RANGE_HRS: u32 = 23;
pub const K_MAX_DATE_RANGE_MINS: u32 = 59;
pub const K_MAX_DATE_RANGE_MONTH: u32 = 12;
pub const K_MAX_DATE_RANGE_DAY: u32 = 31;
pub const K_MAX_DATE_RANGE_DOW: u32 = 7;

/// A setter got a value out of range; the message matches upstream's `std::runtime_error`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct TimeDomainError(pub &'static str);

/// A conditional time range (`TimeDomain`, the `DateRange` union member).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TimeDomain {
    value: u64,
}

bitfield! { TimeDomain {
    value: u64 {
        pub type_ -> u8, set_type_bits: 1,
        pub dow -> u8, set_dow_bits: 7,
        pub begin_hrs -> u8, set_begin_hrs_bits: 5,
        pub begin_mins -> u8, set_begin_mins_bits: 6,
        pub begin_month -> u8, set_begin_month_bits: 4,
        pub begin_day_dow -> u8, set_begin_day_dow_bits: 5,
        pub begin_week -> u8, set_begin_week_bits: 3,
        pub end_hrs -> u8, set_end_hrs_bits: 5,
        pub end_mins -> u8, set_end_mins_bits: 6,
        pub end_month -> u8, set_end_month_bits: 4,
        pub end_day_dow -> u8, set_end_day_dow_bits: 5,
        pub end_week -> u8, set_end_week_bits: 3,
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

    pub fn set_type(&mut self, type_: bool) {
        self.set_type_bits(u8::from(type_));
    }

    /// # Errors
    /// `dow > kMaxDateRangeDowMask`
    pub fn set_dow(&mut self, dow: u8) -> Result<(), TimeDomainError> {
        if u32::from(dow) > K_MAX_DATE_RANGE_DOW_MASK {
            return Err(TimeDomainError("Exceeding max dow value. Skipping"));
        }
        self.set_dow_bits(dow);
        Ok(())
    }

    /// # Errors
    /// Hours above 23 (24 maps to 0).
    pub fn set_begin_hrs(&mut self, begin_hrs: u8) -> Result<(), TimeDomainError> {
        if begin_hrs == 24 {
            self.set_begin_hrs_bits(0);
        } else if u32::from(begin_hrs) > K_MAX_DATE_RANGE_HRS {
            return Err(TimeDomainError("Exceeding max begin hrs value. Skipping"));
        } else {
            self.set_begin_hrs_bits(begin_hrs);
        }
        Ok(())
    }

    /// # Errors
    /// Minutes above 59 (60 maps to 0).
    pub fn set_begin_mins(&mut self, begin_mins: u8) -> Result<(), TimeDomainError> {
        if begin_mins == 60 {
            self.set_begin_mins_bits(0);
        } else if u32::from(begin_mins) > K_MAX_DATE_RANGE_MINS {
            return Err(TimeDomainError("Exceeding max begin mins value. Skipping"));
        } else {
            self.set_begin_mins_bits(begin_mins);
        }
        Ok(())
    }

    /// # Errors
    /// Month above 12.
    pub fn set_begin_month(&mut self, begin_month: u8) -> Result<(), TimeDomainError> {
        if u32::from(begin_month) > K_MAX_DATE_RANGE_MONTH {
            return Err(TimeDomainError("Exceeding max begin month value. Skipping"));
        }
        self.set_begin_month_bits(begin_month);
        Ok(())
    }

    /// # Errors
    /// Day above 31 (kYMD) or weekday above 7 (kNthDow).
    pub fn set_begin_day_dow(&mut self, begin_day_dow: u8) -> Result<(), TimeDomainError> {
        let t = u32::from(self.type_());
        if t == K_YMD && u32::from(begin_day_dow) > K_MAX_DATE_RANGE_DAY {
            return Err(TimeDomainError("Exceeding max begin day value. Skipping"));
        } else if t == K_NTH_DOW && u32::from(begin_day_dow) > K_MAX_DATE_RANGE_DOW {
            return Err(TimeDomainError("Exceeding max begin dow value. Skipping"));
        }
        self.set_begin_day_dow_bits(begin_day_dow);
        Ok(())
    }

    /// # Errors
    /// Week above 5.
    pub fn set_begin_week(&mut self, begin_week: u8) -> Result<(), TimeDomainError> {
        if u32::from(begin_week) > K_MAX_DATE_RANGE_WEEK {
            return Err(TimeDomainError("Exceeding max begin week value. Skipping"));
        }
        self.set_begin_week_bits(begin_week);
        Ok(())
    }

    /// # Errors
    /// Hours above 23 (24 maps to 0).
    pub fn set_end_hrs(&mut self, end_hrs: u8) -> Result<(), TimeDomainError> {
        if end_hrs == 24 {
            self.set_end_hrs_bits(0);
        } else if u32::from(end_hrs) > K_MAX_DATE_RANGE_HRS {
            return Err(TimeDomainError("Exceeding max end hrs value. Skipping"));
        } else {
            self.set_end_hrs_bits(end_hrs);
        }
        Ok(())
    }

    /// # Errors
    /// Minutes above 59 (60 maps to 0).
    pub fn set_end_mins(&mut self, end_mins: u8) -> Result<(), TimeDomainError> {
        if end_mins == 60 {
            self.set_end_mins_bits(0);
        } else if u32::from(end_mins) > K_MAX_DATE_RANGE_MINS {
            return Err(TimeDomainError("Exceeding max end mins value. Skipping"));
        } else {
            self.set_end_mins_bits(end_mins);
        }
        Ok(())
    }

    /// # Errors
    /// Month above 12.
    pub fn set_end_month(&mut self, end_month: u8) -> Result<(), TimeDomainError> {
        if u32::from(end_month) > K_MAX_DATE_RANGE_MONTH {
            return Err(TimeDomainError("Exceeding max end month value. Skipping"));
        }
        self.set_end_month_bits(end_month);
        Ok(())
    }

    /// # Errors
    /// Day above 31 (kYMD) or weekday above 7 (kNthDow).
    pub fn set_end_day_dow(&mut self, end_day_dow: u8) -> Result<(), TimeDomainError> {
        let t = u32::from(self.type_());
        if t == K_YMD && u32::from(end_day_dow) > K_MAX_DATE_RANGE_DAY {
            return Err(TimeDomainError("Exceeding max end day value. Skipping"));
        } else if t == K_NTH_DOW && u32::from(end_day_dow) > K_MAX_DATE_RANGE_DOW {
            return Err(TimeDomainError("Exceeding max end dow value. Skipping"));
        }
        self.set_end_day_dow_bits(end_day_dow);
        Ok(())
    }

    /// # Errors
    /// Week above 5.
    pub fn set_end_week(&mut self, end_week: u8) -> Result<(), TimeDomainError> {
        if u32::from(end_week) > K_MAX_DATE_RANGE_WEEK {
            return Err(TimeDomainError("Exceeding max end week value. Skipping"));
        }
        self.set_end_week_bits(end_week);
        Ok(())
    }

    /// The parameters `DateTime::is_conditional_active` takes.
    #[must_use]
    pub fn conditional(&self) -> ConditionalTime {
        ConditionalTime {
            dt_type: self.type_() != 0,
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

    /// Whether the condition is active at a unix time in a zone
    /// (`DateTime::is_conditional_active` with this domain's fields).
    #[must_use]
    pub fn is_active(&self, current_time: u64, time_zone: Option<&TimeZone>) -> bool {
        self.conditional().is_active(current_time, time_zone)
    }
}

impl From<TimeDomain> for u64 {
    fn from(td: TimeDomain) -> Self {
        td.value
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

impl ConditionalTime {
    /// `DateTime::is_conditional_active`.
    #[must_use]
    pub fn is_active(&self, current_time: u64, time_zone: Option<&TimeZone>) -> bool {
        datetime::is_conditional_active(
            self.dt_type,
            self.begin_hrs,
            self.begin_mins,
            self.end_hrs,
            self.end_mins,
            self.dow,
            self.begin_week,
            self.begin_month,
            self.begin_day_dow,
            self.end_week,
            self.end_month,
            self.end_day_dow,
            current_time,
            time_zone,
        )
    }
}

/// Evaluates whether a conditional time range is active at a moment in a timezone
/// (`DateTime::is_conditional_active` with the timezone looked up by index). Tests can supply
/// fixed answers; [`TzConditionalEvaluator`] is the real one.
pub trait ConditionalEvaluator: Send + Sync {
    /// `current_time` is seconds since the epoch, `tz_index` an index into the timezone database.
    fn is_conditional_active(
        &self,
        condition: &ConditionalTime,
        current_time: u64,
        tz_index: u32,
    ) -> bool;
}

/// [`ConditionalEvaluator`] over the bundled timezone database
/// (`DateTime::get_tz_db().from_index(tz_index)`).
#[derive(Clone, Copy, Debug, Default)]
pub struct TzConditionalEvaluator;

impl ConditionalEvaluator for TzConditionalEvaluator {
    fn is_conditional_active(
        &self,
        condition: &ConditionalTime,
        current_time: u64,
        tz_index: u32,
    ) -> bool {
        condition.is_active(
            current_time,
            datetime::get_tz_db().from_index(tz_index as usize),
        )
    }
}

fn month_name(month: u8) -> &'static str {
    const MONTHS: [&str; 13] = [
        "", "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    MONTHS.get(usize::from(month)).copied().unwrap_or("")
}

fn dow_name(dow: u8) -> &'static str {
    const DAYS: [&str; 8] = ["", "Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
    DAYS.get(usize::from(dow)).copied().unwrap_or("")
}

// Week starts from Sunday in the mask: 0b1000001 => Su,Sa; 0b0111110 => Mo-Fr; 0b0101110 => Mo-We,Fr
fn format_dow(dow_mask: u64, ss: &mut String) {
    const DAYS: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
    let mut prev = false;
    let mut preprev = false;
    let mut empty = true;
    for i in 0..7u8 {
        let curr = dow_mask & (1 << i) != 0;
        if curr && !prev {
            if !empty {
                ss.push(',');
            }
            ss.push_str(dow_name(i + 1));
            empty = false;
        }
        if !curr && prev && preprev {
            ss.push('-');
            ss.push_str(dow_name(i));
        }
        preprev = prev;
        prev = curr;
    }
    if prev && preprev {
        ss.push('-');
        ss.push_str(DAYS[6]);
    }
}

impl std::fmt::Display for TimeDomain {
    #[allow(clippy::too_many_lines)]
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut ss = String::new();
        let mut need_space = false;
        let (bm, bd, bw) = (self.begin_month(), self.begin_day_dow(), self.begin_week());
        let (em, ed, ew) = (self.end_month(), self.end_day_dow(), self.end_week());
        if u32::from(self.type_()) == K_YMD {
            if bm != 0 {
                ss.push_str(month_name(bm));
                if bd != 0 {
                    let _ = write!(ss, " {bd}");
                }
                need_space = true;
            }
            if em != 0 && (em != bm || ed != bd) {
                if em != bm || ed != 0 {
                    ss.push('-');
                }
                ss.push_str(month_name(em));
                if ed != 0 {
                    let _ = write!(ss, " {ed}");
                }
                need_space = true;
            }
        } else {
            if bm != 0 {
                ss.push_str(month_name(bm));
                ss.push(' ');
            }
            if bw != 0 {
                let nth = if bw == 5 { -1 } else { i32::from(bw) };
                let _ = write!(ss, "{}[{nth}]", dow_name(bd));
            } else {
                let _ = write!(ss, "{bd}");
            }
            if ed != 0 && (ed != bd || ew != bw || em != bm) {
                ss.push('-');
                if em != bm {
                    ss.push_str(month_name(em));
                    ss.push(' ');
                }
                if ew != 0 {
                    let nth = if ew == 5 { -1 } else { i32::from(ew) };
                    let _ = write!(ss, "{}[{nth}]", dow_name(ed));
                } else {
                    let _ = write!(ss, "{ed}");
                }
            }
            need_space = true;
        }

        let dow = self.dow();
        if dow != 0 && dow != 0b111_1111 {
            if need_space {
                ss.push(' ');
            }
            format_dow(u64::from(dow), &mut ss);
            need_space = true;
        }

        let (bh, bmi, eh, emi) = (
            self.begin_hrs(),
            self.begin_mins(),
            self.end_hrs(),
            self.end_mins(),
        );
        if bh != 0 || eh != 0 || bmi != 0 || emi != 0 {
            if need_space {
                ss.push(' ');
            }
            let _ = write!(ss, "{bh:02}:{bmi:02}");
            if eh != 0 || emi != 0 {
                let _ = write!(ss, "-{eh:02}:{emi:02}");
            }
        }
        f.write_str(&ss)
    }
}
