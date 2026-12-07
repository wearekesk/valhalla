//! Port of `valhalla/baldr/turn.h` and `src/baldr/turn.cc`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum TurnType {
    Straight = 0,
    SlightRight = 1,
    Right = 2,
    SharpRight = 3,
    Reverse = 4,
    SharpLeft = 5,
    Left = 6,
    SlightLeft = 7,
}

const fn make_turn_type_lut() -> [TurnType; 360] {
    let mut t = [TurnType::Straight; 360];
    let ranges: [(usize, usize, TurnType); 9] = [
        (0, 10, TurnType::Straight),
        (11, 44, TurnType::SlightRight),
        (45, 135, TurnType::Right),
        (136, 159, TurnType::SharpRight),
        (160, 200, TurnType::Reverse),
        (201, 224, TurnType::SharpLeft),
        (225, 315, TurnType::Left),
        (316, 349, TurnType::SlightLeft),
        (350, 359, TurnType::Straight),
    ];
    let mut r = 0;
    while r < ranges.len() {
        let (from, to, ty) = ranges[r];
        let mut a = from;
        while a <= to {
            t[a] = ty;
            a += 1;
        }
        r += 1;
    }
    t
}

const K_TURN_TYPE_LUT: [TurnType; 360] = make_turn_type_lut();

/// `baldr::Turn`
pub struct Turn;

impl Turn {
    /// Turn type for a turn degree (taken modulo 360).
    #[must_use]
    pub fn get_type(turn_degree: u32) -> TurnType {
        K_TURN_TYPE_LUT[(turn_degree % 360) as usize]
    }

    #[must_use]
    pub fn get_type_string(turn_type: TurnType) -> String {
        match turn_type {
            TurnType::Straight => "straight",
            TurnType::SlightRight => "slight right",
            TurnType::Right => "right",
            TurnType::SharpRight => "sharp right",
            TurnType::Reverse => "reverse",
            TurnType::SharpLeft => "sharp left",
            TurnType::Left => "left",
            TurnType::SlightLeft => "slight left",
        }
        .to_string()
    }
}
