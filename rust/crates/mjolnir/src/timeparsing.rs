//! Port of `valhalla/mjolnir/timeparsing.h` / `src/mjolnir/timeparsing.cc`: OSM conditional
//! time grammar (`opening_hours`-like) to packed [`TimeDomain`] values.

use baldr::graphconstants::K_ALL_DAYS_OF_WEEK;
use baldr::time_domain::{
    K_MAX_DATE_RANGE_DAY, K_MAX_DATE_RANGE_DOW, K_MAX_DATE_RANGE_DOW_MASK, K_MAX_DATE_RANGE_HRS,
    K_MAX_DATE_RANGE_MINS, K_MAX_DATE_RANGE_MONTH, K_MAX_DATE_RANGE_WEEK, K_NTH_DOW, K_YMD,
    TimeDomain,
};

use crate::util::{BuildStats, Counter};

// A single lexical piece of a condition. Tokenizing first keeps the grammar rules readable
// and tolerant to the free form spacing and punctuation mappers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Month,   // value is 1 (January) to 12 (December)
    Weekday, // value is 1 (Sunday) to 7 (Saturday), as baldr::DOW
    Number,  // a bare number, e.g. a day of the month
    Year,    // four digits in [1900, 3000), makes a date range temporary
    Time,    // value is minutes since midnight
    Nth,     // [n] or [-n], the nth weekday of a month, negative counts from the end
    Dash,
    Comma,
    Semicolon,
    Plus,
    Always,   // 24/7
    Holiday,  // PH or SH
    SunEvent, // sunrise, sunset, dawn or dusk
    Off,      // off or closed
    Noise,    // filler words like "and", skipped entirely
    Unknown,  // anything else, e.g. a `weight>3.5` qualifier, skipped within a rule
    End,
}

#[derive(Debug, Clone, Copy)]
struct Token {
    kind: TokenKind,
    value: i32,
}

const fn tok(kind: TokenKind, value: i32) -> Token {
    Token { kind, value }
}

// Month and weekday names with common mapper variations, holidays and keywords
fn word_lookup(word: &str) -> Option<Token> {
    use TokenKind::{Holiday, Month, Noise, Off, SunEvent, Weekday};
    Some(match word {
        "jan" | "january" => tok(Month, 1),
        "feb" | "february" => tok(Month, 2),
        "mar" | "march" => tok(Month, 3),
        "apr" | "april" => tok(Month, 4),
        "may" => tok(Month, 5),
        "jun" | "june" => tok(Month, 6),
        "jul" | "july" => tok(Month, 7),
        "aug" | "august" => tok(Month, 8),
        "sep" | "sept" | "september" => tok(Month, 9),
        "oct" | "october" => tok(Month, 10),
        "nov" | "november" => tok(Month, 11),
        "dec" | "december" => tok(Month, 12),

        "su" | "sun" | "sunday" => tok(Weekday, 1),
        "mo" | "mon" | "monday" => tok(Weekday, 2),
        "tu" | "tue" | "tues" | "tuesday" => tok(Weekday, 3),
        "we" | "wed" | "weds" | "wednesday" => tok(Weekday, 4),
        "th" | "thu" | "thur" | "thurs" | "thursday" => tok(Weekday, 5),
        "fr" | "fri" | "friday" => tok(Weekday, 6),
        "sa" | "sat" | "saturday" => tok(Weekday, 7),

        "ph" | "sh" => tok(Holiday, 0),
        "off" | "closed" => tok(Off, 0),
        "sunrise" | "sunset" | "dawn" | "dusk" => tok(SunEvent, 0),
        "and" => tok(Noise, 0),
        _ => return None,
    })
}

// Recognizes a word of the condition regardless of its case
fn word_token(word: &[u8]) -> Token {
    // longest recognized word is "wednesday"
    if word.len() >= 10 {
        return tok(TokenKind::Unknown, 0);
    }
    let lower: String = word
        .iter()
        .map(|c| c.to_ascii_lowercase() as char)
        .collect();
    word_lookup(&lower).unwrap_or(tok(TokenKind::Unknown, 0))
}

