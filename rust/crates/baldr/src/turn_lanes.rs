//! Port of `valhalla/baldr/turnlanes.h` (8 bytes on disk).

use crate::bitfield;

pub const K_LANE_DELIMITER: char = '|';
pub const K_TURN_LANE_DELIMITER: char = ';';
pub const K_TURN_LANE_TYPE_COUNT: u16 = 11;
pub const K_TURN_LANE_EMPTY: u16 = 0;
pub const K_TURN_LANE_NONE: u16 = 1 << 0;
pub const K_TURN_LANE_THROUGH: u16 = 1 << 1;
pub const K_TURN_LANE_SHARP_LEFT: u16 = 1 << 2;
pub const K_TURN_LANE_LEFT: u16 = 1 << 3;
pub const K_TURN_LANE_SLIGHT_LEFT: u16 = 1 << 4;
pub const K_TURN_LANE_SLIGHT_RIGHT: u16 = 1 << 5;
pub const K_TURN_LANE_RIGHT: u16 = 1 << 6;
pub const K_TURN_LANE_SHARP_RIGHT: u16 = 1 << 7;
pub const K_TURN_LANE_REVERSE: u16 = 1 << 8;
pub const K_TURN_LANE_MERGE_TO_LEFT: u16 = 1 << 9;
pub const K_TURN_LANE_MERGE_TO_RIGHT: u16 = 1 << 10;

/// `kTurnLaneNames`: mask -> name.
#[must_use]
pub fn turn_lane_name(mask: u16) -> Option<&'static str> {
    Some(match mask {
        0 => "|",
        K_TURN_LANE_NONE => "none",
        K_TURN_LANE_THROUGH => "through",
        K_TURN_LANE_SHARP_LEFT => "sharp_left",
        K_TURN_LANE_LEFT => "left",
        K_TURN_LANE_SLIGHT_LEFT => "slight_left",
        K_TURN_LANE_SLIGHT_RIGHT => "slight_right",
        K_TURN_LANE_RIGHT => "right",
        K_TURN_LANE_SHARP_RIGHT => "sharp_right",
        K_TURN_LANE_REVERSE => "reverse",
        K_TURN_LANE_MERGE_TO_LEFT => "merge_to_left",
        K_TURN_LANE_MERGE_TO_RIGHT => "merge_to_right",
        _ => return None,
    })
}

/// `kTurnLaneMasks`: name -> mask.
#[must_use]
pub fn turn_lane_mask(name: &str) -> Option<u16> {
    Some(match name {
        "|" => K_TURN_LANE_EMPTY,
        "none" => K_TURN_LANE_NONE,
        "through" => K_TURN_LANE_THROUGH,
        "sharp_left" => K_TURN_LANE_SHARP_LEFT,
        "left" => K_TURN_LANE_LEFT,
        "slight_left" => K_TURN_LANE_SLIGHT_LEFT,
        "slight_right" => K_TURN_LANE_SLIGHT_RIGHT,
        "right" => K_TURN_LANE_RIGHT,
        "sharp_right" => K_TURN_LANE_SHARP_RIGHT,
        "reverse" => K_TURN_LANE_REVERSE,
        "merge_to_left" => K_TURN_LANE_MERGE_TO_LEFT,
        "merge_to_right" => K_TURN_LANE_MERGE_TO_RIGHT,
        _ => return None,
    })
}

/// Splits like `std::getline` with a delimiter: a trailing delimiter does not yield an empty item.
fn getline_split(s: &str, delim: char) -> impl Iterator<Item = &str> {
    let trimmed = s.strip_suffix(delim).unwrap_or(s);
    let empty = s.is_empty();
    trimmed.split(delim).filter(move |_| !empty)
}

/// Turn lane text offset for a directed edge.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TurnLanes {
    w0: u32,
    text_offset: u32,
}

const _: () = assert!(std::mem::size_of::<TurnLanes>() == 8);

bitfield! { TurnLanes {
    w0: u32 {
        pub edgeindex -> u32, pub set_edgeindex: 22,
        spare -> u32, set_spare: 10,
    }
}}

impl TurnLanes {
    #[must_use]
    pub fn new(idx: u32, text_offset: u32) -> Self {
        let mut t = Self { w0: 0, text_offset };
        t.set_edgeindex(idx);
        t
    }

    #[must_use]
    pub fn text_offset(&self) -> u32 {
        self.text_offset
    }

    /// `lanemasks`: parse a `|`-separated list of numeric masks. Items that are not numbers
    /// make the whole parse fail (`stoi` throws).
    pub fn lanemasks(s: &str) -> Option<Vec<u16>> {
        getline_split(s, K_LANE_DELIMITER)
            .map(|item| {
                let t = item.trim_start();
                let end = t
                    .char_indices()
                    .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
                    .map_or(t.len(), |(i, _)| i);
                t[..end].parse::<i32>().ok().map(|v| v as u16)
            })
            .collect()
    }

    /// `turnlane_string`: masks back to OSM-style `left;through|right` text.
    #[must_use]
    pub fn turnlane_string(lanemasks: &[u16]) -> String {
        let mut out = String::new();
        if lanemasks.is_empty() {
            return out;
        }
        for &m in lanemasks {
            if out.is_empty() && m == 0 {
                out.push(K_LANE_DELIMITER);
            } else {
                if m > 0 {
                    let mut tl = String::new();
                    for i in 0..K_TURN_LANE_TYPE_COUNT {
                        if m & (1 << i) != 0 {
                            if let Some(name) = turn_lane_name(1 << i) {
                                if !tl.is_empty() {
                                    tl.push(K_TURN_LANE_DELIMITER);
                                }
                                tl.push_str(name);
                            }
                        }
                    }
                    out.push_str(&tl);
                }
                out.push(K_LANE_DELIMITER);
            }
        }
        out.pop();
        out
    }

    /// `GetTurnLaneString`: OSM `turn:lanes` text to `|`-separated numeric masks.
    #[must_use]
    pub fn get_turn_lane_string(osmstr: &str) -> String {
        let mut tl = String::new();
        for item in getline_split(osmstr, K_LANE_DELIMITER) {
            if !tl.is_empty() {
                tl.push(K_LANE_DELIMITER);
            }
            let mask = getline_split(item, K_TURN_LANE_DELIMITER)
                .filter_map(turn_lane_mask)
                .fold(0u16, |a, b| a | b);
            tl.push_str(&mask.to_string());
        }
        if osmstr.ends_with(K_LANE_DELIMITER) {
            tl.push(K_LANE_DELIMITER);
            tl.push('0');
        }
        tl
    }
}
