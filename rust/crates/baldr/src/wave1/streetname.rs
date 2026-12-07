//! Port of `streetname.h`, `streetname_us.h`, `streetnames.h`, `streetnames_us.h` and
//! `streetnames_factory.h` (+ their `.cc`).
//!
//! The C++ class hierarchy (`StreetName` / `StreetNameUs`, `StreetNames` / `StreetNamesUs`) is a
//! [`NameLocale`] tag on each value; the virtual methods dispatch on it.

use super::verbal_text_formatter::{MarkupFormatter, VerbalTextFormatter};

/// Which `StreetName(s)` subclass an object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NameLocale {
    /// `StreetName` / `StreetNames`
    #[default]
    Generic,
    /// `StreetNameUs` / `StreetNamesUs`
    Us,
}

/// `baldr::Pronunciation`; `alphabet` holds the `valhalla::Pronunciation_Alphabet` proto value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pronunciation {
    pub alphabet: i32,
    pub value: String,
}

const PRE_DIRS: [&str; 8] = [
    "North ",
    "East ",
    "South ",
    "West ",
    "Northeast ",
    "Southeast ",
    "Southwest ",
    "Northwest ",
];
const POST_DIRS: [&str; 8] = [
    " North",
    " East",
    " South",
    " West",
    " Northeast",
    " Southeast",
    " Southwest",
    " Northwest",
];
const POST_CARDINAL_DIRS: [&str; 4] = [" North", " East", " South", " West"];

#[derive(Debug, Clone)]
pub struct StreetName {
    value: String,
    is_route_number: bool,
    pronunciation: Option<Pronunciation>,
    locale: NameLocale,
}

impl PartialEq for StreetName {
    fn eq(&self, rhs: &Self) -> bool {
        self.value == rhs.value && self.is_route_number == rhs.is_route_number
    }
}

impl StreetName {
    /// `StreetName(value, is_route_number, pronunciation)`
    #[must_use]
    pub fn new(
        value: impl Into<String>,
        is_route_number: bool,
        pronunciation: Option<Pronunciation>,
    ) -> Self {
        Self::with_locale(value, is_route_number, pronunciation, NameLocale::Generic)
    }

    /// `StreetNameUs(value, is_route_number, pronunciation)`
    #[must_use]
    pub fn new_us(
        value: impl Into<String>,
        is_route_number: bool,
        pronunciation: Option<Pronunciation>,
    ) -> Self {
        Self::with_locale(value, is_route_number, pronunciation, NameLocale::Us)
    }

    #[must_use]
    pub fn with_locale(
        value: impl Into<String>,
        is_route_number: bool,
        pronunciation: Option<Pronunciation>,
        locale: NameLocale,
    ) -> Self {
        Self {
            value: value.into(),
            is_route_number,
            pronunciation,
            locale,
        }
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }

    /// True for reference route numbers such as `I 81 South` or `US 322 West`.
    #[must_use]
    pub fn is_route_number(&self) -> bool {
        self.is_route_number
    }

    #[must_use]
    pub fn pronunciation(&self) -> Option<&Pronunciation> {
        self.pronunciation.as_ref()
    }

    #[must_use]
    pub fn locale(&self) -> NameLocale {
        self.locale
    }

    #[must_use]
    pub fn starts_with(&self, prefix: &str) -> bool {
        self.value.starts_with(prefix)
    }

    #[must_use]
    pub fn ends_with(&self, suffix: &str) -> bool {
        self.value.ends_with(suffix)
    }

