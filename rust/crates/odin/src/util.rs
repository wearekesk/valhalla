//! Port of `valhalla/odin/util.h` and `src/odin/util.cc`.

use std::collections::HashMap;
use std::sync::OnceLock;

use baldr::turn_lanes::{
    K_TURN_LANE_LEFT, K_TURN_LANE_REVERSE, K_TURN_LANE_RIGHT, K_TURN_LANE_SHARP_LEFT,
    K_TURN_LANE_SHARP_RIGHT, K_TURN_LANE_SLIGHT_LEFT, K_TURN_LANE_SLIGHT_RIGHT,
    K_TURN_LANE_THROUGH,
};
use regex::Regex;
use serde_json::Value;

use crate::narrative_dictionary::{NarrativeDictionary, get_child};

pub const K_LIMIT_BY_CONSEUCTIVE_COUNT: bool = true;
pub const K_ELEMENT_MAX_COUNT: u32 = 4;
pub const K_VERBAL_ALERT_ELEMENT_MAX_COUNT: u32 = 1;
pub const K_VERBAL_PRE_ELEMENT_MAX_COUNT: u32 = 2;
pub const K_VERBAL_POST_ELEMENT_MAX_COUNT: u32 = 2;
pub const K_VERBAL_DELIM: &str = ", ";

// tyr::osrmconstants (tyr depends on odin, so they are repeated here)
const K_MODIFIER_STRAIGHT: &str = "straight";
const K_MODIFIER_UTURN: &str = "uturn";
const K_MODIFIER_SLIGHT_LEFT: &str = "slight left";
const K_MODIFIER_LEFT: &str = "left";
const K_MODIFIER_SHARP_LEFT: &str = "sharp left";
const K_MODIFIER_SLIGHT_RIGHT: &str = "slight right";
const K_MODIFIER_RIGHT: &str = "right";
const K_MODIFIER_SHARP_RIGHT: &str = "sharp right";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bcp47Locale {
    pub langtag: String,
    pub language: String,
    pub script: String,
    pub region: String,
    pub privateuse: String,
}

impl Bcp47Locale {
    #[must_use]
    pub fn get_lang_script(&self) -> String {
        let mut lang_script = self.language.clone();
        if !self.script.is_empty() {
            lang_script.push('-');
            lang_script.push_str(&self.script);
        }
        lang_script
    }

    #[must_use]
    pub fn valid(&self) -> bool {
        !self.langtag.is_empty()
    }
}

/// Returns the specified item surrounded with quotes.
#[must_use]
pub fn get_quoted_string(item: &str) -> String {
    format!("\"{item}\"")
}

/// `IsSimilarTurnDegree`; pass [`K_DEFAULT_TURN_DEGREE_THRESHOLD`] for the C++ default argument.
#[must_use]
pub fn is_similar_turn_degree(
    path_turn_degree: u32,
    intersecting_turn_degree: u32,
    is_right: bool,
    turn_degree_threshold: u32,
) -> bool {
    let turn_degree_delta = if is_right {
        intersecting_turn_degree
            .wrapping_sub(path_turn_degree)
            .wrapping_add(360)
            % 360
    } else {
        path_turn_degree
            .wrapping_sub(intersecting_turn_degree)
            .wrapping_add(360)
            % 360
    };
    turn_degree_delta <= turn_degree_threshold
}

/// The default `turn_degree_threshold` of `IsSimilarTurnDegree`.
pub const K_DEFAULT_TURN_DEGREE_THRESHOLD: u32 = 40;

