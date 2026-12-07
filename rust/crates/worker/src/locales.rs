//! The narrative locales `ParseApi` accepts as `language`: the names and aliases of
//! `../locales/*.json`, i.e. the keys of `odin::get_locales()`.

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// Whether `odin::get_locales()` has `language`.
#[must_use]
pub fn is_supported_locale(language: &str) -> bool {
    LOCALE_NAMES.contains(&language)
}

/// Every locale name and alias.
#[must_use]
pub fn locale_names() -> &'static [&'static str] {
    LOCALE_NAMES
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_and_aliases() {
        for l in [
            "en-US",
            "en",
            "de-DE",
            "de",
            "pt-BR",
            "en-US-x-pirate",
            "en-x-pirate",
            "au",
        ] {
            assert!(super::is_supported_locale(l), "{l}");
        }
        assert!(!super::is_supported_locale("pt-br"));
        assert!(!super::is_supported_locale("xx"));
    }
}
