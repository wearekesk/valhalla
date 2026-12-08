//! Port of `test/util_odin.cc`.
//!
//! C++ formats through the host C library's locales, so its expectations differ between glibc and
//! macOS. The Rust port carries glibc's `LC_TIME` data and produces the glibc (Linux) results on
//! every platform; those are the expectations asserted here.

use std::collections::BTreeSet;

use odin::util::{
    Locale, get_locales, get_locales_json, get_localized_date, get_localized_time, get_word_count,
    strlen_utf8,
};
use regex::Regex;
use serde_json::Value;

#[test]
fn util_odin_test_get_locales() {
    let init = get_locales();
    assert!(
        !init.is_empty(),
        "Should be at least one parsable test json file"
    );
    assert!(
        init.contains_key("en-US"),
        "Should find 'en-US' locales file"
    );
}

fn try_get_formatted_time(date_time: &str, expected_date_time: &str, locale: &Locale) {
    let localized_time = get_localized_time(date_time, locale);
    assert_eq!(
        localized_time,
        expected_date_time,
        "locale {}",
        locale.name()
    );
}

fn try_get_formatted_date(date_time: &str, expected_date_time: &str, locale: &Locale) {
    let localized_date = get_localized_date(date_time, locale);
    assert_eq!(
        localized_date,
        expected_date_time,
        "locale {}",
        locale.name()
    );
}

fn try_get_word_count(street_name: &str, expected_word_count: usize) {
    let word_count = get_word_count(street_name);
    assert_eq!(
        word_count, expected_word_count,
        "{street_name} :: Word Count :: {word_count}"
    );
}

fn try_get_strlen_utf8(street_name: &str, expected_strlen: usize) {
    let length = strlen_utf8(street_name);
    assert_eq!(
        length, expected_strlen,
        "{street_name} :: Length :: {length}"
    );
}

fn locale(name: &str) -> Locale {
    Locale::new(name).unwrap_or_else(|| panic!("locale not found: {name}"))
}

#[test]
fn util_odin_test_time() {
    try_get_formatted_time("2014-01-02T23:59-05:00", "23:59", &Locale::classic());

    let locale_en = locale("en_US.UTF-8");
    try_get_formatted_time("20140101", "", &locale_en);
    try_get_formatted_time("Blah", "", &locale_en);
    // glibc uses 12-hour format with AM/PM for en_US.UTF-8
    try_get_formatted_time("2014-01-02T23:59-05:00", "11:59 PM", &locale_en);
    try_get_formatted_time("2014-01-02T17:01-05:00", "5:01 PM", &locale_en);
    try_get_formatted_time("2014-01-02T15:00-05:00", "3:00 PM", &locale_en);
    try_get_formatted_time("2014-01-02T22:00-05:00", "10:00 PM", &locale_en);
    try_get_formatted_time("2014-01-02T12:00-05:00", "12:00 PM", &locale_en);

    for name in ["de_DE.UTF-8", "cs_CZ.UTF-8", "it_IT.UTF-8", "ru_RU.UTF-8"] {
        let l = locale(name);
        try_get_formatted_time("20140101", "", &l);
        try_get_formatted_time("Blah", "", &l);
        try_get_formatted_time("2014-01-02T23:59+01:00", "23:59", &l);
        try_get_formatted_time("2014-01-02T17:01+01:00", "17:01", &l);
        try_get_formatted_time("2014-01-02T15:00+01:00", "15:00", &l);
        try_get_formatted_time("2014-01-02T22:00+01:00", "22:00", &l);
        try_get_formatted_time("2014-01-02T12:00+01:00", "12:00", &l);
    }
}