/// The `LC_TIME` data of a POSIX locale, standing in for `std::locale`.
///
/// The formats are glibc 2.39's `localedata/locales` (Ubuntu 24.04, the upstream CI image), so
/// formatting is identical on every platform (C++ output depends on the host's C library; macOS
/// libc differs for `en_US`, `cs_CZ` and `it_IT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    name: String,
    d_fmt: &'static str,
    t_fmt: &'static str,
    t_fmt_ampm: &'static str,
    am_pm: [&'static str; 2],
    day: [&'static str; 7],
    abmon: [&'static str; 12],
    mon: [&'static str; 12],
}

const C_DAY: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const C_ABMON: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const C_MON: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const AR_DAY: [&str; 7] = [
    "الأحد",
    "الإثنين",
    "الثلاثاء",
    "الأربعاء",
    "الخميس",
    "الجمعـة",
    "السبت",
];
const AR_SA_MON: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];
const NB_ABMON: [&str; 12] = [
    "jan.", "feb.", "mars", "april", "mai", "juni", "juli", "aug.", "sep.", "okt.", "nov.", "des.",
];

/// (`language_territory`, `d_fmt`, `t_fmt`, `t_fmt_ampm`, `am_pm`)
type LcTime = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    [&'static str; 2],
);

const NO_AM_PM: [&str; 2] = ["", ""];
const TIME_LOCALES: &[LcTime] = &[
    ("ar_SA", "%A %e %B %Y", "%k:%M:%S", "%k:%M:%S", NO_AM_PM),
    ("bg_BG", "%e.%m.%Y", "%k:%M:%S", "", NO_AM_PM),
    ("ca_ES", "%-d/%-m/%y", "%T", "", ["a. m.", "p. m."]),
    ("cs_CZ", "%-d.%-m.%Y", "%H:%M:%S", "", NO_AM_PM),
    ("da_DK", "%d-%m-%Y", "%T", "", NO_AM_PM),
    ("de_DE", "%d.%m.%Y", "%T", "", NO_AM_PM),
    ("el_GR", "%d/%m/%Y", "%T", "%I:%M:%S %p", ["πμ", "μμ"]),
    ("en_AU", "%d/%m/%y", "%T", "%I:%M:%S %p", ["AM", "PM"]),
    ("en_GB", "%d/%m/%y", "%T", "%l:%M:%S %P %Z", ["am", "pm"]),
    ("en_US", "%m/%d/%Y", "%r", "%I:%M:%S %p", ["AM", "PM"]),
    (
        "es_ES",
        "%d/%m/%y",
        "%T",
        "",
        ["a.\u{202f}m.", "p.\u{202f}m."],
    ),
    ("et_EE", "%d.%m.%Y", "%T", "", NO_AM_PM),
    ("fi_FI", "%d.%m.%Y", "%H.%M.%S", "", NO_AM_PM),
    ("fr_FR", "%d/%m/%Y", "%T", "", NO_AM_PM),
    ("he_IL", "%d/%m/%y", "%H:%M:%S", "%I:%M:%S %P", ["AM", "PM"]),
    (
        "hi_IN",
        "%-d/%-m/%y",
        "%I:%M:%S %p %Z",
        "%I:%M:%S %p %Z",
        ["पूर्वाह्न", "अपराह्न"],
    ),
    ("hu_HU", "%Y-%m-%d", "%H:%M:%S", "%H:%M:%S", NO_AM_PM),
    ("it_IT", "%d/%m/%Y", "%T", "", NO_AM_PM),
    (
        "ja_JP",
        "%Y年%m月%d日",
        "%H時%M分%S秒",
        "%p%I時%M分%S秒",
        ["午前", "午後"],
    ),
    (
        "ko_KR",
        "%Y년 %m월 %d일",
        "%H시 %M분 %S초",
        "%p %I시 %M분 %S초",
        ["오전", "오후"],
    ),
    ("mn_MN", "%Y.%m.%d", "%T", "", NO_AM_PM),
    ("nb_NO", "%d. %b %Y", "kl. %H.%M %z", "", NO_AM_PM),
    ("nl_NL", "%d-%m-%y", "%T", "", NO_AM_PM),
    ("pl_PL", "%d.%m.%Y", "%T", "", NO_AM_PM),
    ("pt_BR", "%d/%m/%Y", "%T", "", NO_AM_PM),
    ("pt_PT", "%d/%m/%Y", "%T", "", NO_AM_PM),
    ("ro_RO", "%d.%m.%Y", "%T", "", NO_AM_PM),
    ("ru_RU", "%d.%m.%Y", "%T", "", NO_AM_PM),
    ("sk_SK", "%d.%m.%Y", "%H:%M:%S", "", NO_AM_PM),
    ("sl_SI", "%d. %m. %Y", "%T", "", NO_AM_PM),
    ("sv_SE", "%Y-%m-%d", "%H:%M:%S", "", NO_AM_PM),
    ("tr_TR", "%d-%m-%Y", "%T", "%I:%M:%S %p", ["ÖÖ", "ÖS"]),
    ("uk_UA", "%d.%m.%y", "%T", "", NO_AM_PM),
    ("vi_VN", "%d/%m/%Y", "%T", "%I:%M %p", ["AM", "PM"]),
    (
        "zh_CN",
        "%Y年%m月%d日",
        "%H时%M分%S秒",
        "%p %I时%M分%S秒",
        ["上午", "下午"],
    ),
];

impl Locale {
    /// `std::locale::classic()`, the "C" locale.
    #[must_use]
    pub fn classic() -> Self {
        Self {
            name: "C".to_owned(),
            d_fmt: "%m/%d/%y",
            t_fmt: "%H:%M:%S",
            t_fmt_ampm: "%I:%M:%S %p",
            am_pm: ["AM", "PM"],
            day: C_DAY,
            abmon: C_ABMON,
            mon: C_MON,
        }
    }

    /// `std::locale(name)`; `None` where the C++ constructor throws (unknown locale).
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        if matches!(name, "C" | "POSIX") {
            return Some(Self::classic());
        }
        let (lang_territory, codeset) = match name.split_once('.') {
            Some((l, c)) => (l, Some(c)),
            None => (name, None),
        };
        if let Some(c) = codeset
            && !matches!(c.to_ascii_lowercase().as_str(), "utf-8" | "utf8")
        {
            return None;
        }
        let &(_, d_fmt, t_fmt, t_fmt_ampm, am_pm) =
            TIME_LOCALES.iter().find(|l| l.0 == lang_territory)?;
        let mut locale = Self {
            name: name.to_owned(),
            d_fmt,
            t_fmt,
            t_fmt_ampm,
            am_pm,
            ..Self::classic()
        };
        match lang_territory {
            "ar_SA" => {
                locale.day = AR_DAY;
                locale.mon = AR_SA_MON;
                locale.abmon = AR_SA_MON;
            }
            "nb_NO" => locale.abmon = NB_ABMON,
            _ => {}
        }
        Some(locale)
    }

    /// `std::locale::name()`
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    fn lc_numeric(&self) -> LcNumeric {
        let lang_territory = self.name.split('.').next().unwrap_or("");
        NUMERIC_LOCALES
            .iter()
            .find(|l| l.0 == lang_territory)
            .map_or(C_NUMERIC, |l| l.1)
    }

    /// `std::numpunct<char>::decimal_point()`
    #[must_use]
    pub fn decimal_point(&self) -> char {
        self.lc_numeric().0
    }

    /// `std::numpunct<char>::thousands_sep()`; `None` when the locale does not group digits.
    #[must_use]
    pub fn thousands_sep(&self) -> Option<char> {
        self.lc_numeric().1
    }

    /// `std::numpunct<char>::grouping()` as group sizes, the last one repeating.
    #[must_use]
    pub fn grouping(&self) -> &'static [u8] {
        self.lc_numeric().2
    }
}