fn starts_with_at(s: &[u8], i: usize, pat: &[u8]) -> bool {
    s.len() >= i + pat.len() && &s[i..i + pat.len()] == pat
}

fn find_from(s: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from > s.len() {
        return None;
    }
    s[from..]
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| p + from)
}

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

// the scanner keeps the C++ variable names (s, n, i, j, c)
#[allow(clippy::many_single_char_names)]
fn tokenize(input: &str) -> Vec<Token> {
    use TokenKind as K;
    let s = input.as_bytes();
    let mut tokens = Vec::new();
    let n = s.len();
    let mut i = 0usize;
    while i < n {
        let c = s[i];
        // parens and stray colons carry no meaning
        if c == b' ' || c == b'\t' || c == b'(' || c == b')' || c == b':' {
            i += 1;
        } else if c >= 0x80 {
            // a byte outside ascii opens a utf-8 sequence and mappers use a handful of them: en
            // dash, em dash and the minus sign all stand for a dash, a non breaking space for a
            // space
            if starts_with_at(s, i, b"\xE2\x80\x93")
                || starts_with_at(s, i, b"\xE2\x80\x94")
                || starts_with_at(s, i, b"\xE2\x88\x92")
            {
                tokens.push(tok(K::Dash, 0));
                i += 3;
            } else if starts_with_at(s, i, b"\xC2\xA0") {
                i += 2;
            } else {
                tokens.push(tok(K::Unknown, 0));
                i += 1;
            }
        } else if c == b'-' {
            tokens.push(tok(K::Dash, 0));
            i += 1;
        } else if c == b',' {
            tokens.push(tok(K::Comma, 0));
            i += 1;
        } else if c == b';' || c == b'|' {
            // a `||` fallback rule is close enough to a rule of its own
            tokens.push(tok(K::Semicolon, 0));
            i += 1;
        } else if c == b'+' {
            tokens.push(tok(K::Plus, 0));
            i += 1;
        } else if c == b'"' {
            // a quoted comment carries nothing to parse
            i = find_from(s, i + 1, b"\"").map_or(n, |p| p + 1);
        } else if c == b'&' && starts_with_at(s, i, b"&quot;") {
            i = find_from(s, i + 6, b"&quot;").map_or(n, |p| p + 6);
        } else if c == b'[' {
            // [n] or [-n]
            let mut j = i + 1;
            let negative = j < n && s[j] == b'-';
            j += usize::from(negative);
            let mut value = 0i32;
            let mut digits = 0usize;
            while j < n && is_digit(s[j]) && digits < 2 {
                value = value * 10 + i32::from(s[j] - b'0');
                j += 1;
                digits += 1;
            }
            if digits > 0 && j < n && s[j] == b']' {
                tokens.push(tok(K::Nth, if negative { -value } else { value }));
                i = j + 1;
            } else {
                // a group we don't parse, e.g. the [1,-1] of Su[1,-1]. Dropped whole so its
                // contents don't read as selectors on their own
                i = match find_from(s, i + 1, b"]") {
                    Some(close) if close - i <= 8 => close + 1,
                    _ => i + 1,
                };
                tokens.push(tok(K::Unknown, 0));
            }
        } else if is_digit(c) {
            let mut value = 0i32;
            let mut digits = 0usize;
            while i < n && is_digit(s[i]) && digits < 6 {
                value = value * 10 + i32::from(s[i] - b'0');
                i += 1;
                digits += 1;
            }
            if i < n && s[i] == b':' && i + 1 < n && is_digit(s[i + 1]) {
                // hh:mm
                let mut minutes = 0i32;
                let mut mm_digits = 0usize;
                i += 1;
                while i < n && is_digit(s[i]) && mm_digits < 2 {
                    minutes = minutes * 10 + i32::from(s[i] - b'0');
                    i += 1;
                    mm_digits += 1;
                }
                // a 12 hour clock, e.g. 04:00pm. A suffix that can't apply to the hour is only
                // dropped
                if i + 1 < n
                    && matches!(s[i], b'a' | b'A' | b'p' | b'P')
                    && matches!(s[i + 1], b'm' | b'M')
                {
                    if (1..=12).contains(&value) {
                        value = (value % 12) + if matches!(s[i], b'p' | b'P') { 12 } else { 0 };
                    }
                    i += 2;
                }
                if value <= 48 && minutes <= 59 {
                    tokens.push(tok(K::Time, value * 60 + minutes));
                } else {
                    tokens.push(tok(K::Unknown, 0));
                }
            } else if value == 24
                && i + 1 < n
                && s[i] == b'/'
                && s[i + 1] == b'7'
                && (i + 2 == n || !is_digit(s[i + 2]))
            {
                tokens.push(tok(K::Always, 0));
                i += 2;
            } else if digits == 4 && (1900..3000).contains(&value) {
                tokens.push(tok(K::Year, value));
            } else {
                tokens.push(tok(K::Number, value));
            }
        } else if c.is_ascii_alphabetic() {
            let mut j = i;
            while j < n && s[j].is_ascii_alphabetic() {
                j += 1;
            }
            let token = word_token(&s[i..j]);
            if token.kind != K::Noise {
                tokens.push(token);
            }
            i = j;
        } else {
            tokens.push(tok(K::Unknown, 0));
            i += 1;
        }
    }
    tokens
}

