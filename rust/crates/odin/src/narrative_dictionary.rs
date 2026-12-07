//! Port of `valhalla/odin/narrative_dictionary.h` and `src/odin/narrative_dictionary.cc`.
//!
//! C++ subset structs inherit from each other (`StartVerbalSubset : StartSubset : PhraseSet`);
//! here every subset carries the inherited fields directly.

use std::collections::HashMap;

use serde_json::Value;

use crate::util::Locale;

// Subset keys
pub const K_START_KEY: &str = "instructions.start";
pub const K_START_VERBAL_KEY: &str = "instructions.start_verbal";
pub const K_DESTINATION_KEY: &str = "instructions.destination";
pub const K_DESTINATION_VERBAL_ALERT_KEY: &str = "instructions.destination_verbal_alert";
pub const K_DESTINATION_VERBAL_KEY: &str = "instructions.destination_verbal";
pub const K_BECOMES_KEY: &str = "instructions.becomes";
pub const K_BECOMES_VERBAL_KEY: &str = "instructions.becomes_verbal";
pub const K_CONTINUE_KEY: &str = "instructions.continue";
pub const K_CONTINUE_VERBAL_ALERT_KEY: &str = "instructions.continue_verbal_alert";
pub const K_CONTINUE_VERBAL_KEY: &str = "instructions.continue_verbal";
pub const K_BEAR_KEY: &str = "instructions.bear";
pub const K_BEAR_VERBAL_KEY: &str = "instructions.bear_verbal";
pub const K_TURN_KEY: &str = "instructions.turn";
pub const K_TURN_VERBAL_KEY: &str = "instructions.turn_verbal";
pub const K_SHARP_KEY: &str = "instructions.sharp";
pub const K_SHARP_VERBAL_KEY: &str = "instructions.sharp_verbal";
pub const K_UTURN_KEY: &str = "instructions.uturn";
pub const K_UTURN_VERBAL_KEY: &str = "instructions.uturn_verbal";
pub const K_RAMP_STRAIGHT_KEY: &str = "instructions.ramp_straight";
pub const K_RAMP_STRAIGHT_VERBAL_KEY: &str = "instructions.ramp_straight_verbal";
pub const K_RAMP_KEY: &str = "instructions.ramp";
pub const K_RAMP_VERBAL_KEY: &str = "instructions.ramp_verbal";
pub const K_EXIT_KEY: &str = "instructions.exit";
pub const K_EXIT_VERBAL_KEY: &str = "instructions.exit_verbal";
pub const K_EXIT_VISUAL_KEY: &str = "instructions.exit_visual";
pub const K_KEEP_KEY: &str = "instructions.keep";
pub const K_KEEP_VERBAL_KEY: &str = "instructions.keep_verbal";
pub const K_KEEP_TO_STAY_ON_KEY: &str = "instructions.keep_to_stay_on";
pub const K_KEEP_TO_STAY_ON_VERBAL_KEY: &str = "instructions.keep_to_stay_on_verbal";
pub const K_MERGE_KEY: &str = "instructions.merge";
pub const K_MERGE_VERBAL_KEY: &str = "instructions.merge_verbal";
pub const K_ENTER_ROUNDABOUT_KEY: &str = "instructions.enter_roundabout";
pub const K_ENTER_ROUNDABOUT_VERBAL_KEY: &str = "instructions.enter_roundabout_verbal";
pub const K_EXIT_ROUNDABOUT_KEY: &str = "instructions.exit_roundabout";
pub const K_EXIT_ROUNDABOUT_VERBAL_KEY: &str = "instructions.exit_roundabout_verbal";
pub const K_ENTER_FERRY_KEY: &str = "instructions.enter_ferry";
pub const K_ENTER_FERRY_VERBAL_KEY: &str = "instructions.enter_ferry_verbal";
pub const K_EXIT_FERRY_KEY: &str = "instructions.exit_ferry";
pub const K_EXIT_FERRY_VERBAL_KEY: &str = "instructions.exit_ferry_verbal";
pub const K_TRANSIT_CONNECTION_START_KEY: &str = "instructions.transit_connection_start";
pub const K_TRANSIT_CONNECTION_START_VERBAL_KEY: &str =
    "instructions.transit_connection_start_verbal";
