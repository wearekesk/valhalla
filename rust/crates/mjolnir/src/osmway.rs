//! Port of `valhalla/mjolnir/osmway.h` and `src/mjolnir/osmway.cc` (`OSMWay`, 320 bytes on disk).

use std::collections::{BTreeMap, HashMap};

use baldr::bitfield;
use baldr::edge_info::{K_LINGUISTIC_HEADER_SIZE, LinguisticTextHeader};
use baldr::graphconstants::{
    CycleLane, HOVEdgeType, K_LEVEL_RANGE_SEPARATOR, K_MAX_LANE_COUNT, Language,
    PronunciationAlphabet, RoadClass, SacScale, Surface, TaggedValue, Use,
};

use crate::osmlinguistic::{DiffType, OSMLinguisticType};
use crate::uniquenames::UniqueNames;

const K_MAX_NODES_PER_WAY: u32 = 65535;
const K_UNLIMITED_OSM_SPEED: u8 = u8::MAX;
const K_MAX_OSM_SPEED: f32 = 140.0;

/// `(OSMLinguistic::Type, PronunciationAlphabet)` → string index, as built by the graph builder.
pub type LinguisticMap = BTreeMap<(u8, u8), u32>;

/// Counters of `build_stats` that `osmway.cc` increments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OSMWayStat {
    ExceededMaxNodesPerWay,
    ExceededMaxOSMSpeed,
    ExceededMaxOSMSpeedLimit,
    ExceededMaxOSMTruckSpeed,
    InvalidLevel,
}

/// The single point where `osmway.cc` reports to `build_stats`. `build_stats` lives in
/// `crate::util`; route these to it when the two modules are merged.
fn increment_stat(stat: OSMWayStat) {
    tracing::debug!("build_stats: {stat:?}");
}

/// `GetTagTokens(tag_value, delim)`: split on a char, keeping empty tokens (an empty input
/// gives one empty token). Duplicate of the `util` helper so this module stands alone.
pub(crate) fn get_tag_tokens(tag_value: &str, delim: char) -> Vec<String> {
    tag_value.split(delim).map(str::to_string).collect()
}

/// `GetTagTokens(tag_value, delim_str)`: split on a string; an empty trailing token is dropped.
pub(crate) fn get_tag_tokens_str(tag_value: &str, delim_str: &str) -> Vec<String> {
    if delim_str.is_empty() {
        return vec![tag_value.to_string()];
    }
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(pos) = tag_value[start..].find(delim_str) {
        tokens.push(tag_value[start..start + pos].to_string());
        start += pos + delim_str.len();
    }
    if start < tag_value.len() {
        tokens.push(tag_value[start..].to_string());
    }
    tokens
}

/// `midgard::to_float<float>`: `std::from_chars` on the longest valid prefix, with a leading
/// `+` allowed (but not `+-`). `None` where C++ throws `std::invalid_argument`.
pub(crate) fn to_float(value: &str) -> Option<f32> {
    let had_plus = value.starts_with('+');
    let v = if had_plus { &value[1..] } else { value };
    let b = v.as_bytes();
    let mut i = 0;
    let neg = b.first() == Some(&b'-');
    if neg {
        i = 1;
    }
    let rest = &v[i..];
    let starts_ci = |s: &str, p: &str| s.len() >= p.len() && s[..p.len()].eq_ignore_ascii_case(p);
    let result: f32 = if starts_ci(rest, "inf") {
        if neg {
            f32::NEG_INFINITY
        } else {
            f32::INFINITY
        }
    } else if starts_ci(rest, "nan") {
        f32::NAN
    } else {
        let start = i;
        let mut digits = 0;
        let mut nonzero = false;
        while i < b.len() && b[i].is_ascii_digit() {
            nonzero |= b[i] != b'0';
            i += 1;
            digits += 1;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                nonzero |= b[i] != b'0';
                i += 1;
                digits += 1;
            }
        }
        if digits == 0 {
            return None;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                j += 1;
            }
            if j < b.len() && b[j].is_ascii_digit() {
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let parsed: f32 = v[start..i].parse().ok()?;
        // from_chars reports result_out_of_range for overflow and underflow
        if parsed.is_infinite() || (nonzero && (parsed == 0.0 || parsed.is_subnormal())) {
            return None;
        }
        if neg { -parsed } else { parsed }
    };
    if had_plus && result < 0.0 {
        return None;
    }
    Some(result)
}

/// Length of capture group 1 of the first match of `\d+\.(\d+)` in `s`.
fn float_regex_precision(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    for j in 1..b.len().saturating_sub(1) {
        if b[j] == b'.' && b[j - 1].is_ascii_digit() && b[j + 1].is_ascii_digit() {
            return Some(b[j + 1..].iter().take_while(|c| c.is_ascii_digit()).count());
        }
    }
    None
}

/// `boost::split(..., token_compress_on)` on a single char.
fn split_compress(s: &str, delim: char) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    let mut last_was_delim = false;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if c == delim {
            if !last_was_delim {
                out.push(&s[start..i]);
            }
            start = i + c.len_utf8();
            last_was_delim = true;
        } else {
            last_was_delim = false;
        }
    }
    out.push(&s[start..]);
    out
}

/// 7-bit varint encoding of a level with `precision` decimal digits (zigzag for negatives).
fn encode_level(lvl: f32, precision: i32) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(2);
    let mut val = (f64::from(lvl) * 10f64.powi(precision)) as i32;
    val = if val < 0 {
        !((val as u32) << 1) as i32
    } else {
        val.wrapping_shl(1)
    };
    while val > 0x7f {
        encoded.push((0x80 | (val & 0x7f)) as u8);
        val >>= 7;
    }
    encoded.push((val & 0x7f) as u8);
    encoded
}

fn header_bytes(
    language: u8,
    length: u8,
    alphabet: PronunciationAlphabet,
    name_index: u8,
) -> [u8; K_LINGUISTIC_HEADER_SIZE] {
    let mut h = LinguisticTextHeader::default();
    h.set_language(language);
    h.set_length(length);
    h.set_phonetic_alphabet(alphabet.0);
    h.set_name_index(name_index);
    h.stored_bytes()
}

fn find_lang(default_languages: &[(String, bool)], lang: &str) -> bool {
    default_languages.iter().any(|p| p.0 == lang)
}

macro_rules! index_fields {
    ($($field:ident, $get:ident, $set:ident;)*) => {
        impl OSMWay {
            $(
                pub fn $set(&mut self, idx: u32) {
                    self.$field = idx;
                }
                pub fn $get(&self) -> u32 {
                    self.$field
                }
            )*
        }
    };
}