// dow mask bit for a DOW value: Sunday (1) -> kSunday (1), Saturday (7) -> kSaturday (64)
fn dow_mask_bit(dow: i32) -> u8 {
    (1i32 << (dow - 1)) as u8
}

// A rule either parses in full, uses something TimeDomain can't represent (years, sun
// events, semantic inversion with "off"), or is not a valid time condition at all
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleResult {
    Ok,
    Unsupported,
    Failed,
}

// The parse position within the token stream, shared by the rule parsing functions below
struct TokenCursor<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl TokenCursor<'_> {
    fn kind_at(&self, ahead: usize) -> TokenKind {
        self.tokens
            .get(self.pos + ahead)
            .map_or(TokenKind::End, |t| t.kind)
    }

    fn kind(&self) -> TokenKind {
        self.kind_at(0)
    }

    fn value(&self) -> i32 {
        self.tokens[self.pos].value
    }

    fn eat(&mut self) -> i32 {
        let v = self.tokens[self.pos].value;
        self.pos += 1;
        v
    }
}

fn at_rule_end(t: &TokenCursor) -> bool {
    matches!(
        t.kind(),
        TokenKind::Semicolon | TokenKind::Comma | TokenKind::End
    )
}

fn part_of_selector(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Weekday
            | TokenKind::Month
            | TokenKind::Number
            | TokenKind::Year
            | TokenKind::Nth
            | TokenKind::Holiday
            | TokenKind::Comma
            | TokenKind::Dash
    )
}

// A selector followed by times of its own, by 24/7 or by an `off` is a rule of its own, e.g. the
// Sa of `Mo-Fr 18:00-11:00 AND Sa 00:00-10:00`, while the Mo-Fr of `08:00-20:00 Mo-Fr` states
// the weekdays of the rule that precedes it
fn starts_another_rule(t: &TokenCursor) -> bool {
    let mut ahead = 0;
    while part_of_selector(t.kind_at(ahead)) {
        ahead += 1;
    }
    matches!(
        t.kind_at(ahead),
        TokenKind::Time | TokenKind::Always | TokenKind::Off
    )
}

// consume the rest of the rule, the next one starts after a semicolon
fn skip_rule(t: &mut TokenCursor) {
    while t.kind() != TokenKind::Semicolon && t.kind() != TokenKind::End {
        t.pos += 1;
    }
}

// A date point within a range: either a day of the month or the nth weekday of it
#[derive(Debug, Clone, Copy, Default)]
struct DatePoint {
    month: i32,
    day: i32,
    weekday: i32,
    week: i32,
    year: i32,
}