pub const K_TRANSIT_CONNECTION_TRANSFER_KEY: &str = "instructions.transit_connection_transfer";
pub const K_TRANSIT_CONNECTION_TRANSFER_VERBAL_KEY: &str =
    "instructions.transit_connection_transfer_verbal";
pub const K_TRANSIT_CONNECTION_DESTINATION_KEY: &str =
    "instructions.transit_connection_destination";
pub const K_TRANSIT_CONNECTION_DESTINATION_VERBAL_KEY: &str =
    "instructions.transit_connection_destination_verbal";
pub const K_DEPART_KEY: &str = "instructions.depart";
pub const K_DEPART_VERBAL_KEY: &str = "instructions.depart_verbal";
pub const K_ARRIVE_KEY: &str = "instructions.arrive";
pub const K_ARRIVE_VERBAL_KEY: &str = "instructions.arrive_verbal";
pub const K_TRANSIT_KEY: &str = "instructions.transit";
pub const K_TRANSIT_VERBAL_KEY: &str = "instructions.transit_verbal";
pub const K_TRANSIT_REMAIN_ON_KEY: &str = "instructions.transit_remain_on";
pub const K_TRANSIT_REMAIN_ON_VERBAL_KEY: &str = "instructions.transit_remain_on_verbal";
pub const K_TRANSIT_TRANSFER_KEY: &str = "instructions.transit_transfer";
pub const K_TRANSIT_TRANSFER_VERBAL_KEY: &str = "instructions.transit_transfer_verbal";
pub const K_POST_TRANSIT_CONNECTION_DESTINATION_KEY: &str =
    "instructions.post_transit_connection_destination";
pub const K_POST_TRANSIT_CONNECTION_DESTINATION_VERBAL_KEY: &str =
    "instructions.post_transit_connection_destination_verbal";
pub const K_POST_TRANSITION_VERBAL_KEY: &str = "instructions.post_transition_verbal";
pub const K_POST_TRANSIT_TRANSITION_VERBAL_KEY: &str =
    "instructions.post_transition_transit_verbal";
pub const K_VERBAL_MULTI_CUE_KEY: &str = "instructions.verbal_multi_cue";
pub const K_APPROACH_VERBAL_ALERT_KEY: &str = "instructions.approach_verbal_alert";
pub const K_PASS_KEY: &str = "instructions.pass";
pub const K_ELEVATOR_KEY: &str = "instructions.elevator";
pub const K_STEPS_KEY: &str = "instructions.steps";
pub const K_ESCALATOR_KEY: &str = "instructions.escalator";
pub const K_ENTER_BUILDING_KEY: &str = "instructions.enter_building";
pub const K_EXIT_BUILDING_KEY: &str = "instructions.exit_building";
pub const K_POSIX_LOCALE_KEY: &str = "posix_locale";
pub const K_LEVEL_CHANGE_KEY: &str = "instructions.level_change";
pub const K_PARK_VEHICLE_KEY: &str = "instructions.park_vehicle";

// Variable keys
pub const K_PHRASES_KEY: &str = "phrases";
pub const K_CARDINAL_DIRECTIONS_KEY: &str = "cardinal_directions";
pub const K_RELATIVE_DIRECTIONS_KEY: &str = "relative_directions";
pub const K_ORDINAL_VALUES_KEY: &str = "ordinal_values";
pub const K_EMPTY_STREET_NAME_LABELS_KEY: &str = "empty_street_name_labels";
pub const K_METRIC_LENGTHS_KEY: &str = "metric_lengths";
pub const K_US_CUSTOMARY_LENGTHS_KEY: &str = "us_customary_lengths";
pub const K_FERRY_LABEL_KEY: &str = "ferry_label";
pub const K_STATION_LABEL_KEY: &str = "station_label";
pub const K_EMPTY_TRANSIT_NAME_LABELS_KEY: &str = "empty_transit_name_labels";
pub const K_TRANSIT_STOP_COUNT_LABELS_KEY: &str = "transit_stop_count_labels";
pub const K_OBJECT_LABELS_KEY: &str = "object_labels";

pub const K_PLURAL_CATEGORY_ZERO_KEY: &str = "zero";
pub const K_PLURAL_CATEGORY_ONE_KEY: &str = "one";
pub const K_PLURAL_CATEGORY_TWO_KEY: &str = "two";
pub const K_PLURAL_CATEGORY_FEW_KEY: &str = "few";
pub const K_PLURAL_CATEGORY_MANY_KEY: &str = "many";
pub const K_PLURAL_CATEGORY_OTHER_KEY: &str = "other";

