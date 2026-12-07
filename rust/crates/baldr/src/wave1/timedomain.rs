//! Port of `valhalla/baldr/timedomain.h` and `src/baldr/timedomain.cc`.
//!
//! A single 64 bit value describing a date/time range from an OSM conditional
//! (`https://wiki.openstreetmap.org/wiki/Key:opening_hours`). Bit layout (LSB first):
//! `type:1, dow:7, begin_hrs:5, begin_mins:6, begin_month:4, begin_day_dow:5, begin_week:3,
//! end_hrs:5, end_mins:6, end_month:4, end_day_dow:5, end_week:3, spare:10`.

use std::fmt::Write as _;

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TimeDomain {
    value: u64,
}

macro_rules! field {
    ($get:ident, $shift:expr, $bits:expr) => {
        #[must_use]
        pub fn $get(&self) -> u8 {
            ((self.value >> $shift) & ((1u64 << $bits) - 1)) as u8
        }
    };
}

const TYPE: (u32, u32) = (0, 1);
const DOW: (u32, u32) = (1, 7);
const BEGIN_HRS: (u32, u32) = (8, 5);
const BEGIN_MINS: (u32, u32) = (13, 6);
const BEGIN_MONTH: (u32, u32) = (19, 4);
const BEGIN_DAY_DOW: (u32, u32) = (23, 5);
const BEGIN_WEEK: (u32, u32) = (28, 3);
const END_HRS: (u32, u32) = (31, 5);
const END_MINS: (u32, u32) = (36, 6);
const END_MONTH: (u32, u32) = (42, 4);
const END_DAY_DOW: (u32, u32) = (46, 5);
const END_WEEK: (u32, u32) = (51, 3);