#[derive(Debug, Clone, Copy, Default)]
struct DateRange {
    begin: DatePoint,
    end: DatePoint,
}

#[derive(Debug, Clone, Copy, Default)]
struct TimeRange {
    begin: i32,
    end: i32,
}

// The weekday selector of a rule, e.g. Mo-Fr or Su[1]
#[derive(Debug, Clone, Copy, Default)]
struct Weekdays {
    dow: u8,
    week: u8,      // nth weekday of every month, from a Su[1] style selector
    nth_dow: bool, // whether that selector was there, [1] and no week are both 1
}

fn starts_dates(t: &TokenCursor, ahead: usize) -> bool {
    t.kind_at(ahead) == TokenKind::Month
        || (t.kind_at(ahead) == TokenKind::Year && t.kind_at(ahead + 1) == TokenKind::Month)
        // a day in front of its month, e.g. 26 November
        || (t.kind_at(ahead) == TokenKind::Number && t.kind_at(ahead + 1) == TokenKind::Month)
}

// Tokens a TimeDomain can't hold: a qualifier on top of the time, e.g. `weight>3.5 AND
// 20:00-06:00`, or a holiday. Skipping them leaves the rule covering more than the tag says
fn is_ignorable(t: &TokenCursor, ahead: usize) -> bool {
    matches!(
        t.kind_at(ahead),
        TokenKind::Unknown | TokenKind::Number | TokenKind::Holiday
    )
}

fn parse_date_point(t: &mut TokenCursor, point: &mut DatePoint, expect_month: bool) -> RuleResult {
    // a year is written on either side of the date, e.g. 2025 Feb 15 or Feb 15 2025
    if expect_month {
        if t.kind() == TokenKind::Year {
            point.year = t.eat();
        }
        // the day comes in front of its month too, e.g. 26 November
        if t.kind() == TokenKind::Number && t.kind_at(1) == TokenKind::Month {
            if t.value() < 1 || t.value() > 31 {
                return RuleResult::Failed;
            }
            point.day = t.eat();
        }
        if t.kind() != TokenKind::Month {
            return RuleResult::Failed;
        }
        point.month = t.eat();
        if point.day != 0 {
            return RuleResult::Ok;
        }
    }
    if t.kind() == TokenKind::Number {
        if t.value() < 1 || t.value() > 31 {
            return RuleResult::Failed;
        }
        point.day = t.eat();
        if t.kind() == TokenKind::Year {
            point.year = t.eat();
        }
    } else if t.kind() == TokenKind::Weekday && t.kind_at(1) == TokenKind::Nth {
        point.weekday = t.eat();
        let nth = t.eat();
        if (1..=5).contains(&nth) {
            point.week = nth;
        } else if nth == -1 {
            // the last week of the month
            point.week = 5;
        } else {
            return RuleResult::Unsupported;
        }
    }
    RuleResult::Ok
}

fn parse_date_range(t: &mut TokenCursor, range: &mut DateRange) -> RuleResult {
    let mut result = parse_date_point(t, &mut range.begin, true);
    if result != RuleResult::Ok {
        return result;
    }

    if t.kind() == TokenKind::Dash {
        t.pos += 1;
        if starts_dates(t, 0) {
            result = parse_date_point(t, &mut range.end, true);
        } else if t.kind() == TokenKind::Number && range.begin.day != 0 {
            // a range within one month, e.g. May 16-31
            result = parse_date_point(t, &mut range.end, false);
            range.end.month = range.begin.month;
        } else {
            return RuleResult::Failed;
        }
        if result != RuleResult::Ok {
            return result;
        }
    } else {
        // a single point spans onto itself, e.g. Dec or May 15 or Dec Su[-1]
        range.end.month = range.begin.month;
        range.end.day = range.begin.day;
        range.end.week = range.begin.week;
    }

    // TimeDomain repeats a range every year, so a year on both ends bounds it to an interval it
    // cannot hold: a multi year closure stored yearly is even open for the months in between
    if range.begin.year != 0 && range.end.year != 0 {
        return RuleResult::Unsupported;
    }
    RuleResult::Ok
}