    #[must_use]
    pub fn get_pre_dir(&self) -> &'static str {
        match self.locale {
            NameLocale::Generic => "",
            NameLocale::Us => PRE_DIRS
                .iter()
                .copied()
                .find(|d| self.starts_with(d))
                .unwrap_or(""),
        }
    }

    #[must_use]
    pub fn get_post_dir(&self) -> &'static str {
        match self.locale {
            NameLocale::Generic => "",
            NameLocale::Us => POST_DIRS
                .iter()
                .copied()
                .find(|d| self.ends_with(d))
                .unwrap_or(""),
        }
    }

    #[must_use]
    pub fn get_post_cardinal_dir(&self) -> &'static str {
        match self.locale {
            NameLocale::Generic => "",
            NameLocale::Us => POST_CARDINAL_DIRS
                .iter()
                .copied()
                .find(|d| self.ends_with(d))
                .unwrap_or(""),
        }
    }

    /// The name without pre/post directionals.
    #[must_use]
    pub fn get_base_name(&self) -> String {
        let pre = self.get_pre_dir().len();
        let post = self.get_post_dir().len();
        // value_.substr(pre, size - pre - post); pre and post overlap only if the name is just a
        // directional, where substr's count saturates to the end
        let len = self.value.len().saturating_sub(pre + post);
        let end = if pre + post > self.value.len() {
            self.value.len()
        } else {
            pre + len
        };
        self.value
            .get(pre.min(self.value.len())..end)
            .unwrap_or_default()
            .to_string()
    }

    #[must_use]
    pub fn has_same_base_name(&self, rhs: &StreetName) -> bool {
        self.get_base_name() == rhs.get_base_name()
    }
}

/// `StreetNames` / `StreetNamesUs`: an ordered list of street names.
#[derive(Debug, Clone, Default)]
pub struct StreetNames {
    locale: NameLocale,
    names: Vec<StreetName>,
}

impl StreetNames {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn new_us() -> Self {
        Self {
            locale: NameLocale::Us,
            names: Vec::new(),
        }
    }

    /// `StreetNames(const std::vector<std::pair<std::string, bool>>&)`
    pub fn from_pairs<S: Into<String>, I: IntoIterator<Item = (S, bool)>>(names: I) -> Self {
        Self::from_pairs_with_locale(names, NameLocale::Generic)
    }

    /// `StreetNamesUs(const std::vector<std::pair<std::string, bool>>&)`
    pub fn from_pairs_us<S: Into<String>, I: IntoIterator<Item = (S, bool)>>(names: I) -> Self {
        Self::from_pairs_with_locale(names, NameLocale::Us)
    }

    pub fn from_pairs_with_locale<S: Into<String>, I: IntoIterator<Item = (S, bool)>>(
        names: I,
        locale: NameLocale,
    ) -> Self {
        Self {
            locale,
            names: names
                .into_iter()
                .map(|(v, r)| StreetName::with_locale(v, r, None, locale))
                .collect(),
        }
    }

    /// Construct from proto-like `(value, is_route_number, pronunciation)` triples.
    pub fn from_names_with_locale<I: IntoIterator<Item = (String, bool, Option<Pronunciation>)>>(
        names: I,
        locale: NameLocale,
    ) -> Self {
        Self {
            locale,
            names: names
                .into_iter()
                .map(|(v, r, p)| StreetName::with_locale(v, r, p, locale))
                .collect(),
        }
    }

    #[must_use]
    pub fn locale(&self) -> NameLocale {
        self.locale
    }

    pub fn iter(&self) -> std::slice::Iter<'_, StreetName> {
        self.names.iter()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    #[must_use]
    pub fn front(&self) -> Option<&StreetName> {
        self.names.first()
    }

    pub fn push(&mut self, name: StreetName) {
        self.names.push(name);
    }

    pub fn push_front(&mut self, name: StreetName) {
        self.names.insert(0, name);
    }

    pub fn pop_front(&mut self) -> Option<StreetName> {
        (!self.names.is_empty()).then(|| self.names.remove(0))
    }

