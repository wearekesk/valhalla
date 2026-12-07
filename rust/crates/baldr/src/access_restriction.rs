//! Port of `valhalla/baldr/accessrestriction.h` / `src/baldr/accessrestriction.cc` (16 bytes).

use crate::bitfield;
use crate::graphconstants::AccessType;

/// A per-edge access restriction (max height, timed access, ...).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct AccessRestriction {
    w0: u64,
    value: u64,
}

const _: () = assert!(std::mem::size_of::<AccessRestriction>() == 16);

bitfield! { AccessRestriction {
    w0: u64 {
        pub edgeindex -> u32, pub set_edgeindex: 22,
        pub access_type -> AccessType, set_access_type: 6,
        pub modes -> u32, set_modes: 12,
        pub except_destination -> bool, pub set_except_destination: 1,
        spare -> u64, set_spare: 23,
    }
}}

/// Names of `AccessType` values, indexed by value (`kTypeToString`).
pub const ACCESS_TYPE_STRINGS: [&str; 10] = [
    "hazmat",
    "max_height",
    "max_width",
    "max_length",
    "max_weight",
    "max_axle_load",
    "timed_allowed",
    "timed_denied",
    "destination_allowed",
    "max_axles",
];

impl AccessRestriction {
    #[must_use]
    pub fn new(edgeindex: u32, access_type: AccessType, modes: u32, value: u64, except_destination: bool) -> Self {
        let mut r = Self { w0: 0, value };
        r.set_edgeindex(edgeindex);
        r.set_access_type(access_type);
        r.set_modes(modes);
        r.set_except_destination(except_destination);
        r
    }

    /// The restriction value; meaning depends on the type (e.g. centimeters, a time domain).
    #[must_use]
    pub fn value(&self) -> u64 {
        self.value
    }

    pub fn set_value(&mut self, v: u64) {
        self.value = v;
    }

    /// The C++ `operator<`: edge index, modes, type, value.
    #[must_use]
    pub fn cpp_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.edgeindex()
            .cmp(&other.edgeindex())
            .then(self.modes().cmp(&other.modes()))
            .then(self.access_type().cmp(&other.access_type()))
            .then(self.value().cmp(&other.value()))
    }
}