fn parse_dates(t: &mut TokenCursor, dates: &mut Vec<DateRange>) -> RuleResult {
    loop {
        let mut range = DateRange::default();
        let result = parse_date_range(t, &mut range);
        if result != RuleResult::Ok {
            return result;
        }
        dates.push(range);

        // a list of dates, e.g. Jan 01,Apr 19,Dec 25 or Jan 07-Jul 14,Sep 01-Dec 19
        if t.kind() == TokenKind::Comma && starts_dates(t, 1) {
            t.pos += 1;
            continue;
        }
        return RuleResult::Ok;
    }
}

fn parse_weekdays(t: &mut TokenCursor, weekdays: &mut Weekdays) -> RuleResult {
    loop {
        let first = t.eat();
        weekdays.dow |= dow_mask_bit(first);

        if t.kind() == TokenKind::Nth {
            // Su[1] is the first Sunday of every month
            let nth = t.eat();
            if nth == -1 {
                weekdays.week = 5;
            } else if (1..=5).contains(&nth) {
                weekdays.week = nth as u8;
            } else {
                return RuleResult::Unsupported;
            }
            weekdays.nth_dow = true;
        } else if t.kind() == TokenKind::Dash {
            t.pos += 1;
            if t.kind() != TokenKind::Weekday {
                return RuleResult::Failed;
            }
            let mut from = first;
            let to = t.eat();
            if from > to {
                // Th-Tu wraps around the end of the week
                while from <= 7 {
                    weekdays.dow |= dow_mask_bit(from);
                    from += 1;
                }
                from = 1;
            }
            while from <= to {
                weekdays.dow |= dow_mask_bit(from);
                from += 1;
            }
        }

        // a holiday in the list has no dates to resolve, but it must not end the list either
        while t.kind() == TokenKind::Comma && t.kind_at(1) == TokenKind::Holiday {
            t.pos += 2;
        }
        // a list mixes single days and ranges, e.g. Mo-Tu,Th-Fr
        if t.kind() == TokenKind::Comma && t.kind_at(1) == TokenKind::Weekday {
            t.pos += 1;
            continue;
        }
        return RuleResult::Ok;
    }
}

fn parse_times(t: &mut TokenCursor, times: &mut Vec<TimeRange>) -> RuleResult {
    loop {
        let begin = t.eat();
        let end = if t.kind() == TokenKind::Dash {
            t.pos += 1;
            if t.kind() == TokenKind::SunEvent {
                return RuleResult::Unsupported;
            }
            if t.kind() != TokenKind::Time {
                return RuleResult::Failed;
            }
            t.eat()
        } else if t.kind() == TokenKind::Plus {
            // an open ended time lasts until the end of the day
            t.pos += 1;
            24 * 60
        } else {
            return RuleResult::Failed;
        };
        // an hour past midnight belongs to the next day, e.g. 20:00-26:00 is 20:00-02:00. A
        // range longer than a day cannot repeat daily, which is all TimeDomain can do
        if end - begin > 24 * 60 {
            return RuleResult::Unsupported;
        }
        times.push(TimeRange {
            begin: begin % (24 * 60),
            end: end % (24 * 60),
        });

        // ranges are usually comma separated, but a bare space between them happens too
        if t.kind() == TokenKind::Time {
            continue;
        }
        if t.kind() == TokenKind::Comma && t.kind_at(1) == TokenKind::Time {
            t.pos += 1;
            continue;
        }
        return RuleResult::Ok;
    }
}

/// The range-checked `TimeDomain` setters of `baldr/timedomain.h`. The C++ setters throw on out
/// of range values (and take `uint8_t`, so callers truncate first); baldr's bitfield setters are
/// crate-private, so the `DateRange` bitfields are packed here in declaration order.
#[derive(Clone, Copy)]
struct CheckedTimeDomain {
    value: u64,
}

struct OutOfRange;