/// (`decimal_point`, `thousands_sep`, `grouping`) as libstdc++ narrows glibc's `LC_NUMERIC`: a
/// multibyte separator (U+202F / U+00A0) becomes a plain space, and an empty separator or a
/// `grouping -1` turns grouping off.
type LcNumeric = (char, Option<char>, &'static [u8]);

const C_NUMERIC: LcNumeric = ('.', None, &[]);
const DOT_COMMA: LcNumeric = ('.', Some(','), &[3]);
const COMMA_DOT: LcNumeric = (',', Some('.'), &[3]);
const COMMA_SPACE: LcNumeric = (',', Some(' '), &[3]);
const NUMERIC_LOCALES: &[(&str, LcNumeric)] = &[
    ("ar_SA", ('.', None, &[])),
    ("bg_BG", (',', None, &[])),
    ("ca_ES", COMMA_DOT),
    ("cs_CZ", COMMA_SPACE),
    ("da_DK", COMMA_DOT),
    ("de_DE", COMMA_DOT),
    ("el_GR", (',', None, &[])),
    ("en_AU", DOT_COMMA),
    ("en_GB", DOT_COMMA),
    ("en_US", DOT_COMMA),
    ("es_ES", COMMA_DOT),
    ("et_EE", COMMA_SPACE),
    ("fi_FI", COMMA_SPACE),
    ("fr_FR", COMMA_SPACE),
    ("he_IL", DOT_COMMA),
    ("hi_IN", DOT_COMMA),
    ("hu_HU", COMMA_DOT),
    ("it_IT", COMMA_DOT),
    ("ja_JP", DOT_COMMA),
    ("ko_KR", DOT_COMMA),
    ("mn_MN", COMMA_DOT),
    ("nb_NO", COMMA_SPACE),
    ("nl_NL", COMMA_DOT),
    ("pl_PL", COMMA_SPACE),
    ("pt_BR", COMMA_DOT),
    ("pt_PT", (',', None, &[])),
    ("ro_RO", COMMA_DOT),
    ("ru_RU", COMMA_SPACE),
    ("sk_SK", COMMA_SPACE),
    ("sl_SI", (',', None, &[])),
    ("sv_SE", COMMA_SPACE),
    ("tr_TR", COMMA_DOT),
    ("uk_UA", COMMA_SPACE),
    ("vi_VN", COMMA_DOT),
    ("zh_CN", DOT_COMMA),
];

impl Default for Locale {
    fn default() -> Self {
        Self::classic()
    }
}

/// A broken-down local time (`std::tm` without zone information).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LocalTime {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
}