// Empty street names label indexes
pub const K_WALKWAY_INDEX: usize = 0;
pub const K_CYCLEWAY_INDEX: usize = 1;
pub const K_MOUNTAIN_BIKE_TRAIL_INDEX: usize = 2;
pub const K_PEDESTRIAN_CROSSING_INDEX: usize = 3;
pub const K_STEPS_INDEX: usize = 4;
pub const K_BRIDGE_INDEX: usize = 5;
pub const K_TUNNEL_INDEX: usize = 6;

// Object label indexes
pub const K_GATE_INDEX: usize = 0;
pub const K_BOLLARD_INDEX: usize = 1;
pub const K_STREET_INTERSECTION_INDEX: usize = 2;

// Metric length indexes
pub const K_KILOMETERS_INDEX: usize = 0;
pub const K_ONE_KILOMETER_INDEX: usize = 1;
pub const K_METERS_INDEX: usize = 2;
pub const K_SMALL_METERS_INDEX: usize = 3;

// US Customary length indexes
pub const K_MILES_INDEX: usize = 0;
pub const K_ONE_MILE_INDEX: usize = 1;
pub const K_HALF_MILE_INDEX: usize = 2;
pub const K_QUARTER_MILE_INDEX: usize = 3;
pub const K_FEET_INDEX: usize = 4;
pub const K_SMALL_FEET_INDEX: usize = 5;

// Phrase tags
pub const K_CARDINAL_DIRECTION_TAG: &str = "<CARDINAL_DIRECTION>";
pub const K_RELATIVE_DIRECTION_TAG: &str = "<RELATIVE_DIRECTION>";
pub const K_ORDINAL_VALUE_TAG: &str = "<ORDINAL_VALUE>";
pub const K_STREET_NAMES_TAG: &str = "<STREET_NAMES>";
pub const K_PREVIOUS_STREET_NAMES_TAG: &str = "<PREVIOUS_STREET_NAMES>";
pub const K_BEGIN_STREET_NAMES_TAG: &str = "<BEGIN_STREET_NAMES>";
pub const K_CROSS_STREET_NAMES_TAG: &str = "<CROSS_STREET_NAMES>";
pub const K_ROUNDABOUT_EXIT_STREET_NAMES_TAG: &str = "<ROUNDABOUT_EXIT_STREET_NAMES>";
pub const K_ROUNDABOUT_EXIT_BEGIN_STREET_NAMES_TAG: &str = "<ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>";
pub const K_RAMP_EXIT_NUMBERS_VISUAL_TAG: &str = "<EXIT_NUMBERS>";
pub const K_OBJECT_LABEL_TAG: &str = "<OBJECT_LABEL>";
pub const K_LENGTH_TAG: &str = "<LENGTH>";
pub const K_DESTINATION_TAG: &str = "<DESTINATION>";
pub const K_CURRENT_VERBAL_CUE_TAG: &str = "<CURRENT_VERBAL_CUE>";
pub const K_NEXT_VERBAL_CUE_TAG: &str = "<NEXT_VERBAL_CUE>";
pub const K_KILOMETERS_TAG: &str = "<KILOMETERS>";
pub const K_METERS_TAG: &str = "<METERS>";
pub const K_MILES_TAG: &str = "<MILES>";
pub const K_TENTHS_OF_MILES_TAG: &str = "<TENTHS_OF_MILE>";
pub const K_FEET_TAG: &str = "<FEET>";
pub const K_NUMBER_SIGN_TAG: &str = "<NUMBER_SIGN>";
pub const K_BRANCH_SIGN_TAG: &str = "<BRANCH_SIGN>";
pub const K_TOWARD_SIGN_TAG: &str = "<TOWARD_SIGN>";
pub const K_NAME_SIGN_TAG: &str = "<NAME_SIGN>";
pub const K_JUNCTION_NAME_TAG: &str = "<JUNCTION_NAME>";
pub const K_FERRY_LABEL_TAG: &str = "<FERRY_LABEL>";
pub const K_TRANSIT_PLATFORM_TAG: &str = "<TRANSIT_STOP>";
pub const K_STATION_LABEL_TAG: &str = "<STATION_LABEL>";
pub const K_TIME_TAG: &str = "<TIME>";
pub const K_TRANSIT_NAME_TAG: &str = "<TRANSIT_NAME>";
pub const K_TRANSIT_HEAD_SIGN_TAG: &str = "<TRANSIT_HEADSIGN>";
pub const K_TRANSIT_PLATFORM_COUNT_TAG: &str = "<TRANSIT_STOP_COUNT>";
pub const K_TRANSIT_PLATFORM_COUNT_LABEL_TAG: &str = "<TRANSIT_STOP_COUNT_LABEL>";
pub const K_LEVEL_TAG: &str = "<LEVEL>";