    /// `ToString(max_count, delim, verbal_formatter)`; `"unnamed"` when empty.
    #[must_use]
    pub fn to_string_with(
        &self,
        max_count: u32,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
    ) -> String {
        let mut name_string = String::new();
        if self.names.is_empty() {
            name_string.push_str("unnamed");
        }
        for (count, street_name) in self.names.iter().enumerate() {
            if max_count > 0 && count as u32 == max_count {
                break;
            }
            if !name_string.is_empty() {
                name_string.push_str(delim);
            }
            match verbal_formatter {
                Some(f) => name_string
                    .push_str(&f.format_street_name(street_name, None::<&dyn MarkupFormatter>)),
                None => name_string.push_str(street_name.value()),
            }
            if let Some(p) = street_name.pronunciation() {
                name_string.push('(');
                name_string.push_str(&p.value);
                name_string.push(')');
            }
        }
        name_string
    }

    /// `ToString()` with the defaults (all names, `/` delimiter).
    #[must_use]
    pub fn to_string_default(&self) -> String {
        self.to_string_with(0, "/", None)
    }

    fn copy_of(&self, name: &StreetName) -> StreetName {
        StreetName::with_locale(
            name.value.clone(),
            name.is_route_number,
            name.pronunciation.clone(),
            self.locale,
        )
    }

    fn empty_like(&self) -> Self {
        Self {
            locale: self.locale,
            names: Vec::new(),
        }
    }

    /// `clone()`: a deep copy whose names take the container's locale.
    #[must_use]
    pub fn clone_names(&self) -> Self {
        let mut out = self.empty_like();
        for n in &self.names {
            out.names.push(self.copy_of(n));
        }
        out
    }

    #[must_use]
    pub fn find_common_street_names(&self, other_street_names: &StreetNames) -> Self {
        let mut common = self.empty_like();
        for street_name in &self.names {
            if other_street_names.names.iter().any(|o| street_name == o) {
                common.names.push(self.copy_of(street_name));
            }
        }
        common
    }

    #[must_use]
    pub fn find_common_base_names(&self, other_street_names: &StreetNames) -> Self {
        let mut common = self.empty_like();
        for street_name in &self.names {
            if let Some(other) = other_street_names
                .names
                .iter()
                .find(|o| street_name.has_same_base_name(o))
            {
                if !street_name.get_post_cardinal_dir().is_empty() {
                    common.names.push(self.copy_of(street_name));
                } else if !other.get_post_cardinal_dir().is_empty() {
                    common.names.push(self.copy_of(other));
                } else {
                    common.names.push(self.copy_of(street_name));
                }
            }
        }
        common
    }

    #[must_use]
    pub fn get_route_numbers(&self) -> Self {
        let mut out = self.empty_like();
        for n in self.names.iter().filter(|n| n.is_route_number()) {
            out.names.push(self.copy_of(n));
        }
        out
    }

    #[must_use]
    pub fn get_non_route_numbers(&self) -> Self {
        let mut out = self.empty_like();
        for n in self.names.iter().filter(|n| !n.is_route_number()) {
            out.names.push(self.copy_of(n));
        }
        out
    }
}

impl<'a> IntoIterator for &'a StreetNames {
    type Item = &'a StreetName;
    type IntoIter = std::slice::Iter<'a, StreetName>;
    fn into_iter(self) -> Self::IntoIter {
        self.names.iter()
    }
}

/// `StreetNamesFactory`
pub struct StreetNamesFactory;

impl StreetNamesFactory {
    /// `StreetNamesUs` for `"US"`, `StreetNames` otherwise.
    pub fn create<S: Into<String>, I: IntoIterator<Item = (S, bool)>>(
        country_code: &str,
        names: I,
    ) -> StreetNames {
        let locale = if country_code == "US" {
            NameLocale::Us
        } else {
            NameLocale::Generic
        };
        StreetNames::from_pairs_with_locale(names, locale)
    }

    /// Factory over proto-like `(value, is_route_number, pronunciation)` triples.
    pub fn create_with_pronunciations<
        I: IntoIterator<Item = (String, bool, Option<Pronunciation>)>,
    >(
        country_code: &str,
        names: I,
    ) -> StreetNames {
        let locale = if country_code == "US" {
            NameLocale::Us
        } else {
            NameLocale::Generic
        };
        StreetNames::from_names_with_locale(names, locale)
    }
}
