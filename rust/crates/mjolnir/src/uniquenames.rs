//! Port of `valhalla/mjolnir/uniquenames.h`: an interning table of strings.

use std::borrow::Cow;
use std::collections::HashMap;

/// Interns strings and hands out dense indexes. Index 0 is always the empty string.
///
/// Like a C++ `std::string`, a name is raw bytes: the bike share pass stores serialized
/// protobuf here. [`UniqueNames::name`] is for text, [`UniqueNames::name_bytes`] for anything.
#[derive(Debug, Clone)]
pub struct UniqueNames {
    names: HashMap<Box<[u8]>, u32>,
    indexes: Vec<Box<[u8]>>,
}

impl Default for UniqueNames {
    fn default() -> Self {
        Self::new()
    }
}

impl UniqueNames {
    pub fn new() -> Self {
        let mut n = Self {
            names: HashMap::new(),
            indexes: Vec::new(),
        };
        n.index("");
        n
    }

    /// Index of `name`, adding it if it is new.
    pub fn index(&mut self, name: &str) -> u32 {
        self.index_bytes(name.as_bytes())
    }

    /// Index of the raw bytes `name`, adding it if it is new.
    pub fn index_bytes(&mut self, name: &[u8]) -> u32 {
        if let Some(&i) = self.names.get(name) {
            return i;
        }
        let i = self.indexes.len() as u32;
        self.names.insert(name.into(), i);
        self.indexes.push(name.into());
        i
    }

    /// The raw bytes of the name at `index`; out-of-range indexes return the empty name at
    /// index 0.
    pub fn name_bytes(&self, index: u32) -> &[u8] {
        match self.indexes.get(index as usize) {
            Some(s) => s,
            // C++ returns indexes_[0]; after Clear() that is undefined, here it is "".
            None => self.indexes.first().map_or(&[], |s| s),
        }
    }

    /// The name at `index` as text (borrowed when it is valid UTF-8, which every OSM tag value
    /// is; only binary payloads stored via [`UniqueNames::index_bytes`] get replaced chars).
    pub fn name(&self, index: u32) -> Cow<'_, str> {
        String::from_utf8_lossy(self.name_bytes(index))
    }

    /// `Clear()`: removes every name, including the empty name at index 0.
    pub fn clear(&mut self) {
        self.names.clear();
        self.indexes.clear();
    }

    /// `Size()`: the number of names excluding the empty name.
    pub fn size(&self) -> usize {
        self.names.len().saturating_sub(1)
    }
}
