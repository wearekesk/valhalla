//! Port of `valhalla/baldr/attributes_controller.h` and `src/baldr/attributes_controller.cc`.
//!
//! The proto `Options` the C++ constructor reads (`filter_action`, `filter_attributes`,
//! `elevation_interval`) are passed in directly.

use midgard::fast_hash::{FastHashMap as HashMap, FastHashSet as HashSet};

pub use crate::attribute_keys::*;

/// `valhalla::FilterAction`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterAction {
    #[default]
    NoAction,
    Include,
    Exclude,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributesController {
    attributes: HashMap<&'static str, bool>,
    enabled_categories: HashSet<&'static str>,
}

fn precompute_enabled_categories(
    attributes: &HashMap<&'static str, bool>,
) -> HashSet<&'static str> {
    let mut enabled = HashSet::default();
    for (key, &on) in attributes {
        if !on {
            continue;
        }
        if let Some(dot) = key.find('.') {
            enabled.insert(&key[..=dot]);
        }
    }
    enabled
}

fn default_attributes() -> HashMap<&'static str, bool> {
    let mut map = HashMap::with_capacity_and_hasher(
        DEFAULT_ATTRIBUTES.len(),
        std::hash::BuildHasherDefault::default(),
    );
    for &(k, v) in DEFAULT_ATTRIBUTES {
        // initializer-list semantics: the first occurrence of a key wins
        map.entry(k).or_insert(v);
    }
    map
}

impl Default for AttributesController {
    fn default() -> Self {
        let attributes = default_attributes();
        let enabled_categories = precompute_enabled_categories(&attributes);
        Self {
            attributes,
            enabled_categories,
        }
    }
}

impl AttributesController {
    /// `kDefaultAttributes`
    #[must_use]
    pub fn default_attributes() -> HashMap<&'static str, bool> {
        default_attributes()
    }

    /// `AttributesController(options, is_strict_filter)`
    #[must_use]
    pub fn from_options<S: AsRef<str>>(
        filter_action: FilterAction,
        filter_attributes: &[S],
        elevation_interval: f32,
        is_strict_filter: bool,
    ) -> Self {
        let mut c = Self {
            attributes: default_attributes(),
            enabled_categories: HashSet::default(),
        };
        let value = match filter_action {
            FilterAction::Include => Some(true),
            FilterAction::Exclude => Some(false),
            FilterAction::NoAction => None,
        };
        if let Some(value) = value {
            if is_strict_filter {
                c.set_all(!value);
            }
            for filter_attribute in filter_attributes {
                let key = filter_attribute.as_ref();
                if let Some(v) = c.attributes.get_mut(key) {
                    *v = value;
                } else {
                    tracing::error!("{}", format!("Invalid filter attribute {key}"));
                }
            }
        }
        c.attributes
            .insert(K_EDGE_ELEVATION, elevation_interval > 0.0);
        c.enabled_categories = precompute_enabled_categories(&c.attributes);
        c
    }

    /// `operator()(key)`; `None` for unknown keys (upstream `at()` throws).
    #[must_use]
    pub fn get(&self, key: &str) -> Option<bool> {
        self.attributes.get(key).copied()
    }

    /// Whether a known attribute is enabled (unknown keys are disabled).
    #[must_use]
    pub fn enabled(&self, key: &str) -> bool {
        self.get(key).unwrap_or(false)
    }

    /// Whether any attribute of a category (`"node."`, `"admin."`, ...) is enabled.
    #[must_use]
    pub fn category_attribute_enabled(&self, category: &str) -> bool {
        self.enabled_categories.contains(category)
    }

    pub fn set_all(&mut self, value: bool) {
        for v in self.attributes.values_mut() {
            *v = value;
        }
    }
}