/// An OSM way as stored in `ways.bin`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct OSMWay {
    pub osmwayid_: u64,

    pub ref_index_: u32,
    pub ref_lang_index_: u32,
    pub ref_left_index_: u32,
    pub ref_left_lang_index_: u32,
    pub ref_right_index_: u32,
    pub ref_right_lang_index_: u32,

    pub int_ref_index_: u32,
    pub int_ref_lang_index_: u32,
    pub int_ref_left_index_: u32,
    pub int_ref_left_lang_index_: u32,
    pub int_ref_right_index_: u32,
    pub int_ref_right_lang_index_: u32,

    pub name_index_: u32,
    pub name_lang_index_: u32,
    pub name_left_index_: u32,
    pub name_left_lang_index_: u32,
    pub name_right_index_: u32,
    pub name_right_lang_index_: u32,

    pub name_forward_index_: u32,
    pub name_forward_lang_index_: u32,
    pub name_backward_index_: u32,
    pub name_backward_lang_index_: u32,

    pub alt_name_index_: u32,
    pub alt_name_lang_index_: u32,
    pub alt_name_left_index_: u32,
    pub alt_name_left_lang_index_: u32,
    pub alt_name_right_index_: u32,
    pub alt_name_right_lang_index_: u32,

    pub official_name_index_: u32,
    pub official_name_lang_index_: u32,
    pub official_name_left_index_: u32,
    pub official_name_left_lang_index_: u32,
    pub official_name_right_index_: u32,
    pub official_name_right_lang_index_: u32,

    pub tunnel_name_index_: u32,
    pub tunnel_name_lang_index_: u32,
    pub tunnel_name_left_index_: u32,
    pub tunnel_name_left_lang_index_: u32,
    pub tunnel_name_right_index_: u32,
    pub tunnel_name_right_lang_index_: u32,

    pub fwd_turn_lanes_index_: u32,
    pub bwd_turn_lanes_index_: u32,

    pub fwd_jct_base_index_: u32,
    pub bwd_jct_base_index_: u32,

    pub fwd_jct_overlay_index_: u32,
    pub bwd_jct_overlay_index_: u32,

    pub fwd_signboard_base_index_: u32,
    pub bwd_signboard_base_index_: u32,

    pub destination_index_: u32,
    pub destination_lang_index_: u32,
    pub destination_forward_index_: u32,
    pub destination_backward_index_: u32,
    pub destination_forward_lang_index_: u32,
    pub destination_backward_lang_index_: u32,
    pub destination_ref_index_: u32,
    pub destination_ref_lang_index_: u32,
    pub destination_ref_to_index_: u32,
    pub destination_ref_to_lang_index_: u32,
    pub destination_int_ref_index_: u32,
    pub destination_int_ref_to_index_: u32,
    pub destination_street_index_: u32,
    pub destination_street_lang_index_: u32,
    pub destination_street_to_index_: u32,
    pub destination_street_to_lang_index_: u32,
    pub junction_name_index_: u32,
    pub junction_name_lang_index_: u32,
    pub junction_ref_index_: u32,
    pub junction_ref_lang_index_: u32,

    pub level_index_: u32,
    pub level_ref_index_: u32,

    /// Duration of a ferry in seconds.
    pub duration_: u32,

    attributes_: u32,
    classification_: u32,
    access_: u16,
    bike_: u16,

    pub nodecount_: u16,
    pub speed_limit_: u8,
    pub speed_: u8,
    pub backward_speed_: u8,
    pub forward_speed_: u8,
    pub truck_speed_: u8,
    pub truck_speed_forward_: u8,
    pub truck_speed_backward_: u8,
    pub layer_: i8,
    /// Trailing padding of the C++ struct (alignment 8).
    _pad: [u8; 6],
}

const _: () = assert!(std::mem::size_of::<OSMWay>() == 320);

bitfield! { OSMWay {
    attributes_: u32 {
        pub destination_only -> bool, pub set_destination_only: 1,
        pub no_thru_traffic -> bool, pub set_no_thru_traffic: 1,
        pub oneway -> bool, pub set_oneway: 1,
        pub oneway_reverse -> bool, pub set_oneway_reverse: 1,
        pub roundabout -> bool, pub set_roundabout: 1,
        pub ferry -> bool, pub set_ferry: 1,
        pub rail -> bool, pub set_rail: 1,
        pub surface -> Surface, pub set_surface: 3,
        pub tunnel -> bool, pub set_tunnel: 1,
        pub toll -> bool, pub set_toll: 1,
        pub bridge -> bool, pub set_bridge: 1,
        pub multiple_levels -> bool, pub set_multiple_levels: 1,
        pub drive_on_right -> bool, pub set_drive_on_right: 1,
        pub bike_network -> u32, pub set_bike_network: 4,
        pub exit -> bool, pub set_exit: 1,
        pub tagged_speed -> bool, pub set_tagged_speed: 1,
        pub forward_tagged_speed -> bool, pub set_forward_tagged_speed: 1,
        pub backward_tagged_speed -> bool, pub set_backward_tagged_speed: 1,
        pub tagged_lanes -> bool, pub set_tagged_lanes: 1,
        pub forward_tagged_lanes -> bool, pub set_forward_tagged_lanes: 1,
        pub backward_tagged_lanes -> bool, pub set_backward_tagged_lanes: 1,
        pub truck_route -> bool, pub set_truck_route: 1,
        pub sidewalk_right -> bool, pub set_sidewalk_right: 1,
        pub sidewalk_left -> bool, pub set_sidewalk_left: 1,
        pub sac_scale -> SacScale, pub set_sac_scale: 3,
    }
    classification_: u32 {
        pub road_class -> RoadClass, pub set_road_class: 3,
        pub link -> bool, pub set_link: 1,
        pub use_ -> Use, pub set_use: 6,
        pub lanes -> u32, set_lanes_bits: 4,
        pub forward_lanes -> u32, set_forward_lanes_bits: 4,
        pub backward_lanes -> u32, set_backward_lanes_bits: 4,
        pub turn_channel -> bool, pub set_turn_channel: 1,
        pub wheelchair -> bool, pub set_wheelchair: 1,
        pub wheelchair_tag -> bool, pub set_wheelchair_tag: 1,
        pub has_user_tags -> bool, pub set_has_user_tags: 1,
        pub has_pronunciation_tags -> bool, pub set_has_pronunciation_tags: 1,
        pub internal -> bool, pub set_internal: 1,
        pub hov_type -> HOVEdgeType, pub set_hov_type: 1,
        pub indoor -> bool, pub set_indoor: 1,
        pub pedestrian_forward -> bool, pub set_pedestrian_forward: 1,
        pub pedestrian_backward -> bool, pub set_pedestrian_backward: 1,
    }
    access_: u16 {
        pub auto_forward -> bool, pub set_auto_forward: 1,
        pub bus_forward -> bool, pub set_bus_forward: 1,
        pub taxi_forward -> bool, pub set_taxi_forward: 1,
        pub truck_forward -> bool, pub set_truck_forward: 1,
        pub motorcycle_forward -> bool, pub set_motorcycle_forward: 1,
        pub emergency_forward -> bool, pub set_emergency_forward: 1,
        pub hov_forward -> bool, pub set_hov_forward: 1,
        pub moped_forward -> bool, pub set_moped_forward: 1,
        pub auto_backward -> bool, pub set_auto_backward: 1,
        pub bus_backward -> bool, pub set_bus_backward: 1,
        pub taxi_backward -> bool, pub set_taxi_backward: 1,
        pub truck_backward -> bool, pub set_truck_backward: 1,
        pub motorcycle_backward -> bool, pub set_motorcycle_backward: 1,
        pub emergency_backward -> bool, pub set_emergency_backward: 1,
        pub hov_backward -> bool, pub set_hov_backward: 1,
        pub moped_backward -> bool, pub set_moped_backward: 1,
    }
    bike_: u16 {
        pub cyclelane_right -> CycleLane, pub set_cyclelane_right: 2,
        pub cyclelane_left -> CycleLane, pub set_cyclelane_left: 2,
        pub cyclelane_right_opposite -> bool, pub set_cyclelane_right_opposite: 1,
        pub cyclelane_left_opposite -> bool, pub set_cyclelane_left_opposite: 1,
        pub shoulder_right -> bool, pub set_shoulder_right: 1,
        pub shoulder_left -> bool, pub set_shoulder_left: 1,
        pub dismount -> bool, pub set_dismount: 1,
        pub use_sidepath -> bool, pub set_use_sidepath: 1,
        pub bike_forward -> bool, pub set_bike_forward: 1,
        pub bike_backward -> bool, pub set_bike_backward: 1,
        pub lit -> bool, pub set_lit: 1,
        pub destination_only_hgv -> bool, pub set_destination_only_hgv: 1,
        pub area -> bool, pub set_area: 1,
        spare2 -> u16, set_spare2: 1,
    }
}}