impl TimeDomain {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self { value }
    }

    fn set(&mut self, (shift, bits): (u32, u32), v: u64) {
        let mask = ((1u64 << bits) - 1) << shift;
        self.value = (self.value & !mask) | ((v << shift) & mask);
    }

    pub fn set_type(&mut self, type_: bool) {
        self.set(TYPE, u64::from(type_));
    }

    /// # Errors
    /// `dow > kMaxDateRangeDowMask`
    pub fn set_dow(&mut self, dow: u8) -> Result<(), TimeDomainError> {
        if u32::from(dow) > K_MAX_DATE_RANGE_DOW_MASK {
            return Err(TimeDomainError("Exceeding max dow value. Skipping"));
        }
        self.set(DOW, u64::from(dow));
        Ok(())
    }

    /// # Errors
    /// Hours above 23 (24 maps to 0).
    pub fn set_begin_hrs(&mut self, begin_hrs: u8) -> Result<(), TimeDomainError> {
        if begin_hrs == 24 {
            self.set(BEGIN_HRS, 0);
        } else if u32::from(begin_hrs) > K_MAX_DATE_RANGE_HRS {
            return Err(TimeDomainError("Exceeding max begin hrs value. Skipping"));
        } else {
            self.set(BEGIN_HRS, u64::from(begin_hrs));
        }
        Ok(())
    }

    /// # Errors
    /// Minutes above 59 (60 maps to 0).
    pub fn set_begin_mins(&mut self, begin_mins: u8) -> Result<(), TimeDomainError> {
        if begin_mins == 60 {
            self.set(BEGIN_MINS, 0);
        } else if u32::from(begin_mins) > K_MAX_DATE_RANGE_MINS {
            return Err(TimeDomainError("Exceeding max begin mins value. Skipping"));
        } else {
            self.set(BEGIN_MINS, u64::from(begin_mins));
        }
        Ok(())
    }

    /// # Errors
    /// Month above 12.
    pub fn set_begin_month(&mut self, begin_month: u8) -> Result<(), TimeDomainError> {
        if u32::from(begin_month) > K_MAX_DATE_RANGE_MONTH {
            return Err(TimeDomainError("Exceeding max begin month value. Skipping"));
        }
        self.set(BEGIN_MONTH, u64::from(begin_month));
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
        self.set(BEGIN_DAY_DOW, u64::from(begin_day_dow));
        Ok(())
    }

    /// # Errors
    /// Week above 5.
    pub fn set_begin_week(&mut self, begin_week: u8) -> Result<(), TimeDomainError> {
        if u32::from(begin_week) > K_MAX_DATE_RANGE_WEEK {
            return Err(TimeDomainError("Exceeding max begin week value. Skipping"));
        }
        self.set(BEGIN_WEEK, u64::from(begin_week));
        Ok(())
    }

    /// # Errors
    /// Hours above 23 (24 maps to 0).
    pub fn set_end_hrs(&mut self, end_hrs: u8) -> Result<(), TimeDomainError> {
        if end_hrs == 24 {
            self.set(END_HRS, 0);
        } else if u32::from(end_hrs) > K_MAX_DATE_RANGE_HRS {
            return Err(TimeDomainError("Exceeding max end hrs value. Skipping"));
        } else {
            self.set(END_HRS, u64::from(end_hrs));
        }
        Ok(())
    }

    /// # Errors
    /// Minutes above 59 (60 maps to 0).
    pub fn set_end_mins(&mut self, end_mins: u8) -> Result<(), TimeDomainError> {
        if end_mins == 60 {
            self.set(END_MINS, 0);
        } else if u32::from(end_mins) > K_MAX_DATE_RANGE_MINS {
            return Err(TimeDomainError("Exceeding max end mins value. Skipping"));
        } else {
            self.set(END_MINS, u64::from(end_mins));
        }
        Ok(())
    }

    /// # Errors
    /// Month above 12.
    pub fn set_end_month(&mut self, end_month: u8) -> Result<(), TimeDomainError> {
        if u32::from(end_month) > K_MAX_DATE_RANGE_MONTH {
            return Err(TimeDomainError("Exceeding max end month value. Skipping"));
        }
        self.set(END_MONTH, u64::from(end_month));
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
        self.set(END_DAY_DOW, u64::from(end_day_dow));
        Ok(())
    }

    /// # Errors
    /// Week above 5.
    pub fn set_end_week(&mut self, end_week: u8) -> Result<(), TimeDomainError> {
        if u32::from(end_week) > K_MAX_DATE_RANGE_WEEK {
            return Err(TimeDomainError("Exceeding max end week value. Skipping"));
        }
        self.set(END_WEEK, u64::from(end_week));
        Ok(())
    }

    #[must_use]
    pub fn td_value(&self) -> u64 {
        self.value
    }

    field!(type_, TYPE.0, TYPE.1);
    field!(dow, DOW.0, DOW.1);
    field!(begin_hrs, BEGIN_HRS.0, BEGIN_HRS.1);
    field!(begin_mins, BEGIN_MINS.0, BEGIN_MINS.1);
    field!(begin_month, BEGIN_MONTH.0, BEGIN_MONTH.1);
    field!(begin_day_dow, BEGIN_DAY_DOW.0, BEGIN_DAY_DOW.1);
    field!(begin_week, BEGIN_WEEK.0, BEGIN_WEEK.1);
    field!(end_hrs, END_HRS.0, END_HRS.1);
    field!(end_mins, END_MINS.0, END_MINS.1);
    field!(end_month, END_MONTH.0, END_MONTH.1);
    field!(end_day_dow, END_DAY_DOW.0, END_DAY_DOW.1);
    field!(end_week, END_WEEK.0, END_WEEK.1);

    /// Whether the condition is active at a unix time in a zone
    /// (`DateTime::is_conditional_active` with this domain's fields).
    #[must_use]
    pub fn is_active(
        &self,
        current_time: u64,
        time_zone: Option<&super::datetime::TimeZone>,
    ) -> bool {
        super::datetime::is_conditional_active(
            self.type_() != 0,
            self.begin_hrs(),
            self.begin_mins(),
            self.end_hrs(),
            self.end_mins(),
            self.dow(),
            self.begin_week(),
            self.begin_month(),
            self.begin_day_dow(),
            self.end_week(),
            self.end_month(),
            self.end_day_dow(),
            current_time,
            time_zone,
        )
    }
}

impl From<TimeDomain> for u64 {
    fn from(td: TimeDomain) -> Self {
        td.value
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
