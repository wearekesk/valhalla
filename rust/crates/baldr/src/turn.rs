//! Port of `valhalla/baldr/turn.h` / `src/baldr/turn.cc`.

use crate::c_enum;

c_enum! {
    /// `Turn::Type`.
    pub struct TurnType(u8) {
        Straight = 0,
        SlightRight = 1,
        Right = 2,
        SharpRight = 3,
        Reverse = 4,
        SharpLeft = 5,
        Left = 6,
        SlightLeft = 7,
    }
}

impl TurnType {
    /// `Turn::GetType`: classify a turn degree (taken modulo 360).
    #[must_use]
    pub const fn from_degree(turn_degree: u32) -> Self {
        match turn_degree % 360 {
            0..=10 | 350..=359 => Self::Straight,
            11..=44 => Self::SlightRight,
            45..=135 => Self::Right,
            136..=159 => Self::SharpRight,
            160..=200 => Self::Reverse,
            201..=224 => Self::SharpLeft,
            225..=315 => Self::Left,
            _ => Self::SlightLeft,
        }
    }

    /// `Turn::GetTypeString`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "straight",
            1 => "slight right",
            2 => "right",
            3 => "sharp right",
            4 => "reverse",
            5 => "sharp left",
            6 => "left",
            7 => "slight left",
            _ => "undefined",
        }
    }
}