#[test]
fn util_odin_test_date() {
    // The "C" locale formats dates the same on all platforms
    try_get_formatted_date("2014-11-13T07:01-05:00", "11/13/14", &Locale::classic());

    let l = locale("en_US.UTF-8");
    try_get_formatted_date("20140101", "", &l);
    try_get_formatted_date("Blah", "", &l);
    try_get_formatted_date("2014-11-13T07:01-05:00", "11/13/2014", &l);
    try_get_formatted_date("2015-10-25T15:00-05:00", "10/25/2015", &l);
    try_get_formatted_date("2015-12-13T15:00-05:00", "12/13/2015", &l);

    let l = locale("de_DE.UTF-8");
    try_get_formatted_date("20140101", "", &l);
    try_get_formatted_date("Blah", "", &l);
    try_get_formatted_date("2014-11-13T07:01+01:00", "13.11.2014", &l);
    try_get_formatted_date("2015-10-25T15:00+01:00", "25.10.2015", &l);
    try_get_formatted_date("2015-12-13T15:00+01:00", "13.12.2015", &l);

    let l = locale("cs_CZ.UTF-8");
    try_get_formatted_date("20140101", "", &l);
    try_get_formatted_date("Blah", "", &l);
    try_get_formatted_date("2014-11-13T07:01+01:00", "13.11.2014", &l);
    try_get_formatted_date("2015-10-25T15:00+01:00", "25.10.2015", &l);
    try_get_formatted_date("2015-12-13T15:00+01:00", "13.12.2015", &l);

    let l = locale("it_IT.UTF-8");
    try_get_formatted_date("20140101", "", &l);
    try_get_formatted_date("Blah", "", &l);
    try_get_formatted_date("2014-11-13T07:01+01:00", "13/11/2014", &l);
    try_get_formatted_date("2015-10-25T15:00+01:00", "25/10/2015", &l);
    try_get_formatted_date("2015-12-13T15:00+01:00", "13/12/2015", &l);

    let l = locale("ru_RU.UTF-8");
    try_get_formatted_date("20140101", "", &l);
    try_get_formatted_date("Blah", "", &l);
    try_get_formatted_date("2014-11-13T07:01+01:00", "13.11.2014", &l);
    try_get_formatted_date("2015-10-25T15:00+01:00", "25.10.2015", &l);
    try_get_formatted_date("2015-12-13T15:00+01:00", "13.12.2015", &l);
}

/// ptree children of a JSON node: object members, or array elements with empty keys.
fn children(v: &Value) -> Vec<(String, &Value)> {
    match v {
        Value::Object(m) => m.iter().map(|(k, x)| (k.clone(), x)).collect(),
        Value::Array(a) => a.iter().map(|x| (String::new(), x)).collect(),
        _ => Vec::new(),
    }
}

fn get_child<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(v, |node, key| node.as_object().and_then(|m| m.get(key)))
}

#[test]
fn util_odin_test_supported_locales() {
    // crack open english
    let jsons = get_locales_json();
    let en_us_json = jsons.get("en-US").expect("No en-US found!");
    let en_us: Value = serde_json::from_str(en_us_json).unwrap();
    let tag_pattern = Regex::new("(<[A-Z_0-9]+>)").unwrap();

    // look at each one
    for (locale_name, json) in jsons {
        if locale_name == "en-US" {
            continue;
        }
        let other: Value = serde_json::from_str(json).unwrap();

        // check the locale is supported
        let posix_locale = config::ptree_data(get_child(&other, "posix_locale").unwrap());
        assert!(
            Locale::new(&posix_locale).is_some(),
            "Locale not found for: {posix_locale}"
        );

        // check each instruction
        for (instruction_key, instruction) in children(get_child(&en_us, "instructions").unwrap()) {
            let other_inst = get_child(&other, &format!("instructions.{instruction_key}"))
                .unwrap_or_else(|| panic!("No such node (instructions.{instruction_key})"));
            // check the number of things in each thing
            for (sub_key, sub) in children(instruction) {
                let other_sub = get_child(other_inst, &sub_key);
                assert!(
                    other_sub.is_some(),
                    "Missing: {locale_name}::{instruction_key}.{sub_key}"
                );
                let other_sub = other_sub.unwrap();
                // Check for "transit_stop_count_labels.other" - it must be present for all
                if sub_key == "transit_stop_count_labels" {
                    assert!(
                        get_child(other_sub, "other").is_some(),
                        "Missing: {locale_name}::{instruction_key}.{sub_key}.other"
                    );
                    continue; // Skip the other checks
                }
                assert_eq!(
                    children(sub).len(),
                    children(other_sub).len(),
                    "Wrong number of elements in {locale_name}::{instruction_key}.{sub_key}"
                );
                // check the keys
                let keys: BTreeSet<String> = children(sub).into_iter().map(|(k, _)| k).collect();
                let other_keys: BTreeSet<String> =
                    children(other_sub).into_iter().map(|(k, _)| k).collect();
                assert_eq!(
                    keys, other_keys,
                    "Wrong keys in {locale_name}::{instruction_key}.{sub_key}"
                );
            }
            // check the phrases
            for (phrase_key, phrase) in children(get_child(instruction, "phrases").unwrap()) {
                let other_phrase = config::ptree_data(
                    get_child(other_inst, &format!("phrases.{phrase_key}"))
                        .unwrap_or_else(|| panic!("No such node (phrases.{phrase_key})")),
                );
                // parse out tags from phrase, and check for them; std::regex_search finds the
                // first tag only
                let str = config::ptree_data(phrase);
                if let Some(m) = tag_pattern.captures(&str) {
                    for tag in m.iter().flatten() {
                        assert!(
                            other_phrase.contains(tag.as_str()),
                            "Couldn't find {} in {locale_name}::{instruction_key}.phrases.{phrase_key}",
                            tag.as_str()
                        );
                    }
                }
            }
        }
    }
}