index_fields! {
    ref_index_, ref_index, set_ref_index;
    ref_lang_index_, ref_lang_index, set_ref_lang_index;
    ref_left_index_, ref_left_index, set_ref_left_index;
    ref_left_lang_index_, ref_left_lang_index, set_ref_left_lang_index;
    ref_right_index_, ref_right_index, set_ref_right_index;
    ref_right_lang_index_, ref_right_lang_index, set_ref_right_lang_index;
    int_ref_index_, int_ref_index, set_int_ref_index;
    int_ref_lang_index_, int_ref_lang_index, set_int_ref_lang_index;
    int_ref_left_index_, int_ref_left_index, set_int_ref_left_index;
    int_ref_left_lang_index_, int_ref_left_lang_index, set_int_ref_left_lang_index;
    int_ref_right_index_, int_ref_right_index, set_int_ref_right_index;
    int_ref_right_lang_index_, int_ref_right_lang_index, set_int_ref_right_lang_index;
    name_index_, name_index, set_name_index;
    name_lang_index_, name_lang_index, set_name_lang_index;
    name_left_index_, name_left_index, set_name_left_index;
    name_left_lang_index_, name_left_lang_index, set_name_left_lang_index;
    name_right_index_, name_right_index, set_name_right_index;
    name_right_lang_index_, name_right_lang_index, set_name_right_lang_index;
    name_forward_index_, name_forward_index, set_name_forward_index;
    name_forward_lang_index_, name_forward_lang_index, set_name_forward_lang_index;
    name_backward_index_, name_backward_index, set_name_backward_index;
    name_backward_lang_index_, name_backward_lang_index, set_name_backward_lang_index;
    alt_name_index_, alt_name_index, set_alt_name_index;
    alt_name_lang_index_, alt_name_lang_index, set_alt_name_lang_index;
    alt_name_left_index_, alt_name_left_index, set_alt_name_left_index;
    alt_name_left_lang_index_, alt_name_left_lang_index, set_alt_name_left_lang_index;
    alt_name_right_index_, alt_name_right_index, set_alt_name_right_index;
    alt_name_right_lang_index_, alt_name_right_lang_index, set_alt_name_right_lang_index;
    official_name_index_, official_name_index, set_official_name_index;
    official_name_lang_index_, official_name_lang_index, set_official_name_lang_index;
    official_name_left_index_, official_name_left_index, set_official_name_left_index;
    official_name_left_lang_index_, official_name_left_lang_index,
        set_official_name_left_lang_index;
    official_name_right_index_, official_name_right_index, set_official_name_right_index;
    official_name_right_lang_index_, official_name_right_lang_index,
        set_official_name_right_lang_index;
    tunnel_name_index_, tunnel_name_index, set_tunnel_name_index;
    tunnel_name_lang_index_, tunnel_name_lang_index, set_tunnel_name_lang_index;
    tunnel_name_left_index_, tunnel_name_left_index, set_tunnel_name_left_index;
    tunnel_name_left_lang_index_, tunnel_name_left_lang_index, set_tunnel_name_left_lang_index;
    tunnel_name_right_index_, tunnel_name_right_index, set_tunnel_name_right_index;
    tunnel_name_right_lang_index_, tunnel_name_right_lang_index,
        set_tunnel_name_right_lang_index;
    fwd_turn_lanes_index_, fwd_turn_lanes_index, set_fwd_turn_lanes_index;
    bwd_turn_lanes_index_, bwd_turn_lanes_index, set_bwd_turn_lanes_index;
    fwd_jct_base_index_, fwd_jct_base_index, set_fwd_jct_base_index;
    bwd_jct_base_index_, bwd_jct_base_index, set_bwd_jct_base_index;
    fwd_jct_overlay_index_, fwd_jct_overlay_index, set_fwd_jct_overlay_index;
    bwd_jct_overlay_index_, bwd_jct_overlay_index, set_bwd_jct_overlay_index;
    fwd_signboard_base_index_, fwd_signboard_base_index, set_fwd_signboard_base_index;
    bwd_signboard_base_index_, bwd_signboard_base_index, set_bwd_signboard_base_index;
    destination_index_, destination_index, set_destination_index;
    destination_lang_index_, destination_lang_index, set_destination_lang_index;
    destination_forward_index_, destination_forward_index, set_destination_forward_index;
    destination_forward_lang_index_, destination_forward_lang_index,
        set_destination_forward_lang_index;
    destination_backward_index_, destination_backward_index, set_destination_backward_index;
    destination_backward_lang_index_, destination_backward_lang_index,
        set_destination_backward_lang_index;
    destination_ref_index_, destination_ref_index, set_destination_ref_index;
    destination_ref_lang_index_, destination_ref_lang_index, set_destination_ref_lang_index;
    destination_ref_to_index_, destination_ref_to_index, set_destination_ref_to_index;
    destination_ref_to_lang_index_, destination_ref_to_lang_index,
        set_destination_ref_to_lang_index;
    destination_int_ref_index_, destination_int_ref_index, set_destination_int_ref_index;
    destination_int_ref_to_index_, destination_int_ref_to_index,
        set_destination_int_ref_to_index;
    destination_street_index_, destination_street_index, set_destination_street_index;
    destination_street_lang_index_, destination_street_lang_index,
        set_destination_street_lang_index;
    destination_street_to_index_, destination_street_to_index, set_destination_street_to_index;
    destination_street_to_lang_index_, destination_street_to_lang_index,
        set_destination_street_to_lang_index;
    junction_name_index_, junction_name_index, set_junction_name_index;
    junction_name_lang_index_, junction_name_lang_index, set_junction_name_lang_index;
    junction_ref_index_, junction_ref_index, set_junction_ref_index;
    junction_ref_lang_index_, junction_ref_lang_index, set_junction_ref_lang_index;
    level_index_, level_index, set_level_index;
    level_ref_index_, level_ref_index, set_level_ref_index;
    duration_, duration, set_duration;
}

