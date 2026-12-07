//! Port of `valhalla/odin/narrative_builder_factory.h` / `src/odin/narrative_builder_factory.cc`.

use proto::options::HasLanguage;
use proto::{Options, TripLeg};

use crate::markup_formatter::MarkupFormatter;
use crate::narrative_builder::NarrativeBuilder;
use crate::util::get_locales;

/// `Options::language()`: the empty string when unset.
fn language(options: &Options) -> &str {
    match &options.has_language {
        Some(HasLanguage::Language(language)) => language,
        None => "",
    }
}

pub struct NarrativeBuilderFactory;

impl NarrativeBuilderFactory {
    /// The narrative builder for `options.language`; the language picks the
    /// [`NarrativeLanguage`](crate::narrative_builder::NarrativeLanguage) variant.
    pub fn create<'a>(
        options: &'a Options,
        trip_path: Option<&'a TripLeg>,
        markup_formatter: &'a MarkupFormatter,
    ) -> Result<NarrativeBuilder<'a>, String> {
        // Get the locale dictionary
        let phrase_dictionary = get_locales()
            .get(language(options))
            // If language tag is not found then throw error
            .ok_or_else(|| "Invalid language tag.".to_owned())?;

        Ok(NarrativeBuilder::new(
            options,
            trip_path,
            phrase_dictionary,
            markup_formatter,
        ))
    }
}

/// The verbal alert approach instruction for `options.language` and `options.units`, as the OSRM
/// serializer forms `voiceInstructions`; like C++, `distance_km` is formatted in `options.units`.
///
/// # Panics
/// When `options.language` is not a known locale (C++ throws "Invalid language tag.").
pub fn form_verbal_alert_approach_instruction(
    options: &Options,
    distance_km: f32,
    verbal_cue: &str,
) -> String {
    let markup_formatter = MarkupFormatter::default();
    let mut narrative_builder = NarrativeBuilderFactory::create(options, None, &markup_formatter)
        .unwrap_or_else(|e| panic!("{e}"));
    narrative_builder.form_verbal_alert_approach_instruction(distance_km, verbal_cue)
}