// (shift, width) of each `TimeDomain::DateRange` bitfield
const TD_TYPE: (u32, u32) = (0, 1);
const TD_DOW: (u32, u32) = (1, 7);
const TD_BEGIN_HRS: (u32, u32) = (8, 5);
const TD_BEGIN_MINS: (u32, u32) = (13, 6);
const TD_BEGIN_MONTH: (u32, u32) = (19, 4);
const TD_BEGIN_DAY_DOW: (u32, u32) = (23, 5);
const TD_BEGIN_WEEK: (u32, u32) = (28, 3);
const TD_END_HRS: (u32, u32) = (31, 5);
const TD_END_MINS: (u32, u32) = (36, 6);
const TD_END_MONTH: (u32, u32) = (42, 4);
const TD_END_DAY_DOW: (u32, u32) = (46, 5);
const TD_END_WEEK: (u32, u32) = (51, 3);

impl CheckedTimeDomain {
    fn put(&mut self, (shift, width): (u32, u32), v: u8) {
        let mask = ((1u64 << width) - 1) << shift;
        self.value = (self.value & !mask) | ((u64::from(v) << shift) & mask);
    }

    fn is_ymd(self) -> bool {
        u32::try_from(self.value & 1).unwrap_or(0) == K_YMD
    }

    fn set_type(&mut self, t: bool) {
        self.put(TD_TYPE, u8::from(t));
    }

    fn set_dow(&mut self, dow: u8) -> Result<(), OutOfRange> {
        if u32::from(dow) > K_MAX_DATE_RANGE_DOW_MASK {
            return Err(OutOfRange);
        }
        self.put(TD_DOW, dow);
        Ok(())
    }

    fn hrs(v: u8) -> Result<u8, OutOfRange> {
        if v == 24 {
            Ok(0)
        } else if u32::from(v) > K_MAX_DATE_RANGE_HRS {
            Err(OutOfRange)
        } else {
            Ok(v)
        }
    }

    fn mins(v: u8) -> Result<u8, OutOfRange> {
        if v == 60 {
            Ok(0)
        } else if u32::from(v) > K_MAX_DATE_RANGE_MINS {
            Err(OutOfRange)
        } else {
            Ok(v)
        }
    }

    fn set_begin_hrs(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_BEGIN_HRS, Self::hrs(v)?);
        Ok(())
    }

    fn set_begin_mins(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_BEGIN_MINS, Self::mins(v)?);
        Ok(())
    }

    fn set_end_hrs(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_END_HRS, Self::hrs(v)?);
        Ok(())
    }

    fn set_end_mins(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_END_MINS, Self::mins(v)?);
        Ok(())
    }

    fn month(v: u8) -> Result<u8, OutOfRange> {
        if u32::from(v) > K_MAX_DATE_RANGE_MONTH {
            Err(OutOfRange)
        } else {
            Ok(v)
        }
    }

    fn set_begin_month(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_BEGIN_MONTH, Self::month(v)?);
        Ok(())
    }

    fn set_end_month(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_END_MONTH, Self::month(v)?);
        Ok(())
    }

    fn day_dow(self, v: u8) -> Result<u8, OutOfRange> {
        let ymd = self.is_ymd();
        if (ymd && u32::from(v) > K_MAX_DATE_RANGE_DAY)
            || (!ymd && u32::from(v) > K_MAX_DATE_RANGE_DOW)
        {
            Err(OutOfRange)
        } else {
            Ok(v)
        }
    }

    fn set_begin_day_dow(&mut self, v: u8) -> Result<(), OutOfRange> {
        let v = self.day_dow(v)?;
        self.put(TD_BEGIN_DAY_DOW, v);
        Ok(())
    }

    fn set_end_day_dow(&mut self, v: u8) -> Result<(), OutOfRange> {
        let v = self.day_dow(v)?;
        self.put(TD_END_DAY_DOW, v);
        Ok(())
    }

    fn week(v: u8) -> Result<u8, OutOfRange> {
        if u32::from(v) > K_MAX_DATE_RANGE_WEEK {
            Err(OutOfRange)
        } else {
            Ok(v)
        }
    }

    fn set_begin_week(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_BEGIN_WEEK, Self::week(v)?);
        Ok(())
    }

    fn set_end_week(&mut self, v: u8) -> Result<(), OutOfRange> {
        self.put(TD_END_WEEK, Self::week(v)?);
        Ok(())
    }

    fn td_value(self) -> u64 {
        TimeDomain::from_value(self.value).td_value()
    }
}