impl LocalTime {
    const EPOCH: Self = Self {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
    };

    fn weekday(&self) -> usize {
        // days_from_civil (Howard Hinnant), 1970-01-01 was a Thursday
        let y = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        usize::try_from((days + 4).rem_euclid(7)).unwrap_or(0)
    }
}

fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(y) => 29,
        _ => 28,
    }
}

/// Reads between `min` and `max` ASCII digits, optionally signed.
fn read_int(s: &[u8], pos: &mut usize, min: usize, max: usize, signed: bool) -> Option<i64> {
    let mut i = *pos;
    let mut neg = false;
    if signed && i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        neg = s[i] == b'-';
        i += 1;
    }
    let start = i;
    while i < s.len() && i - start < max && s[i].is_ascii_digit() {
        i += 1;
    }
    if i - start < min {
        return None;
    }
    let v: i64 = std::str::from_utf8(&s[start..i]).ok()?.parse().ok()?;
    *pos = i;
    Some(if neg { -v } else { v })
}

fn expect(s: &[u8], pos: &mut usize, c: u8) -> Option<()> {
    (*pos < s.len() && s[*pos] == c).then(|| *pos += 1)
}

/// `in >> date::parse("%FT%R%z", local_tp)`: the offset is read but a `local_time` ignores it.
fn parse_local_time(date_time: &str) -> Option<LocalTime> {
    let s = date_time.as_bytes();
    let mut p = 0;
    let year = read_int(s, &mut p, 1, 4, true)?;
    expect(s, &mut p, b'-')?;
    let month = u32::try_from(read_int(s, &mut p, 1, 2, false)?).ok()?;
    expect(s, &mut p, b'-')?;
    let day = u32::try_from(read_int(s, &mut p, 1, 2, false)?).ok()?;
    expect(s, &mut p, b'T')?;
    let hour = u32::try_from(read_int(s, &mut p, 1, 2, false)?).ok()?;
    expect(s, &mut p, b':')?;
    let minute = u32::try_from(read_int(s, &mut p, 1, 2, false)?).ok()?;
    // %z: a mandatory sign, two hour digits and optionally two minute digits
    if p >= s.len() || (s[p] != b'+' && s[p] != b'-') {
        return None;
    }
    p += 1;
    read_int(s, &mut p, 2, 2, false)?;
    if p < s.len() && s[p].is_ascii_digit() {
        read_int(s, &mut p, 2, 2, false)?;
    }
    if !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
    {
        return None;
    }
    Some(LocalTime {
        year,
        month,
        day,
        hour,
        minute,
    })
}

