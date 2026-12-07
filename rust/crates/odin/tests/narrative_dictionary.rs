//! Port of `test/narrative_dictionary.cc`.
#![allow(clippy::similar_names)]

use std::collections::HashMap;

use odin::{NarrativeDictionary, get_locales};

fn get_narrative_dictionary(lang_tag: &str) -> &'static NarrativeDictionary {
    get_locales().get(lang_tag).expect("Invalid language tag.")
}

trait Validate<E> {
    fn check(&self, expected: E);
}

impl Validate<&str> for String {
    fn check(&self, expected: &str) {
        assert_eq!(self, expected);
    }
}

impl Validate<&[&str]> for Vec<String> {
    fn check(&self, expected: &[&str]) {
        assert_eq!(self.len(), expected.len());
        for (test_target_item, expected_item) in self.iter().zip(expected) {
            assert_eq!(test_target_item, expected_item);
        }
    }
}

impl Validate<&[(&str, &str)]> for HashMap<String, String> {
    fn check(&self, expected: &[(&str, &str)]) {
        for (key, value) in expected {
            assert_eq!(&self[*key], value);
        }
    }
}

fn validate<T: Validate<E>, E>(test_target: &T, expected: E) {
    test_target.check(expected);
}

// Expected strings
const K_EXPECTED_EMPTY_STREET_NAME_LABELS: &[&str] = &[
    "the walkway",
    "the cycleway",
    "the mountain bike trail",
    "the crosswalk",
    "the stairs",
    "the bridge",
    "the tunnel",
];
const K_EXPECTED_CARDINAL_DIRECTIONS: &[&str] = &[
    "north",
    "northeast",
    "east",
    "southeast",
    "south",
    "southwest",
    "west",
    "northwest",
];
const K_EXPECTED_METRIC_LENGTHS: &[&str] = &[
    "<KILOMETERS> kilometers",
    "1 kilometer",
    "<METERS> meters",
    "less than 10 meters",
];
const K_EXPECTED_US_CUSTOMARY_LENGTHS: &[&str] = &[
    "<MILES> miles",
    "1 mile",
    "a half mile",
    "a quarter mile",
    "<FEET> feet",
    "less than 10 feet",
];
const K_EXPECTED_RELATIVE_TWO_DIRECTIONS: &[&str] = &["left", "right"];
const K_EXPECTED_RELATIVE_THREE_DIRECTIONS: &[&str] = &["left", "straight", "right"];
const K_EXPECTED_ORDINAL_VALUES: &[&str] = &[
    "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th",
];
const K_EXPECTED_FERRY_LABEL: &str = "Ferry";
const K_EXPECTED_STATION_LABEL: &str = "Station";
const K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS: &[&str] = &[
    "tram",
    "metro",
    "train",
    "bus",
    "ferry",
    "cable car",
    "gondola",
    "funicular",
];
const K_EXPECTED_TRANSIT_STOP_COUNT_LABELS: &[(&str, &str)] =
    &[("one", "stop"), ("other", "stops")];

