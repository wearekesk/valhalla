//! `MarkupFormatter` and BCP 47 parsing checks (no dedicated C++ test file; the C++ coverage is in
//! `test_route_with_pronunciations.cc` and `test_route_with_narrative_languages.cc`).

use baldr::street_name::{Pronunciation, StreetName};
use baldr::verbal_text_formatter::MarkupFormatter as _;
use odin::MarkupFormatter;
use odin::util::parse_string_into_locale;

fn formatter() -> MarkupFormatter {
    let config = config::Config::from_value(serde_json::json!({
        "odin": {"markup_formatter": {
            "markup_enabled": true,
            "phoneme_format": "<TEXTUAL_STRING> (<span class=<QUOTES>phoneme<QUOTES>>/<VERBAL_STRING>/</span>)"
        }}
    }))
    .unwrap();
    MarkupFormatter::new(&config)
}

#[test]
fn markup_formatter_phoneme_quotes() {
    let ipa = Pronunciation {
        alphabet: proto::pronunciation::Alphabet::KIpa as i32,
        value: "ˈmeɪn".to_owned(),
    };
    let name = StreetName::new("Main Street", false, Some(ipa));
    assert_eq!(
        formatter().format_phoneme_element(&name).as_deref(),
        Some("Main Street (<span class=\"phoneme\">/ˈmeɪn/</span>)")
    );

    let sampa = Pronunciation {
        alphabet: proto::pronunciation::Alphabet::KNtSampa as i32,
        value: "meIn".to_owned(),
    };
    assert_eq!(
        formatter()
            .format_phoneme_element_parts("Main Street", Some(&sampa))
            .as_deref(),
        Some("Main Street (<span class='phoneme'>/meIn/</span>)")
    );
}

#[test]
fn markup_formatter_disabled() {
    let mut f = formatter();
    f.set_markup_enabled(false);
    let ipa = Pronunciation {
        alphabet: proto::pronunciation::Alphabet::KIpa as i32,
        value: "x".to_owned(),
    };
    assert_eq!(f.format_phoneme_element_parts("Main", Some(&ipa)), None);
    assert_eq!(
        MarkupFormatter::default().format_phoneme_element_parts("Main", Some(&ipa)),
        None
    );
    assert_eq!(formatter().format_phoneme_element_parts("Main", None), None);
}

#[test]
fn bcp47_parse_string_into_locale() {
    let l = parse_string_into_locale("en_us");
    assert_eq!(l.langtag, "en-US");
    assert_eq!(l.language, "en");
    assert_eq!(l.region, "US");
    assert!(l.valid());

    let l = parse_string_into_locale("zh-hant-tw");
    assert_eq!(l.langtag, "zh-Hant-TW");
    assert_eq!(l.get_lang_script(), "zh-Hant");

    let l = parse_string_into_locale("en-US-x-pirate");
    assert_eq!(l.langtag, "en-US-x-pirate");
    assert_eq!(l.privateuse, "x-pirate");

    assert!(!parse_string_into_locale("1234").valid());
}