/// glibc `strftime` over the subset of conversions the locale formats use.
fn strftime(fmt: &str, t: &LocalTime, locale: &Locale) -> String {
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = chars.next();
        let mut no_pad = false;
        if spec == Some('-') {
            no_pad = true;
            spec = chars.next();
        }
        let pad2 = |v: u32, fill: char| {
            if no_pad {
                v.to_string()
            } else if fill == '0' {
                format!("{v:02}")
            } else {
                format!("{v:>2}")
            }
        };
        let hour12 = if t.hour.is_multiple_of(12) {
            12
        } else {
            t.hour % 12
        };
        let second = 0u32;
        match spec {
            Some('d') => out.push_str(&pad2(t.day, '0')),
            Some('e') => out.push_str(&pad2(t.day, ' ')),
            Some('m') => out.push_str(&pad2(t.month, '0')),
            Some('Y') => out.push_str(&t.year.to_string()),
            Some('y') => out.push_str(&pad2(
                u32::try_from(t.year.rem_euclid(100)).unwrap_or(0),
                '0',
            )),
            Some('H') => out.push_str(&pad2(t.hour, '0')),
            Some('k') => out.push_str(&pad2(t.hour, ' ')),
            Some('I') => out.push_str(&pad2(hour12, '0')),
            Some('l') => out.push_str(&pad2(hour12, ' ')),
            Some('M') => out.push_str(&pad2(t.minute, '0')),
            Some('S') => out.push_str(&pad2(second, '0')),
            Some('p') => out.push_str(locale.am_pm[usize::from(t.hour >= 12)]),
            Some('P') => out.push_str(&locale.am_pm[usize::from(t.hour >= 12)].to_lowercase()),
            Some('T') => out.push_str(&strftime("%H:%M:%S", t, locale)),
            Some('R') => out.push_str(&strftime("%H:%M", t, locale)),
            Some('r') => out.push_str(&strftime(locale.t_fmt_ampm, t, locale)),
            Some('A') => out.push_str(locale.day[t.weekday()]),
            Some('B') => out.push_str(locale.mon[(t.month - 1) as usize]),
            Some('b') => out.push_str(locale.abmon[(t.month - 1) as usize]),
            // date.h hands time_put a std::tm with no zone: tm_zone null, tm_gmtoff 0
            Some('Z') => {}
            Some('z') => out.push_str("+0000"),
            Some(other) if other != '%' => {
                out.push('%');
                out.push(other);
            }
            _ => out.push('%'),
        }
    }
    out
}

/// Get the time from the provided date; `date_time` is in the format of 2015-05-06T08:00-05:00.
#[must_use]
pub fn get_localized_time(date_time: &str, locale: &Locale) -> String {
    if !date_time.contains('T') {
        return String::new();
    }

    let local_tp = parse_local_time(date_time).unwrap_or(LocalTime::EPOCH);
    let mut time = strftime(locale.t_fmt, &local_tp, locale);

    // seconds is too granular so we try to remove
    if !time.contains("PM") && !time.contains("AM") {
        if let Some(found) = time.rfind(':') {
            time.truncate(found);
        } else if let Some(found) = time.rfind('0') {
            // std::string::substr(0, found - 1); found == 0 wraps to npos and keeps everything
            if found > 0 {
                time = String::from_utf8_lossy(&time.as_bytes()[..found - 1]).into_owned();
            }
        }
    } else {
        time = time.replace(":00 ", " ");
        if time.starts_with('0') {
            time.remove(0);
        }
    }

    trim_ascii_whitespace(&time).to_owned()
}

/// Get the date from the provided date; `date_time` is in the format of 2015-05-06T08:00-05:00.
#[must_use]
pub fn get_localized_date(date_time: &str, locale: &Locale) -> String {
    if !date_time.contains('T') {
        return String::new();
    }
    let local_tp = parse_local_time(date_time).unwrap_or(LocalTime::EPOCH);
    strftime(locale.d_fmt, &local_tp, locale)
}

/// `boost::algorithm::trim` in the classic locale.
fn trim_ascii_whitespace(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b')
}

fn load_narrative_locales() -> Result<HashMap<String, NarrativeDictionary>, String> {
    let mut locales: HashMap<String, NarrativeDictionary> = HashMap::new();
    for (tag, json) in crate::locales::LOCALES_JSON {
        let narrative_pt: Value =
            serde_json::from_str(json).map_err(|e| format!("{tag}.json: {e}"))?;
        let narrative_dictionary = NarrativeDictionary::new(tag, &narrative_pt)?;
        let aliases: Vec<String> = match get_child(&narrative_pt, "aliases")? {
            Value::Array(a) => a.iter().map(config::ptree_data).collect(),
            Value::Object(m) => m.values().map(config::ptree_data).collect(),
            _ => Vec::new(),
        };
        locales
            .entry((*tag).to_owned())
            .or_insert_with(|| narrative_dictionary.clone());
        for name in aliases {
            if let Some(existing) = locales.get(&name) {
                return Err(format!(
                    "Alias '{name}' in json locale '{tag}' has duplicate with posix_locale '{}",
                    existing.get_locale().name()
                ));
            }
            locales.insert(name, narrative_dictionary.clone());
        }
    }
    Ok(locales)
}

