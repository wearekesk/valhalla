//! Port of `valhalla/mjolnir/osmaccess.h`: user-set access tags of a way, the record type of
//! `access.bin`.

use bytemuck::{Pod, Zeroable};

/// `OSMAccess`: `uint64_t osmwayid_` followed by a `uint32_t` attribute union (16 bytes with
/// the trailing padding, which C++ zeroes with `memset`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Pod, Zeroable)]
#[repr(C)]
pub struct OSMAccess {
    pub osmwayid: u64,
    attributes: u32,
    padding: u32,
}

const _: () = assert!(std::mem::size_of::<OSMAccess>() == 16);

baldr::bitfield! { OSMAccess {
    attributes: u32 {
        pub auto_tag -> bool, pub set_auto_tag: 1,
        pub bike_tag -> bool, pub set_bike_tag: 1,
        pub bus_tag -> bool, pub set_bus_tag: 1,
        pub foot_tag -> bool, pub set_foot_tag: 1,
        pub truck_tag -> bool, pub set_truck_tag: 1,
        pub hov_tag -> bool, pub set_hov_tag: 1,
        pub taxi_tag -> bool, pub set_taxi_tag: 1,
        pub motorroad_tag -> bool, pub set_motorroad_tag: 1,
        pub moped_tag -> bool, pub set_moped_tag: 1,
        pub motorcycle_tag -> bool, pub set_motorcycle_tag: 1,
        spare -> u32, set_spare: 22,
    }
}}

impl OSMAccess {
    /// `OSMAccess(const uint64_t id)`.
    pub fn new(id: u64) -> Self {
        Self {
            osmwayid: id,
            ..Self::default()
        }
    }

    pub fn set_way_id(&mut self, id: u64) {
        self.osmwayid = id;
    }

    pub fn way_id(&self) -> u64 {
        self.osmwayid
    }

    /// The raw attribute word (`attributes_.v`).
    pub fn attributes(&self) -> u32 {
        self.attributes
    }
}
