//! Port of `test/gurka/test_route_with_narrative_languages.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::options::Action;
use valhalla::odin::util::{get_locales, parse_string_into_locale};

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
                     D
                     |
                     |
                     |
                A----B----C
                     |
                     |
                     |
                     E

    ";

        let ways = gurka::ways! {
            "ABC" => {"highway" => "secondary", "name" => "Second Avenue"},
            "DBE" => {"highway" => "primary", "name" => "Main Street"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(-82.68811, 40.22535),
        );
        let admin = format!(
            "{}test/data/language_admin.sqlite",
            test_utils::source_dir()
        );
        buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_route_with_narrative_languages",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

/// The language tag and the expected "Turn right onto Main Street." text instruction.
const LANG_PHRASE: &[(&str, &str)] = &[
    ("ar", "Turn اليمين onto Main Street."),
    ("ar-SA", "Turn اليمين onto Main Street."),
    ("bg", "Завийте на дясно по Main Street."),
    ("bg-BG", "Завийте на дясно по Main Street."),
    ("ca", "Gira a la dreta cap a Main Street."),
    ("ca-ES", "Gira a la dreta cap a Main Street."),
    ("cs", "Odbočte vpravo na Main Street."),
    ("cs-CZ", "Odbočte vpravo na Main Street."),
    ("da", "Drej til højre ind på Main Street."),
    ("da-DK", "Drej til højre ind på Main Street."),
    ("de", "Rechts auf Main Street abbiegen."),
    ("de-DE", "Rechts auf Main Street abbiegen."),
    ("el", "Στρίψτε δεξιά στη Main Street."),
    ("el-GR", "Στρίψτε δεξιά στη Main Street."),
    ("en-AU", "Turn right onto Main Street."),
    ("au", "Turn right onto Main Street."),
    ("en-GB", "Turn right onto Main Street."),
    ("en", "Turn right onto Main Street."),
    ("en-US", "Turn right onto Main Street."),
    (
        "en-x-pirate",
        "Turn starboard onto Main Street me hearties.",
    ),
    (
        "en-US-x-pirate",
        "Turn starboard onto Main Street me hearties.",
    ),
    ("es", "Gire a la derecha hacia Main Street."),
    ("es-ES", "Gire a la derecha hacia Main Street."),
    ("et", "Pööra paremal Main Street teele."),
    ("et-EE", "Pööra paremal Main Street teele."),
    ("fi", "Käänny oikealle kadulle Main Street."),
    ("fi-FI", "Käänny oikealle kadulle Main Street."),
    ("fr", "Tournez à droite dans Main Street."),
    ("fr-FR", "Tournez à droite dans Main Street."),
    ("he", "פנה ימינה אל Main Street."),
    ("he-IL", "פנה ימינה אל Main Street."),
    ("hi", "Main Street पर दाएँ मुड़ें."),
    ("hi-IN", "Main Street पर दाएँ मुड़ें."),
    ("hu", "Forduljon jobbra a(z) Main Street utcára."),
    ("hu-HU", "Forduljon jobbra a(z) Main Street utcára."),
    ("it", "Svolta a destra su Main Street."),
    ("it-IT", "Svolta a destra su Main Street."),
    ("ja", "右方向です。その先Main Streetです。"),
    ("ja-JP", "右方向です。その先Main Streetです。"),
    ("ko", "Main Street에서 우회전"),
    ("ko-KR", "Main Street에서 우회전"),
    ("mn", "баруун эргээд Main Street руу ор."),
    ("mn-MN", "баруун эргээд Main Street руу ор."),
    ("nb", "Ta til høyre inn på Main Street."),
    ("nb-NO", "Ta til høyre inn på Main Street."),
    ("nl", "Sla rechtsaf naar Main Street."),
    ("nl-NL", "Sla rechtsaf naar Main Street."),
    ("pl", "Skręć w prawo w Main Street."),
    ("pl-PL", "Skręć w prawo w Main Street."),
    ("pt-BR", "Vire à direita para Main Street."),
    ("pt", "Vire à direita em direção à Main Street."),
    ("pt-PT", "Vire à direita em direção à Main Street."),
    ("ro", "Virează la dreapta pe Main Street."),
    ("ro-RO", "Virează la dreapta pe Main Street."),
    ("ru", "Поверните направо на Main Street."),
    ("ru-RU", "Поверните направо на Main Street."),
    ("sk", "Odbočte vpravo na Main Street."),
    ("sk-SK", "Odbočte vpravo na Main Street."),
    ("sl", "Zavijte desno na Main Street."),
    ("sl-SI", "Zavijte desno na Main Street."),
    ("sv", "Sväng höger in på Main Street."),
    ("sv-SE", "Sväng höger in på Main Street."),
    ("tr", "Main Street yönüne sağa dönün."),
    ("tr-TR", "Main Street yönüne sağa dönün."),
    ("uk", "Поверніть праворуч на Main Street."),
    ("uk-UA", "Поверніть праворуч на Main Street."),
    ("vi", "Rẽ phải vào Main Street."),
    ("vi-VN", "Rẽ phải vào Main Street."),
    ("zh", "右转进入Main Street。"),
    ("zh-CN", "右转进入Main Street。"),
];

#[test]
fn route_with_narrative_languages_check_language_count() {
    map();
    // Verify that the language/phrase test count matches the narrative locale count
    assert_eq!(get_locales().len(), LANG_PHRASE.len());
}

#[test]
fn route_with_narrative_languages_check_language_bcp47_compliant() {
    map();
    for langtag in get_locales().keys() {
        // Verify that the narrative locale is IETF BCP47 compliant
        let parsed_bcp47_langtag = parse_string_into_locale(langtag).langtag;
        assert_eq!(*langtag, parsed_bcp47_langtag);
    }
}

#[test]
fn route_with_narrative_languages_check_right_turn_per_language() {
    let map = map();
    for (lang, phrase) in LANG_PHRASE {
        let result = gurka::do_action_waypoints(
            Action::Route,
            map,
            &["A", "E"],
            "auto",
            [("/language", *lang)],
            None,
            None,
            "break",
            None,
        );
        gurka::assert::raw::expect_path(&result, &["Second Avenue", "Main Street"], "");

        // Verify "Turn right onto Main Street."
        let maneuver_index = 1;
        assert_eq!(
            result.directions.as_ref().unwrap().routes[0].legs[0].maneuver[maneuver_index]
                .text_instruction,
            *phrase,
            ">>LANG_TAG={lang}"
        );
    }
}