/// Locale strings (language tags and their aliases) mapped to their narrative dictionaries.
///
/// # Panics
/// If the embedded locale JSON is malformed or two locales share an alias.
pub fn get_locales() -> &'static HashMap<String, NarrativeDictionary> {
    static LOCALES: OnceLock<HashMap<String, NarrativeDictionary>> = OnceLock::new();
    LOCALES.get_or_init(|| load_narrative_locales().unwrap_or_else(|e| panic!("{e}")))
}

/// Locale strings mapped to the JSON defining their dictionaries.
pub fn get_locales_json() -> &'static HashMap<String, String> {
    static JSON: OnceLock<HashMap<String, String>> = OnceLock::new();
    JSON.get_or_init(|| {
        crate::locales::LOCALES_JSON
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    })
}

/// Normalizes a BCP 47 language tag (`en_us` -> `en-US`).
///
/// # Panics
/// Never: the pattern is a valid constant.
#[must_use]
pub fn parse_string_into_locale(locale_string: &str) -> Bcp47Locale {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    // Normalize
    let source = locale_string.to_ascii_lowercase().replace('_', "-");

    let mut locale = Bcp47Locale::default();
    // std::regex's \b is an ASCII word boundary, hence (?-u)
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r"(?-u)^([a-z]{2,3})(?:-([a-z]{4}))?(?:-([a-z]{2}))?(?:-(x-[a-z0-9]{1,8}))?\b")
            .expect("valid regex")
    });
    if let Some(matches) = pattern.captures(&source) {
        if let Some(m) = matches.get(1) {
            m.as_str().clone_into(&mut locale.language);
            locale.langtag.clone_from(&locale.language);
        }
        if let Some(m) = matches.get(2) {
            let mut script = m.as_str().to_owned();
            if !script.is_empty() {
                script[..1].make_ascii_uppercase();
                locale.langtag.push('-');
                locale.langtag.push_str(&script);
            }
            locale.script = script;
        }
        if let Some(m) = matches.get(3) {
            let region = m.as_str().to_ascii_uppercase();
            if !region.is_empty() {
                locale.langtag.push('-');
                locale.langtag.push_str(&region);
            }
            locale.region = region;
        }
        if let Some(m) = matches.get(4) {
            m.as_str().clone_into(&mut locale.privateuse);
            if !locale.privateuse.is_empty() {
                locale.langtag.push('-');
                locale.langtag.push_str(&locale.privateuse);
            }
        }
    }
    locale
}

/// The OSRM modifier string for a turn lane direction.
#[must_use]
pub fn turn_lane_direction(turn_lane: u16) -> String {
    match turn_lane {
        K_TURN_LANE_REVERSE => K_MODIFIER_UTURN,
        K_TURN_LANE_SHARP_LEFT => K_MODIFIER_SHARP_LEFT,
        K_TURN_LANE_LEFT => K_MODIFIER_LEFT,
        K_TURN_LANE_SLIGHT_LEFT => K_MODIFIER_SLIGHT_LEFT,
        K_TURN_LANE_THROUGH => K_MODIFIER_STRAIGHT,
        K_TURN_LANE_SLIGHT_RIGHT => K_MODIFIER_SLIGHT_RIGHT,
        K_TURN_LANE_RIGHT => K_MODIFIER_RIGHT,
        K_TURN_LANE_SHARP_RIGHT => K_MODIFIER_SHARP_RIGHT,
        _ => "",
    }
    .to_owned()
}

/// `std::isspace || std::ispunct` in the classic locale, per byte.
fn is_separator(b: u8) -> bool {
    b == b' ' || matches!(b, b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r') || b.is_ascii_punctuation()
}

#[must_use]
pub fn get_word_count(street_name: &str) -> usize {
    let s = street_name.as_bytes();
    let mut word_count = 0;
    let mut pos = 0;
    while pos < s.len() {
        // Skip over space, white space, and punctuation
        while pos < s.len() && is_separator(s[pos]) {
            pos += 1;
        }
        // Word found - increment
        word_count += usize::from(pos < s.len());
        // Skip over letters in word
        while pos < s.len() && !is_separator(s[pos]) {
            pos += 1;
        }
    }
    word_count
}

/// The number of UTF-8 code points (bytes that are not continuation bytes).
#[must_use]
pub fn strlen_utf8(s: &str) -> usize {
    s.bytes().filter(|&c| (c & 0xC0) != 0x80).count()
}
