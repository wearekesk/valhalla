//! Port of `valhalla/odin/narrativebuilder.h` / `src/odin/narrativebuilder.cc`.
//!
//! The C++ subclasses `NarrativeBuilder_csCZ`, `_hiIN`, `_itIT` and `_ruRU` are a
//! [`NarrativeLanguage`] chosen from the dictionary's language tag; the two virtual methods
//! (`GetPluralCategory`, `FormArticulatedPrepositions`) dispatch on it.
//!
//! Overloaded C++ methods keep the snake_case name for the overload taking a `Maneuver` and get a
//! suffix for the others: `form_verbal_*_instruction_phrase` (the `phrase_id` overloads),
//! `form_length_distance`, `form_street_names_list`, `form_verbal_multi_cue_list` and
//! `form_verbal_multi_cue_cues`.

mod road;
mod transit;

use std::collections::HashMap;

use baldr::street_name::StreetNames;
use baldr::verbal_text_formatter::{MarkupFormatter as BaldrMarkupFormatter, VerbalTextFormatter};
use errors::ValhallaError;
use midgard::constants::{K_FEET_PER_MILE, K_METERS_PER_KM};
use proto::directions_leg::maneuver::{BssManeuverType, Type as ManeuverType};
use proto::options::Units;
use proto::trip_leg::node::Type as NodeType;
use proto::{Options, PedestrianType, TravelMode, TripLeg};

use crate::maneuver::Maneuver;
use crate::markup_formatter::MarkupFormatter;
use crate::narrative_dictionary::{
    K_BOLLARD_INDEX, K_BRIDGE_INDEX, K_CYCLEWAY_INDEX, K_FEET_INDEX, K_FEET_TAG, K_GATE_INDEX,
    K_HALF_MILE_INDEX, K_KILOMETERS_INDEX, K_KILOMETERS_TAG, K_METERS_INDEX, K_METERS_TAG,
    K_MILES_INDEX, K_MILES_TAG, K_MOUNTAIN_BIKE_TRAIL_INDEX, K_NEXT_VERBAL_CUE_TAG,
    K_OBJECT_LABEL_TAG, K_ONE_KILOMETER_INDEX, K_ONE_MILE_INDEX, K_PEDESTRIAN_CROSSING_INDEX,
    K_PLURAL_CATEGORY_FEW_KEY, K_PLURAL_CATEGORY_ONE_KEY, K_PLURAL_CATEGORY_OTHER_KEY,
    K_QUARTER_MILE_INDEX, K_SMALL_FEET_INDEX, K_SMALL_METERS_INDEX, K_STEPS_INDEX,
    K_STREET_INTERSECTION_INDEX, K_TENTHS_OF_MILES_TAG, K_TUNNEL_INDEX, K_WALKWAY_INDEX,
    NarrativeDictionary,
};
use crate::narrative_dictionary::{K_CURRENT_VERBAL_CUE_TAG, K_LENGTH_TAG};
use crate::util::Locale;

// Basic time threshold in seconds for creating a verbal multi-cue
const K_VERBAL_MULTI_CUE_TIME_THRESHOLD: f64 = 13.0;
const K_VERBAL_MULTI_CUE_TIME_START_MANEUVER_THRESHOLD: f64 =
    K_VERBAL_MULTI_CUE_TIME_THRESHOLD * 3.0;

const K_VERBAL_POST_MINIMUM_RAMP_LENGTH: f32 = 2.0; // Kilometers
const K_VERBAL_ALERT_MERGE_PRIOR_MANEUVER_MINIMUM_LENGTH: f32 = K_VERBAL_POST_MINIMUM_RAMP_LENGTH;

// Lower and upper bounds for roundabout_exit_count
const K_ROUNDABOUT_EXIT_COUNT_LOWER_BOUND: u32 = 1;
const K_ROUNDABOUT_EXIT_COUNT_UPPER_BOUND: u32 = 10;

const ITALIAN_ARTICULATED_PREPOSITIONS: [(&str, &str); 2] =
    [(" su il ", " sul "), (" su la ", " sulla ")];

/// Which `NarrativeBuilder` subclass the builder behaves as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NarrativeLanguage {
    /// `NarrativeBuilder`
    #[default]
    Default,
    /// `NarrativeBuilder_csCZ`
    CsCz,
    /// `NarrativeBuilder_hiIN`
    HiIn,
    /// `NarrativeBuilder_itIT`
    ItIt,
    /// `NarrativeBuilder_ruRU`
    RuRu,
}

impl NarrativeLanguage {
    /// The subclass `NarrativeBuilderFactory::Create` picks for a dictionary language tag.
    #[must_use]
    pub fn from_language_tag(language_tag: &str) -> Self {
        match language_tag {
            "cs-CZ" => Self::CsCz,
            "hi-IN" => Self::HiIn,
            "it-IT" => Self::ItIt,
            "ru-RU" => Self::RuRu,
            _ => Self::Default,
        }
    }
}

/// `std::unordered_map::at` on a phrase set.
fn phrase(phrases: &HashMap<String, String>, phrase_id: u8) -> String {
    phrases
        .get(&phrase_id.to_string())
        .cloned()
        .unwrap_or_else(|| panic!("_Map_base::at: no phrase {phrase_id}"))
}

/// `std::vector::at` on a label list.
fn at(list: &[String], index: usize) -> String {
    list.get(index).cloned().unwrap_or_else(|| {
        panic!(
            "vector::_M_range_check: __n (which is {index}) >= this->size() (which is {})",
            list.len()
        )
    })
}

/// `boost::replace_all`
fn replace_all(s: &mut String, search: &str, format: &str) {
    if s.contains(search) {
        *s = s.replace(search, format);
    }
}

