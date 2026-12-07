//! Port of `valhalla/mjolnir/osmlinguistic.h` (8 bytes on disk).

use baldr::bitfield;

/// `OSMLinguistic::Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum OSMLinguisticType {
    Name,
    NameLeft,
    NameRight,
    NameForward,
    NameBackward,
    NodeName,
    AltName,
    AltNameLeft,
    AltNameRight,
    OfficialName,
    OfficialNameLeft,
    OfficialNameRight,
    TunnelName,
    TunnelNameLeft,
    TunnelNameRight,
    Ref,
    RefLeft,
    RefRight,
    NodeRef,
    IntRef,
    IntRefLeft,
    IntRefRight,
    Destination,
    DestinationForward,
    DestinationBackward,
    DestinationRef,
    DestinationRefTo,
    DestinationStreet,
    DestinationStreetTo,
    JunctionRef,
    JunctionName,
}

/// `OSMLinguistic::DiffType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum DiffType {
    Left,
    #[default]
    Right,
    Forward,
    Backward,
}

/// A pronunciation or language entry for a way: the name offset plus a `(type, alphabet)` key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct OSMLinguistic {
    pub name_offset_: u32,
    key_: u16,
    pub spare_: u16,
}

const _: () = assert!(std::mem::size_of::<OSMLinguistic>() == 8);

bitfield! { OSMLinguistic {
    key_: u16 {
        pub key_type -> u8, pub set_key_type: 8,
        pub key_alpha -> u8, pub set_key_alpha: 8,
    }
}}

impl OSMLinguistic {
    /// An entry with key `(type_, alpha)` pointing at the string `name_offset`.
    pub fn new(type_: u8, alpha: u8, name_offset: u32) -> Self {
        let mut l = Self::default();
        l.set_key(type_, alpha);
        l.name_offset_ = name_offset;
        l
    }

    /// Like C++, the u64-returning getter of a u32 member.
    pub fn name_offset(&self) -> u64 {
        u64::from(self.name_offset_)
    }

    pub fn set_name_offset(&mut self, id: u32) {
        self.name_offset_ = id;
    }

    pub fn set_key(&mut self, type_: u8, alpha: u8) {
        self.set_key_type(type_);
        self.set_key_alpha(alpha);
    }
}
