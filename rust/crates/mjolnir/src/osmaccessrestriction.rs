//! Port of `valhalla/mjolnir/osmaccessrestriction.h` / `.cc` (16 bytes on disk).

use baldr::bitfield;
use baldr::graphconstants::AccessType;

/// `AccessRestrictionDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum AccessRestrictionDirection {
    #[default]
    Both = 0,
    Forward = 1,
    Backward = 2,
}

impl AccessRestrictionDirection {
    /// Values other than 1 and 2 read as `Both` (C++ would keep the raw byte).
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Forward,
            2 => Self::Backward,
            _ => Self::Both,
        }
    }
}

/// An access restriction (weight, height, ...) attached to a way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
#[allow(clippy::struct_field_names)]
pub struct OSMAccessRestriction {
    value_: u64,
    attributes_: u16,
    flags_: u16,
    direction_: u8,
    spare1_: u8,
    spare2_: u16,
}

const _: () = assert!(std::mem::size_of::<OSMAccessRestriction>() == 16);

bitfield! { OSMAccessRestriction {
    attributes_: u16 {
        pub type_ -> AccessType, pub set_type: 4,
        pub modes -> u16, pub set_modes: 12,
    }
    flags_: u16 {
        pub except_destination -> bool, pub set_except_destination: 1,
        spare -> u16, set_spare: 15,
    }
}}

impl OSMAccessRestriction {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_value(&mut self, value: u64) {
        self.value_ = value;
    }

    pub fn value(&self) -> u64 {
        self.value_
    }

    pub fn direction(&self) -> AccessRestrictionDirection {
        AccessRestrictionDirection::from_u8(self.direction_)
    }

    pub fn set_direction(&mut self, direction: AccessRestrictionDirection) {
        self.direction_ = direction as u8;
    }
}