/// `ptree::get_child(path)`: walks a dotted path through nested objects.
pub(crate) fn get_child<'a>(pt: &'a Value, path: &str) -> Result<&'a Value, String> {
    let mut node = pt;
    for key in path.split('.') {
        node = node
            .as_object()
            .and_then(|m| m.get(key))
            .ok_or_else(|| format!("No such node ({path})"))?;
    }
    Ok(node)
}

/// The children of a ptree node in order: array elements (empty keys) or object members.
fn children(v: &Value) -> Vec<(&str, &Value)> {
    match v {
        Value::Array(a) => a.iter().map(|x| ("", x)).collect(),
        Value::Object(m) => m.iter().map(|(k, x)| (k.as_str(), x)).collect(),
        _ => Vec::new(),
    }
}

fn as_vector(pt: &Value, key: &str) -> Result<Vec<String>, String> {
    Ok(children(get_child(pt, key)?)
        .into_iter()
        .map(|(_, v)| config::ptree_data(v))
        .collect())
}

fn as_unordered_map(pt: &Value, key: &str) -> Result<HashMap<String, String>, String> {
    let mut items = HashMap::new();
    for (k, v) in children(get_child(pt, key)?) {
        items
            .entry(k.to_owned())
            .or_insert_with(|| config::ptree_data(v));
    }
    Ok(items)
}

/// `ptree::get<std::string>(path)`
fn get_string(pt: &Value, key: &str) -> Result<String, String> {
    get_child(pt, key).map(config::ptree_data)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhraseSet {
    pub phrases: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartSubset {
    pub phrases: HashMap<String, String>,
    pub cardinal_directions: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartVerbalSubset {
    pub phrases: HashMap<String, String>,
    pub cardinal_directions: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
    pub metric_lengths: Vec<String>,
    pub us_customary_lengths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DestinationSubset {
    pub phrases: HashMap<String, String>,
    pub relative_directions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContinueSubset {
    pub phrases: HashMap<String, String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContinueVerbalSubset {
    pub phrases: HashMap<String, String>,
    pub empty_street_name_labels: Vec<String>,
    pub metric_lengths: Vec<String>,
    pub us_customary_lengths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnSubset {
    pub phrases: HashMap<String, String>,
    pub relative_directions: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RampSubset {
    pub phrases: HashMap<String, String>,
    pub relative_directions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeepSubset {
    pub phrases: HashMap<String, String>,
    pub relative_directions: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnterFerrySubset {
    pub phrases: HashMap<String, String>,
    pub empty_street_name_labels: Vec<String>,
    pub ferry_label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnterRoundaboutSubset {
    pub phrases: HashMap<String, String>,
    pub ordinal_values: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitConnectionSubset {
    pub phrases: HashMap<String, String>,
    pub station_label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitSubset {
    pub phrases: HashMap<String, String>,
    pub empty_transit_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransitStopSubset {
    pub phrases: HashMap<String, String>,
    pub empty_transit_name_labels: Vec<String>,
    pub transit_stop_count_labels: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostTransitionVerbalSubset {
    pub phrases: HashMap<String, String>,
    pub metric_lengths: Vec<String>,
    pub us_customary_lengths: Vec<String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PostTransitionTransitVerbalSubset {
    pub phrases: HashMap<String, String>,
    pub transit_stop_count_labels: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerbalMultiCueSubset {
    pub phrases: HashMap<String, String>,
    pub metric_lengths: Vec<String>,
    pub us_customary_lengths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApproachVerbalAlertSubset {
    pub phrases: HashMap<String, String>,
    pub metric_lengths: Vec<String>,
    pub us_customary_lengths: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassSubset {
    pub phrases: HashMap<String, String>,
    pub object_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnterBuildingSubset {
    pub phrases: HashMap<String, String>,
    pub empty_street_name_labels: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExitBuildingSubset {
    pub phrases: HashMap<String, String>,
    pub empty_street_name_labels: Vec<String>,
}

fn phrases(pt: &Value) -> Result<HashMap<String, String>, String> {
    as_unordered_map(pt, K_PHRASES_KEY)
}

impl PhraseSet {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
        })
    }
}

impl StartSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            cardinal_directions: as_vector(pt, K_CARDINAL_DIRECTIONS_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl StartVerbalSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            cardinal_directions: as_vector(pt, K_CARDINAL_DIRECTIONS_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
            metric_lengths: as_vector(pt, K_METRIC_LENGTHS_KEY)?,
            us_customary_lengths: as_vector(pt, K_US_CUSTOMARY_LENGTHS_KEY)?,
        })
    }
}

impl DestinationSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            relative_directions: as_vector(pt, K_RELATIVE_DIRECTIONS_KEY)?,
        })
    }
}

impl ContinueSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl ContinueVerbalSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
            metric_lengths: as_vector(pt, K_METRIC_LENGTHS_KEY)?,
            us_customary_lengths: as_vector(pt, K_US_CUSTOMARY_LENGTHS_KEY)?,
        })
    }
}

impl TurnSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            relative_directions: as_vector(pt, K_RELATIVE_DIRECTIONS_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl RampSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            relative_directions: as_vector(pt, K_RELATIVE_DIRECTIONS_KEY)?,
        })
    }
}

impl KeepSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            relative_directions: as_vector(pt, K_RELATIVE_DIRECTIONS_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl EnterRoundaboutSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            ordinal_values: as_vector(pt, K_ORDINAL_VALUES_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl EnterFerrySubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
            ferry_label: get_string(pt, K_FERRY_LABEL_KEY)?,
        })
    }
}

impl TransitConnectionSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            station_label: get_string(pt, K_STATION_LABEL_KEY)?,
        })
    }
}

