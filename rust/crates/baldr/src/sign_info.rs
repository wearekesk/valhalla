//! Port of `valhalla/baldr/signinfo.h`.
//!
//! Ordering is by sign type only, like the C++ `operator<`.

use crate::sign::SignType;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInfo {
    linguistic_start_index: u32,
    linguistic_count: u32,
    type_: SignType,
    is_route_num: bool,
    is_tagged: bool,
    has_linguistic: bool,
    text: String,
}

impl SignInfo {
    #[must_use]
    pub fn new(
        type_: SignType,
        rn: bool,
        tagged: bool,
        has_linguistic: bool,
        linguistic_start_index: u32,
        linguistic_count: u32,
        text: impl Into<String>,
    ) -> Self {
        Self {
            linguistic_start_index,
            linguistic_count,
            type_,
            is_route_num: rn,
            is_tagged: tagged,
            has_linguistic,
            text: text.into(),
        }
    }

    #[must_use]
    pub fn linguistic_start_index(&self) -> u32 {
        self.linguistic_start_index
    }

    #[must_use]
    pub fn linguistic_count(&self) -> u32 {
        self.linguistic_count
    }

    #[must_use]
    pub fn type_(&self) -> SignType {
        self.type_
    }

    #[must_use]
    pub fn is_route_num(&self) -> bool {
        self.is_route_num
    }

    #[must_use]
    pub fn is_tagged(&self) -> bool {
        self.is_tagged
    }

    #[must_use]
    pub fn has_linguistic(&self) -> bool {
        self.has_linguistic
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `operator<`: sort by type (use with a stable sort to keep insertion order within a type).
    #[must_use]
    pub fn cmp_by_type(&self, other: &Self) -> std::cmp::Ordering {
        self.type_.cmp(&other.type_)
    }
}
