//! The way tag handling of the C++ `graph_parser`: the `tag_handlers_` table and the
//! conditional-access / name / pronunciation prefix handling of `graph_parser::way`.
//!
//! Most arms are transcribed mechanically from the C++ lambdas (one arm per `tag_handlers_` key).

use baldr::ConditionalSpeedLimit;
use baldr::graphconstants::{
    AccessType, CycleLane, HOVEdgeType, K_ALL_ACCESS, K_AUTO_ACCESS, K_BICYCLE_ACCESS,
    K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_MAX_ASSUMED_SPEED, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS,
    K_UNLIMITED_SPEED_LIMIT, K_WHEELCHAIR_ACCESS, PronunciationAlphabet, RoadClass, SacScale,
    Surface, Use,
};
use tracing::debug;

use super::num::{U32Stream, to_float, to_int};
use super::{GraphParser, LingType, alphabet_of, lt, names};
use crate::osmaccessrestriction::{AccessRestrictionDirection, OSMAccessRestriction};
use crate::timeparsing::get_time_range;
use crate::util::{BuildStats, Counter, get_tag_tokens};

/// The value conversion passed to the C++ `set_access_restriction_value`.
#[derive(Clone, Copy)]
pub(super) enum ValueSetter {
    /// `val == "true"`
    Bool,
    /// `to_float(val) * 100`
    Float100,
    /// `to_float(val)`
    Float,
}

/// The tilde graph.lua appends to a restriction value when destination traffic is exempt.
const EXCEPT_DESTINATION_RESTRICTION_FLAG: char = '~';

/// `(CycleLane)to_int(value)`: unknown values become `kNone`.
fn cycle_lane(v: i32) -> CycleLane {
    let c = CycleLane(v as u8);
    if c == CycleLane::Dedicated || c == CycleLane::Separated || c == CycleLane::Shared {
        c
    } else {
        CycleLane::None
    }
}

/// C++ float to `uint64_t` conversion (truncation; negative and NaN values become 0 here, where
/// C++ is undefined).
fn float_to_u64(f: f32) -> u64 {
    f as u64
}

fn set_nonempty(field: &mut String, v: &str) {
    if !v.is_empty() {
        *field = v.to_string();
    }
}

