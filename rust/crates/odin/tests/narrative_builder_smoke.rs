//! Sanity checks of the narrative builder; the full `test/narrativebuilder.cc` port lives in
//! `narrativebuilder.rs`.

use odin::maneuver::Maneuver;
use odin::narrative_builder::{NarrativeBuilder, NarrativeLanguage};
use odin::{
    MarkupFormatter, NarrativeBuilderFactory, form_verbal_alert_approach_instruction, get_locales,
};
use proto::Options;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::{HasLanguage, Units};

fn options(language: &str, units: Units) -> Options {
    Options {
        units: units as i32,
        has_language: Some(HasLanguage::Language(language.to_owned())),
        ..Default::default()
    }
}

fn post_maneuver(street: &str, kilometers: f32) -> Maneuver {
    let mut maneuver = Maneuver::new();
    maneuver.set_street_names_from_pairs([(street, false)]);
    maneuver.set_length(kilometers);
    maneuver.set_type(ManeuverType::KRight);
    maneuver
}

fn verbal_post(language: &str, units: Units, kilometers: f32, include_names: bool) -> String {
    let options = options(language, units);
    let markup = MarkupFormatter::default();
    let mut nb = NarrativeBuilderFactory::create(&options, None, &markup).unwrap();
    let mut maneuver = post_maneuver("Main Street", kilometers);
    nb.form_verbal_post_transition_instruction(&mut maneuver, include_names, 2, ", ")
}

#[test]
fn narrative_builder_smoke_verbal_alert_approach() {
    let km = options("en-US", Units::Kilometers);
    assert_eq!(
        form_verbal_alert_approach_instruction(&km, 0.125, "Turn right onto Main Street."),
        "In 100 meters, Turn right onto Main Street."
    );
    assert_eq!(
        form_verbal_alert_approach_instruction(&km, 3.0, "Take exit 9 on the left."),
        "In 3 kilometers, Take exit 9 on the left."
    );
    let mi = options("en-US", Units::Miles);
    assert_eq!(
        form_verbal_alert_approach_instruction(&mi, 0.125, "Turn right onto Main Street"),
        "In 700 feet, Turn right onto Main Street"
    );
    assert_eq!(
        form_verbal_alert_approach_instruction(&mi, 0.25, "Turn right onto Main Street"),
        "In a quarter mile, Turn right onto Main Street"
    );
    assert_eq!(
        form_verbal_alert_approach_instruction(&mi, 2.0, "Take exit 3 26."),
        "In 2 miles, Take exit 3 26."
    );
}

#[test]
fn narrative_builder_smoke_lengths() {
    let en = |km, names| verbal_post("en-US", Units::Kilometers, km, names);
    assert_eq!(en(4.0, false), "Continue for 4 kilometers.");
    assert_eq!(en(3.4, false), "Continue for 3 kilometers.");
    assert_eq!(en(2.8, true), "Continue on Main Street for 3 kilometers.");
    assert_eq!(en(2.3, false), "Continue for 2.5 kilometers.");
    assert_eq!(en(1.3, false), "Continue for 1.5 kilometers.");
    assert_eq!(en(0.95, false), "Continue for 1 kilometer.");
    assert_eq!(en(0.85, false), "Continue for 900 meters.");
    assert_eq!(en(0.35, false), "Continue for 400 meters.");
    assert_eq!(en(0.004, false), "Continue for less than 10 meters.");

    // 1 mile = 1.609344 km
    let mi = |miles: f32| verbal_post("en-US", Units::Miles, miles / 0.621_371, false);
    assert_eq!(mi(1.5), "Continue for 1.5 miles.");
    assert_eq!(mi(0.5), "Continue for a half mile.");
    assert_eq!(mi(0.1), "Continue for 500 feet.");

    // The locale decimal separator applies to the fractional kilometers.
    let de = verbal_post("de-DE", Units::Kilometers, 1.5, false);
    assert!(de.contains("1,5"), "{de}");
}