// Expected phrases
const K_EXPECTED_START_PHRASES: &[(&str, &str)] = &[
    ("0", "Head <CARDINAL_DIRECTION>."),
    ("1", "Head <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "2",
        "Head <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("4", "Drive <CARDINAL_DIRECTION>."),
    ("5", "Drive <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "6",
        "Drive <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("8", "Walk <CARDINAL_DIRECTION>."),
    ("9", "Walk <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "10",
        "Walk <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("16", "Bike <CARDINAL_DIRECTION>."),
    ("17", "Bike <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "18",
        "Bike <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
];

const K_EXPECTED_START_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Head <CARDINAL_DIRECTION>."),
    ("1", "Head <CARDINAL_DIRECTION> for <LENGTH>."),
    ("2", "Head <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "3",
        "Head <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
    ),
    ("4", "Head <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>."),
    ("5", "Drive <CARDINAL_DIRECTION>."),
    ("6", "Drive <CARDINAL_DIRECTION> for <LENGTH>."),
    ("7", "Drive <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "8",
        "Drive <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
    ),
    ("9", "Drive <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>."),
    ("10", "Walk <CARDINAL_DIRECTION>."),
    ("11", "Walk <CARDINAL_DIRECTION> for <LENGTH>."),
    ("12", "Walk <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "13",
        "Walk <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
    ),
    ("14", "Walk <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>."),
    ("15", "Bike <CARDINAL_DIRECTION>."),
    ("16", "Bike <CARDINAL_DIRECTION> for <LENGTH>."),
    ("17", "Bike <CARDINAL_DIRECTION> on <STREET_NAMES>."),
    (
        "18",
        "Bike <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
    ),
    ("19", "Bike <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>."),
];

const K_EXPECTED_EXIT_PHRASES: &[(&str, &str)] = &[
    ("0", "Take the exit on the <RELATIVE_DIRECTION>."),
    ("1", "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>."),
    (
        "2",
        "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
    ),
    (
        "3",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
    ),
    (
        "4",
        "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "5",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "6",
        "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "7",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
    (
        "8",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
    ),
    (
        "10",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
    ),
    (
        "12",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "14",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
    ("15", "Take the exit."),
    ("16", "Take exit <NUMBER_SIGN>."),
    ("17", "Take the <BRANCH_SIGN> exit."),
    ("18", "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN>."),
    ("19", "Take the exit toward <TOWARD_SIGN>."),
    ("20", "Take exit <NUMBER_SIGN> toward <TOWARD_SIGN>."),
    ("21", "Take the <BRANCH_SIGN> exit toward <TOWARD_SIGN>."),
    (
        "22",
        "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
    ("23", "Take the <NAME_SIGN> exit."),
    ("25", "Take the <NAME_SIGN> exit onto <BRANCH_SIGN>."),
    ("27", "Take the <NAME_SIGN> exit toward <TOWARD_SIGN>."),
    (
        "29",
        "Take the <NAME_SIGN> exit onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_CONTINUE_PHRASES: &[(&str, &str)] = &[
    ("0", "Continue."),
    ("1", "Continue on <STREET_NAMES>."),
    ("2", "Continue at <JUNCTION_NAME>."),
    ("3", "Continue toward <TOWARD_SIGN>."),
];

const K_EXPECTED_CONTINUE_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Continue."),
    ("1", "Continue for <LENGTH>."),
    ("2", "Continue on <STREET_NAMES>."),
    ("3", "Continue on <STREET_NAMES> for <LENGTH>."),
    ("4", "Continue at <JUNCTION_NAME>."),
    ("5", "Continue at <JUNCTION_NAME> for <LENGTH>."),
    ("6", "Continue toward <TOWARD_SIGN>."),
    ("7", "Continue toward <TOWARD_SIGN> for <LENGTH>."),
];

const K_EXPECTED_CONTINUE_VERBAL_ALERT_PHRASES: &[(&str, &str)] = &[
    ("0", "Continue."),
    ("1", "Continue on <STREET_NAMES>."),
    ("2", "Continue at <JUNCTION_NAME>."),
    ("3", "Continue toward <TOWARD_SIGN>."),
];

const K_EXPECTED_BEAR_PHRASES: &[(&str, &str)] = &[
    ("0", "Bear <RELATIVE_DIRECTION>."),
    ("1", "Bear <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    (
        "2",
        "Bear <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("3", "Bear <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    ("4", "Bear <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    ("5", "Bear <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_BEAR_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Bear <RELATIVE_DIRECTION>."),
    ("1", "Bear <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    ("2", "Bear <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>."),
    ("3", "Bear <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    ("4", "Bear <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    ("5", "Bear <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_TURN_PHRASES: &[(&str, &str)] = &[
    ("0", "Turn <RELATIVE_DIRECTION>."),
    ("1", "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    (
        "2",
        "Turn <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("3", "Turn <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    ("4", "Turn <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    ("5", "Turn <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_TURN_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Turn <RELATIVE_DIRECTION>."),
    ("1", "Turn <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    ("2", "Turn <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>."),
    ("3", "Turn <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    ("4", "Turn <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    ("5", "Turn <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_SHARP_PHRASES: &[(&str, &str)] = &[
    ("0", "Make a sharp <RELATIVE_DIRECTION>."),
    (
        "1",
        "Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>.",
    ),
    (
        "2",
        "Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    (
        "3",
        "Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
    ),
    ("4", "Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    (
        "5",
        "Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_SHARP_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Make a sharp <RELATIVE_DIRECTION>."),
    (
        "1",
        "Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>.",
    ),
    (
        "2",
        "Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>.",
    ),
    (
        "3",
        "Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
    ),
    ("4", "Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."),
    (
        "5",
        "Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_UTURN_PHRASES: &[(&str, &str)] = &[
    ("0", "Make a <RELATIVE_DIRECTION> U-turn."),
    (
        "1",
        "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>.",
    ),
    (
        "2",
        "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>.",
    ),
    (
        "3",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>.",
    ),
    (
        "4",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> onto <STREET_NAMES>.",
    ),
    (
        "5",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> to stay on <STREET_NAMES>.",
    ),
    (
        "6",
        "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>.",
    ),
    (
        "7",
        "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_UTURN_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Make a <RELATIVE_DIRECTION> U-turn."),
    (
        "1",
        "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>.",
    ),
    (
        "2",
        "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>.",
    ),
    (
        "3",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>.",
    ),
    (
        "4",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> onto <STREET_NAMES>.",
    ),
    (
        "5",
        "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> to stay on <STREET_NAMES>.",
    ),
    (
        "6",
        "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>.",
    ),
    (
        "7",
        "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_EXIT_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Take the exit on the <RELATIVE_DIRECTION>."),
    ("1", "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>."),
    (
        "2",
        "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
    ),
    (
        "3",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
    ),
    (
        "4",
        "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "5",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "6",
        "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "7",
        "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
    (
        "8",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
    ),
    (
        "10",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
    ),
    (
        "12",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    ),
    (
        "14",
        "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_EXIT_VISUAL_PHRASES: &[(&str, &str)] = &[("0", "Exit <EXIT_NUMBERS>")];

const K_EXPECTED_KEEP_PHRASES: &[(&str, &str)] = &[
    ("0", "Keep <RELATIVE_DIRECTION> at the fork."),
    ("1", "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>."),
    ("2", "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>."),
    (
        "3",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
    ),
    ("4", "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
    (
        "5",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
    ),
    (
        "6",
        "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
    (
        "7",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_KEEP_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Keep <RELATIVE_DIRECTION> at the fork."),
    ("1", "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>."),
    ("2", "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>."),
    (
        "3",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
    ),
    ("4", "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
    (
        "5",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
    ),
    (
        "6",
        "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
    (
        "7",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_KEEP_TO_STAY_ON_PHRASES: &[(&str, &str)] = &[
    ("0", "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    (
        "1",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
    ),
    (
        "2",
        "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
    (
        "3",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_KEEP_TO_STAY_ON_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."),
    (
        "1",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
    ),
    (
        "2",
        "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
    (
        "3",
        "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_MERGE_PHRASES: &[(&str, &str)] = &[
    ("0", "Merge."),
    ("1", "Merge <RELATIVE_DIRECTION>."),
    ("2", "Merge onto <STREET_NAMES>."),
    ("3", "Merge <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    ("4", "Merge toward <TOWARD_SIGN>."),
    ("5", "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_MERGE_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Merge."),
    ("1", "Merge <RELATIVE_DIRECTION>."),
    ("2", "Merge onto <STREET_NAMES>."),
    ("3", "Merge <RELATIVE_DIRECTION> onto <STREET_NAMES>."),
    ("4", "Merge toward <TOWARD_SIGN>."),
    ("5", "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."),
];

const K_EXPECTED_ENTER_ROUNDABOUT_PHRASES: &[(&str, &str)] = &[
    ("0", "Enter the roundabout."),
    (
        "1",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit.",
    ),
    (
        "2",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "3",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "4",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
    ),
    (
        "5",
        "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "6",
        "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "7",
        "Enter the roundabout and take the exit toward <TOWARD_SIGN>.",
    ),
    ("8", "Enter <STREET_NAMES>"),
    (
        "9",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit.",
    ),
    (
        "10",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "11",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "12",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
    ),
    (
        "13",
        "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "14",
        "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "15",
        "Enter <STREET_NAMES> and take the exit toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_ENTER_ROUNDABOUT_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Enter the roundabout."),
    (
        "1",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit.",
    ),
    (
        "2",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "3",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
    ),
    (
        "4",
        "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
    ),
    (
        "5",
        "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "6",
        "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
    ),
    (
        "7",
        "Enter the roundabout and take the exit toward <TOWARD_SIGN>.",
    ),
    ("8", "Enter <STREET_NAMES>"),
    (
        "9",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit.",
    ),
    (
        "10",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "11",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
    ),
    (
        "12",
        "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
    ),
    (
        "13",
        "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
    ),
    (
        "14",
        "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
    ),
    (
        "15",
        "Enter <STREET_NAMES> and take the exit toward <TOWARD_SIGN>.",
    ),
];

const K_EXPECTED_EXIT_ROUNDABOUT_PHRASES: &[(&str, &str)] = &[
    ("0", "Exit the roundabout."),
    ("1", "Exit the roundabout onto <STREET_NAMES>."),
    (
        "2",
        "Exit the roundabout onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
    ),
    ("3", "Exit the roundabout toward <TOWARD_SIGN>."),
];

const K_EXPECTED_EXIT_ROUNDABOUT_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Exit the roundabout."),
    ("1", "Exit the roundabout onto <STREET_NAMES>."),
    ("2", "Exit the roundabout onto <BEGIN_STREET_NAMES>."),
    ("3", "Exit the roundabout toward <TOWARD_SIGN>."),
];

const K_EXPECTED_ENTER_FERRY_PHRASES: &[(&str, &str)] = &[
    ("0", "Take the Ferry."),
    ("1", "Take the <STREET_NAMES>."),
    ("2", "Take the <STREET_NAMES> <FERRY_LABEL>."),
    ("3", "Take the ferry toward <TOWARD_SIGN>."),
];

const K_EXPECTED_ENTER_FERRY_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Take the Ferry."),
    ("1", "Take the <STREET_NAMES>."),
    ("2", "Take the <STREET_NAMES> <FERRY_LABEL>."),
    ("3", "Take the ferry toward <TOWARD_SIGN>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_START_PHRASES: &[(&str, &str)] = &[
    ("0", "Enter the station."),
    ("1", "Enter the <TRANSIT_STOP>."),
    ("2", "Enter the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_START_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Enter the station."),
    ("1", "Enter the <TRANSIT_STOP>."),
    ("2", "Enter the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_TRANSFER_PHRASES: &[(&str, &str)] = &[
    ("0", "Transfer at the station."),
    ("1", "Transfer at the <TRANSIT_STOP>."),
    ("2", "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_TRANSFER_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Transfer at the station."),
    ("1", "Transfer at the <TRANSIT_STOP>."),
    ("2", "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_DESTINATION_PHRASES: &[(&str, &str)] = &[
    ("0", "Exit the station."),
    ("1", "Exit the <TRANSIT_STOP>."),
    ("2", "Exit the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_TRANSIT_CONNECTION_DESTINATION_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Exit the station."),
    ("1", "Exit the <TRANSIT_STOP>."),
    ("2", "Exit the <TRANSIT_STOP> <STATION_LABEL>."),
];

const K_EXPECTED_DEPART_PHRASES: &[(&str, &str)] = &[
    ("0", "Depart: <TIME>."),
    ("1", "Depart: <TIME> from <TRANSIT_STOP>."),
];

const K_EXPECTED_DEPART_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Depart at <TIME>."),
    ("1", "Depart at <TIME> from <TRANSIT_STOP>."),
];

const K_EXPECTED_ARRIVE_PHRASES: &[(&str, &str)] = &[
    ("0", "Arrive: <TIME>."),
    ("1", "Arrive: <TIME> at <TRANSIT_STOP>."),
];

const K_EXPECTED_ARRIVE_VERBAL_PHRASES: &[(&str, &str)] = &[
    ("0", "Arrive at <TIME>."),
    ("1", "Arrive at <TIME> at <TRANSIT_STOP>."),
];

#[test]
fn narrative_dictionary_test_en_us_start() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate start phrases
    validate(&dictionary.start_subset.phrases, K_EXPECTED_START_PHRASES);

    // cardinal_directions
    let cardinal_directions = &dictionary.start_subset.cardinal_directions;
    validate(cardinal_directions, K_EXPECTED_CARDINAL_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.start_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_start_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate start phrases
    validate(
        &dictionary.start_verbal_subset.phrases,
        K_EXPECTED_START_VERBAL_PHRASES,
    );

    // cardinal_directions
    let cardinal_directions = &dictionary.start_verbal_subset.cardinal_directions;
    validate(cardinal_directions, K_EXPECTED_CARDINAL_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.start_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );

    // metric_lengths
    let metric_lengths = &dictionary.start_verbal_subset.metric_lengths;
    validate(metric_lengths, K_EXPECTED_METRIC_LENGTHS);

    // us_customary_lengths
    let us_customary_lengths = &dictionary.start_verbal_subset.us_customary_lengths;
    validate(us_customary_lengths, K_EXPECTED_US_CUSTOMARY_LENGTHS);
}

#[test]
fn narrative_dictionary_test_en_us_destination() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "You have arrived at your destination.",
    let phrase_0 = &dictionary.destination_subset.phrases["0"];
    validate(phrase_0, "You have arrived at your destination.");

    // "1": "You have arrived at <DESTINATION>.",
    let phrase_1 = &dictionary.destination_subset.phrases["1"];
    validate(phrase_1, "You have arrived at <DESTINATION>.");

    // "2": "Your destination is on the <RELATIVE_DIRECTION>.",
    let phrase_2 = &dictionary.destination_subset.phrases["2"];
    validate(phrase_2, "Your destination is on the <RELATIVE_DIRECTION>.");

    // "3": "<DESTINATION> is on the <RELATIVE_DIRECTION>."
    let phrase_3 = &dictionary.destination_subset.phrases["3"];
    validate(phrase_3, "<DESTINATION> is on the <RELATIVE_DIRECTION>.");

    // relative_directions
    let relative_directions = &dictionary.destination_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_destination_verbal_alert() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "You will arrive at your destination.",
    let phrase_0 = &dictionary.destination_verbal_alert_subset.phrases["0"];
    validate(phrase_0, "You will arrive at your destination.");

    // "1": "You will arrive at <DESTINATION>.",
    let phrase_1 = &dictionary.destination_verbal_alert_subset.phrases["1"];
    validate(phrase_1, "You will arrive at <DESTINATION>.");

    // "2": "Your destination will be on the <RELATIVE_DIRECTION>.",
    let phrase_2 = &dictionary.destination_verbal_alert_subset.phrases["2"];
    validate(
        phrase_2,
        "Your destination will be on the <RELATIVE_DIRECTION>.",
    );

    // "3": "<DESTINATION> will be on the <RELATIVE_DIRECTION>."
    let phrase_3 = &dictionary.destination_verbal_alert_subset.phrases["3"];
    validate(
        phrase_3,
        "<DESTINATION> will be on the <RELATIVE_DIRECTION>.",
    );

    // relative_directions
    let relative_directions = &dictionary
        .destination_verbal_alert_subset
        .relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_destination_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "You have arrived at your destination.",
    let phrase_0 = &dictionary.destination_verbal_subset.phrases["0"];
    validate(phrase_0, "You have arrived at your destination.");

    // "1": "You have arrived at <DESTINATION>.",
    let phrase_1 = &dictionary.destination_verbal_subset.phrases["1"];
    validate(phrase_1, "You have arrived at <DESTINATION>.");

    // "2": "Your destination is on the <RELATIVE_DIRECTION>.",
    let phrase_2 = &dictionary.destination_verbal_subset.phrases["2"];
    validate(phrase_2, "Your destination is on the <RELATIVE_DIRECTION>.");

    // "3": "<DESTINATION> is on the <RELATIVE_DIRECTION>."
    let phrase_3 = &dictionary.destination_verbal_subset.phrases["3"];
    validate(phrase_3, "<DESTINATION> is on the <RELATIVE_DIRECTION>.");

    // relative_directions
    let relative_directions = &dictionary.destination_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_becomes() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>.",
    let phrase_0 = &dictionary.becomes_subset.phrases["0"];
    validate(phrase_0, "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>.");
}

#[test]
fn narrative_dictionary_test_en_us_becomes_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>.",
    let phrase_0 = &dictionary.becomes_verbal_subset.phrases["0"];
    validate(phrase_0, "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>.");
}

#[test]
fn narrative_dictionary_test_en_us_continue() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate continue phrases
    validate(
        &dictionary.continue_subset.phrases,
        K_EXPECTED_CONTINUE_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.continue_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_continue_verbal_alert() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate continue_verbal_alert phrases
    validate(
        &dictionary.continue_verbal_alert_subset.phrases,
        K_EXPECTED_CONTINUE_VERBAL_ALERT_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary
        .continue_verbal_alert_subset
        .empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_continue_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate continue_verbal phrases
    validate(
        &dictionary.continue_verbal_subset.phrases,
        K_EXPECTED_CONTINUE_VERBAL_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.continue_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );

    // metric_lengths
    let metric_lengths = &dictionary.continue_verbal_subset.metric_lengths;
    validate(metric_lengths, K_EXPECTED_METRIC_LENGTHS);

    // us_customary_lengths
    let us_customary_lengths = &dictionary.continue_verbal_subset.us_customary_lengths;
    validate(us_customary_lengths, K_EXPECTED_US_CUSTOMARY_LENGTHS);
}

#[test]
fn narrative_dictionary_test_en_us_bear() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate bear phrases
    validate(&dictionary.bear_subset.phrases, K_EXPECTED_BEAR_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.bear_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.bear_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_bear_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate bear_verbal phrases
    validate(
        &dictionary.bear_verbal_subset.phrases,
        K_EXPECTED_BEAR_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.bear_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.bear_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_turn() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate turn phrases
    validate(&dictionary.turn_subset.phrases, K_EXPECTED_TURN_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.turn_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.turn_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_turn_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate turn_verbal phrases
    validate(
        &dictionary.turn_verbal_subset.phrases,
        K_EXPECTED_TURN_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.turn_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.turn_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_sharp() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate sharp phrases
    validate(&dictionary.sharp_subset.phrases, K_EXPECTED_SHARP_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.sharp_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.sharp_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_sharp_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate sharp_verbal phrases
    validate(
        &dictionary.sharp_verbal_subset.phrases,
        K_EXPECTED_SHARP_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.sharp_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.sharp_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_uturn() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate uturn phrases
    validate(&dictionary.uturn_subset.phrases, K_EXPECTED_UTURN_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.uturn_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.uturn_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_uturn_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate uturn_verbal phrases
    validate(
        &dictionary.uturn_verbal_subset.phrases,
        K_EXPECTED_UTURN_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.uturn_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.uturn_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_ramp_straight() {
    let dictionary = get_narrative_dictionary("en-US");

    //  "0": "Stay straight to take the ramp.",
    let phrase_0 = &dictionary.ramp_straight_subset.phrases["0"];
    validate(phrase_0, "Stay straight to take the ramp.");

    //  "1": "Stay straight to take the <BRANCH_SIGN> ramp.",
    let phrase_1 = &dictionary.ramp_straight_subset.phrases["1"];
    validate(phrase_1, "Stay straight to take the <BRANCH_SIGN> ramp.");

    //  "2": "Stay straight to take the ramp toward <TOWARD_SIGN>.",
    let phrase_2 = &dictionary.ramp_straight_subset.phrases["2"];
    validate(
        phrase_2,
        "Stay straight to take the ramp toward <TOWARD_SIGN>.",
    );

    //  "3": "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    let phrase_3 = &dictionary.ramp_straight_subset.phrases["3"];
    validate(
        phrase_3,
        "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    //  "4": "Stay straight to take the <NAME_SIGN> ramp."
    let phrase_4 = &dictionary.ramp_straight_subset.phrases["4"];
    validate(phrase_4, "Stay straight to take the <NAME_SIGN> ramp.");
}

#[test]
fn narrative_dictionary_test_en_us_ramp_straight_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    //  "0": "Stay straight to take the ramp.",
    let phrase_0 = &dictionary.ramp_straight_verbal_subset.phrases["0"];
    validate(phrase_0, "Stay straight to take the ramp.");

    //  "1": "Stay straight to take the <BRANCH_SIGN> ramp.",
    let phrase_1 = &dictionary.ramp_straight_verbal_subset.phrases["1"];
    validate(phrase_1, "Stay straight to take the <BRANCH_SIGN> ramp.");

    //  "2": "Stay straight to take the ramp toward <TOWARD_SIGN>.",
    let phrase_2 = &dictionary.ramp_straight_verbal_subset.phrases["2"];
    validate(
        phrase_2,
        "Stay straight to take the ramp toward <TOWARD_SIGN>.",
    );

    //  "3": "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    let phrase_3 = &dictionary.ramp_straight_verbal_subset.phrases["3"];
    validate(
        phrase_3,
        "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    //  "4": "Stay straight to take the <NAME_SIGN> ramp."
    let phrase_4 = &dictionary.ramp_straight_verbal_subset.phrases["4"];
    validate(phrase_4, "Stay straight to take the <NAME_SIGN> ramp.");
}

#[test]
fn narrative_dictionary_test_en_us_ramp() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
    let phrase_0 = &dictionary.ramp_subset.phrases["0"];
    validate(phrase_0, "Take the ramp on the <RELATIVE_DIRECTION>.");

    // "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    let phrase_1 = &dictionary.ramp_subset.phrases["1"];
    validate(
        phrase_1,
        "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    );

    // "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    let phrase_2 = &dictionary.ramp_subset.phrases["2"];
    validate(
        phrase_2,
        "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    );

    // "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    let phrase_3 = &dictionary.ramp_subset.phrases["3"];
    validate(
        phrase_3,
        "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    );

    // "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    let phrase_4 = &dictionary.ramp_subset.phrases["4"];
    validate(
        phrase_4,
        "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    );

    // "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
    let phrase_5 = &dictionary.ramp_subset.phrases["5"];
    validate(phrase_5, "Turn <RELATIVE_DIRECTION> to take the ramp.");

    // "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
    let phrase_6 = &dictionary.ramp_subset.phrases["6"];
    validate(
        phrase_6,
        "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
    );

    // "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
    let phrase_7 = &dictionary.ramp_subset.phrases["7"];
    validate(
        phrase_7,
        "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
    );

    // "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    let phrase_8 = &dictionary.ramp_subset.phrases["8"];
    validate(
        phrase_8,
        "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    // "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
    let phrase_9 = &dictionary.ramp_subset.phrases["9"];
    validate(
        phrase_9,
        "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp.",
    );

    // "10": "Take the ramp."
    let phrase_10 = &dictionary.ramp_subset.phrases["10"];
    validate(phrase_10, "Take the ramp.");

    // "11": "Take the <BRANCH_SIGN> ramp."
    let phrase_11 = &dictionary.ramp_subset.phrases["11"];
    validate(phrase_11, "Take the <BRANCH_SIGN> ramp.");

    // "12": "Take the ramp toward <TOWARD_SIGN>."
    let phrase_12 = &dictionary.ramp_subset.phrases["12"];
    validate(phrase_12, "Take the ramp toward <TOWARD_SIGN>.");

    // "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>."
    let phrase_13 = &dictionary.ramp_subset.phrases["13"];
    validate(
        phrase_13,
        "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    // "14": "Take the <NAME_SIGN> ramp."
    let phrase_14 = &dictionary.ramp_subset.phrases["14"];
    validate(phrase_14, "Take the <NAME_SIGN> ramp.");

    // relative_directions
    let relative_directions = &dictionary.ramp_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_ramp_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
    let phrase_0 = &dictionary.ramp_verbal_subset.phrases["0"];
    validate(phrase_0, "Take the ramp on the <RELATIVE_DIRECTION>.");

    // "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    let phrase_1 = &dictionary.ramp_verbal_subset.phrases["1"];
    validate(
        phrase_1,
        "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    );

    // "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    let phrase_2 = &dictionary.ramp_verbal_subset.phrases["2"];
    validate(
        phrase_2,
        "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    );

    // "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    let phrase_3 = &dictionary.ramp_verbal_subset.phrases["3"];
    validate(
        phrase_3,
        "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
    );

    // "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    let phrase_4 = &dictionary.ramp_verbal_subset.phrases["4"];
    validate(
        phrase_4,
        "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
    );

    // "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
    let phrase_5 = &dictionary.ramp_verbal_subset.phrases["5"];
    validate(phrase_5, "Turn <RELATIVE_DIRECTION> to take the ramp.");

    // "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
    let phrase_6 = &dictionary.ramp_verbal_subset.phrases["6"];
    validate(
        phrase_6,
        "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
    );

    // "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
    let phrase_7 = &dictionary.ramp_verbal_subset.phrases["7"];
    validate(
        phrase_7,
        "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
    );

    // "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    let phrase_8 = &dictionary.ramp_verbal_subset.phrases["8"];
    validate(
        phrase_8,
        "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    // "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
    let phrase_9 = &dictionary.ramp_verbal_subset.phrases["9"];
    validate(
        phrase_9,
        "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp.",
    );

    // "10": "Take the ramp."
    let phrase_10 = &dictionary.ramp_verbal_subset.phrases["10"];
    validate(phrase_10, "Take the ramp.");

    // "11": "Take the <BRANCH_SIGN> ramp."
    let phrase_11 = &dictionary.ramp_verbal_subset.phrases["11"];
    validate(phrase_11, "Take the <BRANCH_SIGN> ramp.");

    // "12": "Take the ramp toward <TOWARD_SIGN>."
    let phrase_12 = &dictionary.ramp_verbal_subset.phrases["12"];
    validate(phrase_12, "Take the ramp toward <TOWARD_SIGN>.");

    // "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>."
    let phrase_13 = &dictionary.ramp_verbal_subset.phrases["13"];
    validate(
        phrase_13,
        "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
    );

    // "14": "Take the <NAME_SIGN> ramp."
    let phrase_14 = &dictionary.ramp_verbal_subset.phrases["14"];
    validate(phrase_14, "Take the <NAME_SIGN> ramp.");

    // relative_directions
    let relative_directions = &dictionary.ramp_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_exit() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate exit phrases
    validate(&dictionary.exit_subset.phrases, K_EXPECTED_EXIT_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.exit_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_exit_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate exit_verbal phrases
    validate(
        &dictionary.exit_verbal_subset.phrases,
        K_EXPECTED_EXIT_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.exit_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_TWO_DIRECTIONS);
}

#[test]
fn narrative_dictionary_test_en_us_exit_visual() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate exit_visual phrases
    validate(
        &dictionary.exit_visual_subset.phrases,
        K_EXPECTED_EXIT_VISUAL_PHRASES,
    );
}

#[test]
fn narrative_dictionary_test_en_us_keep() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate keep phrases
    validate(&dictionary.keep_subset.phrases, K_EXPECTED_KEEP_PHRASES);

    // relative_directions
    let relative_directions = &dictionary.keep_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_THREE_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.keep_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_keep_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate keep_verbal phrases
    validate(
        &dictionary.keep_verbal_subset.phrases,
        K_EXPECTED_KEEP_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.keep_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_THREE_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.keep_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_keep_to_stay_on() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate keep_to_stay_on phrases
    validate(
        &dictionary.keep_to_stay_on_subset.phrases,
        K_EXPECTED_KEEP_TO_STAY_ON_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.keep_to_stay_on_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_THREE_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.keep_to_stay_on_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_keep_to_stay_on_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate keep_to_stay_on_verbal phrases
    validate(
        &dictionary.keep_to_stay_on_verbal_subset.phrases,
        K_EXPECTED_KEEP_TO_STAY_ON_VERBAL_PHRASES,
    );

    // relative_directions
    let relative_directions = &dictionary.keep_to_stay_on_verbal_subset.relative_directions;
    validate(relative_directions, K_EXPECTED_RELATIVE_THREE_DIRECTIONS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary
        .keep_to_stay_on_verbal_subset
        .empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_merge() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate merge phrases
    validate(&dictionary.merge_subset.phrases, K_EXPECTED_MERGE_PHRASES);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.merge_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_merge_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate merge_verbal phrases
    validate(
        &dictionary.merge_verbal_subset.phrases,
        K_EXPECTED_MERGE_VERBAL_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.merge_verbal_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_enter_roundabout() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate enter_roundabout phrases
    validate(
        &dictionary.enter_roundabout_subset.phrases,
        K_EXPECTED_ENTER_ROUNDABOUT_PHRASES,
    );

    // ordinal_values: "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th"
    let ordinal_values = &dictionary.enter_roundabout_subset.ordinal_values;
    validate(ordinal_values, K_EXPECTED_ORDINAL_VALUES);
}

#[test]
fn narrative_dictionary_test_en_us_enter_roundabout_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate enter_roundabout_verbal phrases
    validate(
        &dictionary.enter_roundabout_verbal_subset.phrases,
        K_EXPECTED_ENTER_ROUNDABOUT_VERBAL_PHRASES,
    );

    // ordinal_values: "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th"
    let ordinal_values = &dictionary.enter_roundabout_verbal_subset.ordinal_values;
    validate(ordinal_values, K_EXPECTED_ORDINAL_VALUES);
}

#[test]
fn narrative_dictionary_test_en_us_exit_roundabout() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate exit_roundabout phrases
    validate(
        &dictionary.exit_roundabout_subset.phrases,
        K_EXPECTED_EXIT_ROUNDABOUT_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.exit_roundabout_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_exit_roundabout_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate exit_roundabout_verbal phrases
    validate(
        &dictionary.exit_roundabout_verbal_subset.phrases,
        K_EXPECTED_EXIT_ROUNDABOUT_VERBAL_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary
        .exit_roundabout_verbal_subset
        .empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_enter_ferry() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate enter_ferry phrases
    validate(
        &dictionary.enter_ferry_subset.phrases,
        K_EXPECTED_ENTER_FERRY_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary.enter_ferry_subset.empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );

    // Ferry label
    validate(
        &dictionary.enter_ferry_subset.ferry_label,
        K_EXPECTED_FERRY_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_enter_ferry_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate enter_ferry_verbal phrases
    validate(
        &dictionary.enter_ferry_verbal_subset.phrases,
        K_EXPECTED_ENTER_FERRY_VERBAL_PHRASES,
    );

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary
        .enter_ferry_verbal_subset
        .empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );

    // Ferry label
    validate(
        &dictionary.enter_ferry_verbal_subset.ferry_label,
        K_EXPECTED_FERRY_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_start() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_connection_start phrases
    validate(
        &dictionary.transit_connection_start_subset.phrases,
        K_EXPECTED_TRANSIT_CONNECTION_START_PHRASES,
    );

    // Station label
    validate(
        &dictionary.transit_connection_start_subset.station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_start_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_connection_start_verbal phrases
    validate(
        &dictionary.transit_connection_start_verbal_subset.phrases,
        K_EXPECTED_TRANSIT_CONNECTION_START_VERBAL_PHRASES,
    );

    // Station label
    validate(
        &dictionary
            .transit_connection_start_verbal_subset
            .station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_transfer() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_connection_start phrases
    validate(
        &dictionary.transit_connection_transfer_subset.phrases,
        K_EXPECTED_TRANSIT_CONNECTION_TRANSFER_PHRASES,
    );

    // Station label
    validate(
        &dictionary.transit_connection_transfer_subset.station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_transfer_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_connection_start_verbal phrases
    validate(
        &dictionary.transit_connection_transfer_verbal_subset.phrases,
        K_EXPECTED_TRANSIT_CONNECTION_TRANSFER_VERBAL_PHRASES,
    );

    // Station label
    validate(
        &dictionary
            .transit_connection_transfer_verbal_subset
            .station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_destination() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_destination_start phrases
    validate(
        &dictionary.transit_connection_destination_subset.phrases,
        K_EXPECTED_TRANSIT_CONNECTION_DESTINATION_PHRASES,
    );

    // Station label
    validate(
        &dictionary
            .transit_connection_destination_subset
            .station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_connection_destination_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate transit_destination_start_verbal phrases
    validate(
        &dictionary
            .transit_connection_destination_verbal_subset
            .phrases,
        K_EXPECTED_TRANSIT_CONNECTION_DESTINATION_VERBAL_PHRASES,
    );

    // Station label
    validate(
        &dictionary
            .transit_connection_destination_verbal_subset
            .station_label,
        K_EXPECTED_STATION_LABEL,
    );
}

#[test]
fn narrative_dictionary_test_en_us_depart() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate depart phrases
    validate(&dictionary.depart_subset.phrases, K_EXPECTED_DEPART_PHRASES);
}

#[test]
fn narrative_dictionary_test_en_us_depart_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate depart_verbal phrases
    validate(
        &dictionary.depart_verbal_subset.phrases,
        K_EXPECTED_DEPART_VERBAL_PHRASES,
    );
}

#[test]
fn narrative_dictionary_test_en_us_arrive() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate arrive phrases
    validate(&dictionary.arrive_subset.phrases, K_EXPECTED_ARRIVE_PHRASES);
}

#[test]
fn narrative_dictionary_test_en_us_arrive_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // Validate arrive_verbal phrases
    validate(
        &dictionary.arrive_verbal_subset.phrases,
        K_EXPECTED_ARRIVE_VERBAL_PHRASES,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_subset.phrases["0"];
    validate(
        phrase_0,
        "Take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    let phrase_1 = &dictionary.transit_subset.phrases["1"];
    validate(
        phrase_1,
        "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );

    // transit_stop_count_labels
    let transit_stop_count_labels = &dictionary.transit_subset.transit_stop_count_labels;
    validate(
        transit_stop_count_labels,
        K_EXPECTED_TRANSIT_STOP_COUNT_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_verbal_subset.phrases["0"];
    validate(phrase_0, "Take the <TRANSIT_NAME>.");

    let phrase_1 = &dictionary.transit_verbal_subset.phrases["1"];
    validate(
        phrase_1,
        "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>.",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_remain_on() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_remain_on_subset.phrases["0"];
    validate(
        phrase_0,
        "Remain on the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    let phrase_1 = &dictionary.transit_remain_on_subset.phrases["1"];
    validate(
        phrase_1,
        "Remain on the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );

    // transit_stop_count_labels
    let transit_stop_count_labels = &dictionary
        .transit_remain_on_subset
        .transit_stop_count_labels;
    validate(
        transit_stop_count_labels,
        K_EXPECTED_TRANSIT_STOP_COUNT_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_remain_on_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_remain_on_verbal_subset.phrases["0"];
    validate(phrase_0, "Remain on the <TRANSIT_NAME>.");

    let phrase_1 = &dictionary.transit_remain_on_verbal_subset.phrases["1"];
    validate(
        phrase_1,
        "Remain on the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>.",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_transfer() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_transfer_subset.phrases["0"];
    validate(
        phrase_0,
        "Transfer to take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    let phrase_1 = &dictionary.transit_transfer_subset.phrases["1"];
    validate(
        phrase_1,
        "Transfer to take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );

    // transit_stop_count_labels
    let transit_stop_count_labels = &dictionary.transit_transfer_subset.transit_stop_count_labels;
    validate(
        transit_stop_count_labels,
        K_EXPECTED_TRANSIT_STOP_COUNT_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_transit_transfer_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    let phrase_0 = &dictionary.transit_transfer_verbal_subset.phrases["0"];
    validate(phrase_0, "Transfer to take the <TRANSIT_NAME>.");

    let phrase_1 = &dictionary.transit_transfer_verbal_subset.phrases["1"];
    validate(
        phrase_1,
        "Transfer to take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>.",
    );

    // empty_transit_name_labels
    let empty_transit_name_labels = &dictionary.transit_subset.empty_transit_name_labels;
    validate(
        empty_transit_name_labels,
        K_EXPECTED_EMPTY_TRANSIT_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_post_transition_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "Continue for <LENGTH>.",
    let phrase_0 = &dictionary.post_transition_verbal_subset.phrases["0"];
    validate(phrase_0, "Continue for <LENGTH>.");

    // "1": "Continue on <STREET_NAMES> for <LENGTH>."
    let phrase_1 = &dictionary.post_transition_verbal_subset.phrases["1"];
    validate(phrase_1, "Continue on <STREET_NAMES> for <LENGTH>.");

    // metric_lengths
    let metric_lengths = &dictionary.post_transition_verbal_subset.metric_lengths;
    validate(metric_lengths, K_EXPECTED_METRIC_LENGTHS);

    // us_customary_lengths
    let us_customary_lengths = &dictionary
        .post_transition_verbal_subset
        .us_customary_lengths;
    validate(us_customary_lengths, K_EXPECTED_US_CUSTOMARY_LENGTHS);

    // empty_street_name_labels "walkway", "cycleway", "mountain bike trail"
    let empty_street_name_labels = &dictionary
        .post_transition_verbal_subset
        .empty_street_name_labels;
    validate(
        empty_street_name_labels,
        K_EXPECTED_EMPTY_STREET_NAME_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_post_transition_transit_verbal() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "Continue for <LENGTH>.",
    let phrase_0 = &dictionary.post_transition_transit_verbal_subset.phrases["0"];
    validate(
        phrase_0,
        "Travel <TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>.",
    );

    // transit_stop_count_labels
    let transit_stop_count_labels = &dictionary
        .post_transition_transit_verbal_subset
        .transit_stop_count_labels;
    validate(
        transit_stop_count_labels,
        K_EXPECTED_TRANSIT_STOP_COUNT_LABELS,
    );
}

#[test]
fn narrative_dictionary_test_en_us_verbal_multi_cue() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "<CURRENT_VERBAL_CUE> Then <NEXT_VERBAL_CUE>"
    let phrase_0 = &dictionary.verbal_multi_cue_subset.phrases["0"];
    validate(phrase_0, "<CURRENT_VERBAL_CUE> Then <NEXT_VERBAL_CUE>");

    // "1": "<CURRENT_VERBAL_CUE> Then, in <LENGTH>, <NEXT_VERBAL_CUE>"
    let phrase_1 = &dictionary.verbal_multi_cue_subset.phrases["1"];
    validate(
        phrase_1,
        "<CURRENT_VERBAL_CUE> Then, in <LENGTH>, <NEXT_VERBAL_CUE>",
    );

    // metric_lengths
    let metric_lengths = &dictionary.verbal_multi_cue_subset.metric_lengths;
    validate(metric_lengths, K_EXPECTED_METRIC_LENGTHS);

    // us_customary_lengths
    let us_customary_lengths = &dictionary.verbal_multi_cue_subset.us_customary_lengths;
    validate(us_customary_lengths, K_EXPECTED_US_CUSTOMARY_LENGTHS);
}

#[test]
fn narrative_dictionary_test_en_us_approach_verbal_alert() {
    let dictionary = get_narrative_dictionary("en-US");

    // "0": "In <LENGTH>, <CURRENT_VERBAL_CUE>"
    let phrase_0 = &dictionary.approach_verbal_alert_subset.phrases["0"];
    validate(phrase_0, "In <LENGTH>, <CURRENT_VERBAL_CUE>");

    // metric_lengths
    let metric_lengths = &dictionary.approach_verbal_alert_subset.metric_lengths;
    validate(metric_lengths, K_EXPECTED_METRIC_LENGTHS);

    // us_customary_lengths
    let us_customary_lengths = &dictionary.approach_verbal_alert_subset.us_customary_lengths;
    validate(us_customary_lengths, K_EXPECTED_US_CUSTOMARY_LENGTHS);
}
