//! Port of `valhalla/odin/sign.h` / `src/odin/sign.cc`.

use baldr::street_name::{Pronunciation, StreetName};

/// One sign element (exit number, branch, toward, name, ...).
#[derive(Debug, Clone)]
pub struct Sign {
    text: String,
    is_route_number: bool,
    consecutive_count: u32,
    pronunciation: Option<Pronunciation>,
}

impl Sign {
    pub fn new(
        text: impl Into<String>,
        is_route_number: bool,
        pronunciation: Option<Pronunciation>,
    ) -> Self {
        Self {
            text: text.into(),
            is_route_number,
            consecutive_count: 0,
            pronunciation,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// True for reference route numbers such as `I 81 South` or `US 322 West`.
    pub fn is_route_number(&self) -> bool {
        self.is_route_number
    }

    /// The frequency of this sign within a set of consecutive signs.
    pub fn consecutive_count(&self) -> u32 {
        self.consecutive_count
    }

    pub fn set_consecutive_count(&mut self, consecutive_count: u32) {
        self.consecutive_count = consecutive_count;
    }

    pub fn pronunciation(&self) -> Option<&Pronunciation> {
        self.pronunciation.as_ref()
    }

    /// The sign as a street name, which is what the phoneme markup formatter consumes: C++ formats
    /// a sign and a street name through the same `(text, pronunciation)` path.
    pub fn as_street_name(&self) -> StreetName {
        StreetName::new(
            self.text.clone(),
            self.is_route_number,
            self.pronunciation.clone(),
        )
    }

    pub fn to_parameter_string(&self) -> String {
        format!(
            "std::make_tuple(\"{}\", {}, {})",
            self.text,
            u8::from(self.is_route_number),
            self.consecutive_count
        )
    }
}

impl PartialEq for Sign {
    fn eq(&self, rhs: &Self) -> bool {
        (self.consecutive_count == rhs.consecutive_count)
            && (self.is_route_number == rhs.is_route_number)
            && (self.text == rhs.text)
    }
}