// TimeDomain holds one date and one time range, so a rule naming several of either becomes one
// restriction per combination. Values are truncated to uint8_t as the C++ setter calls do
fn emit(
    weekdays: Weekdays,
    date: &DateRange,
    times: &[TimeRange],
    time_domains: &mut Vec<u64>,
) -> Result<(), OutOfRange> {
    let nth_date = date.begin.weekday != 0 || date.end.weekday != 0;

    let mut td = CheckedTimeDomain { value: 0 };
    // the type has to be set first, it decides how the day fields are validated
    if nth_date || weekdays.nth_dow {
        td.set_type(K_NTH_DOW != 0);
    }
    // an nth weekday range with no weekday selector of its own covers the entire week
    td.set_dow(if nth_date && weekdays.dow == 0 {
        K_ALL_DAYS_OF_WEEK
    } else {
        weekdays.dow
    })?;
    td.set_begin_month(date.begin.month as u8)?;
    td.set_end_month(date.end.month as u8)?;
    if nth_date {
        td.set_begin_day_dow(if date.begin.weekday != 0 {
            date.begin.weekday
        } else {
            date.begin.day
        } as u8)?;
        td.set_end_day_dow(if date.end.weekday != 0 {
            date.end.weekday
        } else {
            date.end.day
        } as u8)?;
        td.set_begin_week(date.begin.week as u8)?;
        td.set_end_week(date.end.week as u8)?;
    } else {
        td.set_begin_day_dow(date.begin.day as u8)?;
        td.set_end_day_dow(date.end.day as u8)?;
        td.set_begin_week(weekdays.week)?;
    }

    if times.is_empty() {
        time_domains.push(td.td_value());
        return Ok(());
    }
    for time in times {
        let mut range = td;
        range.set_begin_hrs((time.begin / 60) as u8)?;
        range.set_begin_mins((time.begin % 60) as u8)?;
        range.set_end_hrs((time.end / 60) as u8)?;
        range.set_end_mins((time.end % 60) as u8)?;
        time_domains.push(range.td_value());
    }
    Ok(())
}