/// The C++ code throws `valhalla_exception_t{code}` from deep inside the builder; it only fires on
/// maneuver types the `Build` dispatch never routes there.
fn throw(code: u32) -> ! {
    panic!("{}", ValhallaError::from_code(code))
}

/// `ostream << float` (`%g`, precision 6) with the stream locale's numeric punctuation.
fn locale_general(locale: &Locale, value: f32) -> String {
    let v = f64::from(value);
    if v == 0.0 {
        return "0".to_owned();
    }
    let exponent = v.abs().log10().floor() as i32;
    if !(-4..6).contains(&exponent) {
        let s = format!("{v:.5e}");
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let mantissa = trim_fraction(mantissa);
        let exp: i32 = exp.parse().unwrap_or(0);
        let sign = if exp < 0 { '-' } else { '+' };
        let mantissa = mantissa.replace('.', &locale.decimal_point().to_string());
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    let decimals = (5 - exponent).max(0) as usize;
    let s = format!("{v:.decimals$}");
    apply_numpunct(locale, trim_fraction(&s))
}

/// `ostream << std::fixed << std::setprecision(precision) << float` with the locale punctuation.
fn locale_fixed(locale: &Locale, value: f32, precision: usize) -> String {
    apply_numpunct(locale, &format!("{:.precision$}", f64::from(value)))
}

fn trim_fraction(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// Groups the integer digits and swaps the decimal point like `std::num_put` under a locale.
fn apply_numpunct(locale: &Locale, s: &str) -> String {
    let (sign, unsigned) = s.strip_prefix('-').map_or(("", s), |rest| ("-", rest));
    let (int_part, frac_part) = match unsigned.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (unsigned, None),
    };
    let mut out = String::from(sign);
    match locale.thousands_sep() {
        Some(sep) if !locale.grouping().is_empty() => {
            let digits: Vec<char> = int_part.chars().collect();
            // Group sizes from the right; the last one repeats.
            let mut groups = Vec::new();
            let mut remaining = digits.len();
            let mut gi = 0;
            while remaining > 0 {
                let size = usize::from(locale.grouping()[gi.min(locale.grouping().len() - 1)]);
                if size == 0 || size >= remaining {
                    groups.push(remaining);
                    remaining = 0;
                } else {
                    groups.push(size);
                    remaining -= size;
                }
                gi += 1;
            }
            let mut pos = 0;
            for (i, size) in groups.iter().rev().enumerate() {
                if i > 0 {
                    out.push(sep);
                }
                out.extend(&digits[pos..pos + size]);
                pos += size;
            }
        }
        _ => out.push_str(int_part),
    }
    if let Some(frac) = frac_part {
        out.push(locale.decimal_point());
        out.push_str(frac);
    }
    out
}

/// Forms the instruction text of every maneuver.
#[derive(Debug, Clone)]
pub struct NarrativeBuilder<'a> {
    pub options: &'a Options,
    pub trip_path: Option<&'a TripLeg>,
    pub dictionary: &'a NarrativeDictionary,
    /// Owned copy, as in C++.
    pub markup_formatter: MarkupFormatter,
    pub articulated_preposition_enabled: bool,
    pub language: NarrativeLanguage,
}

impl<'a> NarrativeBuilder<'a> {
    /// Constructs the builder that behaves as the language subclass the factory would choose for
    /// `dictionary`.
    pub fn new(
        options: &'a Options,
        trip_path: Option<&'a TripLeg>,
        dictionary: &'a NarrativeDictionary,
        markup_formatter: &'a MarkupFormatter,
    ) -> Self {
        let language = NarrativeLanguage::from_language_tag(dictionary.get_language_tag());
        Self {
            options,
            trip_path,
            dictionary,
            markup_formatter: markup_formatter.clone(),
            // Enable articulated prepositions for Italian
            articulated_preposition_enabled: language == NarrativeLanguage::ItIt,
            language,
        }
    }

