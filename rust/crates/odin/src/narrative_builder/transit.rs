//! Roundabout, ferry, transit, post-transition, succinct and indoor instructions.

use std::collections::HashMap;

use proto::TravelMode;
use proto::directions_leg::maneuver::Type as ManeuverType;

use super::{
    K_ROUNDABOUT_EXIT_COUNT_LOWER_BOUND, K_ROUNDABOUT_EXIT_COUNT_UPPER_BOUND, NarrativeBuilder, at,
    phrase, replace_all, throw,
};
use crate::maneuver::Maneuver;
use crate::narrative_dictionary::{
    K_BEGIN_STREET_NAMES_TAG, K_CARDINAL_DIRECTION_TAG, K_FERRY_LABEL_TAG, K_JUNCTION_NAME_TAG,
    K_LENGTH_TAG, K_LEVEL_TAG, K_ORDINAL_VALUE_TAG, K_RELATIVE_DIRECTION_TAG,
    K_ROUNDABOUT_EXIT_BEGIN_STREET_NAMES_TAG, K_ROUNDABOUT_EXIT_STREET_NAMES_TAG,
    K_STATION_LABEL_TAG, K_STREET_NAMES_TAG, K_TIME_TAG, K_TOWARD_SIGN_TAG,
    K_TRANSIT_HEAD_SIGN_TAG, K_TRANSIT_NAME_TAG, K_TRANSIT_PLATFORM_COUNT_LABEL_TAG,
    K_TRANSIT_PLATFORM_COUNT_TAG, K_TRANSIT_PLATFORM_TAG, TransitConnectionSubset,
    TransitStopSubset, TransitSubset, TurnSubset,
};
use crate::util::get_localized_time;

fn in_roundabout_exit_count_bounds(maneuver: &Maneuver) -> bool {
    (maneuver.roundabout_exit_count() >= K_ROUNDABOUT_EXIT_COUNT_LOWER_BOUND)
        && (maneuver.roundabout_exit_count() <= K_ROUNDABOUT_EXIT_COUNT_UPPER_BOUND)
}