impl TransitSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_transit_name_labels: as_vector(pt, K_EMPTY_TRANSIT_NAME_LABELS_KEY)?,
        })
    }
}

impl TransitStopSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_transit_name_labels: as_vector(pt, K_EMPTY_TRANSIT_NAME_LABELS_KEY)?,
            transit_stop_count_labels: as_unordered_map(pt, K_TRANSIT_STOP_COUNT_LABELS_KEY)?,
        })
    }
}

impl PostTransitionVerbalSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            metric_lengths: as_vector(pt, K_METRIC_LENGTHS_KEY)?,
            us_customary_lengths: as_vector(pt, K_US_CUSTOMARY_LENGTHS_KEY)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl PostTransitionTransitVerbalSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            transit_stop_count_labels: as_unordered_map(pt, K_TRANSIT_STOP_COUNT_LABELS_KEY)?,
        })
    }
}

impl VerbalMultiCueSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            metric_lengths: as_vector(pt, K_METRIC_LENGTHS_KEY)?,
            us_customary_lengths: as_vector(pt, K_US_CUSTOMARY_LENGTHS_KEY)?,
        })
    }
}

impl ApproachVerbalAlertSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            metric_lengths: as_vector(pt, K_METRIC_LENGTHS_KEY)?,
            us_customary_lengths: as_vector(pt, K_US_CUSTOMARY_LENGTHS_KEY)?,
        })
    }
}

impl PassSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            object_labels: as_vector(pt, K_OBJECT_LABELS_KEY)?,
        })
    }
}

impl EnterBuildingSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

impl ExitBuildingSubset {
    fn load(pt: &Value) -> Result<Self, String> {
        Ok(Self {
            phrases: phrases(pt)?,
            empty_street_name_labels: as_vector(pt, K_EMPTY_STREET_NAME_LABELS_KEY)?,
        })
    }
}

/// The localized narrative instructions of one language.
#[derive(Debug, Clone)]
pub struct NarrativeDictionary {
    // Start
    pub start_subset: StartSubset,
    pub start_verbal_subset: StartVerbalSubset,