    pub fn dictionary(&self) -> &'a NarrativeDictionary {
        self.dictionary
    }

    #[allow(clippy::unnecessary_wraps)]
    fn markup(&self) -> Option<&dyn BaldrMarkupFormatter> {
        Some(&self.markup_formatter)
    }

    fn units(&self) -> Units {
        Units::try_from(self.options.units).unwrap_or(Units::Kilometers)
    }

    fn finish(&mut self, mut instruction: String) -> String {
        // If enabled, form articulated prepositions
        if self.articulated_preposition_enabled {
            self.form_articulated_prepositions(&mut instruction);
        }
        instruction
    }

    #[allow(clippy::ptr_arg)]
    pub fn build(&mut self, maneuvers: &mut Vec<Maneuver>) {
        for i in 0..maneuvers.len() {
            let (before, rest) = maneuvers.split_at_mut(i);
            let prev_maneuver = before.last();
            let maneuver = &mut rest[0];
            self.build_maneuver(maneuver, prev_maneuver);
        }

        // Iterate over maneuvers to form verbal multi-cue instructions
        self.form_verbal_multi_cue_list(maneuvers);
    }

    fn build_maneuver(&mut self, maneuver: &mut Maneuver, prev_maneuver: Option<&Maneuver>) {
        use ManeuverType as T;
        match maneuver.r#type() {
            T::KStartRight
            | T::KStart
            | T::KStartLeft
            | T::KFerryExit
            | T::KPostTransitConnectionDestination => {
                let v = self.form_start_instruction(maneuver);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_start_transition_instruction(maneuver);
                maneuver.set_verbal_succinct_transition_instruction(v);
                let v = self.form_verbal_start_instruction(
                    maneuver,
                    crate::util::K_VERBAL_PRE_ELEMENT_MAX_COUNT,
                    crate::util::K_VERBAL_DELIM,
                );
                maneuver.set_verbal_pre_transition_instruction(v);
                let include = maneuver.has_begin_street_names();
                let v = self.verbal_post(maneuver, include);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KDestinationRight | T::KDestination | T::KDestinationLeft => {
                let v = self.form_destination_instruction(maneuver);
                maneuver.set_instruction(v);
                let v = self.form_verbal_alert_destination_instruction(maneuver);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_destination_instruction(maneuver);
                maneuver.set_verbal_pre_transition_instruction(v);
            }
            T::KBecomes => {
                if let Some(prev) = prev_maneuver {
                    let v = self.form_becomes_instruction(maneuver, prev);
                    maneuver.set_instruction(v);
                    let v = self.form_verbal_becomes_instruction(
                        maneuver,
                        prev,
                        crate::util::K_VERBAL_PRE_ELEMENT_MAX_COUNT,
                        crate::util::K_VERBAL_DELIM,
                    );
                    maneuver.set_verbal_pre_transition_instruction(v);
                }
                let include = maneuver.has_begin_street_names();
                let v = self.verbal_post(maneuver, include);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KSlightRight
            | T::KSlightLeft
            | T::KRight
            | T::KSharpRight
            | T::KSharpLeft
            | T::KLeft => {
                let v = self.form_turn_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_turn_transition_instruction(
                    maneuver, LIMIT, PRE_MAX, DELIM,
                );
                maneuver.set_verbal_succinct_transition_instruction(v);
                let v = self.form_verbal_alert_turn_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_turn_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                let include = maneuver.has_begin_street_names();
                let v = self.verbal_post(maneuver, include);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KUturnRight | T::KUturnLeft => {
                let v = self.form_uturn_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_uturn_transition_instruction(
                    maneuver, LIMIT, PRE_MAX, DELIM,
                );
                maneuver.set_verbal_succinct_transition_instruction(v);
                let v = self.form_verbal_alert_uturn_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_uturn_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KRampStraight => {
                let v = self.form_ramp_straight_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self
                    .form_verbal_alert_ramp_straight_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_ramp_straight_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                self.set_ramp_verbal_post(maneuver);
            }
            T::KRampRight | T::KRampLeft => {
                let v = self.form_ramp_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_alert_ramp_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_ramp_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                self.set_ramp_verbal_post(maneuver);
            }
            T::KExitRight | T::KExitLeft => {
                let v = self.form_exit_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_alert_exit_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_exit_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                self.set_ramp_verbal_post(maneuver);
            }
            T::KStayStraight | T::KStayRight | T::KStayLeft => {
                if maneuver.to_stay_on() {
                    let v = self.form_keep_to_stay_on_instruction(maneuver, LIMIT, ELEMENT_MAX);
                    maneuver.set_instruction(v);
                    let v = self
                        .form_verbal_alert_keep_to_stay_on_instruction(maneuver, ALERT_MAX, DELIM);
                    maneuver.set_verbal_transition_alert_instruction(v);
                    let v = self
                        .form_verbal_keep_to_stay_on_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                    maneuver.set_verbal_pre_transition_instruction(v);
                } else {
                    let v = self.form_keep_instruction(maneuver, LIMIT, ELEMENT_MAX);
                    maneuver.set_instruction(v);
                    let v =
                        self.form_verbal_alert_keep_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                    maneuver.set_verbal_transition_alert_instruction(v);
                    let v = self.form_verbal_keep_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                    maneuver.set_verbal_pre_transition_instruction(v);
                }
                // For a ramp - only set verbal post if > min ramp length
                if maneuver.ramp() && !maneuver.has_collapsed_merge_maneuver() {
                    if maneuver.length(Units::Kilometers) > K_VERBAL_POST_MINIMUM_RAMP_LENGTH {
                        let v = self.verbal_post(maneuver, false);
                        maneuver.set_verbal_post_transition_instruction(v);
                    }
                } else {
                    let v = self.verbal_post(maneuver, false);
                    maneuver.set_verbal_post_transition_instruction(v);
                }
            }
            T::KMerge | T::KMergeRight | T::KMergeLeft => {
                let v = self.form_merge_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_merge_transition_instruction(
                    maneuver, LIMIT, PRE_MAX, DELIM,
                );
                maneuver.set_verbal_succinct_transition_instruction(v);
                // Set verbal transition alert instruction if previous maneuver
                // is greater than 2 km
                if let Some(prev) = prev_maneuver
                    && prev.length(Units::Kilometers)
                        > K_VERBAL_ALERT_MERGE_PRIOR_MANEUVER_MINIMUM_LENGTH
                {
                    let v =
                        self.form_verbal_alert_merge_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                    maneuver.set_verbal_transition_alert_instruction(v);
                }
                let v = self.form_verbal_merge_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KRoundaboutEnter => {
                let v = self.form_enter_roundabout_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_enter_roundabout_transition_instruction(
                    maneuver, LIMIT, PRE_MAX, DELIM,
                );
                maneuver.set_verbal_succinct_transition_instruction(v);
                let v = self.form_verbal_alert_enter_roundabout_instruction(
                    maneuver, LIMIT, ALERT_MAX, DELIM,
                );
                maneuver.set_verbal_transition_alert_instruction(v);
                let v =
                    self.form_verbal_enter_roundabout_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                // If the maneuver has a combined enter exit roundabout instruction
                // then set verbal post transition instruction
                if maneuver.has_combined_enter_exit_roundabout() {
                    let include = maneuver.has_roundabout_exit_begin_street_names();
                    let v = self.verbal_post(maneuver, include);
                    maneuver.set_verbal_post_transition_instruction(v);
                }
            }
            T::KRoundaboutExit => {
                let v = self.form_exit_roundabout_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self.form_verbal_succinct_exit_roundabout_transition_instruction(
                    maneuver, LIMIT, PRE_MAX, DELIM,
                );
                maneuver.set_verbal_succinct_transition_instruction(v);
                let v =
                    self.form_verbal_exit_roundabout_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                let include = maneuver.has_begin_street_names();
                let v = self.verbal_post(maneuver, include);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KFerryEnter => {
                let v = self.form_enter_ferry_instruction(maneuver, LIMIT, ELEMENT_MAX);
                maneuver.set_instruction(v);
                let v = self
                    .form_verbal_alert_enter_ferry_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                maneuver.set_verbal_transition_alert_instruction(v);
                let v = self.form_verbal_enter_ferry_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KTransitConnectionStart => {
                let v = self.form_transit_connection_start_instruction(maneuver);
                maneuver.set_instruction(v);
                let v = self.form_verbal_transit_connection_start_instruction(maneuver);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KTransitConnectionTransfer => {
                let v = self.form_transit_connection_transfer_instruction(maneuver);
                maneuver.set_instruction(v);
                let v = self.form_verbal_transit_connection_transfer_instruction(maneuver);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KTransitConnectionDestination => {
                let v = self.form_transit_connection_destination_instruction(maneuver);
                maneuver.set_instruction(v);
                let v = self.form_verbal_transit_connection_destination_instruction(maneuver);
                maneuver.set_verbal_pre_transition_instruction(v);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KTransit | T::KTransitRemainOn | T::KTransitTransfer => {
                let v = self.form_depart_instruction(maneuver);
                maneuver.set_depart_instruction(v);
                let v = self.form_verbal_depart_instruction(maneuver);
                maneuver.set_verbal_depart_instruction(v);
                let (v, verbal) = match maneuver.r#type() {
                    T::KTransit => (
                        self.form_transit_instruction(maneuver),
                        self.form_verbal_transit_instruction(maneuver),
                    ),
                    T::KTransitRemainOn => (
                        self.form_transit_remain_on_instruction(maneuver),
                        self.form_verbal_transit_remain_on_instruction(maneuver),
                    ),
                    _ => (
                        self.form_transit_transfer_instruction(maneuver),
                        self.form_verbal_transit_transfer_instruction(maneuver),
                    ),
                };
                maneuver.set_instruction(v);
                maneuver.set_verbal_pre_transition_instruction(verbal);
                let v = self.form_verbal_post_transition_transit_instruction(maneuver);
                maneuver.set_verbal_post_transition_instruction(v);
                let v = self.form_arrive_instruction(maneuver);
                maneuver.set_arrive_instruction(v);
                let v = self.form_verbal_arrive_instruction(maneuver);
                maneuver.set_verbal_arrive_instruction(v);
            }
            T::KElevatorEnter => {
                let instr = self.form_elevator_instruction(maneuver);
                maneuver.set_instruction(instr.clone());
                if maneuver.has_node_type() && maneuver.node_type() == NodeType::KElevator {
                    maneuver.set_verbal_transition_alert_instruction(instr.clone());
                    maneuver.set_verbal_pre_transition_instruction(instr);
                    let v = self.verbal_post(maneuver, false);
                    maneuver.set_verbal_post_transition_instruction(v);
                }
            }
            T::KStepsEnter => {
                let instr = self.form_steps_instruction(maneuver);
                maneuver.set_instruction(instr.clone());
                maneuver.set_verbal_transition_alert_instruction(instr.clone());
                maneuver.set_verbal_pre_transition_instruction(instr);
                let v = self.verbal_post(maneuver, false);
                maneuver.set_verbal_post_transition_instruction(v);
            }
            T::KEscalatorEnter => {
                let v = self.form_escalator_instruction(maneuver);
                maneuver.set_instruction(v);
            }
            T::KBuildingEnter => {
                let v = self.form_enter_building_instruction(maneuver);
                maneuver.set_instruction(v);
            }
            T::KBuildingExit => {
                let v = self.form_exit_building_instruction(maneuver);
                maneuver.set_instruction(v);
            }
            T::KLevelChange => {
                let v = self.form_generic_level_change_instruction(maneuver);
                maneuver.set_instruction(v);
            }
            T::KParkVehicle => {
                let v = self.form_park_vehicle_instruction(maneuver);
                maneuver.set_instruction(v);
            }
            _ => {
                if maneuver.has_node_type() {
                    let instr = self.form_pass_instruction(maneuver);
                    maneuver.set_instruction(instr.clone());
                    maneuver.set_verbal_pre_transition_instruction(instr);
                } else {
                    let v = self.form_continue_instruction(maneuver, LIMIT, ELEMENT_MAX);
                    maneuver.set_instruction(v);
                    let v = self
                        .form_verbal_alert_continue_instruction(maneuver, LIMIT, ALERT_MAX, DELIM);
                    maneuver.set_verbal_transition_alert_instruction(v);
                    let v = self.form_verbal_continue_instruction(maneuver, LIMIT, PRE_MAX, DELIM);
                    maneuver.set_verbal_pre_transition_instruction(v);
                    let v = self.verbal_post(maneuver, false);
                    maneuver.set_verbal_post_transition_instruction(v);
                }
            }
        }
        let instruction =
            self.form_bss_maneuver_type(maneuver.bss_maneuver_type()) + maneuver.instruction();
        maneuver.set_instruction(instruction);
    }

    /// `FormVerbalPostTransitionInstruction` with its default element count and delimiter.
    fn verbal_post(&mut self, maneuver: &mut Maneuver, include_street_names: bool) -> String {
        self.form_verbal_post_transition_instruction(
            maneuver,
            include_street_names,
            crate::util::K_VERBAL_POST_ELEMENT_MAX_COUNT,
            DELIM,
        )
    }

    fn set_ramp_verbal_post(&mut self, maneuver: &mut Maneuver) {
        // Only set verbal post if > min ramp length
        // or contains obvious maneuver
        // or has collapsed merge maneuver
        if (maneuver.length(Units::Kilometers) > K_VERBAL_POST_MINIMUM_RAMP_LENGTH)
            || maneuver.contains_obvious_maneuver()
            || maneuver.has_collapsed_merge_maneuver()
        {
            let v = self.verbal_post(maneuver, false);
            maneuver.set_verbal_post_transition_instruction(v);
        }
    }

    pub fn form_transit_platform_count_label(
        &mut self,
        stop_count: usize,
        transit_stop_count_labels: &HashMap<String, String>,
    ) -> String {
        let plural_category = self.get_plural_category(stop_count);
        if let Some(item) = transit_stop_count_labels.get(&plural_category) {
            return item.clone();
        }
        // Return "other" label by default
        transit_stop_count_labels
            .get(K_PLURAL_CATEGORY_OTHER_KEY)
            .cloned()
            .unwrap_or_else(|| panic!("_Map_base::at: no plural category other"))
    }

    pub fn form_pass_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Pass <object>.",
        // "1": "Pass traffic lights on <object>.",
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = 0;
        let mut object_label = String::new();
        let mut dictionary_object_index = K_STREET_INTERSECTION_INDEX;
        if maneuver.has_node_type() {
            match maneuver.node_type() {
                NodeType::KGate => dictionary_object_index = K_GATE_INDEX,
                NodeType::KBollard => dictionary_object_index = K_BOLLARD_INDEX,
                NodeType::KStreetIntersection => {
                    dictionary_object_index = K_STREET_INTERSECTION_INDEX;
                    if maneuver.traffic_signal() {
                        phrase_id = 1;
                    }
                    if maneuver.has_cross_street_names() {
                        object_label = self.form_street_names(
                            maneuver,
                            maneuver.cross_street_names(),
                            None,
                            false,
                            0,
                            "/",
                            None,
                        );
                    }
                }
                _ => {}
            }
            if object_label.is_empty() {
                object_label = at(&d.pass_subset.object_labels, dictionary_object_index);
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.pass_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_OBJECT_LABEL_TAG, &object_label);

        self.finish(instruction)
    }

    /// The plural category of `count` under the language rules (`GetPluralCategory`).
    pub fn get_plural_category(&mut self, count: usize) -> String {
        match self.language {
            NarrativeLanguage::CsCz => {
                if count == 1 {
                    K_PLURAL_CATEGORY_ONE_KEY.to_owned()
                } else if (count > 1) && (count < 5) {
                    K_PLURAL_CATEGORY_FEW_KEY.to_owned()
                } else {
                    K_PLURAL_CATEGORY_OTHER_KEY.to_owned()
                }
            }
            NarrativeLanguage::HiIn => K_PLURAL_CATEGORY_OTHER_KEY.to_owned(),
            NarrativeLanguage::RuRu => {
                let rem10 = count % 10;
                let rem100 = count % 100;
                // http://www.unicode.org/cldr/charts/29/supplemental/language_plural_rules.html#ru
                if rem10 == 1 && rem100 != 11 {
                    K_PLURAL_CATEGORY_ONE_KEY.to_owned()
                } else if (rem10 > 1 && rem10 < 5) && !(rem100 > 11 && rem100 < 15) {
                    K_PLURAL_CATEGORY_FEW_KEY.to_owned()
                } else {
                    K_PLURAL_CATEGORY_OTHER_KEY.to_owned()
                }
            }
            NarrativeLanguage::Default | NarrativeLanguage::ItIt => {
                if count == 1 {
                    K_PLURAL_CATEGORY_ONE_KEY.to_owned()
                } else {
                    K_PLURAL_CATEGORY_OTHER_KEY.to_owned()
                }
            }
        }
    }

    /// The length string of the maneuver (`FormLength(Maneuver&, ...)`).
    pub fn form_length(
        &mut self,
        maneuver: &Maneuver,
        metric_lengths: &[String],
        us_customary_lengths: &[String],
    ) -> String {
        if self.units() == Units::Miles {
            let miles = if maneuver.has_combined_enter_exit_roundabout() {
                maneuver.roundabout_exit_length(Units::Miles)
            } else {
                maneuver.length(Units::Miles)
            };
            self.form_us_customary_length(miles, us_customary_lengths)
        } else {
            let kilometers = if maneuver.has_combined_enter_exit_roundabout() {
                maneuver.roundabout_exit_length(Units::Kilometers)
            } else {
                maneuver.length(Units::Kilometers)
            };
            self.form_metric_length(kilometers, metric_lengths)
        }
    }

    /// The length string of `distance` in user units (`FormLength(float, ...)`).
    pub fn form_length_distance(
        &mut self,
        distance: f32,
        metric_lengths: &[String],
        us_customary_lengths: &[String],
    ) -> String {
        if self.units() == Units::Miles {
            self.form_us_customary_length(distance, us_customary_lengths)
        } else {
            self.form_metric_length(distance, metric_lengths)
        }
    }

    pub fn form_metric_length(&mut self, kilometers: f32, metric_lengths: &[String]) -> String {
        // 0 "<KILOMETERS> kilometers"
        // 1 "1 kilometer"
        // 2 "<METERS> meters" (10-900 meters)
        // 3 "less than 10 meters"

        let mut length_string = String::new();

        // Follow locale rules turning numbers into strings
        let locale = self.dictionary.get_locale();
        let mut distance = String::new();

        let meters = (kilometers * K_METERS_PER_KM).round();

        // These will determine what we say
        // For distances that will round to 1km or greater
        if meters > 949.0 {
            let rounded = if kilometers > 3.0 {
                // Round to integer for distances greater than 3km
                kilometers.round()
            } else {
                // Round to whole or half km for 1km to 3km distances
                (kilometers * 2.0).round() / 2.0
            };

            if rounded == 1.0 {
                // "1 kilometer"
                length_string += &at(metric_lengths, K_ONE_KILOMETER_INDEX);
            } else {
                // "<KILOMETERS> kilometers"
                length_string += &at(metric_lengths, K_KILOMETERS_INDEX);
                // 1 digit of precision for float and 0 for int
                let precision = usize::from(rounded != (rounded as i32) as f32);
                distance = locale_fixed(locale, rounded, precision);
            }
        } else if meters > 94.0 {
            // "<METERS> meters" (100-900 meters)
            length_string += &at(metric_lengths, K_METERS_INDEX);
            distance = locale_general(locale, (meters / 100.0).round() * 100.0);
        } else if meters > 9.0 {
            // "<METERS> meters" (10-90 meters)
            length_string += &at(metric_lengths, K_METERS_INDEX);
            distance = locale_general(locale, (meters / 10.0).round() * 10.0);
        } else {
            // "less than 10 meters"
            length_string += &at(metric_lengths, K_SMALL_METERS_INDEX);
        }

        // Replace tags with length values
        replace_all(&mut length_string, K_KILOMETERS_TAG, &distance);
        replace_all(&mut length_string, K_METERS_TAG, &distance);

        length_string
    }

    pub fn form_us_customary_length(
        &mut self,
        miles: f32,
        us_customary_lengths: &[String],
    ) -> String {
        // 0  "<MILES> miles"
        // 1  "1 mile"
        // 2  "a half mile"
        // 3  "a quarter mile"
        // 4  "<FEET> feet" (10-90, 100-500)
        // 5  "less than 10 feet"

        let mut length_string = String::new();

        // Follow locale rules turning numbers into strings
        let locale = self.dictionary.get_locale();
        let mut distance = String::new();
        let feet = (miles * K_FEET_PER_MILE).round();

        // These will determine what we say
        if feet > 1000.0 {
            let rounded = if miles > 2.0 {
                miles.round()
            } else if miles >= 0.625 {
                (miles * 2.0).round() / 2.0
            } else {
                (miles * 4.0).round() / 4.0
            };

            if rounded == 0.25 {
                // "a quarter mile"
                length_string += &at(us_customary_lengths, K_QUARTER_MILE_INDEX);
            } else if rounded == 0.5 {
                // "a half mile"
                length_string += &at(us_customary_lengths, K_HALF_MILE_INDEX);
            } else if rounded == 1.0 {
                // "1 mile"
                length_string += &at(us_customary_lengths, K_ONE_MILE_INDEX);
            } else {
                // "<MILES> miles"
                length_string += &at(us_customary_lengths, K_MILES_INDEX);
                distance = locale_fixed(locale, rounded, usize::from(rounded == 1.5));
            }
        } else if feet > 94.0 {
            // "<FEET> feet" (100-1000)
            length_string += &at(us_customary_lengths, K_FEET_INDEX);
            distance = locale_general(locale, (feet / 100.0).round() * 100.0);
        } else if feet > 9.0 {
            // "<FEET> feet" (10-90)
            length_string += &at(us_customary_lengths, K_FEET_INDEX);
            distance = locale_general(locale, (feet / 10.0).round() * 10.0);
        } else {
            // "less than 10 feet"
            length_string += &at(us_customary_lengths, K_SMALL_FEET_INDEX);
        }

        // Replace tags with length values
        replace_all(&mut length_string, K_MILES_TAG, &distance);
        replace_all(&mut length_string, K_TENTHS_OF_MILES_TAG, &distance);
        replace_all(&mut length_string, K_FEET_TAG, &distance);

        length_string
    }

    pub fn form_relative_two_direction(
        &mut self,
        r#type: ManeuverType,
        relative_directions: &[String],
    ) -> String {
        use ManeuverType as T;
        match r#type {
            T::KLeft
            | T::KSharpLeft
            | T::KSlightLeft
            | T::KUturnLeft
            | T::KRampLeft
            | T::KExitLeft
            | T::KMergeLeft
            | T::KDestinationLeft => at(relative_directions, 0), // "left"
            T::KRight
            | T::KSharpRight
            | T::KSlightRight
            | T::KUturnRight
            | T::KRampRight
            | T::KExitRight
            | T::KMergeRight
            | T::KDestinationRight => at(relative_directions, 1), // "right"
            _ => throw(231),
        }
    }

    pub fn form_relative_three_direction(
        &mut self,
        r#type: ManeuverType,
        relative_directions: &[String],
    ) -> String {
        match r#type {
            ManeuverType::KStayLeft => at(relative_directions, 0), // "left"
            ManeuverType::KStayStraight => at(relative_directions, 1), // "straight"
            ManeuverType::KStayRight => at(relative_directions, 2), // "right"
            _ => throw(232),
        }
    }

    /// The transit name: short name, else long name, else the generic label of the transit type.
    pub fn form_transit_name(
        &mut self,
        maneuver: &Maneuver,
        empty_transit_name_labels: &[String],
    ) -> String {
        if !maneuver.transit_info().short_name.is_empty() {
            return maneuver.transit_info().short_name.clone();
        } else if !maneuver.transit_info().long_name.is_empty() {
            return maneuver.transit_info().long_name.clone();
        }
        at(empty_transit_name_labels, maneuver.transit_type() as usize)
    }

    /// Case-insensitive `ends_with` (`boost::algorithm::iends_with`).
    pub fn has_label(&mut self, name: &str, label: &str) -> bool {
        let name = name.as_bytes();
        let label = label.as_bytes();
        name.len() >= label.len() && name[name.len() - label.len()..].eq_ignore_ascii_case(label)
    }

    /// `FormStreetNames(const Maneuver&, const StreetNames&, ...)`
    #[allow(clippy::too_many_arguments)]
    pub fn form_street_names(
        &mut self,
        maneuver: &Maneuver,
        street_names: &StreetNames,
        empty_street_name_labels: Option<&[String]>,
        enhance_empty_street_names: bool,
        max_count: u32,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
    ) -> String {
        let mut street_names_string = String::new();

        // Verify that the street name list is not empty
        if !street_names.is_empty() {
            street_names_string =
                self.form_street_names_list(street_names, max_count, delim, verbal_formatter);
        }

        // If empty street names string
        // then determine if walkway or bike path
        if enhance_empty_street_names
            && street_names_string.is_empty()
            && let Some(labels) = empty_street_name_labels
        {
            // Set names in blind user mode:
            if maneuver.pedestrian_type() == PedestrianType::KBlind {
                if maneuver.is_steps() {
                    street_names_string = at(labels, K_STEPS_INDEX);
                } else if maneuver.is_bridge() {
                    street_names_string = at(labels, K_BRIDGE_INDEX);
                } else if maneuver.is_tunnel() {
                    street_names_string = at(labels, K_TUNNEL_INDEX);
                }
            }
            // If pedestrian travel mode on unnamed footway
            // then set street names string to walkway. Additionally, if the path
            // is a pedestrian crossing, use appropriate phrasing.
            else if (maneuver.travel_mode() == TravelMode::KPedestrian)
                && maneuver.unnamed_walkway()
            {
                let dictionary_index = if maneuver.pedestrian_crossing() {
                    K_PEDESTRIAN_CROSSING_INDEX
                } else {
                    K_WALKWAY_INDEX
                };
                street_names_string = at(labels, dictionary_index);
            }
            // If bicycle travel mode on unnamed cycleway
            // then set street names string to cycleway
            else if (maneuver.travel_mode() == TravelMode::KBicycle)
                && maneuver.unnamed_cycleway()
            {
                street_names_string = at(labels, K_CYCLEWAY_INDEX);
            }
            // If bicycle travel mode on unnamed mountain bike trail
            // then set street names string to mountain bike trail
            else if (maneuver.travel_mode() == TravelMode::KBicycle)
                && maneuver.unnamed_mountain_bike_trail()
            {
                street_names_string = at(labels, K_MOUNTAIN_BIKE_TRAIL_INDEX);
            }
        }

        street_names_string
    }

    /// `FormStreetNames(const StreetNames&, max_count, delim, verbal_formatter)`
    pub fn form_street_names_list(
        &mut self,
        street_names: &StreetNames,
        max_count: u32,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
    ) -> String {
        let mut street_names_string = String::new();
        let mut count: u32 = 0;

        for street_name in street_names {
            // If supplied, limit by max count
            if (max_count > 0) && (count == max_count) {
                break;
            }
            // If the street_names_string is not empty then add the delimiter
            if !street_names_string.is_empty() {
                street_names_string += delim;
            }

            // Append next name to string
            match verbal_formatter {
                Some(vf) => {
                    street_names_string += &vf.format_street_name(street_name, self.markup());
                }
                None => street_names_string += street_name.value(),
            }
            count += 1;
        }

        street_names_string
    }

    /// Creates verbal multi-cue instructions for quick maneuvers (`FormVerbalMultiCue(list&)`).
    pub fn form_verbal_multi_cue_list(&mut self, maneuvers: &mut [Maneuver]) {
        let mut prev_index: Option<usize> = None;
        for i in 0..maneuvers.len() {
            if maneuvers[i].pedestrian_type() == PedestrianType::KBlind {
                continue;
            }
            if let Some(p) = prev_index {
                let (head, tail) = maneuvers.split_at_mut(i);
                let prev_maneuver = &mut head[p];
                let maneuver = &mut tail[0];
                if self.is_verbal_multi_cue_possible(prev_maneuver, maneuver) {
                    self.mark_verbal_multi_cue(prev_maneuver, maneuver);
                }
            }

            // Update previous maneuver
            prev_index = Some(i);
        }
    }

    fn mark_verbal_multi_cue(&mut self, prev_maneuver: &mut Maneuver, maneuver: &mut Maneuver) {
        use ManeuverType as T;
        // Determine if imminent or distant verbal multi-cue
        // if previous maneuver has an intersecting traversable outbound edge
        // in the same direction as the maneuver
        match maneuver.r#type() {
            T::KSlightRight
            | T::KRight
            | T::KSharpRight
            | T::KUturnRight
            | T::KRampRight
            | T::KExitRight
            | T::KStayRight => {
                if prev_maneuver.has_right_traversable_outbound_intersecting_edge() {
                    prev_maneuver.set_distant_verbal_multi_cue(true);
                } else {
                    prev_maneuver.set_imminent_verbal_multi_cue(true);
                }
            }
            T::KSlightLeft
            | T::KLeft
            | T::KSharpLeft
            | T::KUturnLeft
            | T::KRampLeft
            | T::KExitLeft
            | T::KStayLeft => {
                if prev_maneuver.has_left_traversable_outbound_intersecting_edge() {
                    prev_maneuver.set_distant_verbal_multi_cue(true);
                } else {
                    prev_maneuver.set_imminent_verbal_multi_cue(true);
                }
            }
            T::KDestination | T::KDestinationLeft | T::KDestinationRight => {
                if prev_maneuver.has_left_traversable_outbound_intersecting_edge()
                    || prev_maneuver.has_right_traversable_outbound_intersecting_edge()
                {
                    prev_maneuver.set_distant_verbal_multi_cue(true);
                } else {
                    prev_maneuver.set_imminent_verbal_multi_cue(true);
                }
            }
            _ => prev_maneuver.set_imminent_verbal_multi_cue(true),
        }

        // Set verbal succinct transition instruction as a verbal multi-cue
        if prev_maneuver.has_verbal_succinct_transition_instruction() {
            let v = self.form_verbal_multi_cue(prev_maneuver, maneuver, true);
            prev_maneuver.set_verbal_succinct_transition_instruction(v);
        }

        // Set verbal pre transition instruction as a verbal multi-cue
        let v = self.form_verbal_multi_cue(prev_maneuver, maneuver, false);
        prev_maneuver.set_verbal_pre_transition_instruction(v);
    }

    /// The verbal multi-cue instruction for `maneuver` followed by `next_maneuver`
    /// (`FormVerbalMultiCue(Maneuver&, Maneuver&, bool)`).
    pub fn form_verbal_multi_cue(
        &mut self,
        maneuver: &mut Maneuver,
        next_maneuver: &mut Maneuver,
        process_succinct: bool,
    ) -> String {
        // Set current verbal cue
        let current_verbal_cue =
            if process_succinct && maneuver.has_verbal_succinct_transition_instruction() {
                maneuver.verbal_succinct_transition_instruction().to_owned()
            } else {
                maneuver.verbal_pre_transition_instruction().to_owned()
            };

        // Set next verbal cue
        let next_verbal_cue = if next_maneuver.has_verbal_transition_alert_instruction() {
            next_maneuver
                .verbal_transition_alert_instruction()
                .to_owned()
        } else {
            next_maneuver.verbal_pre_transition_instruction().to_owned()
        };

        self.form_verbal_multi_cue_cues(maneuver, &current_verbal_cue, &next_verbal_cue)
    }

    /// `FormVerbalMultiCue(Maneuver&, const std::string&, const std::string&)`
    pub fn form_verbal_multi_cue_cues(
        &mut self,
        maneuver: &mut Maneuver,
        first_verbal_cue: &str,
        second_verbal_cue: &str,
    ) -> String {
        // "0": "<CURRENT_VERBAL_CUE> Then <NEXT_VERBAL_CUE>"
        // "1": "<CURRENT_VERBAL_CUE> Then, in <LENGTH>, <NEXT_VERBAL_CUE>"
        let d = self.dictionary;

        // Set instruction to the proper verbal multi-cue
        let mut phrase_id = 0;
        if maneuver.distant_verbal_multi_cue() {
            phrase_id = 1;
        }
        let mut instruction = phrase(&d.verbal_multi_cue_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_CURRENT_VERBAL_CUE_TAG, first_verbal_cue);
        replace_all(&mut instruction, K_NEXT_VERBAL_CUE_TAG, second_verbal_cue);
        let length = self.form_length(
            maneuver,
            &d.post_transition_verbal_subset.metric_lengths,
            &d.post_transition_verbal_subset.us_customary_lengths,
        );
        replace_all(&mut instruction, K_LENGTH_TAG, &length);

        self.finish(instruction)
    }

    pub fn is_verbal_multi_cue_possible(
        &mut self,
        maneuver: &mut Maneuver,
        next_maneuver: &mut Maneuver,
    ) -> bool {
        // Current maneuver must have a verbal pre-transition instruction
        // Next maneuver must have a verbal transition alert or a verbal pre-transition instruction
        // Current maneuver must be within verbal multi-cue bounds
        // Next maneuver must not be a merge
        // Current is not a roundabout OR current maneuver has combined enter/exit roundabout
        // Next maneuver must not be a roundabout
        // Current and next maneuvers must not be transit or transit connection
        maneuver.has_verbal_pre_transition_instruction()
            && (next_maneuver.has_verbal_transition_alert_instruction()
                || next_maneuver.has_verbal_pre_transition_instruction())
            && self.is_within_verbal_multi_cue_bounds(maneuver)
            && !next_maneuver.is_merge_type()
            && (!maneuver.roundabout() || maneuver.has_combined_enter_exit_roundabout())
            && !((maneuver.r#type() == ManeuverType::KRoundaboutExit) && next_maneuver.roundabout())
            && !maneuver.is_transit()
            && !next_maneuver.is_transit()
            && !maneuver.transit_connection()
            && !next_maneuver.transit_connection()
    }

    pub fn is_within_verbal_multi_cue_bounds(&mut self, maneuver: &mut Maneuver) -> bool {
        if maneuver.is_start_type() {
            return maneuver.basic_time() < K_VERBAL_MULTI_CUE_TIME_START_MANEUVER_THRESHOLD;
        }
        // Maneuver must be quick (basic time < 13 sec)
        maneuver.basic_time() < K_VERBAL_MULTI_CUE_TIME_THRESHOLD
    }

    pub fn form_bss_maneuver_type(&mut self, r#type: BssManeuverType) -> String {
        match r#type {
            BssManeuverType::KRentBikeAtBikeShare => "Then rent a bike at BSS. ".to_owned(),
            BssManeuverType::KReturnBikeAtBikeShare => "Then return the bike to BSS. ".to_owned(),
            BssManeuverType::KNoneAction => String::new(),
        }
    }

    /// Combines a simple preposition and a definite article for certain languages.
    pub fn form_articulated_prepositions(&mut self, instruction: &mut String) {
        if self.language == NarrativeLanguage::ItIt {
            for (from, to) in ITALIAN_ARTICULATED_PREPOSITIONS {
                replace_all(instruction, from, to);
            }
        }
    }

    /// If begin street names exist, they become the street names and are cleared.
    pub fn update_obvious_maneuver_street_names(
        &mut self,
        maneuver: &mut Maneuver,
        begin_street_names: &mut String,
        street_names: &mut String,
    ) {
        if maneuver.contains_obvious_maneuver() && !begin_street_names.is_empty() {
            street_names.clone_from(begin_street_names);
            begin_street_names.clear();
        }
    }
}

const LIMIT: bool = crate::util::K_LIMIT_BY_CONSEUCTIVE_COUNT;
const ELEMENT_MAX: u32 = crate::util::K_ELEMENT_MAX_COUNT;
const ALERT_MAX: u32 = crate::util::K_VERBAL_ALERT_ELEMENT_MAX_COUNT;
const PRE_MAX: u32 = crate::util::K_VERBAL_PRE_ELEMENT_MAX_COUNT;
const DELIM: &str = crate::util::K_VERBAL_DELIM;
