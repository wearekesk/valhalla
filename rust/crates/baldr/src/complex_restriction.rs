//! Port of `valhalla/baldr/complexrestriction.h`: a 24-byte head followed on disk by
//! `via_count` 8-byte via `GraphId`s.

use crate::bitfield;
use crate::graph_id::{GraphId, K_INVALID_GRAPH_ID};
use crate::graphconstants::RestrictionType;

pub const K_MAX_VIAS_PER_RESTRICTION: usize = 31;

/// Whether a via walk should continue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkingVia {
    KeepWalking,
    StopWalking,
}

/// The fixed part of a complex (multi-edge) turn restriction.
#[derive(Clone, Copy, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct ComplexRestriction {
    w0: u64,
    w1: u64,
    w2: u64,
}

const _: () = assert!(std::mem::size_of::<ComplexRestriction>() == 24);

bitfield! { ComplexRestriction {
    w0: u64 {
        from_graphid_bits -> u64, set_from_graphid_bits: 46,
        pub has_dt -> bool, pub set_dt: 1,
        pub begin_day_dow -> u8, pub set_begin_day_dow: 5,
        pub begin_month -> u8, pub set_begin_month: 4,
        pub begin_week -> u8, pub set_begin_week: 3,
        pub begin_hrs -> u8, pub set_begin_hrs: 5,
    }
    w1: u64 {
        to_graphid_bits -> u64, set_to_graphid_bits: 46,
        pub dt_type -> bool, pub set_dt_type: 1,
        pub end_day_dow -> u8, pub set_end_day_dow: 5,
        pub end_month -> u8, pub set_end_month: 4,
        pub end_week -> u8, pub set_end_week: 3,
        pub end_hrs -> u8, pub set_end_hrs: 5,
    }
    w2: u64 {
        pub restriction_type -> RestrictionType, pub set_type: 4,
        pub modes -> u16, pub set_modes: 12,
        pub via_count -> u8, set_via_count_bits: 5,
        pub dow -> u8, pub set_dow: 7,
        pub begin_mins -> u8, pub set_begin_mins: 6,
        pub end_mins -> u8, pub set_end_mins: 6,
        pub probability -> u8, pub set_probability: 7,
        spare -> u64, set_spare: 17,
    }
}}

impl Default for ComplexRestriction {
    /// Invalid from/to ids, everything else zero, like the C++ constructor.
    fn default() -> Self {
        let mut r = Self {
            w0: 0,
            w1: 0,
            w2: 0,
        };
        r.set_from_graphid_bits(K_INVALID_GRAPH_ID);
        r.set_to_graphid_bits(K_INVALID_GRAPH_ID);
        r
    }
}

impl ComplexRestriction {
    #[must_use]
    pub fn from_graphid(&self) -> GraphId {
        GraphId::from_value(self.from_graphid_bits())
    }

    #[must_use]
    pub fn to_graphid(&self) -> GraphId {
        GraphId::from_value(self.to_graphid_bits())
    }

    pub fn set_from_id(&mut self, id: GraphId) {
        self.set_from_graphid_bits(id.value);
    }

    pub fn set_to_id(&mut self, id: GraphId) {
        self.set_to_graphid_bits(id.value);
    }

    /// Clamped to `K_MAX_VIAS_PER_RESTRICTION`, as `ComplexRestrictionBuilder::set_via_count`.
    pub fn set_via_count(&mut self, count: u8) {
        self.set_via_count_bits(count.min(K_MAX_VIAS_PER_RESTRICTION as u8));
    }

    /// `SizeOf`: bytes of the head plus its vias.
    #[must_use]
    pub fn size_of(&self) -> usize {
        std::mem::size_of::<Self>() + usize::from(self.via_count()) * std::mem::size_of::<GraphId>()
    }
}

/// A complex restriction as stored in a tile: the head and the via ids that follow it.
#[derive(Clone, Copy, Debug)]
pub struct ComplexRestrictionRef<'a> {
    pub head: ComplexRestriction,
    vias: &'a [u8],
}

impl<'a> ComplexRestrictionRef<'a> {
    /// Parses the record at the start of `bytes`; `None` if it is truncated.
    #[must_use]
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        let head: ComplexRestriction = bytemuck::pod_read_unaligned(bytes.get(..24)?);
        let vias = bytes.get(24..head.size_of())?;
        Some(Self { head, vias })
    }

    #[must_use]
    pub fn size_of(&self) -> usize {
        self.head.size_of()
    }

    #[must_use]
    pub fn via(&self, i: usize) -> GraphId {
        GraphId::from_value(u64::from_le_bytes(
            self.vias[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]),
        ))
    }

    pub fn vias(&self) -> impl Iterator<Item = GraphId> + '_ {
        (0..usize::from(self.head.via_count())).map(|i| self.via(i))
    }

    /// `WalkVias`: visit vias in order until the callback says stop.
    pub fn walk_vias(&self, mut callback: impl FnMut(GraphId) -> WalkingVia) {
        for v in self.vias() {
            if callback(v) == WalkingVia::StopWalking {
                break;
            }
        }
    }
}

impl std::ops::Deref for ComplexRestrictionRef<'_> {
    type Target = ComplexRestriction;
    fn deref(&self) -> &ComplexRestriction {
        &self.head
    }
}

/// `ComplexRestrictionView`: the restrictions of one section whose to-id (forward) or from-id
/// (reverse) equals `id` and whose modes intersect `modes`.
#[derive(Clone, Copy, Debug)]
pub struct ComplexRestrictionView<'a> {
    data: &'a [u8],
    id: GraphId,
    modes: u64,
    forward: bool,
}

impl<'a> ComplexRestrictionView<'a> {
    #[must_use]
    pub fn new(data: &'a [u8], id: GraphId, modes: u64, forward: bool) -> Self {
        Self {
            data,
            id,
            modes,
            forward,
        }
    }

    #[must_use]
    pub fn iter(&self) -> ComplexRestrictionIter<'a> {
        ComplexRestrictionIter {
            view: *self,
            offset: 0,
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }
}

impl<'a> IntoIterator for ComplexRestrictionView<'a> {
    type Item = ComplexRestrictionRef<'a>;
    type IntoIter = ComplexRestrictionIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &ComplexRestrictionView<'a> {
    type Item = ComplexRestrictionRef<'a>;
    type IntoIter = ComplexRestrictionIter<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub struct ComplexRestrictionIter<'a> {
    view: ComplexRestrictionView<'a>,
    offset: usize,
}

impl<'a> Iterator for ComplexRestrictionIter<'a> {
    type Item = ComplexRestrictionRef<'a>;
    fn next(&mut self) -> Option<Self::Item> {
        while self.offset < self.view.data.len() {
            let cr = ComplexRestrictionRef::parse(&self.view.data[self.offset..])?;
            self.offset += cr.size_of();
            let id = if self.view.forward {
                cr.to_graphid()
            } else {
                cr.from_graphid()
            };
            if id == self.view.id && (u64::from(cr.modes()) & self.view.modes) != 0 {
                return Some(cr);
            }
        }
        None
    }
}