/// glibc 2.39 `localedata/locales` fields that differ from a naive guess.
#[test]
fn util_odin_glibc_lc_time() {
    // t_fmt "%k:%M:%S"
    let l = locale("bg_BG.UTF-8");
    try_get_formatted_time("2014-01-02T23:59+02:00", "23:59", &l);
    try_get_formatted_time("2014-01-02T09:05+02:00", "9:05", &l);
    // t_fmt "%T", not "%r"
    try_get_formatted_time("2014-01-02T23:59+02:00", "23:59", &locale("el_GR.UTF-8"));
    // t_fmt "kl. %H.%M %z": no ':', so C++ cuts before the last '0'
    let l = locale("nb_NO.UTF-8");
    try_get_formatted_time("2014-01-02T23:59+01:00", "kl. 23.59 +00", &l);
    try_get_formatted_date("2014-11-13T07:01+01:00", "13. nov. 2014", &l);

    // d_fmt "%-d.%-m.%Y", "%-d/%-m/%y", "%d-%m-%Y"
    try_get_formatted_date("2015-01-05T15:00+01:00", "5.1.2015", &locale("cs_CZ.UTF-8"));
    try_get_formatted_date("2015-01-05T15:00+01:00", "5/1/15", &locale("ca_ES.UTF-8"));
    try_get_formatted_date(
        "2014-11-13T07:01+01:00",
        "13-11-2014",
        &locale("da_DK.UTF-8"),
    );

    // d_fmt "%A %e %B %Y" with the Gregorian month names (and the tatweel in Friday)
    let l = locale("ar_SA.UTF-8");
    try_get_formatted_date("2014-11-13T07:01+03:00", "الخميس 13 نوفمبر 2014", &l);
    try_get_formatted_date("2014-11-14T07:01+03:00", "الجمعـة 14 نوفمبر 2014", &l);
}

#[test]
fn util_odin_glibc_lc_numeric() {
    let numeric = |name: &str| {
        let l = locale(name);
        (l.decimal_point(), l.thousands_sep(), l.grouping().to_vec())
    };
    // empty thousands_sep or grouping -1: no grouping
    for name in ["ar_SA", "bg_BG", "el_GR", "pt_PT", "sl_SI"] {
        let (_, sep, grouping) = numeric(&format!("{name}.UTF-8"));
        assert_eq!((sep, grouping.is_empty()), (None, true), "{name}");
    }
    assert_eq!(numeric("hu_HU.UTF-8"), (',', Some('.'), vec![3]));
    assert_eq!(numeric("hi_IN.UTF-8"), ('.', Some(','), vec![3]));
    // U+202F narrowed to a space by libstdc++
    assert_eq!(numeric("fr_FR.UTF-8"), (',', Some(' '), vec![3]));
    assert_eq!(numeric("en_US.UTF-8"), ('.', Some(','), vec![3]));
}

#[test]
fn util_odin_test_streetname_string_check() {
    let street_name = "Carretera de Santa Agnès de Malanyanes al Coll";
    try_get_word_count(street_name, 8);
    try_get_strlen_utf8(street_name, 46);

    let street_name = "Calle de la Virgen de la Cabeza";
    try_get_word_count(street_name, 7);
    try_get_strlen_utf8(street_name, 31);

    let street_name = "Calle del Arroyo de Pozuelo";
    try_get_word_count(street_name, 5);
    try_get_strlen_utf8(street_name, 27);

    let street_name = "Avenue du Duc de Dantzig";
    try_get_word_count(street_name, 5);
    try_get_strlen_utf8(street_name, 24);

    let street_name = "Богданова вулиця";
    try_get_word_count(street_name, 2);
    try_get_strlen_utf8(street_name, 16);

    let street_name = "Щепкіна вулиця/Schepkina Street";
    try_get_word_count(street_name, 4);
    try_get_strlen_utf8(street_name, 31);

    let street_name = "Набережна Заводська вулиця";
    try_get_word_count(street_name, 3);
    try_get_strlen_utf8(street_name, 26);

    let street_name = "BV-5105";
    try_get_word_count(street_name, 2);
    try_get_strlen_utf8(street_name, 7);

    let street_name = "East Van Buren Street";
    try_get_word_count(street_name, 4);
    try_get_strlen_utf8(street_name, 21);

    let street_name = "246/玉川通り/一般国道246号/Tamagawa-dori";
    try_get_word_count(street_name, 5);
    try_get_strlen_utf8(street_name, 31);

    let street_name = "三田3丁目";
    try_get_word_count(street_name, 1);
    try_get_strlen_utf8(street_name, 5);
}
