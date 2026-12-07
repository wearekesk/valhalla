//! Port of `valhalla/mjolnir/osmrestriction.h` / `.cc` (288 bytes on disk).

use std::cmp::Ordering;

use baldr::GraphId;
use baldr::bitfield;
use baldr::complex_restriction::K_MAX_VIAS_PER_RESTRICTION;
use baldr::graphconstants::RestrictionType;

/// A turn restriction from a relation: from-way, to-way and the via node or via ways.
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct OSMRestriction {
    pub from_: u64,
    pub to_: u64,
    /// `union ViaNode { GraphId id; uint64_t osmid; }`
    pub via_: u64,
    pub vias_: [u64; K_MAX_VIAS_PER_RESTRICTION],
    pub time_domain_: u64,
    attributes_: u32,
    /// Trailing padding of the C++ struct (alignment 8).
    _pad: u32,
}

const _: () = assert!(std::mem::size_of::<OSMRestriction>() == 288);

bitfield! { OSMRestriction {
    attributes_: u32 {
        pub type_ -> RestrictionType, pub set_type: 4,
        pub modes -> u32, pub set_modes: 12,
        pub probability -> u8, pub set_probability: 7,
        spare -> u32, set_spare: 9,
    }
}}

impl Default for OSMRestriction {
    fn default() -> Self {
        bytemuck::Zeroable::zeroed()
    }
}

impl OSMRestriction {
    pub fn new() -> Self {
        Self::default()
    }

    /// `set_via(uint64_t)`: the via OSM node id.
    pub fn set_via(&mut self, via: u64) {
        self.via_ = via;
    }

    pub fn via(&self) -> u64 {
        self.via_
    }

    /// `set_vias`: ignored (with a log line) when there are more than the max allowed.
    pub fn set_vias(&mut self, vias: &[u64]) {
        if vias.len() > K_MAX_VIAS_PER_RESTRICTION {
            tracing::info!("skipping restriction with vias > the max allowed.");
            return;
        }
        self.vias_[..vias.len()].copy_from_slice(vias);
    }

    /// The non-zero via way ids.
    pub fn vias(&self) -> Vec<u64> {
        self.vias_.iter().copied().filter(|&v| v != 0).collect()
    }

    /// `set_via(const GraphId&)`: the via node's graph id (shares storage with the OSM id).
    pub fn set_via_graphid(&mut self, id: GraphId) {
        self.via_ = id.value;
    }

    pub fn via_graphid(&self) -> GraphId {
        GraphId { value: self.via_ }
    }

    pub fn set_from(&mut self, from: u64) {
        self.from_ = from;
    }

    pub fn from(&self) -> u64 {
        self.from_
    }

    pub fn set_to(&mut self, to: u64) {
        self.to_ = to;
    }

    pub fn to(&self) -> u64 {
        self.to_
    }

    pub fn set_time_domain(&mut self, time_domain: u64) {
        self.time_domain_ = time_domain;
    }

    pub fn time_domain(&self) -> u64 {
        self.time_domain_
    }
}

/// `operator==`: compares from, to, the raw vias array, modes, probability and time domain
/// (not the type or the via node).
impl PartialEq for OSMRestriction {
    fn eq(&self, o: &Self) -> bool {
        self.from() == o.from()
            && self.to() == o.to()
            && self.vias_ == o.vias_
            && self.modes() == o.modes()
            && self.probability() == o.probability()
            && self.time_domain() == o.time_domain()
    }
}

impl Eq for OSMRestriction {}

/// `operator<`.
impl Ord for OSMRestriction {
    fn cmp(&self, o: &Self) -> Ordering {
        self.from()
            .cmp(&o.from())
            .then_with(|| self.to().cmp(&o.to()))
            .then_with(|| {
                if self.vias_ == o.vias_ {
                    Ordering::Equal
                } else {
                    self.vias().cmp(&o.vias())
                }
            })
            .then_with(|| self.modes().cmp(&o.modes()))
            .then_with(|| self.probability().cmp(&o.probability()))
            .then_with(|| self.time_domain().cmp(&o.time_domain()))
    }
}

impl PartialOrd for OSMRestriction {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