/// Rounds like `static_cast<unsigned char>(speed + 0.5f)`.
fn round_speed(speed: f32) -> u8 {
    (speed + 0.5) as u8
}

impl OSMWay {
    /// `OSMWay(id)`: zeroed with the way id set.
    pub fn new(id: u64) -> Self {
        Self {
            osmwayid_: id,
            ..Self::default()
        }
    }

    pub fn set_way_id(&mut self, id: u64) {
        self.osmwayid_ = id;
    }

    pub fn way_id(&self) -> u64 {
        self.osmwayid_
    }

    /// Clamped to 65535 nodes.
    pub fn set_node_count(&mut self, count: u32) {
        if count > K_MAX_NODES_PER_WAY {
            tracing::debug!("Exceeded max nodes per way: {count}");
            increment_stat(OSMWayStat::ExceededMaxNodesPerWay);
            self.nodecount_ = K_MAX_NODES_PER_WAY as u16;
        } else {
            self.nodecount_ = count as u16;
        }
    }

    pub fn node_count(&self) -> u32 {
        u32::from(self.nodecount_)
    }

    fn clamp_speed(&self, speed: f32, stat: OSMWayStat, what: &str) -> u8 {
        if speed > K_MAX_OSM_SPEED {
            tracing::debug!("Exceeded max {what}speed for way id: {}", self.osmwayid_);
            increment_stat(stat);
            K_MAX_OSM_SPEED as u8
        } else {
            round_speed(speed)
        }
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed_ = self.clamp_speed(speed, OSMWayStat::ExceededMaxOSMSpeed, "");
    }

    pub fn speed(&self) -> u8 {
        self.speed_
    }

    #[allow(clippy::float_cmp)]
    pub fn set_speed_limit(&mut self, speed_limit: f32) {
        if speed_limit == f32::from(K_UNLIMITED_OSM_SPEED) {
            self.speed_limit_ = K_UNLIMITED_OSM_SPEED;
        } else {
            self.speed_limit_ =
                self.clamp_speed(speed_limit, OSMWayStat::ExceededMaxOSMSpeedLimit, "");
        }
    }

    pub fn speed_limit(&self) -> u8 {
        self.speed_limit_
    }

    pub fn set_backward_speed(&mut self, backward_speed: f32) {
        self.backward_speed_ =
            self.clamp_speed(backward_speed, OSMWayStat::ExceededMaxOSMSpeed, "backward ");
    }

    pub fn backward_speed(&self) -> u8 {
        self.backward_speed_
    }

    pub fn set_forward_speed(&mut self, forward_speed: f32) {
        self.forward_speed_ =
            self.clamp_speed(forward_speed, OSMWayStat::ExceededMaxOSMSpeed, "forward ");
    }

    pub fn forward_speed(&self) -> u8 {
        self.forward_speed_
    }

    pub fn set_truck_speed(&mut self, speed: f32) {
        self.truck_speed_ = self.clamp_speed(speed, OSMWayStat::ExceededMaxOSMTruckSpeed, "truck ");
    }

    pub fn truck_speed(&self) -> u8 {
        self.truck_speed_
    }

    pub fn set_truck_speed_forward(&mut self, speed: f32) {
        self.truck_speed_forward_ = self.clamp_speed(
            speed,
            OSMWayStat::ExceededMaxOSMTruckSpeed,
            "forward truck ",
        );
    }

    pub fn truck_speed_forward(&self) -> u8 {
        self.truck_speed_forward_
    }

    pub fn set_truck_speed_backward(&mut self, speed: f32) {
        self.truck_speed_backward_ = self.clamp_speed(
            speed,
            OSMWayStat::ExceededMaxOSMTruckSpeed,
            "backward truck ",
        );
    }

    pub fn truck_speed_backward(&self) -> u8 {
        self.truck_speed_backward_
    }

    /// Clamped to `kMaxLaneCount`.
    pub fn set_lanes(&mut self, lanes: u32) {
        self.set_lanes_bits(lanes.min(K_MAX_LANE_COUNT));
    }

    pub fn set_backward_lanes(&mut self, backward_lanes: u32) {
        self.set_backward_lanes_bits(backward_lanes.min(K_MAX_LANE_COUNT));
    }

    pub fn set_forward_lanes(&mut self, forward_lanes: u32) {
        self.set_forward_lanes_bits(forward_lanes.min(K_MAX_LANE_COUNT));
    }

    pub fn set_layer(&mut self, layer: i8) {
        self.layer_ = layer;
    }

    pub fn layer(&self) -> i8 {
        self.layer_
    }

