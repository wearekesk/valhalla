//! Test-side stand-in for `mjolnir::ComplexRestrictionBuilder` serialization.
#![allow(dead_code)]
// casts mirror the C++ integer conversions of the binary format
#![allow(clippy::cast_possible_truncation)]

use baldr::complex_restriction::K_MAX_VIAS_PER_RESTRICTION;
use baldr::{ComplexRestriction, GraphId};

#[derive(Default)]
pub struct ComplexRestrictionBuilder {
    pub head: ComplexRestriction,
    pub via_list: Vec<GraphId>,
}

impl ComplexRestrictionBuilder {
    /// A list longer than the maximum is ignored (the previous list is kept).
    pub fn set_via_list(&mut self, via_list: &[GraphId]) {
        if via_list.len() <= K_MAX_VIAS_PER_RESTRICTION {
            self.via_list = via_list.to_vec();
        }
        self.head.set_via_count(self.via_list.len() as u8);
    }

    pub fn serialize(&self) -> Vec<u8> {
        let n = self.via_list.len().min(K_MAX_VIAS_PER_RESTRICTION);
        let mut out = bytemuck::bytes_of(&self.head).to_vec();
        for v in &self.via_list[..n] {
            out.extend_from_slice(&v.value.to_le_bytes());
        }
        out
    }
}
