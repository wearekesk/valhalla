//! Port of `valhalla/odin/markup_formatter.h` and `src/odin/markup_formatter.cc`.

use baldr::street_name::{Pronunciation, StreetName};
use proto::pronunciation::Alphabet;

const K_QUOTES_TAG: &str = "<QUOTES>";
const K_PHONETIC_ALPHABET_TAG: &str = "<PHONETIC_ALPHABET>";
const K_TEXTUAL_STRING_TAG: &str = "<TEXTUAL_STRING>";
const K_VERBAL_STRING_TAG: &str = "<VERBAL_STRING>";
const K_SINGLE_QUOTES: &str = "'";
const K_DOUBLE_QUOTES: &str = "\"";

/// # Panics
/// For an alphabet without a name (`kNone` or an unknown value), where C++ throws.
fn pronunciation_alphabet_to_string(alphabet: i32) -> &'static str {
    match Alphabet::try_from(alphabet) {
        Ok(Alphabet::KIpa) => "ipa",
        Ok(Alphabet::KKatakana) => "katakana",
        Ok(Alphabet::KJeita) => "jeita",
        Ok(Alphabet::KNtSampa) => "nt-sampa",
        _ => panic!("Missing value in protobuf Pronunciation_Alphabet enum to string"),
    }
}

/// Formats phoneme markup for street names and signs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkupFormatter {
    markup_enabled: bool,
    phoneme_format: String,
}

impl MarkupFormatter {
    /// `MarkupFormatter(config)`: reads `odin.markup_formatter.{markup_enabled,phoneme_format}`.
    #[must_use]
    pub fn new(config: &config::Config) -> Self {
        Self {
            markup_enabled: config.get_or("odin.markup_formatter.markup_enabled", false),
            phoneme_format: config.get_or("odin.markup_formatter.phoneme_format", String::new()),
        }
    }

    #[must_use]
    pub fn markup_enabled(&self) -> bool {
        self.markup_enabled
    }

    pub fn set_markup_enabled(&mut self, markup_enabled: bool) {
        self.markup_enabled = markup_enabled;
    }

    /// `FormatPhonemeElement(const Sign&)` on the sign's text and pronunciation.
    #[must_use]
    pub fn format_phoneme_element_parts(
        &self,
        text: &str,
        pronunciation: Option<&Pronunciation>,
    ) -> Option<String> {
        if self.markup_enabled()
            && let Some(pronunciation) = pronunciation
        {
            let phoneme_markup_string = self.format_phoneme_element_text(text, pronunciation);
            if !phoneme_markup_string.is_empty() {
                return Some(phoneme_markup_string);
            }
        }
        None
    }

    #[must_use]
    pub fn phoneme_format(&self) -> &str {
        &self.phoneme_format
    }

    fn use_single_quotes(alphabet: i32) -> bool {
        alphabet == Alphabet::KNtSampa as i32
    }

    fn format_quotes(markup_string: &str, alphabet: i32) -> String {
        if Self::use_single_quotes(alphabet) {
            markup_string.replace(K_QUOTES_TAG, K_SINGLE_QUOTES)
        } else {
            markup_string.replace(K_QUOTES_TAG, K_DOUBLE_QUOTES)
        }
    }

    fn format_phoneme_element_text(
        &self,
        textual_string: &str,
        pronunciation: &Pronunciation,
    ) -> String {
        let phoneme_markup_string =
            Self::format_quotes(self.phoneme_format(), pronunciation.alphabet);
        phoneme_markup_string
            .replace(
                K_PHONETIC_ALPHABET_TAG,
                pronunciation_alphabet_to_string(pronunciation.alphabet),
            )
            .replace(K_TEXTUAL_STRING_TAG, textual_string)
            .replace(K_VERBAL_STRING_TAG, &pronunciation.value)
    }
}

impl baldr::verbal_text_formatter::MarkupFormatter for MarkupFormatter {
    fn format_phoneme_element(&self, street_name: &StreetName) -> Option<String> {
        self.format_phoneme_element_parts(street_name.value(), street_name.pronunciation())
    }
}