    /// `AddPronunciationsWithLang`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_pronunciations_with_lang(
        &self,
        pronunciations: &mut Vec<Vec<u8>>,
        lang_map: &mut BTreeMap<usize, Language>,
        verbal_type: PronunciationAlphabet,
        pronunciation_tokens: &[String],
        pronunciation_langs: &[Language],
        token_langs: &[Language],
        token_size: usize,
        key: usize,
    ) {
        let get_pronunciations = |index_map: &BTreeMap<usize, usize>| -> Vec<u8> {
            let mut name_index = key as u8;
            let mut pronunciation = Vec::new();
            for (i, t) in pronunciation_tokens.iter().enumerate() {
                if !index_map.is_empty() {
                    match index_map.get(&i) {
                        Some(&idx) => name_index = idx as u8,
                        None => continue,
                    }
                }
                if t.is_empty() {
                    // pronunciation is blank: just add the language
                    if pronunciation_langs.is_empty() {
                        continue;
                    }
                    pronunciation.extend_from_slice(&header_bytes(
                        pronunciation_langs[i].0,
                        0,
                        PronunciationAlphabet::None,
                        name_index,
                    ));
                } else {
                    let language = if pronunciation_langs.is_empty() {
                        Language::None.0
                    } else {
                        pronunciation_langs[i].0
                    };
                    pronunciation.extend_from_slice(&header_bytes(
                        language,
                        t.len() as u8,
                        verbal_type,
                        name_index,
                    ));
                    pronunciation.extend_from_slice(t.as_bytes());
                }
                if index_map.is_empty() {
                    // a 4-bit field in C++, so it wraps
                    name_index = name_index.wrapping_add(1) & 0x0f;
                }
            }
            pronunciation
        };

        let mut process = false;
        let mut found = false;
        let mut index_map: BTreeMap<usize, usize> = BTreeMap::new();
        let mut k = key;

        if (pronunciation_langs.is_empty() && token_langs.is_empty())
            || ((!pronunciation_langs.is_empty() && token_langs.is_empty())
                && (pronunciation_langs.len() <= token_size))
        {
            process = true;
        } else {
            for &tl in token_langs {
                for (j, &pl) in pronunciation_langs.iter().enumerate() {
                    if tl == pl {
                        if index_map.contains_key(&j) {
                            continue;
                        }
                        index_map.insert(j, k);
                        k += 1;
                        process = true;
                        found = true;
                        break;
                    }
                }
                if !found {
                    lang_map.entry(k).or_insert(tl);
                    k += 1;
                }
                found = false;
            }
        }

        if lang_map.is_empty() && pronunciation_langs.is_empty() && !token_langs.is_empty() {
            for &tl in token_langs {
                lang_map.entry(k).or_insert(tl);
                k += 1;
            }
        }

        if process {
            let p = get_pronunciations(&index_map);
            if !p.is_empty() {
                pronunciations.push(p);
            }
        }
    }

    /// `AddPronunciations`: one call of [`Self::add_pronunciations_with_lang`] per alphabet
    /// that has a pronunciation.
    #[allow(clippy::too_many_arguments)]
    pub fn add_pronunciations(
        &self,
        pronunciations: &mut Vec<Vec<u8>>,
        lang_map: &mut BTreeMap<usize, Language>,
        name_offset_map: &UniqueNames,
        default_languages: &[(String, bool)],
        token_langs: &[Language],
        ipa_index: u32,
        ipa_lang_index: u32,
        nt_sampa_index: u32,
        nt_sampa_lang_index: u32,
        katakana_index: u32,
        katakana_lang_index: u32,
        jeita_index: u32,
        jeita_lang_index: u32,
        token_size: usize,
        key: usize,
        diff_names: bool,
    ) {
        for (index, lang_index, alphabet) in [
            (ipa_index, ipa_lang_index, PronunciationAlphabet::Ipa),
            (
                nt_sampa_index,
                nt_sampa_lang_index,
                PronunciationAlphabet::NtSampa,
            ),
            (
                katakana_index,
                katakana_lang_index,
                PronunciationAlphabet::Katakana,
            ),
            (jeita_index, jeita_lang_index, PronunciationAlphabet::Jeita),
        ] {
            if index != 0 {
                let mut pronunciation_langs = Vec::new();
                let mut pronunciation_tokens = Vec::new();
                Self::process_names_pronunciations(
                    name_offset_map,
                    default_languages,
                    index,
                    lang_index,
                    &mut pronunciation_tokens,
                    &mut pronunciation_langs,
                    diff_names,
                    true,
                );
                self.add_pronunciations_with_lang(
                    pronunciations,
                    lang_map,
                    alphabet,
                    &pronunciation_tokens,
                    &pronunciation_langs,
                    token_langs,
                    token_size,
                    key,
                );
            }
        }
    }

    /// `AddLanguage`: a header-only linguistic record for `lang` (nothing for `Language::None`).
    pub fn add_language(&self, linguistics: &mut Vec<Vec<u8>>, index: usize, lang: Language) {
        if lang != Language::None {
            linguistics
                .push(header_bytes(lang.0, 0, PronunciationAlphabet::None, index as u8).to_vec());
        }
    }

    /// `ProcessNamesPronunciations`: split the names (or pronunciations) at `name_index` and
    /// their languages at `name_lang_index`, keep the ones in the country's languages and sort
    /// them in the country's language order.
    #[allow(clippy::too_many_arguments)]
    pub fn process_names_pronunciations(
        name_offset_map: &UniqueNames,
        default_languages: &[(String, bool)],
        name_index: u32,
        name_lang_index: u32,
        tokens: &mut Vec<String>,
        token_langs: &mut Vec<Language>,
        diff_names: bool,
        allow_empty_tokens: bool,
    ) {
        let mut found_languages: Vec<String> = Vec::new();
        let mut new_sort_order: Vec<String> = Vec::new();
        let mut updated_token_languages: Vec<(String, String)> = Vec::new();
        let mut tokens_w_langs: Vec<(String, String)> = Vec::new();
        *tokens = get_tag_tokens(&name_offset_map.name(name_index), ';');
        let mut token_languages = get_tag_tokens(&name_offset_map.name(name_lang_index), ';');

        if default_languages.is_empty() {
            return;
        }

        let mut all_default = false;
        let mut all_blank = true;

        if default_languages.len() > 1 && default_languages[1..].iter().all(|p| p.1) {
            all_default = true;
        }

        if name_index != 0 && name_lang_index == 0 {
            token_languages = vec![String::new(); tokens.len()];
        }

        if tokens.len() != token_languages.len() {
            return;
        }

        for i in 0..token_languages.len() {
            let current_lang = &token_languages[i];
            if find_lang(default_languages, current_lang) {
                if !current_lang.is_empty() {
                    all_blank = false;
                }
                if allow_empty_tokens || !tokens[i].is_empty() {
                    updated_token_languages.push((tokens[i].clone(), current_lang.clone()));
                    if !current_lang.is_empty() {
                        tokens_w_langs.push((tokens[i].clone(), current_lang.clone()));
                    }
                }
            }
        }

        let mut lang_sort_order: HashMap<String, u32> = HashMap::new();
        new_sort_order.push(String::new());

        for (i, dl) in default_languages.iter().enumerate() {
            if i != 0 {
                found_languages.push(dl.0.clone());
            }
            lang_sort_order.insert(dl.0.clone(), i as u32);
        }

        // operator[] on a missing key yields 0
        let order = |m: &HashMap<String, u32>, k: &str| m.get(k).copied().unwrap_or(0);

        updated_token_languages.sort_by_key(|p| order(&lang_sort_order, &p.1));
        tokens_w_langs.sort_by_key(|p| order(&lang_sort_order, &p.1));

        let mut multilingual_names: Vec<String> = Vec::new();
        let mut multilingual_names_found: Vec<String> = Vec::new();
        let mut names_w_no_lang: Vec<String> = Vec::new();
        let mut supported_names: Vec<String> = Vec::new();
        let mut multilingual_langs_found: Vec<Language> = Vec::new();
        let mut supported_langs: Vec<Language> = Vec::new();

        for (name, current_lang) in &updated_token_languages {
            if current_lang.is_empty() {
                // multilingual name, e.g. "Place Saint-Pierre - Sint-Pietersplein"
                let mut temp_names = get_tag_tokens_str(name, " - ");
                if temp_names.len() < 2 {
                    temp_names = get_tag_tokens_str(name, " / ");
                }
                if temp_names.len() >= 2 {
                    multilingual_names.extend(temp_names.iter().cloned());
                    if !diff_names {
                        names_w_no_lang.extend(temp_names);
                    }
                } else if let Some(it) = tokens_w_langs.iter().find(|p| p.0 == *name) {
                    new_sort_order.push(it.1.clone());
                } else {
                    names_w_no_lang.push(name.clone());
                }
            } else if multilingual_names.contains(name) {
                multilingual_names_found.push(name.clone());
                multilingual_langs_found.push(Language::from_code(current_lang));
                found_languages.retain(|l| l != current_lang);
                if !diff_names {
                    names_w_no_lang.retain(|n| n != name);
                }
            } else if find_lang(default_languages, current_lang) {
                supported_names.push(name.clone());
                supported_langs.push(Language::from_code(current_lang));
                found_languages.retain(|l| l != current_lang);
            }
        }

        let multi_names = !multilingual_names_found.is_empty();
        let allowed_names = !supported_names.is_empty();

        if multi_names || allowed_names {
            // a name with a language was found in the name key: redo the sort order
            if new_sort_order.len() != 1 {
                let mut count = 0u32;
                lang_sort_order.clear();
                for lang in &new_sort_order {
                    lang_sort_order.insert(lang.clone(), count);
                    count += 1;
                }
                for dl in default_languages {
                    if !lang_sort_order.contains_key(&dl.0) {
                        lang_sort_order.insert(dl.0.clone(), count);
                        count += 1;
                    }
                }
            }

            tokens.clear();
            token_langs.clear();
            if multi_names {
                if !diff_names && !names_w_no_lang.is_empty() && found_languages.len() == 1 {
                    let mut temp: Vec<(String, String)> = names_w_no_lang
                        .iter()
                        .map(|n| (n.clone(), found_languages[0].clone()))
                        .collect();
                    for (n, l) in multilingual_names_found
                        .iter()
                        .zip(&multilingual_langs_found)
                    {
                        temp.push((n.clone(), l.as_str().to_string()));
                    }
                    temp.sort_by_key(|p| order(&lang_sort_order, &p.1));
                    for (n, l) in temp {
                        tokens.push(n);
                        token_langs.push(Language::from_code(&l));
                    }
                } else {
                    tokens.extend(multilingual_names_found.iter().cloned());
                    token_langs.extend(multilingual_langs_found.iter().copied());
                }
            }
            if allowed_names {
                if !names_w_no_lang.is_empty() && found_languages.len() == 1 {
                    // assume the language
                    for n in &names_w_no_lang {
                        tokens.push(n.clone());
                        token_langs.push(Language::from_code(&found_languages[0]));
                    }
                    tokens.extend(supported_names.iter().cloned());
                    token_langs.extend(supported_langs.iter().copied());
                } else {
                    // name key not found but all the languages were found
                    let mut temp: Vec<(String, String)> = names_w_no_lang
                        .iter()
                        .map(|n| (n.clone(), String::new()))
                        .collect();
                    for (n, l) in supported_names.iter().zip(&supported_langs) {
                        temp.push((n.clone(), l.as_str().to_string()));
                    }
                    temp.sort_by_key(|p| order(&lang_sort_order, &p.1));
                    for (n, l) in temp {
                        tokens.push(n);
                        token_langs.push(Language::from_code(&l));
                    }
                }
            }
        } else {
            // bail
            tokens.clear();
            token_langs.clear();
            if (updated_token_languages.len() > 1 && !all_blank && name_lang_index != 0)
                || (default_languages.len() > 2 && all_blank && name_lang_index == 0)
            {
                all_default = false;
            }
            for (name, lang) in &updated_token_languages {
                if lang.is_empty() {
                    tokens.push(name.clone());
                    if all_default {
                        token_langs.push(Language::from_code(&default_languages[1].0));
                    }
                }
            }
        }
    }

    /// The `AddPronunciations` call for one name group with linguistic type `t`.
    #[allow(clippy::too_many_arguments)]
    fn add_group_pronunciations(
        &self,
        t: OSMLinguisticType,
        linguistics: &mut Vec<Vec<u8>>,
        lang_map: &mut BTreeMap<usize, Language>,
        name_offset_map: &UniqueNames,
        pronunciation_map: &LinguisticMap,
        lang_map_in: &LinguisticMap,
        default_languages: &[(String, bool)],
        token_langs: &[Language],
        token_size: usize,
        key: usize,
        diff_names: bool,
    ) {
        use PronunciationAlphabet as PA;
        let t = t as u8;
        let p = |a: PronunciationAlphabet| pronunciation_map.get(&(t, a.0)).copied().unwrap_or(0);
        let l = |a: PronunciationAlphabet| lang_map_in.get(&(t, a.0)).copied().unwrap_or(0);
        self.add_pronunciations(
            linguistics,
            lang_map,
            name_offset_map,
            default_languages,
            token_langs,
            p(PA::Ipa),
            l(PA::Ipa),
            p(PA::NtSampa),
            l(PA::NtSampa),
            p(PA::Katakana),
            l(PA::Katakana),
            p(PA::Jeita),
            l(PA::Jeita),
            token_size,
            key,
            diff_names,
        );
    }

    /// Appends the language-only records after a group's pronunciations.
    fn add_group_languages(
        &self,
        linguistics: &mut Vec<Vec<u8>>,
        lang_map: &BTreeMap<usize, Language>,
        token_langs: &[Language],
        phoneme_start_index: usize,
        mut key: usize,
    ) {
        let add_phoneme = linguistics.len() != phoneme_start_index;
        for &tl in token_langs {
            if lang_map.is_empty() {
                if !add_phoneme {
                    self.add_language(linguistics, key, tl);
                }
            } else if let Some(&lang) = lang_map.get(&key) {
                self.add_language(linguistics, key, lang);
            }
            key += 1;
        }
    }

    /// `GetNames`: the names of the edge in display order (refs first on motorways and trunks)
    /// with their pronunciation/language records. `types` gets a bit set for each ref.
    #[allow(clippy::too_many_arguments)]
    pub fn get_names(
        &self,
        ref_: &str,
        name_offset_map: &UniqueNames,
        pronunciation_map: &LinguisticMap,
        lang_map_in: &LinguisticMap,
        default_languages: &[(String, bool)],
        ref_index: u32,
        ref_lang_index: u32,
        name_index: u32,
        name_lang_index: u32,
        official_name_index: u32,
        official_name_lang_index: u32,
        alt_name_index: u32,
        alt_name_lang_index: u32,
        types: &mut u16,
        names: &mut Vec<String>,
        linguistics: &mut Vec<Vec<u8>>,
        type_: DiffType,
        diff_names: bool,
    ) {
        use OSMLinguisticType as T;
        let mut location: u32 = 0;
        *types = 0;
        let rc = self.road_class();
        let limited_access = rc == RoadClass::Motorway || rc == RoadClass::Trunk;

        let pick = |both: [Option<T>; 4], plain: T| -> Option<T> {
            if diff_names {
                match type_ {
                    DiffType::Right => both[0],
                    DiffType::Left => both[1],
                    DiffType::Forward => both[2],
                    DiffType::Backward => both[3],
                }
            } else {
                Some(plain)
            }
        };

        // one name group: tokens already collected
        let process_group = |tokens: Vec<String>,
                             token_langs: Vec<Language>,
                             lt: Option<T>,
                             names: &mut Vec<String>,
                             linguistics: &mut Vec<Vec<u8>>| {
            let token_size = tokens.len();
            names.extend(tokens);
            let key = names.len() - token_size;
            let phoneme_start_index = linguistics.len();
            let mut lang_map: BTreeMap<usize, Language> = BTreeMap::new();
            if let Some(t) = lt {
                self.add_group_pronunciations(
                    t,
                    linguistics,
                    &mut lang_map,
                    name_offset_map,
                    pronunciation_map,
                    lang_map_in,
                    default_languages,
                    &token_langs,
                    token_size,
                    key,
                    diff_names,
                );
            }
            self.add_group_languages(
                linguistics,
                &lang_map,
                &token_langs,
                phoneme_start_index,
                key,
            );
        };

        let ref_tokens = |tokens: &mut Vec<String>, token_langs: &mut Vec<Language>| {
            if ref_.is_empty() {
                Self::process_names_pronunciations(
                    name_offset_map,
                    default_languages,
                    ref_index,
                    ref_lang_index,
                    tokens,
                    token_langs,
                    diff_names,
                    false,
                );
            } else {
                // use updated refs from relations
                *tokens = get_tag_tokens(ref_, ';');
            }
        };
        let ref_type = pick([Some(T::RefRight), Some(T::RefLeft), None, None], T::Ref);

        // motorway and trunk refs
        if (ref_index != 0 || !ref_.is_empty()) && limited_access {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            ref_tokens(&mut tokens, &mut token_langs);
            for _ in 0..tokens.len() {
                *types |= 1u64.checked_shl(location).unwrap_or(0) as u16;
                location += 1;
            }
            process_group(tokens, token_langs, ref_type, names, linguistics);
        }

        // name
        if name_index != 0 {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            Self::process_names_pronunciations(
                name_offset_map,
                default_languages,
                name_index,
                name_lang_index,
                &mut tokens,
                &mut token_langs,
                diff_names,
                false,
            );
            location += tokens.len() as u32;
            let lt = pick(
                [
                    Some(T::NameRight),
                    Some(T::NameLeft),
                    Some(T::NameForward),
                    Some(T::NameBackward),
                ],
                T::Name,
            );
            process_group(tokens, token_langs, lt, names, linguistics);
        }

        // refs of non limited access roads
        if ref_index != 0 && !limited_access {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            ref_tokens(&mut tokens, &mut token_langs);
            for _ in 0..tokens.len() {
                *types |= 1u64.checked_shl(location).unwrap_or(0) as u16;
                location += 1;
            }
            process_group(tokens, token_langs, ref_type, names, linguistics);
        }

        // alt_name
        if alt_name_index != 0 && alt_name_index != name_index {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            Self::process_names_pronunciations(
                name_offset_map,
                default_languages,
                alt_name_index,
                alt_name_lang_index,
                &mut tokens,
                &mut token_langs,
                diff_names,
                false,
            );
            let lt = pick(
                [Some(T::AltNameRight), Some(T::AltNameLeft), None, None],
                T::AltName,
            );
            process_group(tokens, token_langs, lt, names, linguistics);
        }

        // official_name
        if official_name_index != 0
            && official_name_index != name_index
            && official_name_index != alt_name_index
        {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            Self::process_names_pronunciations(
                name_offset_map,
                default_languages,
                official_name_index,
                official_name_lang_index,
                &mut tokens,
                &mut token_langs,
                diff_names,
                false,
            );
            let lt = pick(
                [
                    Some(T::OfficialNameRight),
                    Some(T::OfficialNameLeft),
                    None,
                    None,
                ],
                T::OfficialName,
            );
            process_group(tokens, token_langs, lt, names, linguistics);
        }
    }

    #[allow(clippy::float_cmp)]
    /// `GetTaggedValues`: tunnel names, layer, levels and level:ref as tagged values (each
    /// prefixed with its `TaggedValue` byte), plus the tunnel names' linguistic records.
    #[allow(clippy::too_many_arguments)]
    pub fn get_tagged_values(
        &self,
        name_offset_map: &UniqueNames,
        pronunciation_map: &LinguisticMap,
        lang_map_in: &LinguisticMap,
        default_languages: &[(String, bool)],
        tunnel_name_index: u32,
        tunnel_name_lang_index: u32,
        names_size: usize,
        names: &mut Vec<Vec<u8>>,
        linguistics: &mut Vec<Vec<u8>>,
        type_: DiffType,
        diff_names: bool,
    ) {
        use OSMLinguisticType as T;
        let encode_tag = |tag: TaggedValue| vec![tag.0];

        if tunnel_name_index != 0 {
            let mut tokens = Vec::new();
            let mut token_langs = Vec::new();
            let mut lang_map: BTreeMap<usize, Language> = BTreeMap::new();
            Self::process_names_pronunciations(
                name_offset_map,
                default_languages,
                tunnel_name_index,
                tunnel_name_lang_index,
                &mut tokens,
                &mut token_langs,
                diff_names,
                false,
            );
            for t in &tokens {
                let mut v = encode_tag(TaggedValue::Tunnel);
                v.extend_from_slice(t.as_bytes());
                names.push(v);
            }
            let key = (names_size + names.len()) - tokens.len();
            let phoneme_start_index = linguistics.len();
            let lt = if diff_names {
                match type_ {
                    DiffType::Right => Some(T::TunnelNameRight),
                    DiffType::Left => Some(T::TunnelNameLeft),
                    DiffType::Forward | DiffType::Backward => None,
                }
            } else {
                Some(T::TunnelName)
            };
            if let Some(t) = lt {
                self.add_group_pronunciations(
                    t,
                    linguistics,
                    &mut lang_map,
                    name_offset_map,
                    pronunciation_map,
                    lang_map_in,
                    default_languages,
                    &token_langs,
                    tokens.len(),
                    key,
                    diff_names,
                );
            }
            self.add_group_languages(
                linguistics,
                &lang_map,
                &token_langs,
                phoneme_start_index,
                key,
            );
        }

        if self.layer_ != 0 {
            let mut v = encode_tag(TaggedValue::Layer);
            v.push(self.layer_ as u8);
            names.push(v);
        }

        if self.level_index_ != 0 {
            let mut values: Vec<(f32, f32)> = Vec::new();
            let tokens = get_tag_tokens(&name_offset_map.name(self.level_index_), ';');
            // the precision is stored once for all values, so keep the max
            let mut precision: usize = 0;
            for token in &tokens {
                let range: (f32, f32);
                let dash_pos = token.find('-');
                if dash_pos.is_some_and(|p| p != 0) {
                    let nums = split_compress(token, '-');
                    for num in &nums {
                        if let Some(p) = float_regex_precision(num) {
                            precision = precision.max(p);
                        }
                    }
                    let (Some(a), Some(b)) = (to_float(nums[0]), to_float(nums[1])) else {
                        tracing::debug!("Invalid level: {token}; way_id {}", self.osmwayid_);
                        increment_stat(OSMWayStat::InvalidLevel);
                        continue;
                    };
                    range = (a, b);
                    if range.0 > range.1 {
                        tracing::debug!(
                            "Invalid level range, {} - {}; way_id {}",
                            range.0,
                            range.1,
                            self.osmwayid_
                        );
                        increment_stat(OSMWayStat::InvalidLevel);
                        continue;
                    }
                } else {
                    if let Some(p) = float_regex_precision(token) {
                        precision = precision.max(p);
                    }
                    if let Some(v) = to_float(token) {
                        range = (v, v);
                    } else {
                        tracing::debug!("Invalid level: {token}; way_id {}", self.osmwayid_);
                        increment_stat(OSMWayStat::InvalidLevel);
                        continue;
                    }
                }
                values.push(range);
            }
            // C++ uses the unstable std::sort; ties on the start keep input order here
            values.sort_by(|l, r| l.0.partial_cmp(&r.0).unwrap_or(std::cmp::Ordering::Equal));

            let mut levels_encoded: Vec<u8> = Vec::with_capacity(values.len() * 4);
            // sentinel value that marks a discontinuity
            let sep = encode_level(K_LEVEL_RANGE_SEPARATOR, 0);
            let prec_power = 10f64.powi(precision as i32);
            for (i, range) in values.iter().enumerate() {
                if i != 0 {
                    levels_encoded.extend_from_slice(&sep);
                }
                levels_encoded
                    .extend_from_slice(&encode_level((f64::from(range.0) * prec_power) as f32, 0));
                if range.0 != range.1 {
                    levels_encoded.extend_from_slice(&encode_level(
                        (f64::from(range.1) * prec_power) as f32,
                        0,
                    ));
                }
            }

            let precision_enc = encode_level(precision as f32, 0);
            let mut encoded = encode_tag(TaggedValue::Levels);
            encoded.extend_from_slice(&encode_level(
                (levels_encoded.len() + precision_enc.len()) as f32,
                0,
            ));
            encoded.extend_from_slice(&precision_enc);
            encoded.extend_from_slice(&levels_encoded);
            names.push(encoded);
        }

        if self.level_ref_index_ != 0 {
            for t in get_tag_tokens(&name_offset_map.name(self.level_ref_index_), ';') {
                let mut v = encode_tag(TaggedValue::LevelRef);
                v.extend_from_slice(t.as_bytes());
                names.push(v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_float_matches_from_chars() {
        assert_eq!(to_float("1.5"), Some(1.5));
        assert_eq!(to_float("+2"), Some(2.0));
        assert_eq!(to_float("+-1"), None);
        assert_eq!(to_float("-1"), Some(-1.0));
        assert_eq!(to_float("3abc"), Some(3.0));
        assert_eq!(to_float(".5"), Some(0.5));
        assert_eq!(to_float("1e"), Some(1.0));
        assert_eq!(to_float(""), None);
        assert_eq!(to_float("abc"), None);
        assert_eq!(to_float(" 1"), None);
        assert_eq!(to_float("1e50"), None);
    }

    #[test]
    fn level_encoding() {
        assert_eq!(encode_level(0.0, 0), vec![0]);
        assert_eq!(encode_level(1.0, 0), vec![2]);
        assert_eq!(encode_level(-1.0, 0), vec![1]);
        assert_eq!(encode_level(64.0, 0), vec![0x80, 0x01]);
        assert_eq!(float_regex_precision("x1.25-2"), Some(2));
        assert_eq!(float_regex_precision("1."), None);
        assert_eq!(split_compress("1--2", '-'), vec!["1", "2"]);
        assert_eq!(split_compress("1-", '-'), vec!["1", ""]);
    }

    #[test]
    fn string_tokens() {
        assert_eq!(get_tag_tokens("", ';'), vec![String::new()]);
        assert_eq!(get_tag_tokens("a;;b", ';'), vec!["a", "", "b"]);
        assert_eq!(get_tag_tokens_str("a - b - ", " - "), vec!["a", "b"]);
    }
}