    // Destination
    pub destination_subset: DestinationSubset,
    pub destination_verbal_alert_subset: DestinationSubset,
    pub destination_verbal_subset: DestinationSubset,

    // Becomes
    pub becomes_subset: PhraseSet,
    pub becomes_verbal_subset: PhraseSet,

    // Continue
    pub continue_subset: ContinueSubset,
    pub continue_verbal_alert_subset: ContinueSubset,
    pub continue_verbal_subset: ContinueVerbalSubset,

    // Bear
    pub bear_subset: TurnSubset,
    pub bear_verbal_subset: TurnSubset,

    // Turn
    pub turn_subset: TurnSubset,
    pub turn_verbal_subset: TurnSubset,

    // Sharp
    pub sharp_subset: TurnSubset,
    pub sharp_verbal_subset: TurnSubset,

    // Uturn
    pub uturn_subset: TurnSubset,
    pub uturn_verbal_subset: TurnSubset,

    // RampStraight
    pub ramp_straight_subset: PhraseSet,
    pub ramp_straight_verbal_subset: PhraseSet,

    // Ramp
    pub ramp_subset: RampSubset,
    pub ramp_verbal_subset: RampSubset,

    // Exit
    pub exit_subset: RampSubset,
    pub exit_verbal_subset: RampSubset,
    pub exit_visual_subset: PhraseSet,

    // Keep
    pub keep_subset: KeepSubset,
    pub keep_verbal_subset: KeepSubset,

    // KeepToStayOn
    pub keep_to_stay_on_subset: KeepSubset,
    pub keep_to_stay_on_verbal_subset: KeepSubset,

    // Merge
    pub merge_subset: TurnSubset,
    pub merge_verbal_subset: TurnSubset,

    // EnterRoundabout
    pub enter_roundabout_subset: EnterRoundaboutSubset,
    pub enter_roundabout_verbal_subset: EnterRoundaboutSubset,

    // ExitRoundabout
    pub exit_roundabout_subset: ContinueSubset,
    pub exit_roundabout_verbal_subset: ContinueSubset,

    // EnterFerry
    pub enter_ferry_subset: EnterFerrySubset,
    pub enter_ferry_verbal_subset: EnterFerrySubset,

    // TransitConnectionStart
    pub transit_connection_start_subset: TransitConnectionSubset,
    pub transit_connection_start_verbal_subset: TransitConnectionSubset,

    // TransitConnectionTransfer
    pub transit_connection_transfer_subset: TransitConnectionSubset,
    pub transit_connection_transfer_verbal_subset: TransitConnectionSubset,

    // TransitConnectionDestination
    pub transit_connection_destination_subset: TransitConnectionSubset,
    pub transit_connection_destination_verbal_subset: TransitConnectionSubset,

    // Depart
    pub depart_subset: PhraseSet,
    pub depart_verbal_subset: PhraseSet,

    // Arrive
    pub arrive_subset: PhraseSet,
    pub arrive_verbal_subset: PhraseSet,

    // Transit
    pub transit_subset: TransitStopSubset,
    pub transit_verbal_subset: TransitSubset,

    // TransitRemainOn
    pub transit_remain_on_subset: TransitStopSubset,
    pub transit_remain_on_verbal_subset: TransitSubset,

    // TransitTransfer
    pub transit_transfer_subset: TransitStopSubset,
    pub transit_transfer_verbal_subset: TransitSubset,

    pub post_transition_verbal_subset: PostTransitionVerbalSubset,
    pub post_transition_transit_verbal_subset: PostTransitionTransitVerbalSubset,
    pub verbal_multi_cue_subset: VerbalMultiCueSubset,
    pub approach_verbal_alert_subset: ApproachVerbalAlertSubset,
    pub pass_subset: PassSubset,
    pub elevator_subset: PhraseSet,
    pub steps_subset: PhraseSet,
    pub escalator_subset: PhraseSet,
    pub level_change_subset: PhraseSet,
    pub enter_building_subset: EnterBuildingSubset,
    pub exit_building_subset: ExitBuildingSubset,
    pub park_vehicle_subset: PhraseSet,

    pub posix_locale: String,

    locale: Locale,
    language_tag: String,
}