fn parse_rule(t: &mut TokenCursor, time_domains: &mut Vec<u64>) -> Result<RuleResult, OutOfRange> {
    // a rule about public or school holidays alone has no dates to resolve, drop it in one
    // piece. Next to other selectors a holiday is merely ignored, see is_ignorable
    if t.kind() == TokenKind::Holiday
        && !(t.kind_at(1) == TokenKind::Comma && t.kind_at(2) == TokenKind::Weekday)
    {
        skip_rule(t);
        return Ok(RuleResult::Ok);
    }

    if t.kind() == TokenKind::SunEvent {
        return Ok(RuleResult::Unsupported);
    }

    let mut weekdays = Weekdays::default();
    let mut dates: Vec<DateRange> = Vec::new();
    let mut times: Vec<TimeRange> = Vec::new();
    // dates and weekdays come in either order, e.g. Su,Mo Jul 16-Sep 04
    loop {
        let result = if starts_dates(t, 0) {
            parse_dates(t, &mut dates)
        } else if t.kind() == TokenKind::Weekday {
            parse_weekdays(t, &mut weekdays)
        } else if t.kind() == TokenKind::Comma
            && times.is_empty()
            && (t.kind_at(1) == TokenKind::Time
                || (t.kind_at(1) == TokenKind::Weekday && weekdays.dow == 0)
                || (starts_dates(t, 1) && dates.is_empty()))
        {
            // mappers also put a comma between the selectors of one rule, e.g. `Oct-Mar,
            // 07:00-19:00` or `Su, Jul-Aug`. Only a selector the rule still lacks can be meant
            // that way
            t.pos += 1;
            continue;
        } else if is_ignorable(t, 0) || (t.kind() == TokenKind::Comma && is_ignorable(t, 1)) {
            // a comma inside a run of them is part of the same list, e.g. `motorcar,moped Mo-Sa
            // 07:30`
            t.pos += 1;
            continue;
        } else {
            break;
        };
        if result != RuleResult::Ok {
            return Ok(result);
        }
    }

    // 24/7 always holds: alone it means the whole week, after a date range it adds nothing
    if t.kind() == TokenKind::Always {
        t.pos += 1;
        if dates.is_empty() && weekdays.dow == 0 {
            weekdays.dow = K_ALL_DAYS_OF_WEEK;
        }
    }

    if t.kind() == TokenKind::Time {
        let result = parse_times(t, &mut times);
        if result != RuleResult::Ok {
            return Ok(result);
        }
    }

    // mappers also write the selector behind the times, e.g. `08:00-20:00 Mo-Fr`. As with a
    // comma between selectors, only one the rule still lacks can be meant that way
    while !starts_another_rule(t)
        && ((t.kind() == TokenKind::Weekday && weekdays.dow == 0)
            || (starts_dates(t, 0) && dates.is_empty()))
    {
        let result = if t.kind() == TokenKind::Weekday {
            parse_weekdays(t, &mut weekdays)
        } else {
            parse_dates(t, &mut dates)
        };
        if result != RuleResult::Ok {
            return Ok(result);
        }
    }

    // "off" inverts the meaning of the rule, which the callers can't represent
    if t.kind() == TokenKind::Off {
        return Ok(RuleResult::Unsupported);
    }

    if dates.is_empty() && times.is_empty() && weekdays.dow == 0 {
        return Ok(RuleResult::Failed);
    }

    if !at_rule_end(t) {
        // trailing junk voids the rule unless the times have already been parsed: unquoted
        // free text comments are common enough to tolerate
        if times.is_empty() {
            return Ok(RuleResult::Failed);
        }
        // a date, weekday or time here starts another rule, e.g. Mo-Fr 18:00-11:00 AND Sa
        // 00:00-10:00, anything else is a tail comment
        if !matches!(
            t.kind(),
            TokenKind::Weekday | TokenKind::Month | TokenKind::Time
        ) {
            skip_rule(t);
        }
    }

    if dates.is_empty() {
        // no date selector, so the rule spans every month, which a default DateRange already
        // says
        emit(weekdays, &DateRange::default(), &times, time_domains)?;
    } else {
        for date in &dates {
            emit(weekdays, date, &times, time_domains)?;
        }
    }
    Ok(RuleResult::Ok)
}

fn parse_conditions(tokens: &[Token]) -> Vec<u64> {
    let mut time_domains = Vec::new();
    let mut t = TokenCursor { tokens, pos: 0 };
    while t.kind() != TokenKind::End {
        if t.kind() == TokenKind::Semicolon || t.kind() == TokenKind::Comma {
            t.pos += 1; // an empty rule or a separator the previous rule stopped at
            continue;
        }
        let rule_start = time_domains.len();
        // TimeDomain setters throw on out of range values
        let result = parse_rule(&mut t, &mut time_domains).unwrap_or(RuleResult::Failed);
        if result != RuleResult::Ok {
            time_domains.truncate(rule_start);
            BuildStats::get().increment(if result == RuleResult::Failed {
                Counter::FailedOSMTimeRange
            } else {
                Counter::UnsupportedOSMTimeRange
            });
            skip_rule(&mut t);
        }
    }
    time_domains
}

/// Parses an OSM conditional time (the part after `@`) into packed `TimeDomain` values, one per
/// rule and date/time combination. Rules that cannot be represented are dropped and counted in
/// `build_stats`.
pub fn get_time_range(condition: &str) -> Vec<u64> {
    parse_conditions(&tokenize(condition))
}
