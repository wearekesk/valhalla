//! Port of `valhalla/baldr/conditional_speed_limit.h` (8 bytes): a `TimeDomain` whose top bits
//! hold the speed limit.

use crate::bitfield;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct ConditionalSpeedLimit {
    w0: u64,
}

const _: () = assert!(std::mem::size_of::<ConditionalSpeedLimit>() == 8);

bitfield! { ConditionalSpeedLimit {
    w0: u64 {
        td_bits -> u64, set_td_bits: 54,
        pub speed -> u32, pub set_speed: 8,
        spare -> u64, set_spare: 2,
    }
}}

impl ConditionalSpeedLimit {
    /// The whole word viewed as a `TimeDomain` value (`td_`); the TimeDomain only uses the low
    /// 54 bits.
    #[must_use]
    pub fn time_domain_value(&self) -> u64 {
        self.w0
    }

    /// Stores the low 54 bits of a `TimeDomain` value, keeping the speed.
    pub fn set_time_domain_value(&mut self, td: u64) {
        self.set_td_bits(td);
    }
}
