//! Port of `valhalla/mjolnir/osmnode.h` (32 bytes on disk).

use baldr::bitfield;
use baldr::graphconstants::NodeType;
use midgard::PointLL;

use crate::error::{MjolnirError, Result};

/// Largest name / ref / exit_to / linguistic index an [`OSMNode`] can store (21 bits).
pub const K_MAX_NODE_NAME_INDEX: u32 = 2_097_151;

/// An OSM node as stored in `way_nodes.bin` (inside `OSMWayNode`) and `bss_nodes.bin`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct OSMNode {
    pub osmid_: u64,
    names_: u64,
    flags_: u32,
    attributes_: u32,
    pub lng7_: u32,
    pub lat7_: u32,
}

const _: () = assert!(std::mem::size_of::<OSMNode>() == 32);

bitfield! { OSMNode {
    names_: u64 {
        name_index_bits -> u32, set_name_index_bits: 21,
        ref_index_bits -> u32, set_ref_index_bits: 21,
        exit_to_index_bits -> u32, set_exit_to_index_bits: 21,
        pub named_intersection -> bool, pub set_named_intersection: 1,
    }
    flags_: u32 {
        linguistic_info_index_bits -> u32, set_linguistic_info_index_bits: 21,
        pub traffic_signal -> bool, pub set_traffic_signal: 1,
        pub forward_signal -> bool, pub set_forward_signal: 1,
        pub backward_signal -> bool, pub set_backward_signal: 1,
        pub stop_sign -> bool, pub set_stop_sign: 1,
        pub forward_stop -> bool, pub set_forward_stop: 1,
        pub backward_stop -> bool, pub set_backward_stop: 1,
        pub yield_sign -> bool, pub set_yield_sign: 1,
        pub forward_yield -> bool, pub set_forward_yield: 1,
        pub backward_yield -> bool, pub set_backward_yield: 1,
        pub minor -> bool, pub set_minor: 1,
        pub direction -> bool, pub set_direction: 1,
    }
    attributes_: u32 {
        pub access -> u32, pub set_access: 12,
        pub type_ -> NodeType, pub set_type: 4,
        pub intersection -> bool, pub set_intersection: 1,
        pub non_link_edge -> bool, pub set_non_link_edge: 1,
        pub link_edge -> bool, pub set_link_edge: 1,
        /// Link edge shorter than `kMaxInternalLength`.
        pub shortlink -> bool, pub set_shortlink: 1,
        pub non_ferry_edge -> bool, pub set_non_ferry_edge: 1,
        pub ferry_edge -> bool, pub set_ferry_edge: 1,
        /// A node on a section of a way that doubles back on itself.
        pub flat_loop -> bool, pub set_flat_loop: 1,
        pub urban -> bool, pub set_urban: 1,
        /// Was access originally tagged?
        pub tagged_access -> bool, pub set_tagged_access: 1,
        pub private_access -> bool, pub set_private_access: 1,
        pub cash_only_toll -> bool, pub set_cash_only_toll: 1,
        pub synthetic -> bool, pub set_synthetic: 1,
        spare -> u32, set_spare: 4,
    }
}}

fn check_index(index: u32, what: &str) -> Result<()> {
    if index > K_MAX_NODE_NAME_INDEX {
        return Err(MjolnirError::Runtime(format!(
            "OSMNode: exceeded maximum {what}"
        )));
    }
    Ok(())
}

impl OSMNode {
    /// `OSMNode(id)`: zeroed, with the id set and both coordinates invalid.
    pub fn new(id: u64) -> Self {
        Self::with_coords(id, f64::MAX, f64::MAX)
    }

    /// `OSMNode(id, lat, lng)`. Note the C++ constructor forwards `(lat, lng)` to
    /// `set_latlng(lng, lat)` unchanged, i.e. its first coordinate is used as the longitude.
    pub fn with_coords(id: u64, lat: f64, lng: f64) -> Self {
        let mut n = Self::default();
        n.set_id(id);
        n.set_latlng(lat, lng);
        n
    }

    pub fn set_id(&mut self, id: u64) {
        self.osmid_ = id;
    }

    pub fn set_osmid(&mut self, id: u64) {
        self.osmid_ = id;
    }

    pub fn osmid(&self) -> u64 {
        self.osmid_
    }

    /// Stores the coordinates at 1e-7 precision, offset to be non-negative; out of range values
    /// are stored as `u32::MAX`.
    pub fn set_latlng(&mut self, lng: f64, lat: f64) {
        let lng = ((lng + 180.0) * 1e7).round();
        self.lng7_ = if (0.0..=360.0 * 1e7).contains(&lng) {
            lng as u32
        } else {
            u32::MAX
        };
        let lat = ((lat + 90.0) * 1e7).round();
        self.lat7_ = if (0.0..=180.0 * 1e7).contains(&lat) {
            lat as u32
        } else {
            u32::MAX
        };
    }

    /// The coordinates, or the invalid default point when either is unset.
    pub fn latlng(&self) -> PointLL {
        if self.lng7_ == u32::MAX || self.lat7_ == u32::MAX {
            return PointLL::default();
        }
        PointLL::new(
            f64::from(self.lng7_) * 1e-7 - 180.0,
            f64::from(self.lat7_) * 1e-7 - 90.0,
        )
    }

    pub fn set_name_index(&mut self, index: u32) -> Result<()> {
        check_index(index, "name index")?;
        self.set_name_index_bits(index);
        Ok(())
    }

    pub fn name_index(&self) -> u32 {
        self.name_index_bits()
    }

    pub fn has_name(&self) -> bool {
        self.name_index_bits() > 0
    }

    pub fn set_ref_index(&mut self, index: u32) -> Result<()> {
        check_index(index, "name index")?;
        self.set_ref_index_bits(index);
        Ok(())
    }

    pub fn ref_index(&self) -> u32 {
        self.ref_index_bits()
    }

    pub fn has_ref(&self) -> bool {
        self.ref_index_bits() > 0
    }

    pub fn set_exit_to_index(&mut self, index: u32) -> Result<()> {
        check_index(index, "name index")?;
        self.set_exit_to_index_bits(index);
        Ok(())
    }

    pub fn exit_to_index(&self) -> u32 {
        self.exit_to_index_bits()
    }

    pub fn has_exit_to(&self) -> bool {
        self.exit_to_index_bits() > 0
    }

    pub fn set_linguistic_info_index(&mut self, idx: u32) -> Result<()> {
        check_index(idx, "linguistic info index")?;
        self.set_linguistic_info_index_bits(idx);
        Ok(())
    }

    pub fn linguistic_info_index(&self) -> u32 {
        self.linguistic_info_index_bits()
    }
}