impl GraphParser<'_> {
    /// One iteration of the tag loop of `graph_parser::way`.
    pub(super) fn way_tag(&mut self, key: &str, v: &str) {
        let is_lang_pronunciation = key.contains(":pronunciation");
        let handled = match self.way_tag_handler(key, v) {
            Ok(handled) => handled,
            Err(e) => {
                debug!(
                    "Error during parsing of `{key}` tag on the way {}: {e}",
                    self.osmid
                );
                BuildStats::get().increment(Counter::InvalidOSMTag);
                true
            }
        };
        if handled {
            return;
        }
        if let Some(mode_prefix) = CONDITIONAL_PREFIXES.iter().find(|p| key.starts_with(*p)) {
            self.conditional_access(key, mode_prefix, v);
        } else if !is_lang_pronunciation {
            self.way_name_tag(key, v);
        } else {
            self.way_pronunciation_tag(key, v);
        }
    }

    /// The `tag_handlers_` table: `Ok(false)` when there is no handler for `key`, `Err` when the
    /// handler threw.
    #[allow(clippy::match_same_arms)]
    fn way_tag_handler(&mut self, key: &str, v: &str) -> Result<bool, String> {
        match key {
            "tagged_internal_intersection" => self.way.set_internal(v == "true"),
            "auto_tag" => {
                self.osm_access.set_auto_tag(true);
                self.has_user_tags = true;
            }
            "truck_tag" => {
                self.osm_access.set_truck_tag(true);
                self.has_user_tags = true;
            }
            "bus_tag" => {
                self.osm_access.set_bus_tag(true);
                self.has_user_tags = true;
            }
            "foot_tag" => {
                self.osm_access.set_foot_tag(true);
                self.has_user_tags = true;
            }
            "bike_tag" => {
                self.osm_access.set_bike_tag(true);
                self.has_user_tags = true;
            }
            "moped_tag" => {
                self.osm_access.set_moped_tag(true);
                self.has_user_tags = true;
            }
            "motorcycle_tag" => {
                self.osm_access.set_motorcycle_tag(true);
                self.has_user_tags = true;
            }
            "hov_tag" => {
                self.osm_access.set_hov_tag(true);
                self.has_user_tags = true;
            }
            "taxi_tag" => {
                self.osm_access.set_taxi_tag(true);
                self.has_user_tags = true;
            }
            "motorroad_tag" => {
                self.osm_access.set_motorroad_tag(true);
                self.has_user_tags = true;
            }
            "auto_forward" => self.way.set_auto_forward(v == "true"),
            "truck_forward" => self.way.set_truck_forward(v == "true"),
            "bus_forward" => self.way.set_bus_forward(v == "true"),
            "bike_forward" => self.way.set_bike_forward(v == "true"),
            "emergency_forward" => self.way.set_emergency_forward(v == "true"),
            "hov_forward" => self.way.set_hov_forward(v == "true"),
            "taxi_forward" => self.way.set_taxi_forward(v == "true"),
            "moped_forward" => self.way.set_moped_forward(v == "true"),
            "motorcycle_forward" => self.way.set_motorcycle_forward(v == "true"),
            "pedestrian_forward" => self.way.set_pedestrian_forward(v == "true"),
            "auto_backward" => self.way.set_auto_backward(v == "true"),
            "truck_backward" => self.way.set_truck_backward(v == "true"),
            "bus_backward" => self.way.set_bus_backward(v == "true"),
            "bike_backward" => self.way.set_bike_backward(v == "true"),
            "emergency_backward" => self.way.set_emergency_backward(v == "true"),
            "hov_backward" => self.way.set_hov_backward(v == "true"),
            "taxi_backward" => self.way.set_taxi_backward(v == "true"),
            "moped_backward" => self.way.set_moped_backward(v == "true"),
            "motorcycle_backward" => self.way.set_motorcycle_backward(v == "true"),
            "pedestrian_backward" => self.way.set_pedestrian_backward(v == "true"),
            "pedestrian_area" => self.way.set_area(v == "true"),
            "no_thru_traffic" => self.way.set_no_thru_traffic(v == "true"),
            "oneway" => self.way.set_oneway(v == "true"),
            "oneway_reverse" => self.way.set_oneway_reverse(v == "true"),
            "roundabout" => self.way.set_roundabout(v == "true"),
            "link" => self.way.set_link(v == "true"),
            "ferry" => self.way.set_ferry(v == "true"),
            "rail" => self.way.set_rail(v == "true"),
            "name" => set_nonempty(&mut self.s.name, v),
            "name:left" => set_nonempty(&mut self.s.name_left, v),
            "name:right" => set_nonempty(&mut self.s.name_right, v),
            "name:forward" => set_nonempty(&mut self.s.name_forward, v),
            "name:backward" => set_nonempty(&mut self.s.name_backward, v),
            "alt_name" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.s.alt_name = v.to_string();
                }
            }
            "alt_name:left" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.s.alt_name_left = v.to_string();
                }
            }
            "alt_name:right" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.s.alt_name_right = v.to_string();
                }
            }
            "official_name" => set_nonempty(&mut self.s.official_name, v),
            "official_name:left" => set_nonempty(&mut self.s.official_name_left, v),
            "official_name:right" => set_nonempty(&mut self.s.official_name_right, v),
            "tunnel:name" => set_nonempty(&mut self.s.tunnel_name, v),
            "tunnel:name:left" => set_nonempty(&mut self.s.tunnel_name_left, v),
            "tunnel:name:right" => set_nonempty(&mut self.s.tunnel_name_right, v),
            "name:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_ipa = v.to_string();
                }
            }
            "name:left:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_left_ipa = v.to_string();
                }
            }
            "name:right:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_right_ipa = v.to_string();
                }
            }
            "name:forward:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_forward_ipa = v.to_string();
                }
            }
            "name:backward:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_backward_ipa = v.to_string();
                }
            }
            "alt_name:pronunciation" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_ipa = v.to_string();
                }
            }
            "alt_name:left:pronunciation" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_left_ipa = v.to_string();
                }
            }
            "alt_name:right:pronunciation" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_right_ipa = v.to_string();
                }
            }
            "official_name:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_ipa = v.to_string();
                }
            }
            "official_name:left:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_left_ipa = v.to_string();
                }
            }
            "official_name:right:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_right_ipa = v.to_string();
                }
            }
            "tunnel:name:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_ipa = v.to_string();
                }
            }
            "tunnel:name:left:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_left_ipa = v.to_string();
                }
            }
            "tunnel:name:right:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_right_ipa = v.to_string();
                }
            }
            "name:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_nt_sampa = v.to_string();
                }
            }
            "name:left:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_left_nt_sampa = v.to_string();
                }
            }
            "name:right:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_right_nt_sampa = v.to_string();
                }
            }
            "name:forward:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_forward_nt_sampa = v.to_string();
                }
            }
            "name:backward:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_backward_nt_sampa = v.to_string();
                }
            }
            "alt_name:pronunciation:nt-sampa" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_nt_sampa = v.to_string();
                }
            }
            "alt_name:left:pronunciation:nt-sampa" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_left_nt_sampa = v.to_string();
                }
            }
            "alt_name:right:pronunciation:nt-sampa" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_right_nt_sampa = v.to_string();
                }
            }
            "official_name:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_nt_sampa = v.to_string();
                }
            }
            "official_name:left:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_left_nt_sampa = v.to_string();
                }
            }
            "official_name:right:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_right_nt_sampa = v.to_string();
                }
            }
            "tunnel:name:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_nt_sampa = v.to_string();
                }
            }
            "tunnel:name:left:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_left_nt_sampa = v.to_string();
                }
            }
            "tunnel:name:right:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_right_nt_sampa = v.to_string();
                }
            }
            "name:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_katakana = v.to_string();
                }
            }
            "name:left:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_left_katakana = v.to_string();
                }
            }
            "name:right:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_right_katakana = v.to_string();
                }
            }
            "name:forward:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_forward_katakana = v.to_string();
                }
            }
            "name:backward:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_backward_katakana = v.to_string();
                }
            }
            "alt_name:pronunciation:katakana" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_katakana = v.to_string();
                }
            }
            "alt_name:left:pronunciation:katakana" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_left_katakana = v.to_string();
                }
            }
            "alt_name:right:pronunciation:katakana" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_right_katakana = v.to_string();
                }
            }
            "official_name:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_katakana = v.to_string();
                }
            }
            "official_name:left:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_left_katakana = v.to_string();
                }
            }
            "official_name:right:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_right_katakana = v.to_string();
                }
            }
            "tunnel:name:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_katakana = v.to_string();
                }
            }
            "tunnel:name:left:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_left_katakana = v.to_string();
                }
            }
            "tunnel:name:right:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_right_katakana = v.to_string();
                }
            }
            "name:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_jeita = v.to_string();
                }
            }
            "name:left:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_left_jeita = v.to_string();
                }
            }
            "name:right:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_right_jeita = v.to_string();
                }
            }
            "name:forward:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_forward_jeita = v.to_string();
                }
            }
            "name:backward:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.name_backward_jeita = v.to_string();
                }
            }
            "alt_name:pronunciation:jeita" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_jeita = v.to_string();
                }
            }
            "alt_name:left:pronunciation:jeita" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_left_jeita = v.to_string();
                }
            }
            "alt_name:right:pronunciation:jeita" => {
                if !v.is_empty() && self.cfg.allow_alt_name {
                    self.has_pronunciation_tags = true;
                    self.s.alt_name_right_jeita = v.to_string();
                }
            }
            "official_name:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_jeita = v.to_string();
                }
            }
            "official_name:left:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_left_jeita = v.to_string();
                }
            }
            "official_name:right:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.official_name_right_jeita = v.to_string();
                }
            }
            "tunnel:name:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_jeita = v.to_string();
                }
            }
            "tunnel:name:left:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_left_jeita = v.to_string();
                }
            }
            "tunnel:name:right:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.tunnel_name_right_jeita = v.to_string();
                }
            }
            "truck_route" => self.way.set_truck_route(v == "true"),
            "hazmat" => self.access_restriction_tag(
                AccessType::Hazmat,
                K_TRUCK_ACCESS,
                None,
                ValueSetter::Bool,
                v,
            )?,
            "hazmat_forward" => self.access_restriction_tag(
                AccessType::Hazmat,
                K_TRUCK_ACCESS,
                Some(AccessRestrictionDirection::Forward),
                ValueSetter::Bool,
                v,
            )?,
            "hazmat_backward" => self.access_restriction_tag(
                AccessType::Hazmat,
                K_TRUCK_ACCESS,
                Some(AccessRestrictionDirection::Backward),
                ValueSetter::Bool,
                v,
            )?,
            "maxheight" => self.access_restriction_tag(
                AccessType::MaxHeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                None,
                ValueSetter::Float100,
                v,
            )?,
            "maxheight_forward" => self.access_restriction_tag(
                AccessType::MaxHeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Forward),
                ValueSetter::Float100,
                v,
            )?,
            "maxheight_backward" => self.access_restriction_tag(
                AccessType::MaxHeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Backward),
                ValueSetter::Float100,
                v,
            )?,
            "maxwidth" => self.access_restriction_tag(
                AccessType::MaxWidth,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                None,
                ValueSetter::Float100,
                v,
            )?,
            "maxwidth_forward" => self.access_restriction_tag(
                AccessType::MaxWidth,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Forward),
                ValueSetter::Float100,
                v,
            )?,
            "maxwidth_backward" => self.access_restriction_tag(
                AccessType::MaxWidth,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Backward),
                ValueSetter::Float100,
                v,
            )?,
            "maxlength" => self.access_restriction_tag(
                AccessType::MaxLength,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                None,
                ValueSetter::Float100,
                v,
            )?,
            "maxlength_forward" => self.access_restriction_tag(
                AccessType::MaxLength,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Forward),
                ValueSetter::Float100,
                v,
            )?,
            "maxlength_backward" => self.access_restriction_tag(
                AccessType::MaxLength,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Backward),
                ValueSetter::Float100,
                v,
            )?,
            "maxweight" => self.access_restriction_tag(
                AccessType::MaxWeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                None,
                ValueSetter::Float100,
                v,
            )?,
            "maxweight_forward" => self.access_restriction_tag(
                AccessType::MaxWeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Forward),
                ValueSetter::Float100,
                v,
            )?,
            "maxweight_backward" => self.access_restriction_tag(
                AccessType::MaxWeight,
                K_TRUCK_ACCESS | K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_BUS_ACCESS,
                Some(AccessRestrictionDirection::Backward),
                ValueSetter::Float100,
                v,
            )?,
            "maxaxleload" => self.access_restriction_tag(
                AccessType::MaxAxleLoad,
                K_TRUCK_ACCESS,
                None,
                ValueSetter::Float100,
                v,
            )?,
            "maxaxles" => self.access_restriction_tag(
                AccessType::MaxAxles,
                K_TRUCK_ACCESS,
                None,
                ValueSetter::Float,
                v,
            )?,
            "ref" => set_nonempty(&mut self.s.r#ref, v),
            "ref:left" => set_nonempty(&mut self.s.ref_left, v),
            "ref:right" => set_nonempty(&mut self.s.ref_right, v),
            "int_ref" => set_nonempty(&mut self.s.int_ref, v),
            "int_ref:left" => set_nonempty(&mut self.s.int_ref_left, v),
            "int_ref:right" => set_nonempty(&mut self.s.int_ref_right, v),
            "ref:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.ref_ipa = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::Ref), PronunciationAlphabet::Ipa.0), i);
                    }
                }
            }
            "ref:left:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_left_ipa = v.to_string();
                }
            }
            "ref:right:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_right_ipa = v.to_string();
                }
            }
            "int_ref:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.int_ref_ipa = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::IntRef), PronunciationAlphabet::Ipa.0), i);
                    }
                }
            }
            "int_ref:left:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_left_ipa = v.to_string();
                }
            }
            "int_ref:right:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_right_ipa = v.to_string();
                }
            }
            "ref:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.ref_nt_sampa = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::Ref), PronunciationAlphabet::NtSampa.0), i);
                    }
                }
            }
            "ref:left:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_left_nt_sampa = v.to_string();
                }
            }
            "ref:right:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_right_nt_sampa = v.to_string();
                }
            }
            "int_ref:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.int_ref_nt_sampa = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::IntRef), PronunciationAlphabet::NtSampa.0), i);
                    }
                }
            }
            "int_ref:left:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_left_nt_sampa = v.to_string();
                }
            }
            "int_ref:right:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_right_nt_sampa = v.to_string();
                }
            }
            "ref:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.ref_katakana = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::Ref), PronunciationAlphabet::Katakana.0), i);
                    }
                }
            }
            "ref:left:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_left_katakana = v.to_string();
                }
            }
            "ref:right:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_right_katakana = v.to_string();
                }
            }
            "int_ref:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.int_ref_katakana = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::IntRef), PronunciationAlphabet::Katakana.0), i);
                    }
                }
            }
            "int_ref:left:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_left_katakana = v.to_string();
                }
            }
            "int_ref:right:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_right_katakana = v.to_string();
                }
            }
            "ref:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.ref_jeita = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::Ref), PronunciationAlphabet::Jeita.0), i);
                    }
                }
            }
            "ref:left:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_left_jeita = v.to_string();
                }
            }
            "ref:right:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.ref_right_jeita = v.to_string();
                }
            }
            "int_ref:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    if self.cfg.use_direction_on_ways {
                        self.s.int_ref_jeita = v.to_string();
                    } else {
                        let i = self.osmdata.name_offset_map.index(v);
                        self.pronunciation_map
                            .insert((lt(LingType::IntRef), PronunciationAlphabet::Jeita.0), i);
                    }
                }
            }
            "int_ref:left:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_left_jeita = v.to_string();
                }
            }
            "int_ref:right:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.int_ref_right_jeita = v.to_string();
                }
            }
            "direction" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.direction = v.to_string();
                }
            }
            "int_direction" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.int_direction = v.to_string();
                }
            }
            "direction:pronunciation" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.direction_pronunciation = v.to_string();
                }
            }
            "int_direction:pronunciation" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.int_direction_pronunciation = v.to_string();
                }
            }
            "direction:pronunciation:nt-sampa" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.direction_pronunciation_nt_sampa = v.to_string();
                }
            }
            "int_direction:pronunciation:nt-sampa" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.int_direction_pronunciation_nt_sampa = v.to_string();
                }
            }
            "direction:pronunciation:katakana" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.direction_pronunciation_katakana = v.to_string();
                }
            }
            "int_direction:pronunciation:katakana" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.int_direction_pronunciation_katakana = v.to_string();
                }
            }
            "direction:pronunciation:jeita" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.direction_pronunciation_jeita = v.to_string();
                }
            }
            "int_direction:pronunciation:jeita" => {
                if !v.is_empty() && self.cfg.use_direction_on_ways {
                    self.s.int_direction_pronunciation_jeita = v.to_string();
                }
            }
            "shoulder_right" => self.way.set_shoulder_right(v == "true"),
            "shoulder_left" => self.way.set_shoulder_left(v == "true"),
            "cycle_lane_right_opposite" => self.way.set_cyclelane_right_opposite(v == "true"),
            "cycle_lane_left_opposite" => self.way.set_cyclelane_left_opposite(v == "true"),
            "tunnel" => self.way.set_tunnel(v == "true"),
            "toll" => self.way.set_toll(v == "true"),
            "bridge" => self.way.set_bridge(v == "true"),
            "indoor" => self.way.set_indoor(v == "yes"),
            "destination" => {
                if !v.is_empty() {
                    self.s.destination = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:forward" => {
                if !v.is_empty() {
                    self.s.destination_forward = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:backward" => {
                if !v.is_empty() {
                    self.s.destination_backward = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:ref" => {
                if !v.is_empty() {
                    self.s.destination_ref = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:ref:to" => {
                if !v.is_empty() {
                    self.s.destination_ref_to = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:int_ref" => {
                if !v.is_empty() {
                    let i = self.osmdata.name_offset_map.index(v);
                    self.way.set_destination_int_ref_index(i);
                    self.way.set_exit(true);
                }
            }
            "destination:int_ref:to" => {
                if !v.is_empty() {
                    let i = self.osmdata.name_offset_map.index(v);
                    self.way.set_destination_int_ref_to_index(i);
                    self.way.set_exit(true);
                }
            }
            "destination:street" => {
                if !v.is_empty() {
                    self.s.destination_street = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:street:to" => {
                if !v.is_empty() {
                    self.s.destination_street_to = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "junction:ref" => {
                if !v.is_empty() {
                    self.s.junction_ref = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "junction:name" => {
                if !v.is_empty() {
                    self.s.junction_name = v.to_string();
                    self.way.set_exit(true);
                }
            }
            "destination:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ipa = v.to_string();
                }
            }
            "destination:forward:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_forward_ipa = v.to_string();
                }
            }
            "destination:backward:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_backward_ipa = v.to_string();
                }
            }
            "destination:ref:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_ipa = v.to_string();
                }
            }
            "destination:ref:to:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_to_ipa = v.to_string();
                }
            }
            "destination:street:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_ipa = v.to_string();
                }
            }
            "destination:street:to:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_to_ipa = v.to_string();
                }
            }
            "junction:ref:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_ref_ipa = v.to_string();
                }
            }
            "junction:name:pronunciation" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_name_ipa = v.to_string();
                }
            }
            "destination:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_nt_sampa = v.to_string();
                }
            }
            "destination:forward:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_forward_nt_sampa = v.to_string();
                }
            }
            "destination:backward:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_backward_nt_sampa = v.to_string();
                }
            }
            "destination:ref:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_nt_sampa = v.to_string();
                }
            }
            "destination:ref:to:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_to_nt_sampa = v.to_string();
                }
            }
            "destination:street:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_nt_sampa = v.to_string();
                }
            }
            "destination:street:to:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_to_nt_sampa = v.to_string();
                }
            }
            "junction:ref:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_ref_nt_sampa = v.to_string();
                }
            }
            "junction:name:pronunciation:nt-sampa" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_name_nt_sampa = v.to_string();
                }
            }
            "destination:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_katakana = v.to_string();
                }
            }
            "destination:forward:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_forward_katakana = v.to_string();
                }
            }
            "destination:backward:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_backward_katakana = v.to_string();
                }
            }
            "destination:ref:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_katakana = v.to_string();
                }
            }
            "destination:ref:to:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_to_katakana = v.to_string();
                }
            }
            "destination:street:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_katakana = v.to_string();
                }
            }
            "destination:street:to:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_to_katakana = v.to_string();
                }
            }
            "junction:ref:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_ref_katakana = v.to_string();
                }
            }
            "junction:name:pronunciation:katakana" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_name_katakana = v.to_string();
                }
            }
            "destination:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_jeita = v.to_string();
                }
            }
            "destination:forward:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_forward_jeita = v.to_string();
                }
            }
            "destination:backward:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_backward_jeita = v.to_string();
                }
            }
            "destination:ref:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_jeita = v.to_string();
                }
            }
            "destination:ref:to:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_ref_to_jeita = v.to_string();
                }
            }
            "destination:street:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_jeita = v.to_string();
                }
            }
            "destination:street:to:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.destination_street_to_jeita = v.to_string();
                }
            }
            "junction:ref:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_ref_jeita = v.to_string();
                }
            }
            "junction:name:pronunciation:jeita" => {
                if !v.is_empty() {
                    self.has_pronunciation_tags = true;
                    self.s.junction_name_jeita = v.to_string();
                }
            }
            "turn:lanes" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_turn_lanes_index(i);
            }
            "turn:lanes:forward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_turn_lanes_index(i);
            }
            "turn:lanes:backward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_bwd_turn_lanes_index(i);
            }
            "guidance_view:jct:base" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_jct_base_index(i);
            }
            "guidance_view:jct:base:forward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_jct_base_index(i);
            }
            "guidance_view:jct:overlay" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_jct_overlay_index(i);
            }
            "guidance_view:jct:overlay:forward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_jct_overlay_index(i);
            }
            "guidance_view:jct:base:backward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_bwd_jct_base_index(i);
            }
            "guidance_view:jct:overlay:backward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_bwd_jct_overlay_index(i);
            }
            "guidance_view:signboard:base" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_signboard_base_index(i);
            }
            "guidance_view:signboard:base:forward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_fwd_signboard_base_index(i);
            }
            "guidance_view:signboard:base:backward" => {
                let i = self.osmdata.name_offset_map.index(v);
                self.way.set_bwd_signboard_base_index(i);
            }
            "lit" => self.way.set_lit(v == "true"),
            "driving_side" => {
                if !self.cfg.use_admin_db {
                    self.way.set_drive_on_right(v == "right");
                }
            }
            "internal_intersection" => {
                if !self.cfg.infer_internal_intersections {
                    self.way.set_internal(v == "true");
                }
            }
            "turn_channel" => {
                if !self.cfg.infer_turn_channels {
                    self.way.set_turn_channel(v == "true");
                }
            }
            "layer" => {
                let layer = to_int(v)? as i8;
                self.way.set_layer(layer);
            }
            "road_class" => {
                let rc = RoadClass(to_int(v)? as u8);
                let known = [
                    RoadClass::Motorway,
                    RoadClass::Trunk,
                    RoadClass::Primary,
                    RoadClass::Secondary,
                    RoadClass::Tertiary,
                    RoadClass::Unclassified,
                    RoadClass::Residential,
                ];
                self.way.set_road_class(if known.contains(&rc) {
                    rc
                } else {
                    RoadClass::ServiceOther
                });
            }
            "wheelchair" => {
                self.way.set_wheelchair_tag(true);
                self.way.set_wheelchair(v == "true");
            }
            "sidewalk" => {
                if v == "both" || v == "yes" || v == "shared" || v == "raised" {
                    self.way.set_sidewalk_left(true);
                    self.way.set_sidewalk_right(true);
                } else if v == "left" {
                    self.way.set_sidewalk_left(true);
                } else if v == "right" {
                    self.way.set_sidewalk_right(true);
                }
            }
            "private" => {
                // Make sure we do not unset this flag if set previously
                if v == "true" {
                    self.way.set_destination_only(true);
                }
            }
            "private_hgv" => {
                if v == "true" {
                    self.way.set_destination_only_hgv(true);
                }
            }
            "service" => {
                if v == "rest_area" {
                    self.s.service = v.to_string();
                }
            }
            "amenity" => {
                if v == "yes" {
                    self.s.amenity = v.to_string();
                }
            }
            "use" => {
                let u = Use(to_int(v)? as u8);
                let plain = [
                    Use::Cycleway,
                    Use::Footway,
                    Use::Sidewalk,
                    Use::Pedestrian,
                    Use::Path,
                    Use::Elevator,
                    Use::Steps,
                    Use::Ladder,
                    Use::Escalator,
                    Use::Bridleway,
                    Use::PedestrianCrossing,
                    Use::LivingStreet,
                    Use::Alley,
                    Use::EmergencyAccess,
                    Use::ServiceRoad,
                    Use::CycleStreet,
                    Use::Track,
                    Use::Other,
                    Use::Construction,
                ];
                if u == Use::ParkingAisle || u == Use::Driveway || u == Use::DriveThru {
                    self.way.set_destination_only(true);
                    self.way.set_destination_only_hgv(true);
                    self.way.set_use(u);
                } else if u == Use::Platform {
                    self.way.set_use(Use::Platform);
                    self.way.set_road_class(RoadClass::ServiceOther);
                } else if plain.contains(&u) {
                    self.way.set_use(u);
                } else {
                    self.way.set_use(Use::Road);
                }
            }
            "duration" => {
                if v.contains(':') {
                    let time = get_tag_tokens(v, ':');
                    let (mut hour, mut min, mut sec) = (0u32, 0u32, 0u32);
                    if time.len() == 1 {
                        let mut ss = U32Stream::new(&time[0]);
                        ss.read(&mut min);
                        min = min.wrapping_mul(60);
                    } else if time.len() == 2 {
                        let mut ss = U32Stream::new(v);
                        ss.read(&mut hour);
                        ss.ignore();
                        hour = hour.wrapping_mul(3600);
                        ss.read(&mut min);
                        min = min.wrapping_mul(60);
                    } else if time.len() == 3 {
                        let mut ss = U32Stream::new(v);
                        ss.read(&mut hour);
                        ss.ignore();
                        hour = hour.wrapping_mul(3600);
                        ss.read(&mut min);
                        ss.ignore();
                        min = min.wrapping_mul(60);
                        ss.read(&mut sec);
                    }
                    self.way
                        .set_duration(hour.wrapping_add(min).wrapping_add(sec));
                }
            }
            "level" => {
                if !v.is_empty() {
                    let i = self.osmdata.name_offset_map.index(v);
                    self.way.set_level_index(i);
                    self.way.set_multiple_levels(v.len() > 2);
                }
            }
            "level:ref" => {
                if !v.is_empty() {
                    let i = self.osmdata.name_offset_map.index(v);
                    self.way.set_level_ref_index(i);
                }
            }
            "max_speed" => {
                self.max_speed = if v == "unlimited" {
                    // this way has an unlimited speed limit (german autobahn)
                    f32::from(K_UNLIMITED_SPEED_LIMIT)
                } else {
                    to_float(v)?
                };
                self.way.set_tagged_speed(true);
                self.has_max_speed = true;
            }
            "average_speed" => {
                self.average_speed = to_float(v)?;
                self.has_average_speed = true;
                self.way.set_tagged_speed(true);
            }
            "advisory_speed" => {
                self.advisory_speed = to_float(v)?;
                self.has_advisory_speed = true;
                self.way.set_tagged_speed(true);
            }
            "forward_speed" => {
                self.way.set_forward_speed(to_float(v)?);
                self.way.set_forward_tagged_speed(true);
            }
            "backward_speed" => {
                self.way.set_backward_speed(to_float(v)?);
                self.way.set_backward_tagged_speed(true);
            }
            "maxspeed:hgv" => self.way.set_truck_speed(to_float(v)?),
            "maxspeed:hgv:forward" => self.way.set_truck_speed_forward(to_float(v)?),
            "maxspeed:hgv:backward" => self.way.set_truck_speed_backward(to_float(v)?),
            "maxspeed:conditional" => self.maxspeed_conditional(v),
            "hov_type" => {
                // If this tag is set then the way is either HOV-2 or HOV-3.
                if v == "HOV2" {
                    self.way.set_hov_type(HOVEdgeType::HOV2);
                } else if v == "HOV3" {
                    self.way.set_hov_type(HOVEdgeType::HOV3);
                } else {
                    debug!("Unrecognized HOV type: {v}");
                    BuildStats::get().increment(Counter::InvalidHovType);
                    self.way.set_hov_type(HOVEdgeType::HOV3);
                }
            }
            "default_speed" => {
                self.default_speed = to_float(v)?;
                self.has_default_speed = true;
            }
            "sac_scale" => {
                let value = v.to_ascii_lowercase();
                let s = if value.contains("difficult_alpine_hiking") {
                    SacScale::DifficultAlpineHiking
                } else if value.contains("demanding_alpine_hiking") {
                    SacScale::DemandingAlpineHiking
                } else if value.contains("alpine_hiking") {
                    SacScale::AlpineHiking
                } else if value.contains("demanding_mountain_hiking") {
                    SacScale::DemandingMountainHiking
                } else if value.contains("mountain_hiking") {
                    SacScale::MountainHiking
                } else if value.contains("hiking") {
                    SacScale::Hiking
                } else {
                    SacScale::None
                };
                self.way.set_sac_scale(s);
            }
            "surface" => self.surface_tag(v),
            "smoothness" => {
                // surface and tracktype tag should win over smoothness.
                if !self.has_surface_tag && !self.has_tracktype_tag {
                    self.has_surface = true;
                    match v {
                        "excellent" | "good" => self.way.set_surface(Surface::PavedSmooth),
                        "intermediate" => self.way.set_surface(Surface::PavedRough),
                        "bad" => self.way.set_surface(Surface::Compacted),
                        "very_bad" => self.way.set_surface(Surface::Dirt),
                        "horrible" => self.way.set_surface(Surface::Gravel),
                        "very_horrible" => self.way.set_surface(Surface::Path),
                        "impassable" => self.way.set_surface(Surface::Impassable),
                        _ => self.has_surface = false,
                    }
                }
            }
            "tracktype" => {
                // surface tag should win over tracktype.
                if !self.has_surface_tag {
                    self.has_surface = true;
                    match v {
                        "grade1" => self.way.set_surface(Surface::PavedRough),
                        "grade2" => self.way.set_surface(Surface::Compacted),
                        "grade3" => self.way.set_surface(Surface::Dirt),
                        "grade4" => self.way.set_surface(Surface::Gravel),
                        "grade5" => self.way.set_surface(Surface::Path),
                        _ => self.has_surface = false,
                    }
                }
            }
            "bicycle" => {
                if v == "dismount" {
                    self.way.set_dismount(true);
                } else if v == "use_sidepath" {
                    self.way.set_use_sidepath(true);
                }
            }
            "cycle_lane_right" => {
                let c = cycle_lane(to_int(v)?);
                self.way.set_cyclelane_right(c);
            }
            "cycle_lane_left" => {
                let c = cycle_lane(to_int(v)?);
                self.way.set_cyclelane_left(c);
            }
            "lanes" => {
                self.way.set_lanes(to_int(v)? as u32);
                self.way.set_tagged_lanes(true);
            }
            "forward_lanes" => {
                self.way.set_forward_lanes(to_int(v)? as u32);
                self.way.set_forward_tagged_lanes(true);
            }
            "backward_lanes" => {
                self.way.set_backward_lanes(to_int(v)? as u32);
                self.way.set_backward_tagged_lanes(true);
            }
            "bike_network_mask" => self.way.set_bike_network(to_int(v)? as u32),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn access_restriction_tag(
        &mut self,
        access_type: AccessType,
        modes: u16,
        direction: Option<AccessRestrictionDirection>,
        setter: ValueSetter,
        value: &str,
    ) -> Result<(), String> {
        let mut restriction = OSMAccessRestriction::default();
        restriction.set_type(access_type);
        restriction.set_modes(modes);
        if let Some(d) = direction {
            restriction.set_direction(d);
        }
        // we appended a tilde in graph.lua in case of a destination exemption
        let pos = value.find(EXCEPT_DESTINATION_RESTRICTION_FLAG);
        let v = pos.map_or(value, |p| &value[..p]);
        let converted = match setter {
            ValueSetter::Bool => u64::from(v == "true"),
            ValueSetter::Float100 => float_to_u64(to_float(v)? * 100.0),
            ValueSetter::Float => float_to_u64(to_float(v)?),
        };
        restriction.set_value(converted);
        restriction.set_except_destination(pos.is_some());
        self.osmdata
            .access_restrictions
            .insert(self.osmid, restriction);
        Ok(())
    }

    fn maxspeed_conditional(&mut self, v: &str) {
        let tokens = get_tag_tokens(v, '@');
        if tokens.len() < 2 {
            return; // just ignore bad entries
        }
        let speed: u8 = if tokens[0] == "no" || tokens[0] == "none" {
            // Handle autobahns that have unlimited speed during smaller part of the day
            K_UNLIMITED_SPEED_LIMIT
        } else {
            match to_float(&tokens[0]) {
                Ok(parsed) => {
                    if parsed > f32::from(K_MAX_ASSUMED_SPEED) {
                        return;
                    }
                    (parsed + 0.5) as u8
                }
                Err(_) => return, // ignore strange things like 'walk @...'
            }
        };
        for td in get_time_range(&tokens[1]) {
            let mut limit = ConditionalSpeedLimit::default();
            limit.set_time_domain_value(td);
            limit.set_speed(u32::from(speed));
            self.osmdata.conditional_speeds.insert(self.osmid, limit);
        }
    }

    fn surface_tag(&mut self, v: &str) {
        let value = v.to_ascii_lowercase();
        let has = |s: &str| value.contains(s);
        // Find unpaved before paved since they have common string
        let surface = if has("unpaved") {
            Some(Surface::Gravel)
        } else if has("paved")
            || has("pavement")
            || has("asphalt")
            || has("concrete")
            || has("cement")
            || has("chipseal")
            || has("metal")
        {
            Some(Surface::PavedSmooth)
        } else if has("tartan")
            || has("pavingstone")
            || has("paving_stones")
            || has("sett")
            || has("grass_paver")
            || has("rubber")
            || has("acrylic")
            || has("plastic")
        {
            Some(Surface::Paved)
        } else if has("cobblestone") || has("brick") || value == "stone" {
            Some(Surface::PavedRough)
        } else if has("compacted") || has("wood") || has("boardwalk") {
            Some(Surface::Compacted)
        } else if has("dirt")
            || has("natural")
            || has("earth")
            || has("ground")
            || has("mud")
            || has("clay")
            || has("laterite")
            || has("soil")
        {
            Some(Surface::Dirt)
        } else if has("gravel") || has("pebblestone") || has("sand") {
            Some(Surface::Gravel)
        } else if has("grass") || has("artificial_turf") || has("rock") || has("stepping_stones") {
            Some(Surface::Path)
        } else {
            None
        };
        match surface {
            Some(s) => self.way.set_surface(s),
            // We have to set a flag as surface may come before Road classes and Uses
            None => self.has_surface = false,
        }
    }

    /// `motor_vehicle:conditional=no @ (16:30-07:00)` and friends.
    fn conditional_access(&mut self, key: &str, _prefix: &str, v: &str) {
        let tokens = get_tag_tokens(v, '@');
        let tmp = tokens[0].trim_matches(|c: char| c.is_ascii_whitespace());
        let access_type = match tmp {
            "yes" | "delivery" | "designated" => AccessType::TimedAllowed,
            "destination" | "private" => AccessType::DestinationAllowed,
            _ => AccessType::TimedDenied,
        };
        if tokens.len() != 2 || tmp.is_empty() {
            return;
        }
        let k = |p: &str| key.starts_with(p);
        let mode: u16 = if k("access:conditional") {
            K_ALL_ACCESS
        } else if k("motor_vehicle:conditional") {
            K_AUTO_ACCESS
                | K_TRUCK_ACCESS
                | K_EMERGENCY_ACCESS
                | K_TAXI_ACCESS
                | K_BUS_ACCESS
                | K_HOV_ACCESS
                | K_MOPED_ACCESS
                | K_MOTORCYCLE_ACCESS
        } else if k("motorcar:conditional") {
            if access_type == AccessType::TimedAllowed {
                K_AUTO_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS
            } else {
                K_AUTO_ACCESS
                    | K_TRUCK_ACCESS
                    | K_EMERGENCY_ACCESS
                    | K_TAXI_ACCESS
                    | K_BUS_ACCESS
                    | K_HOV_ACCESS
            }
        } else if k("bicycle:conditional") {
            K_BICYCLE_ACCESS
        } else if k("foot:conditional") || k("pedestrian:conditional") {
            K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS
        } else if k("hgv:conditional") {
            K_TRUCK_ACCESS
        } else if k("moped:conditional") || k("mofa:conditional") {
            K_MOPED_ACCESS
        } else if k("motorcycle:conditional") {
            K_MOTORCYCLE_ACCESS
        } else if k("psv:conditional") {
            K_TAXI_ACCESS | K_BUS_ACCESS
        } else if k("taxi:conditional") {
            K_TAXI_ACCESS
        } else if k("bus:conditional") {
            K_BUS_ACCESS
        } else if k("hov:conditional") {
            K_HOV_ACCESS
        } else if k("emergency:conditional") {
            K_EMERGENCY_ACCESS
        } else {
            0
        };
        for value in get_time_range(&tokens[1]) {
            let mut restriction = OSMAccessRestriction::default();
            restriction.set_type(access_type);
            restriction.set_modes(mode);
            restriction.set_value(value);
            self.osmdata
                .access_restrictions
                .insert(self.osmid, restriction);
        }
    }

    /// The `name:*` / `ref:*` / `destination:*` language-suffixed name tags.
    fn way_name_tag(&mut self, key: &str, v: &str) {
        let adm = self.cfg.use_admin_db;
        let alt = self.cfg.allow_alt_name;
        let s = &mut self.s;
        let k = |p: &str| key.starts_with(p);
        let stripped = if k("name:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.name_left_w_lang,
                &mut s.lang_left,
                false,
            )
        } else if k("name:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.name_right_w_lang,
                &mut s.lang_right,
                false,
            )
        } else if k("name:forward:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.name_forward_w_lang,
                &mut s.lang_forward,
                false,
            )
        } else if k("name:backward:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.name_backward_w_lang,
                &mut s.lang_backward,
                false,
            )
        } else if k("name:") {
            names::process_name_tag(key, v, &mut s.name_w_lang, &mut s.language, false)
        } else if k("official_name:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.official_name_left_w_lang,
                &mut s.official_lang_left,
                false,
            )
        } else if k("official_name:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.official_name_right_w_lang,
                &mut s.official_lang_right,
                false,
            )
        } else if k("official_name:") {
            names::process_name_tag(
                key,
                v,
                &mut s.official_name_w_lang,
                &mut s.official_language,
                false,
            )
        } else if alt && k("alt_name:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.alt_name_left_w_lang,
                &mut s.alt_lang_left,
                false,
            )
        } else if alt && k("alt_name:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.alt_name_right_w_lang,
                &mut s.alt_lang_right,
                false,
            )
        } else if alt && k("alt_name:") {
            names::process_name_tag(key, v, &mut s.alt_name_w_lang, &mut s.alt_language, false)
        } else if k("ref:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.ref_left_w_lang,
                &mut s.ref_lang_left,
                false,
            )
        } else if k("ref:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.ref_right_w_lang,
                &mut s.ref_lang_right,
                false,
            )
        } else if k("ref:") {
            names::process_name_tag(key, v, &mut s.ref_w_lang, &mut s.ref_language, false)
        } else if k("int_ref:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.int_ref_left_w_lang,
                &mut s.int_ref_lang_left,
                false,
            )
        } else if k("int_ref:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.int_ref_right_w_lang,
                &mut s.int_ref_lang_right,
                false,
            )
        } else if k("int_ref:") {
            names::process_name_tag(
                key,
                v,
                &mut s.int_ref_w_lang,
                &mut s.int_ref_language,
                false,
            )
        } else if k("tunnel:name:left:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.tunnel_name_left_w_lang,
                &mut s.tunnel_lang_left,
                false,
            )
        } else if k("tunnel:name:right:") {
            names::process_left_right_name_tag(
                adm,
                key,
                v,
                &mut s.tunnel_name_right_w_lang,
                &mut s.tunnel_lang_right,
                false,
            )
        } else if k("tunnel:name:") {
            names::process_name_tag(
                key,
                v,
                &mut s.tunnel_name_w_lang,
                &mut s.tunnel_language,
                false,
            )
        } else if k("destination:backward:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_backward_w_lang,
                &mut s.destination_backward_language,
                false,
            )
        } else if k("destination:forward:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_forward_w_lang,
                &mut s.destination_forward_language,
                false,
            )
        } else if k("destination:ref:to:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_ref_to_w_lang,
                &mut s.destination_ref_to_language,
                false,
            )
        } else if k("destination:ref:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_ref_w_lang,
                &mut s.destination_ref_language,
                false,
            )
        } else if k("destination:street:to:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_street_to_w_lang,
                &mut s.destination_street_to_language,
                false,
            )
        } else if k("destination:street:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_street_w_lang,
                &mut s.destination_street_language,
                false,
            )
        } else if k("destination:") {
            names::process_name_tag(
                key,
                v,
                &mut s.destination_w_lang,
                &mut s.destination_language,
                false,
            )
        } else if k("junction:ref:") {
            names::process_name_tag(
                key,
                v,
                &mut s.junction_ref_w_lang,
                &mut s.junction_ref_language,
                false,
            )
        } else if k("junction:name:") {
            names::process_name_tag(
                key,
                v,
                &mut s.junction_name_w_lang,
                &mut s.junction_name_language,
                false,
            )
        } else {
            false
        };
        if stripped {
            self.has_pronunciation_tags = true;
        }
    }

    /// The `*:pronunciation[:alphabet]` tags with a language suffix.
    fn way_pronunciation_tag(&mut self, t: &str, v: &str) {
        let alphabet = alphabet_of(t);
        let alt = self.cfg.allow_alt_name;
        let k = |p: &str| t.starts_with(p);
        let lr =
            |p: &mut Self, ty: LingType| p.process_left_right_pronunciation_tag(ty, alphabet, t, v);
        let pt = |p: &mut Self, ty: LingType| p.process_pronunciation_tag(ty, alphabet, t, v, None);
        if k("name:left:") {
            lr(self, LingType::NameLeft);
        } else if k("name:right:") {
            lr(self, LingType::NameRight);
        } else if k("name:forward:") {
            lr(self, LingType::NameForward);
        } else if k("name:backward:") {
            lr(self, LingType::NameBackward);
        } else if k("name:") {
            pt(self, LingType::Name);
        } else if k("official_name:left:") {
            lr(self, LingType::OfficialNameLeft);
        } else if k("official_name:right:") {
            lr(self, LingType::OfficialNameRight);
        } else if k("official_name:") {
            pt(self, LingType::OfficialName);
        } else if alt && k("alt_name:left:") {
            lr(self, LingType::AltNameLeft);
        } else if alt && k("alt_name:right:") {
            lr(self, LingType::AltNameRight);
        } else if alt && k("alt_name:") {
            pt(self, LingType::AltName);
        } else if k("ref:left:") {
            lr(self, LingType::RefLeft);
        } else if k("ref:right:") {
            lr(self, LingType::RefRight);
        } else if k("ref:") {
            pt(self, LingType::Ref);
        } else if k("int_ref:left:") {
            lr(self, LingType::IntRefLeft);
        } else if k("int_ref:right:") {
            lr(self, LingType::IntRefRight);
        } else if k("int_ref:") {
            pt(self, LingType::IntRef);
        } else if k("tunnel:name:left:") {
            lr(self, LingType::TunnelNameLeft);
        } else if k("tunnel:name:right:") {
            lr(self, LingType::TunnelNameRight);
        } else if k("tunnel:name:") {
            pt(self, LingType::TunnelName);
        } else if k("destination:forward:") {
            lr(self, LingType::DestinationForward);
        } else if k("destination:backward:") {
            lr(self, LingType::DestinationBackward);
        } else if k("destination:ref:to:") {
            lr(self, LingType::DestinationRefTo);
        } else if k("destination:ref:") {
            lr(self, LingType::DestinationRef);
        } else if k("destination:street:to:") {
            lr(self, LingType::DestinationStreetTo);
        } else if k("destination:street:") {
            lr(self, LingType::DestinationStreet);
        } else if k("destination:") {
            pt(self, LingType::Destination);
        } else if k("junction:ref:") {
            lr(self, LingType::JunctionRef);
        } else if k("junction:name:") {
            pt(self, LingType::JunctionName);
        }
    }
}

/// The key prefixes of the conditional access tags, in the C++ test order.
const CONDITIONAL_PREFIXES: [&str; 15] = [
    "access:conditional",
    "motorcar:conditional",
    "motor_vehicle:conditional",
    "bicycle:conditional",
    "motorcycle:conditional",
    "foot:conditional",
    "pedestrian:conditional",
    "hgv:conditional",
    "moped:conditional",
    "mofa:conditional",
    "psv:conditional",
    "taxi:conditional",
    "bus:conditional",
    "hov:conditional",
    "emergency:conditional",
];
