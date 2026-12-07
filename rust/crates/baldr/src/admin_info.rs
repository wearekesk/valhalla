//! Port of `valhalla/baldr/admininfo.h`: the string form of an admin record.

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AdminInfo {
    country_text: String,
    state_text: String,
    country_iso: String,
    state_iso: String,
}

impl AdminInfo {
    #[must_use]
    pub fn new(country_text: &str, state_text: &str, country_iso: &str, state_iso: &str) -> Self {
        Self {
            country_text: country_text.to_string(),
            state_text: state_text.to_string(),
            country_iso: country_iso.to_string(),
            state_iso: state_iso.to_string(),
        }
    }

    #[must_use]
    pub fn country_text(&self) -> &str {
        &self.country_text
    }

    #[must_use]
    pub fn state_text(&self) -> &str {
        &self.state_text
    }

    #[must_use]
    pub fn country_iso(&self) -> &str {
        &self.country_iso
    }

    #[must_use]
    pub fn state_iso(&self) -> &str {
        &self.state_iso
    }
}

impl std::hash::Hash for AdminInfo {
    /// `AdminInfoHasher`: hash of `country_iso + country_text + state_iso + state_text`.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let mut s = String::with_capacity(
            self.country_iso.len()
                + self.country_text.len()
                + self.state_iso.len()
                + self.state_text.len(),
        );
        s.push_str(&self.country_iso);
        s.push_str(&self.country_text);
        s.push_str(&self.state_iso);
        s.push_str(&self.state_text);
        s.hash(state);
    }
}
