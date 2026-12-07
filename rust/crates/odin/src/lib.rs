//! Maneuver generation and narrative (port of `valhalla/odin`, `src/odin`).

mod locales {
    include!(concat!(env!("OUT_DIR"), "/locales.rs"));
}

pub mod markup_formatter;
pub mod narrative_dictionary;
pub mod util;

pub use markup_formatter::MarkupFormatter;
pub use narrative_dictionary::NarrativeDictionary;
pub use util::get_locales;