impl NarrativeBuilder<'_> {
    pub fn form_enter_roundabout_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Enter the roundabout.",
        // "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit.",
        // "2": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "3": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "4": "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
        // "5": "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "6": "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.
        // Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "7": "Enter the roundabout and take the exit toward <TOWARD_SIGN>.",
        // "8": "Enter <STREET_NAMES>",
        // "9": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit.",
        // "10": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "11": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>. Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "12": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
        // "13": "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "14": "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.
        // Continue on <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "15": "Enter <STREET_NAMES> and take the exit toward <TOWARD_SIGN>.";
        let d = self.dictionary;

        // Assign the street names
        let street_names =
            self.form_street_names(maneuver, maneuver.street_names(), None, false, 0, "/", None);

        // Roundabout exit maneuvers are always created (C++ `option_roundabout_exits` is fixed to
        // true), so only the roundabout exit street names are assigned.
        let roundabout_exit_street_names =
            if maneuver.roundabout_exit_begin_street_names().is_empty() {
                // Use the street names
                self.form_street_names(
                    maneuver,
                    maneuver.roundabout_exit_street_names(),
                    None,
                    false,
                    0,
                    "/",
                    None,
                )
            } else {
                // Use the begin street names
                self.form_street_names(
                    maneuver,
                    maneuver.roundabout_exit_begin_street_names(),
                    None,
                    false,
                    0,
                    "/",
                    None,
                )
            };
        let roundabout_exit_begin_street_names = String::new();

        // Determine which phrase to use - start with unnamed roundabout base phrase
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        // Determine between unnamed roundabout vs named roundabout
        if !street_names.is_empty() {
            // Assign named roundabout base phrase
            phrase_id = 8;
        }

        // Determine if we are using an ordinal value
        let mut ordinal_value = String::new();
        if in_roundabout_exit_count_bounds(maneuver) {
            // Increment for ordinal phrase
            phrase_id += 1;
            // Set ordinal_value
            ordinal_value = at(
                &d.enter_roundabout_subset.ordinal_values,
                (maneuver.roundabout_exit_count() - 1) as usize,
            );
        } else if !roundabout_exit_street_names.is_empty()
            || !roundabout_exit_begin_street_names.is_empty()
            || maneuver.roundabout_exit_signs().has_guide()
        {
            // Skip to the non-ordinal phrase with additional info
            phrase_id += 4;
        }

        if maneuver.roundabout_exit_signs().has_guide() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id += 3;
            // Assign guide sign
            guide_sign = maneuver.roundabout_exit_signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else {
            if !roundabout_exit_street_names.is_empty() {
                // Increment for roundabout exit street name phrase
                phrase_id += 1;
            }
            if !roundabout_exit_begin_street_names.is_empty() {
                // Increment for roundabout exit begin street name phrase
                phrase_id += 1;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.enter_roundabout_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_ORDINAL_VALUE_TAG, &ordinal_value);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);
        replace_all(
            &mut instruction,
            K_ROUNDABOUT_EXIT_STREET_NAMES_TAG,
            &roundabout_exit_street_names,
        );
        replace_all(
            &mut instruction,
            K_ROUNDABOUT_EXIT_BEGIN_STREET_NAMES_TAG,
            &roundabout_exit_begin_street_names,
        );

        self.finish(instruction)
    }

    pub fn form_verbal_alert_enter_roundabout_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        self.form_verbal_enter_roundabout_instruction(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        )
    }

    pub fn form_verbal_enter_roundabout_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Enter the roundabout.",
        // "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit.",
        // "2": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "3": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
        // "4": "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
        // "5": "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "6": "Enter the roundabout and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
        // "7": "Enter the roundabout and take the exit toward <TOWARD_SIGN>.",
        // "8": "Enter <STREET_NAMES>",
        // "9": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit.",
        // "10": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "11": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto
        // <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
        // "12": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
        // "13": "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_STREET_NAMES>.",
        // "14": "Enter <STREET_NAMES> and take the exit onto <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>.",
        // "15": "Enter <STREET_NAMES> and take the exit toward <TOWARD_SIGN>.";
        let d = self.dictionary;
        let labels = Some(
            d.enter_roundabout_verbal_subset
                .empty_street_name_labels
                .as_slice(),
        );

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            labels,
            false,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Empty street names are only enhanced when enter/exit are combined, which never happens
        // while roundabout exit maneuvers are always created.
        let enhance_empty_street_names = false;

        // Assign the roundabout exit street names
        let roundabout_exit_street_names = self.form_street_names(
            maneuver,
            maneuver.roundabout_exit_street_names(),
            labels,
            enhance_empty_street_names,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Assign the roundabout exit begin street names
        let roundabout_exit_begin_street_names = self.form_street_names(
            maneuver,
            maneuver.roundabout_exit_begin_street_names(),
            labels,
            false,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Determine which phrase to use - start with unnamed roundabout base phrase
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        // Determine between unnamed roundabout vs named roundabout
        if !street_names.is_empty() {
            // Assign named roundabout base phrase
            phrase_id = 8;
        }

        // Determine if we are using an ordinal value
        let mut ordinal_value = String::new();
        if in_roundabout_exit_count_bounds(maneuver) {
            // Increment for ordinal phrase
            phrase_id += 1;
            // Set ordinal_value
            ordinal_value = at(
                &d.enter_roundabout_verbal_subset.ordinal_values,
                (maneuver.roundabout_exit_count() - 1) as usize,
            );
        } else if !roundabout_exit_street_names.is_empty()
            || !roundabout_exit_begin_street_names.is_empty()
            || maneuver.roundabout_exit_signs().has_guide()
        {
            // Skip to the non-ordinal phrase with additional info
            phrase_id += 4;
        }

        if maneuver.roundabout_exit_signs().has_guide() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id += 3;
            // Assign guide sign
            guide_sign = maneuver.roundabout_exit_signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else {
            if !roundabout_exit_street_names.is_empty() {
                // Increment for roundabout exit street name phrase
                phrase_id += 1;
            }
            if !roundabout_exit_begin_street_names.is_empty() {
                // Increment for roundabout exit begin street name phrase
                phrase_id += 1;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.enter_roundabout_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_ORDINAL_VALUE_TAG, &ordinal_value);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);
        replace_all(
            &mut instruction,
            K_ROUNDABOUT_EXIT_STREET_NAMES_TAG,
            &roundabout_exit_street_names,
        );
        replace_all(
            &mut instruction,
            K_ROUNDABOUT_EXIT_BEGIN_STREET_NAMES_TAG,
            &roundabout_exit_begin_street_names,
        );

        self.finish(instruction)
    }

    pub fn form_exit_roundabout_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Exit the roundabout.",
        // "1": "Exit the roundabout onto <STREET_NAMES>.",
        // "2": "Exit the roundabout onto <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
        // "3": "Exit the roundabout toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let labels = Some(d.exit_roundabout_subset.empty_street_name_labels.as_slice());

        // Assign the street names
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            labels,
            true,
            0,
            "/",
            None,
        );

        // Assign the begin street names
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            labels,
            false,
            0,
            "/",
            None,
        );

        // Update street names for maneuvers that contain obvious maneuvers
        self.update_obvious_maneuver_street_names(
            maneuver,
            &mut begin_street_names,
            &mut street_names,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else {
            if !street_names.is_empty() {
                // Increment for street name phrase
                phrase_id += 1;
            }
            if !begin_street_names.is_empty() {
                // Increment for begin street name phrase
                phrase_id += 1;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.exit_roundabout_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_exit_roundabout_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Exit the roundabout.",
        // "1": "Exit the roundabout onto <STREET_NAMES>.",
        // "2": "Exit the roundabout onto <BEGIN_STREET_NAMES>.",
        // "3": "Exit the roundabout toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let labels = Some(
            d.exit_roundabout_verbal_subset
                .empty_street_name_labels
                .as_slice(),
        );

        // Assign the street names
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            labels,
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Assign the begin street names
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            labels,
            false,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Update street names for maneuvers that contain obvious maneuvers
        self.update_obvious_maneuver_street_names(
            maneuver,
            &mut begin_street_names,
            &mut street_names,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else {
            if !street_names.is_empty() {
                // Increment for street name phrase
                phrase_id += 1;
            }
            if !begin_street_names.is_empty() {
                // Increment for begin street name phrase
                phrase_id += 1;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.exit_roundabout_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_enter_ferry_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Take the Ferry."
        // "1": "Take the <STREET_NAMES>."
        // "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
        // "3": "Take the ferry toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.enter_ferry_subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        let ferry_label = d.enter_ferry_subset.ferry_label.clone();

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if !street_names.is_empty() {
            phrase_id = 1;
            if !self.has_label(&street_names, &ferry_label) {
                phrase_id = 2;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.enter_ferry_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_FERRY_LABEL_TAG, &ferry_label);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_enter_ferry_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the Ferry."
        // "1": "Take the <STREET_NAMES>."
        // "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
        // "3": "Take the ferry toward <TOWARD_SIGN>."
        self.form_verbal_enter_ferry_instruction(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        )
    }

    pub fn form_verbal_enter_ferry_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the Ferry."
        // "1": "Take the <STREET_NAMES>."
        // "2": "Take the <STREET_NAMES> <FERRY_LABEL>."
        // "3": "Take the ferry toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.enter_ferry_verbal_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        let ferry_label = d.enter_ferry_verbal_subset.ferry_label.clone();

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if !street_names.is_empty() {
            phrase_id = 1;
            if !self.has_label(&street_names, &ferry_label) {
                phrase_id = 2;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.enter_ferry_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_FERRY_LABEL_TAG, &ferry_label);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    fn form_transit_connection(
        &mut self,
        maneuver: &Maneuver,
        subset: &TransitConnectionSubset,
    ) -> String {
        // Assign transit stop
        let transit_stop = maneuver.transit_connection_platform_info().name.clone();

        // Assign station label
        let station_label = subset.station_label.clone();

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if !transit_stop.is_empty() {
            phrase_id = 1;
            if !self.has_label(&transit_stop, &station_label) {
                phrase_id = 2;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_TRANSIT_PLATFORM_TAG, &transit_stop);
        replace_all(&mut instruction, K_STATION_LABEL_TAG, &station_label);

        self.finish(instruction)
    }

    pub fn form_transit_connection_start_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Enter the station.",
        // "1": "Enter the <TRANSIT_STOP>.",
        // "2": "Enter the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_start_subset;
        self.form_transit_connection(maneuver, subset)
    }

    pub fn form_verbal_transit_connection_start_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Enter the station.",
        // "1": "Enter the <TRANSIT_STOP>.",
        // "2": "Enter the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_start_verbal_subset;
        self.form_transit_connection(maneuver, subset)
    }

    pub fn form_transit_connection_transfer_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Transfer at the station.",
        // "1": "Transfer at the <TRANSIT_STOP>.",
        // "2": "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_transfer_subset;
        self.form_transit_connection(maneuver, subset)
    }

    pub fn form_verbal_transit_connection_transfer_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Transfer at the station.",
        // "1": "Transfer at the <TRANSIT_STOP>.",
        // "2": "Transfer at the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_transfer_verbal_subset;
        self.form_transit_connection(maneuver, subset)
    }

    pub fn form_transit_connection_destination_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Exit the station.",
        // "1": "Exit the <TRANSIT_STOP>.",
        // "2": "Exit the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_destination_subset;
        self.form_transit_connection(maneuver, subset)
    }

    pub fn form_verbal_transit_connection_destination_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Exit the station.",
        // "1": "Exit the <TRANSIT_STOP>.",
        // "2": "Exit the <TRANSIT_STOP> <STATION_LABEL>."
        let subset = &self.dictionary.transit_connection_destination_verbal_subset;
        self.form_transit_connection(maneuver, subset)
    }

    /// Depart/arrive phrases: the first (depart) or last (arrive) stop name and its time.
    fn form_transit_time(
        &mut self,
        maneuver: &Maneuver,
        phrases: &HashMap<String, String>,
        arrive: bool,
    ) -> String {
        let stops = maneuver.get_transit_stops();
        let stop = if arrive { stops.back() } else { stops.front() };
        let transit_stop_name = stop.map(|s| s.name.clone()).unwrap_or_default();

        let mut phrase_id: u8 = 0;
        if !transit_stop_name.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(phrases, phrase_id);

        // Replace phrase tags with values
        let time = if arrive {
            maneuver.get_transit_arrival_time()
        } else {
            maneuver.get_transit_departure_time()
        };
        replace_all(&mut instruction, K_TRANSIT_PLATFORM_TAG, &transit_stop_name);
        replace_all(
            &mut instruction,
            K_TIME_TAG,
            &get_localized_time(&time, self.dictionary.get_locale()),
        );

        self.finish(instruction)
    }

    pub fn form_depart_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Depart: <TIME>",
        // "1": "Depart: <TIME> from <TRANSIT_STOP>"
        let phrases = &self.dictionary.depart_subset.phrases;
        self.form_transit_time(maneuver, phrases, false)
    }

    pub fn form_verbal_depart_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Depart at <TIME>",
        // "1": "Depart at <TIME> from <TRANSIT_STOP>"
        let phrases = &self.dictionary.depart_verbal_subset.phrases;
        self.form_transit_time(maneuver, phrases, false)
    }

    pub fn form_arrive_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Arrive: <TIME>",
        // "1": "Arrive: <TIME> at <TRANSIT_STOP>"
        let phrases = &self.dictionary.arrive_subset.phrases;
        self.form_transit_time(maneuver, phrases, true)
    }

    pub fn form_verbal_arrive_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Arrive at <TIME>",
        // "1": "Arrive at <TIME> at <TRANSIT_STOP>"
        let phrases = &self.dictionary.arrive_verbal_subset.phrases;
        self.form_transit_time(maneuver, phrases, true)
    }

    /// The transit instructions with a stop count (take, remain on, transfer).
    fn form_transit_stop(&mut self, maneuver: &Maneuver, subset: &TransitStopSubset) -> String {
        let transit_headsign = maneuver.transit_info().headsign.clone();
        let stop_count = maneuver.get_transit_stop_count();
        let stop_count_label =
            self.form_transit_platform_count_label(stop_count, &subset.transit_stop_count_labels);

        let mut phrase_id: u8 = 0;
        if !transit_headsign.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let transit_name = self.form_transit_name(maneuver, &subset.empty_transit_name_labels);
        replace_all(&mut instruction, K_TRANSIT_NAME_TAG, &transit_name);
        replace_all(&mut instruction, K_TRANSIT_HEAD_SIGN_TAG, &transit_headsign);
        replace_all(
            &mut instruction,
            K_TRANSIT_PLATFORM_COUNT_TAG,
            &stop_count.to_string(),
        );
        replace_all(
            &mut instruction,
            K_TRANSIT_PLATFORM_COUNT_LABEL_TAG,
            &stop_count_label,
        );

        self.finish(instruction)
    }

    /// The verbal transit instructions (take, remain on, transfer).
    fn form_verbal_transit(&mut self, maneuver: &Maneuver, subset: &TransitSubset) -> String {
        let transit_headsign = maneuver.transit_info().headsign.clone();

        let mut phrase_id: u8 = 0;
        if !transit_headsign.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let transit_name = self.form_transit_name(maneuver, &subset.empty_transit_name_labels);
        replace_all(&mut instruction, K_TRANSIT_NAME_TAG, &transit_name);
        replace_all(&mut instruction, K_TRANSIT_HEAD_SIGN_TAG, &transit_headsign);

        self.finish(instruction)
    }

    pub fn form_transit_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
        // "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
        // <TRANSIT_STOP_COUNT_LABEL>)"
        let subset = &self.dictionary.transit_subset;
        self.form_transit_stop(maneuver, subset)
    }

    pub fn form_verbal_transit_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Take the <TRANSIT_NAME>.",
        // "1": "Take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>."
        let subset = &self.dictionary.transit_verbal_subset;
        self.form_verbal_transit(maneuver, subset)
    }

    pub fn form_transit_remain_on_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Remain on the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)",
        // "1": "Remain on the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>. (<TRANSIT_STOP_COUNT>
        // <TRANSIT_STOP_COUNT_LABEL>)"
        let subset = &self.dictionary.transit_remain_on_subset;
        self.form_transit_stop(maneuver, subset)
    }

    pub fn form_verbal_transit_remain_on_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Remain on the <TRANSIT_NAME>.",
        // "1": "Remain on the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>."
        let subset = &self.dictionary.transit_remain_on_verbal_subset;
        self.form_verbal_transit(maneuver, subset)
    }

    pub fn form_transit_transfer_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Transfer to take the <TRANSIT_NAME>. (<TRANSIT_STOP_COUNT>
        // <TRANSIT_STOP_COUNT_LABEL>)",
        // "1": "Transfer to take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>.
        // (<TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>)"
        let subset = &self.dictionary.transit_transfer_subset;
        self.form_transit_stop(maneuver, subset)
    }

    pub fn form_verbal_transit_transfer_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Transfer to take the <TRANSIT_NAME>.",
        // "1": "Transfer to take the <TRANSIT_NAME> toward <TRANSIT_HEADSIGN>."
        let subset = &self.dictionary.transit_transfer_verbal_subset;
        self.form_verbal_transit(maneuver, subset)
    }

    pub fn form_verbal_post_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        include_street_names: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Continue for <LENGTH>.",
        // "1": "Continue on <STREET_NAMES> for <LENGTH>."
        let d = self.dictionary;
        let subset = &d.post_transition_verbal_subset;

        // Assign the street names if maneuver does not contain an obvious maneuver
        let mut street_names = String::new();
        if !maneuver.contains_obvious_maneuver() && !maneuver.has_long_street_name() {
            // Use the maneuver roundabout_exit_street_names
            // if the maneuver has a combined enter/exit roundabout instruction
            // otherwise use the maneuver street names
            let street_name_list = if maneuver.has_combined_enter_exit_roundabout() {
                maneuver.roundabout_exit_street_names()
            } else {
                maneuver.street_names()
            };
            street_names = self.form_street_names(
                maneuver,
                street_name_list,
                Some(&subset.empty_street_name_labels),
                true,
                element_max_count,
                delim,
                maneuver.verbal_formatter(),
            );
        }

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if include_street_names && !street_names.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let length = self.form_length(
            maneuver,
            &subset.metric_lengths,
            &subset.us_customary_lengths,
        );
        replace_all(&mut instruction, K_LENGTH_TAG, &length);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);

        self.finish(instruction)
    }

    pub fn form_verbal_post_transition_transit_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Travel <TRANSIT_STOP_COUNT> <TRANSIT_STOP_COUNT_LABEL>."
        let subset = &self.dictionary.post_transition_transit_verbal_subset;
        let stop_count = maneuver.get_transit_stop_count();
        let stop_count_label =
            self.form_transit_platform_count_label(stop_count, &subset.transit_stop_count_labels);

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, 0);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_TRANSIT_PLATFORM_COUNT_TAG,
            &stop_count.to_string(),
        );
        replace_all(
            &mut instruction,
            K_TRANSIT_PLATFORM_COUNT_LABEL_TAG,
            &stop_count_label,
        );

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_start_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
    ) -> String {
        // "0": "Head <CARDINAL_DIRECTION>.",
        // "1": "Head <CARDINAL_DIRECTION> for <LENGTH>.",
        // "5": "Drive <CARDINAL_DIRECTION>.",
        // "6": "Drive <CARDINAL_DIRECTION> for <LENGTH>.",
        // "10": "Walk <CARDINAL_DIRECTION>.",
        // "11": "Walk <CARDINAL_DIRECTION> for <LENGTH>.",
        // "15": "Bike <CARDINAL_DIRECTION>."
        // "16": "Bike <CARDINAL_DIRECTION> for <LENGTH>.",
        let subset = &self.dictionary.start_verbal_subset;

        // Set cardinal_direction value
        let cardinal_direction = at(
            &subset.cardinal_directions,
            maneuver.begin_cardinal_direction() as usize,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;

        // Set base phrase id per mode
        if maneuver.travel_mode() == TravelMode::KDrive {
            phrase_id += 5;
        } else if maneuver.travel_mode() == TravelMode::KPedestrian {
            phrase_id += 10;
        } else if maneuver.travel_mode() == TravelMode::KBicycle {
            phrase_id += 15;
        }

        if maneuver.include_verbal_pre_transition_length() {
            // Increment phrase id for length
            phrase_id += 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_CARDINAL_DIRECTION_TAG,
            &cardinal_direction,
        );
        let length = self.form_length(
            maneuver,
            &subset.metric_lengths,
            &subset.us_customary_lengths,
        );
        replace_all(&mut instruction, K_LENGTH_TAG, &length);

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_turn_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION>."
        // "4": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."
        // "5": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let subset: &TurnSubset = match maneuver.r#type() {
            ManeuverType::KSlightRight | ManeuverType::KSlightLeft => &d.bear_verbal_subset,
            ManeuverType::KRight | ManeuverType::KLeft => &d.turn_verbal_subset,
            ManeuverType::KSharpRight | ManeuverType::KSharpLeft => &d.sharp_verbal_subset,
            _ => throw(230),
        };

        let mut phrase_id: u8 = 0;
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 5;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_junction_name_sign() {
            // Set the junction phrase - it takes priority over street names
            phrase_id = 4;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir =
            self.form_relative_two_direction(maneuver.r#type(), &subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_uturn_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Make a <RELATIVE_DIRECTION> U-turn."
        // "6": "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>."
        // "7": "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let mut phrase_id: u8 = 0;
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 7;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_junction_name_sign() {
            // Set the junction phrase - it takes priority over street names
            phrase_id = 6;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.uturn_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.uturn_verbal_subset.relative_directions,
        );
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_merge_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Merge."
        // "1": "Merge <RELATIVE_DIRECTION>."
        // "4": "Merge toward <TOWARD_SIGN>."
        // "5": "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Use toward phrase if street names is empty
            phrase_id = 4;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        // Check for merge relative direction
        let mut relative_direction = String::new();
        if (maneuver.r#type() == ManeuverType::KMergeLeft)
            || (maneuver.r#type() == ManeuverType::KMergeRight)
        {
            phrase_id += 1;
            relative_direction = self.form_relative_two_direction(
                maneuver.r#type(),
                &d.merge_verbal_subset.relative_directions,
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.merge_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_RELATIVE_DIRECTION_TAG,
            &relative_direction,
        );
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_enter_roundabout_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Enter the roundabout.",
        // "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit."
        // "4": "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>.",
        // "7": "Enter the roundabout and take the exit toward <TOWARD_SIGN>.",
        let d = self.dictionary;
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();
        let mut ordinal_value = String::new();
        if in_roundabout_exit_count_bounds(maneuver) {
            // Increment for ordinal phrase
            phrase_id += 1;
            // Set ordinal_value
            ordinal_value = at(
                &d.enter_roundabout_verbal_subset.ordinal_values,
                (maneuver.roundabout_exit_count() - 1) as usize,
            );
        }
        if maneuver.roundabout_exit_signs().has_guide() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id += 3;
            // Assign guide sign
            guide_sign = maneuver.roundabout_exit_signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.enter_roundabout_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_ORDINAL_VALUE_TAG, &ordinal_value);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_succinct_exit_roundabout_transition_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Exit the roundabout."
        // "3": "Exit the roundabout toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Skip to the toward phrase - it takes priority over street names
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.exit_roundabout_verbal_subset.phrases, phrase_id);

        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    /// Elevator, stairs and escalator: "Take the ..." optionally "to <LEVEL>". These never form
    /// articulated prepositions.
    fn form_level_instruction(maneuver: &Maneuver, phrases: &HashMap<String, String>) -> String {
        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut end_level = String::new();

        if !maneuver.end_level_ref().is_empty() {
            phrase_id += 1;
            maneuver.end_level_ref().clone_into(&mut end_level);
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_LEVEL_TAG, &end_level);

        instruction
    }

    pub fn form_elevator_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Take the elevator.",
        // "1": "Take the elevator to <LEVEL>."
        Self::form_level_instruction(maneuver, &self.dictionary.elevator_subset.phrases)
    }

    pub fn form_steps_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Take the stairs.",
        // "1": "Take the stairs to <LEVEL>."
        Self::form_level_instruction(maneuver, &self.dictionary.steps_subset.phrases)
    }

    pub fn form_generic_level_change_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Change to <LEVEL>",
        let mut end_level = String::new();
        if !maneuver.end_level_ref().is_empty() {
            maneuver.end_level_ref().clone_into(&mut end_level);
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&self.dictionary.level_change_subset.phrases, 0);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_LEVEL_TAG, &end_level);

        instruction
    }

    pub fn form_park_vehicle_instruction(&mut self, _maneuver: &mut Maneuver) -> String {
        // "0": "Park your vehicle.",
        phrase(&self.dictionary.park_vehicle_subset.phrases, 0)
    }

    pub fn form_escalator_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Take the escalator.",
        // "1": "Take the escalator to <LEVEL>."
        Self::form_level_instruction(maneuver, &self.dictionary.escalator_subset.phrases)
    }

    fn form_building_instruction(
        &mut self,
        maneuver: &Maneuver,
        phrases: &HashMap<String, String>,
        empty_street_name_labels: &[String],
    ) -> String {
        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if !street_names.is_empty() {
            phrase_id += 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);

        instruction
    }

    pub fn form_enter_building_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Enter the building.",
        // "1": "Enter the building, and continue on <STREET_NAMES>."
        let subset = &self.dictionary.enter_building_subset;
        self.form_building_instruction(maneuver, &subset.phrases, &subset.empty_street_name_labels)
    }

    pub fn form_exit_building_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Exit the building.",
        // "1": "Exit the building, and continue on <STREET_NAMES>."
        let subset = &self.dictionary.exit_building_subset;
        self.form_building_instruction(maneuver, &subset.phrases, &subset.empty_street_name_labels)
    }
}
