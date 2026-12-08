//! Port of `valhalla/baldr/sign.h` (8 bytes on disk).

use crate::{bitfield, c_enum};

c_enum! {
    /// `Sign::Type`.
    pub struct SignType(u8) {
        ExitNumber = 0,
        ExitBranch = 1,
        ExitToward = 2,
        ExitName = 3,
        GuideBranch = 4,
        GuideToward = 5,
        JunctionName = 6,
        GuidanceViewJunction = 7,
        GuidanceViewSignboard = 8,
        TollName = 9,
        Linguistic = 255,
    }
}

/// A sign record attached to a directed edge or node index.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Sign {
    w0: u32,
    text_offset: u32,
}

const _: () = assert!(std::mem::size_of::<Sign>() == 8);

bitfield! { Sign {
    w0: u32 {
        pub index -> u32, pub set_index: 22,
        pub sign_type -> SignType, set_sign_type: 8,
        pub is_route_num_type -> bool, set_route_num_type: 1,
        pub tagged -> bool, set_tagged: 1,
    }
}}

impl Sign {
    #[must_use]
    pub fn new(
        idx: u32,
        sign_type: SignType,
        rn_type: bool,
        tagged: bool,
        text_offset: u32,
    ) -> Self {
        let mut s = Self { w0: 0, text_offset };
        s.set_index(idx);
        s.set_sign_type(sign_type);
        s.set_route_num_type(rn_type);
        s.set_tagged(tagged);
        s
    }

    #[must_use]
    pub fn text_offset(&self) -> u32 {
        self.text_offset
    }
}

impl Sign {
    /// The C++ `operator<` ordering: index, then type. Not an `Ord` impl because it ignores the
    /// other fields that equality compares.
    #[must_use]
    pub fn cpp_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.index()
            .cmp(&other.index())
            .then(self.sign_type().cmp(&other.sign_type()))
    }
}