impl NarrativeDictionary {
    /// `NarrativeDictionary(language_tag, narrative_pt)`.
    ///
    /// # Errors
    /// A missing node, named like ptree's `ptree_bad_path`.
    #[allow(clippy::too_many_lines)]
    pub fn new(language_tag: &str, narrative_pt: &Value) -> Result<Self, String> {
        let pt = narrative_pt;
        // C++ strips the codeset on Windows only; the locale table here accepts both spellings.
        let posix_locale = match get_child(pt, K_POSIX_LOCALE_KEY) {
            Ok(v) => config::ptree_data(v),
            Err(_) => "en_US.UTF-8".to_owned(),
        };
        let locale = Locale::new(&posix_locale).unwrap_or_else(|| {
            midgard::log_trace!(format!(
                "Using the default locale because a locale was not found for: {posix_locale}"
            ));
            Locale::classic()
        });

        let child = |key: &str| get_child(pt, key);
        Ok(Self {
            start_subset: StartSubset::load(child(K_START_KEY)?)?,
            start_verbal_subset: StartVerbalSubset::load(child(K_START_VERBAL_KEY)?)?,
            destination_subset: DestinationSubset::load(child(K_DESTINATION_KEY)?)?,
            destination_verbal_alert_subset: DestinationSubset::load(child(
                K_DESTINATION_VERBAL_ALERT_KEY,
            )?)?,
            destination_verbal_subset: DestinationSubset::load(child(K_DESTINATION_VERBAL_KEY)?)?,
            becomes_subset: PhraseSet::load(child(K_BECOMES_KEY)?)?,
            becomes_verbal_subset: PhraseSet::load(child(K_BECOMES_VERBAL_KEY)?)?,
            continue_subset: ContinueSubset::load(child(K_CONTINUE_KEY)?)?,
            continue_verbal_alert_subset: ContinueSubset::load(child(
                K_CONTINUE_VERBAL_ALERT_KEY,
            )?)?,
            continue_verbal_subset: ContinueVerbalSubset::load(child(K_CONTINUE_VERBAL_KEY)?)?,
            bear_subset: TurnSubset::load(child(K_BEAR_KEY)?)?,
            bear_verbal_subset: TurnSubset::load(child(K_BEAR_VERBAL_KEY)?)?,
            turn_subset: TurnSubset::load(child(K_TURN_KEY)?)?,
            turn_verbal_subset: TurnSubset::load(child(K_TURN_VERBAL_KEY)?)?,
            sharp_subset: TurnSubset::load(child(K_SHARP_KEY)?)?,
            sharp_verbal_subset: TurnSubset::load(child(K_SHARP_VERBAL_KEY)?)?,
            uturn_subset: TurnSubset::load(child(K_UTURN_KEY)?)?,
            uturn_verbal_subset: TurnSubset::load(child(K_UTURN_VERBAL_KEY)?)?,
            ramp_straight_subset: PhraseSet::load(child(K_RAMP_STRAIGHT_KEY)?)?,
            ramp_straight_verbal_subset: PhraseSet::load(child(K_RAMP_STRAIGHT_VERBAL_KEY)?)?,
            ramp_subset: RampSubset::load(child(K_RAMP_KEY)?)?,
            ramp_verbal_subset: RampSubset::load(child(K_RAMP_VERBAL_KEY)?)?,
            exit_subset: RampSubset::load(child(K_EXIT_KEY)?)?,
            exit_verbal_subset: RampSubset::load(child(K_EXIT_VERBAL_KEY)?)?,
            exit_visual_subset: PhraseSet::load(child(K_EXIT_VISUAL_KEY)?)?,
            keep_subset: KeepSubset::load(child(K_KEEP_KEY)?)?,
            keep_verbal_subset: KeepSubset::load(child(K_KEEP_VERBAL_KEY)?)?,
            keep_to_stay_on_subset: KeepSubset::load(child(K_KEEP_TO_STAY_ON_KEY)?)?,
            keep_to_stay_on_verbal_subset: KeepSubset::load(child(K_KEEP_TO_STAY_ON_VERBAL_KEY)?)?,
            merge_subset: TurnSubset::load(child(K_MERGE_KEY)?)?,
            merge_verbal_subset: TurnSubset::load(child(K_MERGE_VERBAL_KEY)?)?,
            enter_roundabout_subset: EnterRoundaboutSubset::load(child(K_ENTER_ROUNDABOUT_KEY)?)?,
            enter_roundabout_verbal_subset: EnterRoundaboutSubset::load(child(
                K_ENTER_ROUNDABOUT_VERBAL_KEY,
            )?)?,
            exit_roundabout_subset: ContinueSubset::load(child(K_EXIT_ROUNDABOUT_KEY)?)?,
            exit_roundabout_verbal_subset: ContinueSubset::load(child(
                K_EXIT_ROUNDABOUT_VERBAL_KEY,
            )?)?,
            enter_ferry_subset: EnterFerrySubset::load(child(K_ENTER_FERRY_KEY)?)?,
            enter_ferry_verbal_subset: EnterFerrySubset::load(child(K_ENTER_FERRY_VERBAL_KEY)?)?,
            transit_connection_start_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_START_KEY,
            )?)?,
            transit_connection_start_verbal_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_START_VERBAL_KEY,
            )?)?,
            transit_connection_transfer_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_TRANSFER_KEY,
            )?)?,
            transit_connection_transfer_verbal_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_TRANSFER_VERBAL_KEY,
            )?)?,
            transit_connection_destination_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_DESTINATION_KEY,
            )?)?,
            transit_connection_destination_verbal_subset: TransitConnectionSubset::load(child(
                K_TRANSIT_CONNECTION_DESTINATION_VERBAL_KEY,
            )?)?,
            depart_subset: PhraseSet::load(child(K_DEPART_KEY)?)?,
            depart_verbal_subset: PhraseSet::load(child(K_DEPART_VERBAL_KEY)?)?,
            arrive_subset: PhraseSet::load(child(K_ARRIVE_KEY)?)?,
            arrive_verbal_subset: PhraseSet::load(child(K_ARRIVE_VERBAL_KEY)?)?,
            transit_subset: TransitStopSubset::load(child(K_TRANSIT_KEY)?)?,
            transit_verbal_subset: TransitSubset::load(child(K_TRANSIT_VERBAL_KEY)?)?,
            transit_remain_on_subset: TransitStopSubset::load(child(K_TRANSIT_REMAIN_ON_KEY)?)?,
            transit_remain_on_verbal_subset: TransitSubset::load(child(
                K_TRANSIT_REMAIN_ON_VERBAL_KEY,
            )?)?,
            transit_transfer_subset: TransitStopSubset::load(child(K_TRANSIT_TRANSFER_KEY)?)?,
            transit_transfer_verbal_subset: TransitSubset::load(child(
                K_TRANSIT_TRANSFER_VERBAL_KEY,
            )?)?,
            post_transition_verbal_subset: PostTransitionVerbalSubset::load(child(
                K_POST_TRANSITION_VERBAL_KEY,
            )?)?,
            post_transition_transit_verbal_subset: PostTransitionTransitVerbalSubset::load(child(
                K_POST_TRANSIT_TRANSITION_VERBAL_KEY,
            )?)?,
            verbal_multi_cue_subset: VerbalMultiCueSubset::load(child(K_VERBAL_MULTI_CUE_KEY)?)?,
            approach_verbal_alert_subset: ApproachVerbalAlertSubset::load(child(
                K_APPROACH_VERBAL_ALERT_KEY,
            )?)?,
            pass_subset: PassSubset::load(child(K_PASS_KEY)?)?,
            elevator_subset: PhraseSet::load(child(K_ELEVATOR_KEY)?)?,
            steps_subset: PhraseSet::load(child(K_STEPS_KEY)?)?,
            escalator_subset: PhraseSet::load(child(K_ESCALATOR_KEY)?)?,
            enter_building_subset: EnterBuildingSubset::load(child(K_ENTER_BUILDING_KEY)?)?,
            exit_building_subset: ExitBuildingSubset::load(child(K_EXIT_BUILDING_KEY)?)?,
            level_change_subset: PhraseSet::load(child(K_LEVEL_CHANGE_KEY)?)?,
            park_vehicle_subset: PhraseSet::load(child(K_PARK_VEHICLE_KEY)?)?,
            posix_locale,
            locale,
            language_tag: language_tag.to_owned(),
        })
    }

    /// The locale named by `posix_locale` (the classic "C" locale when it is unknown).
    #[must_use]
    pub fn get_locale(&self) -> &Locale {
        &self.locale
    }

    #[must_use]
    pub fn get_language_tag(&self) -> &str {
        &self.language_tag
    }
}