#[test]
fn narrative_builder_smoke_language_variants() {
    let locales = get_locales();
    let options = options("en-US", Units::Kilometers);
    let markup = MarkupFormatter::default();
    for (tag, language) in [
        ("cs-CZ", NarrativeLanguage::CsCz),
        ("hi-IN", NarrativeLanguage::HiIn),
        ("it-IT", NarrativeLanguage::ItIt),
        ("ru-RU", NarrativeLanguage::RuRu),
        ("en-US", NarrativeLanguage::Default),
    ] {
        let nb = NarrativeBuilder::new(&options, None, &locales[tag], &markup);
        assert_eq!(nb.language, language);
        assert_eq!(
            nb.articulated_preposition_enabled,
            language == NarrativeLanguage::ItIt
        );
    }

    let mut cs = NarrativeBuilder::new(&options, None, &locales["cs-CZ"], &markup);
    assert_eq!(cs.get_plural_category(1), "one");
    assert_eq!(cs.get_plural_category(3), "few");
    assert_eq!(cs.get_plural_category(5), "other");
    let mut ru = NarrativeBuilder::new(&options, None, &locales["ru-RU"], &markup);
    assert_eq!(ru.get_plural_category(21), "one");
    assert_eq!(ru.get_plural_category(22), "few");
    assert_eq!(ru.get_plural_category(12), "other");
    let mut hi = NarrativeBuilder::new(&options, None, &locales["hi-IN"], &markup);
    assert_eq!(hi.get_plural_category(1), "other");

    let mut it = NarrativeBuilder::new(&options, None, &locales["it-IT"], &markup);
    let mut text = "Gira a destra su il ponte e su la strada.".to_owned();
    it.form_articulated_prepositions(&mut text);
    assert_eq!(text, "Gira a destra sul ponte e sulla strada.");
}

#[test]
fn narrative_builder_smoke_build_turns_and_multi_cue() {
    let options = options("en-US", Units::Miles);
    let markup = MarkupFormatter::default();
    let mut nb = NarrativeBuilderFactory::create(&options, None, &markup).unwrap();

    let mut first = post_maneuver("North Plum Street", 0.06);
    first.set_type(ManeuverType::KLeft);
    first.set_basic_time(5.0);
    let mut second = post_maneuver("East Fulton Street", 0.12);
    second.set_type(ManeuverType::KLeft);
    second.set_basic_time(30.0);
    let mut maneuvers = vec![first, second];
    nb.build(&mut maneuvers);

    assert_eq!(
        maneuvers[0].instruction(),
        "Turn left onto North Plum Street."
    );
    assert_eq!(
        maneuvers[0].verbal_succinct_transition_instruction(),
        "Turn left. Then Turn left onto East Fulton Street."
    );
    assert_eq!(
        maneuvers[0].verbal_transition_alert_instruction(),
        "Turn left onto North Plum Street."
    );
    assert_eq!(
        maneuvers[0].verbal_pre_transition_instruction(),
        "Turn left onto North Plum Street. Then Turn left onto East Fulton Street."
    );
    assert_eq!(
        maneuvers[0].verbal_post_transition_instruction(),
        "Continue for 200 feet."
    );
    assert!(maneuvers[0].imminent_verbal_multi_cue());
    assert_eq!(
        maneuvers[1].instruction(),
        "Turn left onto East Fulton Street."
    );
    assert_eq!(
        maneuvers[1].verbal_post_transition_instruction(),
        "Continue for 400 feet."
    );
}

#[test]
fn narrative_builder_smoke_invalid_language() {
    let options = options("xx-XX", Units::Kilometers);
    let markup = MarkupFormatter::default();
    let err = NarrativeBuilderFactory::create(&options, None, &markup).unwrap_err();
    assert_eq!(err, "Invalid language tag.");
}
