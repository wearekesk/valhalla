//! Start, destination, becomes, continue, turn, u-turn, ramp, exit, keep and merge instructions.

use proto::TravelMode;
use proto::directions_leg::maneuver::Type as ManeuverType;

use super::{NarrativeBuilder, at, phrase, replace_all, throw};
use crate::enhanced_trip_path::EnhancedTripLeg;
use crate::maneuver::{Maneuver, RelativeDirection};
use crate::narrative_dictionary::{
    K_BEGIN_STREET_NAMES_TAG, K_BRANCH_SIGN_TAG, K_CARDINAL_DIRECTION_TAG,
    K_CROSS_STREET_NAMES_TAG, K_CURRENT_VERBAL_CUE_TAG, K_DESTINATION_TAG, K_JUNCTION_NAME_TAG,
    K_LENGTH_TAG, K_NAME_SIGN_TAG, K_NUMBER_SIGN_TAG, K_PREVIOUS_STREET_NAMES_TAG,
    K_RELATIVE_DIRECTION_TAG, K_STREET_NAMES_TAG, K_TOWARD_SIGN_TAG, TurnSubset,
};
use proto::Location;

impl NarrativeBuilder<'_> {
    fn destination_location(&self) -> &Location {
        self.trip_path
            .expect("NarrativeBuilder needs a trip path to form destination instructions")
            .get_destination()
            .unwrap_or_else(|e| panic!("{e}"))
    }

    /// The verbal alert approach instruction: `distance` (in user units) plus `verbal_cue`.
    pub fn form_verbal_alert_approach_instruction(
        &mut self,
        distance: f32,
        verbal_cue: &str,
    ) -> String {
        let d = self.dictionary;
        let phrase_id = 0;

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.approach_verbal_alert_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let length = self.form_length_distance(
            distance,
            &d.approach_verbal_alert_subset.metric_lengths,
            &d.approach_verbal_alert_subset.us_customary_lengths,
        );
        replace_all(&mut instruction, K_LENGTH_TAG, &length);
        replace_all(&mut instruction, K_CURRENT_VERBAL_CUE_TAG, verbal_cue);

        self.finish(instruction)
    }

    pub fn form_start_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "Head <CARDINAL_DIRECTION>.",
        // "1": "Head <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "2": "Head <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
        // "4": "Drive <CARDINAL_DIRECTION>.",
        // "5": "Drive <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "6": "Drive <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
        // "8": "Walk <CARDINAL_DIRECTION>.",
        // "9": "Walk <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "10": "Walk <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>.",
        // "16": "Bike <CARDINAL_DIRECTION>.",
        // "17": "Bike <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "18": "Bike <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>. Continue on <STREET_NAMES>."
        let d = self.dictionary;

        // Set cardinal_direction value
        let cardinal_direction = at(
            &d.start_subset.cardinal_directions,
            maneuver.begin_cardinal_direction() as usize,
        );

        // Set street_names value
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.start_subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Set begin_street_names value
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            None,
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
        if !street_names.is_empty() {
            phrase_id += 1;
        }
        if !begin_street_names.is_empty() {
            phrase_id += 1;
        }
        if maneuver.travel_mode() == TravelMode::KDrive {
            phrase_id += 4;
        } else if maneuver.travel_mode() == TravelMode::KPedestrian {
            phrase_id += 8;
        } else if maneuver.travel_mode() == TravelMode::KBicycle {
            phrase_id += 16;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.start_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_CARDINAL_DIRECTION_TAG,
            &cardinal_direction,
        );
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );

        self.finish(instruction)
    }

    pub fn form_verbal_start_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Head <CARDINAL_DIRECTION>.",
        // "1": "Head <CARDINAL_DIRECTION> for <LENGTH>.",
        // "2": "Head <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "3": "Head <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
        // "4": "Head <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>.",
        // "5": "Drive <CARDINAL_DIRECTION>.",
        // "6": "Drive <CARDINAL_DIRECTION> for <LENGTH>.",
        // "7": "Drive <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "8": "Drive <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
        // "9": "Drive <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>.",
        // "10": "Walk <CARDINAL_DIRECTION>.",
        // "11": "Walk <CARDINAL_DIRECTION> for <LENGTH>.",
        // "12": "Walk <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "13": "Walk <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
        // "14": "Walk <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>.",
        // "15": "Bike <CARDINAL_DIRECTION>.",
        // "16": "Bike <CARDINAL_DIRECTION> for <LENGTH>.",
        // "17": "Bike <CARDINAL_DIRECTION> on <STREET_NAMES>.",
        // "18": "Bike <CARDINAL_DIRECTION> on <STREET_NAMES> for <LENGTH>.",
        // "19": "Bike <CARDINAL_DIRECTION> on <BEGIN_STREET_NAMES>."
        let d = self.dictionary;
        let subset = &d.start_verbal_subset;

        // Set cardinal_direction value
        let cardinal_direction = at(
            &subset.cardinal_directions,
            maneuver.begin_cardinal_direction() as usize,
        );

        // Set street_names value
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Set begin_street_names value
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            Some(&subset.empty_street_name_labels),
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

        // Set base phrase id per mode
        if maneuver.travel_mode() == TravelMode::KDrive {
            phrase_id += 5;
        } else if maneuver.travel_mode() == TravelMode::KPedestrian {
            phrase_id += 10;
        } else if maneuver.travel_mode() == TravelMode::KBicycle {
            phrase_id += 15;
        }

        if !street_names.is_empty() {
            // Increment phrase id for street names
            phrase_id += 2;
        }

        if !begin_street_names.is_empty() {
            // Increment phrase id for begin street names
            phrase_id += 2;
        } else if maneuver.include_verbal_pre_transition_length() {
            // For non begin street names, increment phrase id for length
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
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );
        let length = self.form_length(
            maneuver,
            &subset.metric_lengths,
            &subset.us_customary_lengths,
        );
        replace_all(&mut instruction, K_LENGTH_TAG, &length);

        self.finish(instruction)
    }

    pub fn form_destination_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "You have arrived at your destination."
        // "1": "You have arrived at <DESTINATION>."
        // "2": "Your destination is on the <RELATIVE_DIRECTION>."
        // "3": "<DESTINATION> is on the <RELATIVE_DIRECTION>."
        let d = self.dictionary;
        let mut phrase_id: u8 = 0;

        // Determine if location (name or street) exists
        let mut destination = String::new();
        let dest = self.destination_location();
        // Check for destination name
        if !dest.name.is_empty() {
            phrase_id += 1;
            destination.clone_from(&dest.name);
        }
        // Check for destination street
        else if !dest.street.is_empty() {
            phrase_id += 1;
            destination.clone_from(&dest.street);
        }

        // Check for side of street relative direction
        let mut relative_direction = String::new();
        if maneuver.r#type() == ManeuverType::KDestinationLeft {
            phrase_id += 2;
            relative_direction = at(&d.destination_subset.relative_directions, 0);
        } else if maneuver.r#type() == ManeuverType::KDestinationRight {
            phrase_id += 2;
            relative_direction = at(&d.destination_subset.relative_directions, 1);
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.destination_subset.phrases, phrase_id);

        if phrase_id > 0 {
            // Replace phrase tags with values
            replace_all(
                &mut instruction,
                K_RELATIVE_DIRECTION_TAG,
                &relative_direction,
            );
            replace_all(&mut instruction, K_DESTINATION_TAG, &destination);
        }

        self.finish(instruction)
    }

    pub fn form_verbal_alert_destination_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "You will arrive at your destination.",
        // "1": "You will arrive at <DESTINATION>.",
        // "2": "Your destination will be on the <RELATIVE_DIRECTION>.",
        // "3": "<DESTINATION> will be on the <RELATIVE_DIRECTION>."
        let phrases = &self.dictionary.destination_verbal_alert_subset.phrases;
        self.form_verbal_destination(maneuver, phrases)
    }

    pub fn form_verbal_destination_instruction(&mut self, maneuver: &mut Maneuver) -> String {
        // "0": "You have arrived at your destination.",
        // "1": "You have arrived at <DESTINATION>.",
        // "2": "Your destination is on the <RELATIVE_DIRECTION>.",
        // "3": "<DESTINATION> is on the <RELATIVE_DIRECTION>."
        let phrases = &self.dictionary.destination_verbal_subset.phrases;
        self.form_verbal_destination(maneuver, phrases)
    }

    fn form_verbal_destination(
        &mut self,
        maneuver: &Maneuver,
        phrases: &std::collections::HashMap<String, String>,
    ) -> String {
        let d = self.dictionary;
        let mut phrase_id: u8 = 0;

        // Determine if destination (name or street) exists
        let mut destination = String::new();
        let dest = self.destination_location();
        // Check for destination name
        if !dest.name.is_empty() {
            phrase_id += 1;
            destination.clone_from(&dest.name);
        }
        // Check for destination street
        else if !dest.street.is_empty() {
            phrase_id += 1;
            destination = match maneuver.verbal_formatter() {
                Some(verbal_formatter) => verbal_formatter.format(&dest.street),
                None => dest.street.clone(),
            };
        }

        // Check for side of street relative direction
        let mut relative_direction = String::new();
        if maneuver.r#type() == ManeuverType::KDestinationLeft {
            phrase_id += 2;
            relative_direction = at(&d.destination_subset.relative_directions, 0);
        } else if maneuver.r#type() == ManeuverType::KDestinationRight {
            phrase_id += 2;
            relative_direction = at(&d.destination_subset.relative_directions, 1);
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(phrases, phrase_id);

        if phrase_id > 0 {
            // Replace phrase tags with values
            replace_all(
                &mut instruction,
                K_RELATIVE_DIRECTION_TAG,
                &relative_direction,
            );
            replace_all(&mut instruction, K_DESTINATION_TAG, &destination);
        }

        self.finish(instruction)
    }

    pub fn form_becomes_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        prev_maneuver: &Maneuver,
    ) -> String {
        // "0": "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>."
        let d = self.dictionary;

        // Assign the street names and the previous maneuver street names
        let street_names =
            self.form_street_names(maneuver, maneuver.street_names(), None, false, 0, "/", None);
        let prev_street_names = self.form_street_names(
            prev_maneuver,
            prev_maneuver.street_names(),
            None,
            false,
            0,
            "/",
            None,
        );

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.becomes_subset.phrases, 0);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_PREVIOUS_STREET_NAMES_TAG,
            &prev_street_names,
        );
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);

        self.finish(instruction)
    }

    pub fn form_verbal_becomes_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        prev_maneuver: &Maneuver,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "<PREVIOUS_STREET_NAMES> becomes <STREET_NAMES>."
        let d = self.dictionary;

        // Assign the street names and the previous maneuver street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            None,
            false,
            element_max_count,
            delim,
            prev_maneuver.verbal_formatter(),
        );
        let prev_street_names = self.form_street_names(
            prev_maneuver,
            prev_maneuver.street_names(),
            None,
            false,
            element_max_count,
            delim,
            prev_maneuver.verbal_formatter(),
        );

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.becomes_verbal_subset.phrases, 0);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_PREVIOUS_STREET_NAMES_TAG,
            &prev_street_names,
        );
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);

        self.finish(instruction)
    }

    pub fn form_continue_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Continue.",
        // "1": "Continue on <STREET_NAMES>."
        // "2": "Continue at <JUNCTION_NAME>."
        // "3": "Continue toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.continue_subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 3;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if maneuver.has_junction_name_sign() {
            // Set the junction phrase - it takes priority over street names
            phrase_id = 2;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if !street_names.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.continue_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_continue_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Continue.",
        // "1": "Continue on <STREET_NAMES>."
        // "2": "Continue at <JUNCTION_NAME>."
        // "3": "Continue toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.continue_verbal_alert_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 3;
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
            phrase_id = 2;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if !street_names.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.continue_verbal_alert_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_continue_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Continue.",
        // "1": "Continue for <LENGTH>.",
        // "2": "Continue on <STREET_NAMES>.",
        // "3": "Continue on <STREET_NAMES> for <LENGTH>."
        // "4": "Continue at <JUNCTION_NAME>."
        // "5": "Continue at <JUNCTION_NAME> for <LENGTH>."
        // "6": "Continue toward <TOWARD_SIGN>."
        // "7": "Continue toward <TOWARD_SIGN> for <LENGTH>."
        let d = self.dictionary;
        let subset = &d.continue_verbal_subset;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Determine base phrase
        let mut phrase_id: u8 = 0;
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 6;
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
        } else if !street_names.is_empty() {
            phrase_id = 2;
        }

        if maneuver.include_verbal_pre_transition_length() {
            // Increment phrase id for length
            phrase_id += 1;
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
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_turn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION>.",
        // "1": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>.",
        // "2": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>. Continue on
        // <STREET_NAMES>.",
        // "3": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
        // "4": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."
        // "5": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let subset: &TurnSubset = match maneuver.r#type() {
            ManeuverType::KSlightRight | ManeuverType::KSlightLeft => &d.bear_subset,
            ManeuverType::KRight | ManeuverType::KLeft => &d.turn_subset,
            ManeuverType::KSharpRight | ManeuverType::KSharpLeft => &d.sharp_subset,
            _ => throw(230),
        };

        // Assign the street names
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Assign the begin street names
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            None,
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
        let mut junction_name = String::new();
        let mut guide_sign = String::new();

        if maneuver.has_guide_sign() {
            // Set the toward phrase - it takes priority over street names and junction name
            phrase_id = 5;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if maneuver.has_junction_name_sign() {
            // Set the junction phrase - it takes priority over street names
            phrase_id = 4;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if maneuver.to_stay_on() {
            phrase_id = 3;
        } else if !begin_street_names.is_empty() {
            phrase_id = 2;
        } else if !street_names.is_empty() {
            phrase_id = 1;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir =
            self.form_relative_two_direction(maneuver.r#type(), &subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_turn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION>.",
        // "1": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>.",
        // "2": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>.",
        // "3": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
        // "4": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."
        // "5": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        self.form_verbal_turn_instruction(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        )
    }

    pub fn form_verbal_turn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION>.",
        // "1": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <STREET_NAMES>.",
        // "2": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> onto <BEGIN_STREET_NAMES>.",
        // "3": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> to stay on <STREET_NAMES>."
        // "4": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> at <JUNCTION_NAME>."
        // "5": "Turn/Bear/Make a sharp <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;
        let subset: &TurnSubset = match maneuver.r#type() {
            ManeuverType::KSlightRight | ManeuverType::KSlightLeft => &d.bear_verbal_subset,
            ManeuverType::KRight | ManeuverType::KLeft => &d.turn_verbal_subset,
            ManeuverType::KSharpRight | ManeuverType::KSharpLeft => &d.sharp_verbal_subset,
            _ => throw(230),
        };

        // Assign the street names
        let mut street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Assign the begin street names
        let mut begin_street_names = self.form_street_names(
            maneuver,
            maneuver.begin_street_names(),
            Some(&subset.empty_street_name_labels),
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
        } else {
            if !street_names.is_empty() {
                phrase_id = 1;
            }
            if !begin_street_names.is_empty() {
                phrase_id = 2;
            }
            if maneuver.to_stay_on() {
                phrase_id = 3;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir =
            self.form_relative_two_direction(maneuver.r#type(), &subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_BEGIN_STREET_NAMES_TAG,
            &begin_street_names,
        );
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_uturn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Make a <RELATIVE_DIRECTION> U-turn.",
        // "1": "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>.",
        // "2": "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>.",
        // "3": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>.",
        // "4": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> onto <STREET_NAMES>.",
        // "5": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> to stay on
        // <STREET_NAMES>."
        // "6": "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>."
        // "7": "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.uturn_subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Assign the cross street names
        let cross_street_names = self.form_street_names(
            maneuver,
            maneuver.cross_street_names(),
            None,
            false,
            0,
            "/",
            None,
        );

        // Determine which phrase to use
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
                "/",
                None,
                None,
            );
        } else if maneuver.has_junction_name_sign() {
            // Set the junction phrase - it takes priority over street names
            phrase_id = 6;
            // Assign guide sign
            junction_name = maneuver.signs().get_junction_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else {
            if !street_names.is_empty() {
                phrase_id += 1;
                if maneuver.to_stay_on() {
                    phrase_id += 1;
                }
            }
            if !cross_street_names.is_empty() {
                phrase_id += 3;
            }
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.uturn_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir = self
            .form_relative_two_direction(maneuver.r#type(), &d.uturn_subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(
            &mut instruction,
            K_CROSS_STREET_NAMES_TAG,
            &cross_street_names,
        );
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, &junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_uturn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Make a <RELATIVE_DIRECTION> U-turn.",
        // "1": "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>.",
        // "2": "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>.",
        // "3": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>."
        // "6": "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>."
        // "7": "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>."
        self.form_verbal_uturn(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
            true,
        )
    }

    pub fn form_verbal_uturn_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Make a <RELATIVE_DIRECTION> U-turn.",
        // "1": "Make a <RELATIVE_DIRECTION> U-turn onto <STREET_NAMES>.",
        // "2": "Make a <RELATIVE_DIRECTION> U-turn to stay on <STREET_NAMES>.",
        // "3": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES>.",
        // "4": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> onto <STREET_NAMES>.",
        // "5": "Make a <RELATIVE_DIRECTION> U-turn at <CROSS_STREET_NAMES> to stay on
        // <STREET_NAMES>."
        // "6": "Make a <RELATIVE_DIRECTION> U-turn at <JUNCTION_NAME>."
        // "7": "Make a <RELATIVE_DIRECTION> U-turn toward <TOWARD_SIGN>."
        self.form_verbal_uturn(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
            false,
        )
    }

    /// The alert variant picks exactly one phrase element; the pre-transition one combines them.
    fn form_verbal_uturn(
        &mut self,
        maneuver: &Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
        alert: bool,
    ) -> String {
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.uturn_verbal_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Assign the cross street names
        let cross_street_names = self.form_street_names(
            maneuver,
            maneuver.cross_street_names(),
            Some(&d.uturn_verbal_subset.empty_street_name_labels),
            false,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Determine which phrase to use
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
        } else if alert {
            if !street_names.is_empty() {
                phrase_id = 1;
                if maneuver.to_stay_on() {
                    phrase_id = 2;
                }
            }
            if !cross_street_names.is_empty() {
                phrase_id = 3;
            }
        } else {
            if !street_names.is_empty() {
                phrase_id += 1;
                if maneuver.to_stay_on() {
                    phrase_id += 1;
                }
            }
            if !cross_street_names.is_empty() {
                phrase_id += 3;
            }
        }

        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.uturn_verbal_subset.relative_directions,
        );
        self.form_verbal_uturn_instruction_phrase(
            phrase_id,
            &relative_dir,
            &street_names,
            &cross_street_names,
            &junction_name,
            &guide_sign,
        )
    }

    /// `FormVerbalUturnInstruction(uint8_t phrase_id, ...)`
    pub fn form_verbal_uturn_instruction_phrase(
        &mut self,
        phrase_id: u8,
        relative_dir: &str,
        street_names: &str,
        cross_street_names: &str,
        junction_name: &str,
        guide_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&self.dictionary.uturn_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, street_names);
        replace_all(
            &mut instruction,
            K_CROSS_STREET_NAMES_TAG,
            cross_street_names,
        );
        replace_all(&mut instruction, K_JUNCTION_NAME_TAG, junction_name);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, guide_sign);

        self.finish(instruction)
    }

    pub fn form_ramp_straight_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Stay straight to take the ramp.",
        // "1": "Stay straight to take the <BRANCH_SIGN> ramp.",
        // "2": "Stay straight to take the ramp toward <TOWARD_SIGN>.",
        // "3": "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "4": "Stay straight to take the <NAME_SIGN> ramp."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();
        if maneuver.has_exit_branch_sign() {
            phrase_id += 1;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_name_sign()
            && !maneuver.has_exit_branch_sign()
            && !maneuver.has_exit_toward_sign()
        {
            phrase_id += 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.ramp_straight_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, &exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, &exit_name_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_ramp_straight_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Stay straight to take the ramp.",
        // "1": "Stay straight to take the <BRANCH_SIGN> ramp.",
        // "2": "Stay straight to take the ramp toward <TOWARD_SIGN>.",
        // "4": "Stay straight to take the <NAME_SIGN> ramp."

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();
        if maneuver.has_exit_branch_sign() {
            phrase_id = 1;
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_toward_sign() {
            phrase_id = 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_name_sign() {
            phrase_id = 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        self.form_verbal_ramp_straight_instruction_phrase(
            phrase_id,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    pub fn form_verbal_ramp_straight_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Stay straight to take the ramp.",
        // "1": "Stay straight to take the <BRANCH_SIGN> ramp.",
        // "2": "Stay straight to take the ramp toward <TOWARD_SIGN>.",
        // "3": "Stay straight to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "4": "Stay straight to take the <NAME_SIGN> ramp."

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();
        if maneuver.has_exit_branch_sign() {
            phrase_id += 1;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_name_sign()
            && !maneuver.has_exit_branch_sign()
            && !maneuver.has_exit_toward_sign()
        {
            phrase_id += 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        self.form_verbal_ramp_straight_instruction_phrase(
            phrase_id,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    /// `FormVerbalRampStraightInstruction(uint8_t phrase_id, ...)`
    pub fn form_verbal_ramp_straight_instruction_phrase(
        &mut self,
        phrase_id: u8,
        exit_branch_sign: &str,
        exit_toward_sign: &str,
        exit_name_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(
            &self.dictionary.ramp_straight_verbal_subset.phrases,
            phrase_id,
        );

        // Replace phrase tags with values
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, exit_name_sign);

        self.finish(instruction)
    }

    /// The ramp phrase base: 5 to turn, 10 to "take" on the driving side, else 0.
    fn ramp_base_phrase_id(maneuver: &Maneuver) -> u8 {
        // Determine if turn, else it's a "Take" instruction
        if (maneuver.begin_relative_direction() == RelativeDirection::Right)
            || (maneuver.begin_relative_direction() == RelativeDirection::Left)
        {
            5
            // Determine if driving side matches relative direction
        } else if ((maneuver.begin_relative_direction() == RelativeDirection::KeepRight)
            && maneuver.drive_on_right())
            || ((maneuver.begin_relative_direction() == RelativeDirection::KeepLeft)
                && !maneuver.drive_on_right())
        {
            10
        } else {
            0
        }
    }

    pub fn form_ramp_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
        // "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
        // "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
        // "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
        // "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
        // "10": "Take the ramp.",
        // "11": "Take the <BRANCH_SIGN> ramp.",
        // "12": "Take the ramp toward <TOWARD_SIGN>.",
        // "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "14": "Take the <NAME_SIGN> ramp."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::ramp_base_phrase_id(maneuver);
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_branch_sign() {
            phrase_id += 1;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_name_sign()
            && !maneuver.has_exit_branch_sign()
            && !maneuver.has_exit_toward_sign()
        {
            phrase_id += 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.ramp_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir =
            self.form_relative_two_direction(maneuver.r#type(), &d.ramp_subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, &exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, &exit_name_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_ramp_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
        // "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
        // "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
        // "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
        // "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
        // "10": "Take the ramp.",
        // "11": "Take the <BRANCH_SIGN> ramp.",
        // "12": "Take the ramp toward <TOWARD_SIGN>.",
        // "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "14": "Take the <NAME_SIGN> ramp."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::ramp_base_phrase_id(maneuver);
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_branch_sign() {
            phrase_id += 1;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_toward_sign() {
            phrase_id += 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_name_sign() {
            phrase_id += 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.ramp_verbal_subset.relative_directions,
        );
        self.form_verbal_ramp_instruction_phrase(
            phrase_id,
            &relative_dir,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    pub fn form_verbal_ramp_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the ramp on the <RELATIVE_DIRECTION>.",
        // "1": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "2": "Take the ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "3": "Take the <BRANCH_SIGN> ramp on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "4": "Take the <NAME_SIGN> ramp on the <RELATIVE_DIRECTION>.",
        // "5": "Turn <RELATIVE_DIRECTION> to take the ramp.",
        // "6": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp.",
        // "7": "Turn <RELATIVE_DIRECTION> to take the ramp toward <TOWARD_SIGN>.",
        // "8": "Turn <RELATIVE_DIRECTION> to take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "9": "Turn <RELATIVE_DIRECTION> to take the <NAME_SIGN> ramp."
        // "10": "Take the ramp.",
        // "11": "Take the <BRANCH_SIGN> ramp.",
        // "12": "Take the ramp toward <TOWARD_SIGN>.",
        // "13": "Take the <BRANCH_SIGN> ramp toward <TOWARD_SIGN>.",
        // "14": "Take the <NAME_SIGN> ramp."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::ramp_base_phrase_id(maneuver);
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_branch_sign() {
            phrase_id += 1;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 2;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_name_sign()
            && !maneuver.has_exit_branch_sign()
            && !maneuver.has_exit_toward_sign()
        {
            phrase_id += 4;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.ramp_verbal_subset.relative_directions,
        );
        self.form_verbal_ramp_instruction_phrase(
            phrase_id,
            &relative_dir,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    /// `FormVerbalRampInstruction(uint8_t phrase_id, ...)`
    pub fn form_verbal_ramp_instruction_phrase(
        &mut self,
        phrase_id: u8,
        relative_dir: &str,
        exit_branch_sign: &str,
        exit_toward_sign: &str,
        exit_name_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&self.dictionary.ramp_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, relative_dir);
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, exit_name_sign);

        self.finish(instruction)
    }

    /// 15 when the exit is on the driving side, else 0.
    fn exit_base_phrase_id(maneuver: &Maneuver) -> u8 {
        // Determine if driving side matches relative direction
        if ((maneuver.r#type() == ManeuverType::KExitRight) && maneuver.drive_on_right())
            || ((maneuver.r#type() == ManeuverType::KExitLeft) && !maneuver.drive_on_right())
        {
            15
        } else {
            0
        }
    }

    pub fn form_exit_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Take the exit on the <RELATIVE_DIRECTION>.",
        // "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
        // "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "3": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
        // "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "5": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "6": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "7": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
        // <TOWARD_SIGN>.",
        // "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "10": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
        // "12": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "14": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
        // <TOWARD_SIGN>."
        // "15": "Take the exit.",
        // "16": "Take exit <NUMBER_SIGN>.",
        // "17": "Take the <BRANCH_SIGN> exit.",
        // "18": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN>.",
        // "19": "Take the exit toward <TOWARD_SIGN>.",
        // "20": "Take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
        // "21": "Take the <BRANCH_SIGN> exit toward <TOWARD_SIGN>.",
        // "22": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
        // "23": "Take the <NAME_SIGN> exit.",
        // "25": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN>.",
        // "27": "Take the <NAME_SIGN> exit toward <TOWARD_SIGN>.",
        // "29": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN> toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::exit_base_phrase_id(maneuver);
        let mut exit_number_sign = String::new();
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver
                .signs()
                .get_exit_number_string(0, false, "/", None, None);
        }
        if maneuver.has_exit_branch_sign() {
            phrase_id += 2;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 4;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }
        if maneuver.has_exit_name_sign() && !maneuver.has_exit_number_sign() {
            phrase_id += 8;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.exit_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir =
            self.form_relative_two_direction(maneuver.r#type(), &d.exit_subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, &exit_number_sign);
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, &exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, &exit_name_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_exit_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the exit on the <RELATIVE_DIRECTION>.",
        // "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
        // "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "15": "Take the exit.",
        // "16": "Take exit <NUMBER_SIGN>.",
        // "17": "Take the <BRANCH_SIGN> exit.",
        // "19": "Take the exit toward <TOWARD_SIGN>.",
        // "23": "Take the <NAME_SIGN> exit.",
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::exit_base_phrase_id(maneuver);
        let mut exit_number_sign = String::new();
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver.signs().get_exit_number_string(
                0,
                false,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_branch_sign() {
            phrase_id += 2;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_toward_sign() {
            phrase_id += 4;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_name_sign() {
            phrase_id += 8;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.exit_verbal_subset.relative_directions,
        );
        self.form_verbal_exit_instruction_phrase(
            phrase_id,
            &relative_dir,
            &exit_number_sign,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    pub fn form_verbal_exit_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Take the exit on the <RELATIVE_DIRECTION>.",
        // "1": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION>.",
        // "2": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "3": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
        // "4": "Take the exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "5": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "6": "Take the <BRANCH_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "7": "Take exit <NUMBER_SIGN> on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
        // <TOWARD_SIGN>.",
        // "8": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION>.",
        // "10": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN>.",
        // "12": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "14": "Take the <NAME_SIGN> exit on the <RELATIVE_DIRECTION> onto <BRANCH_SIGN> toward
        // <TOWARD_SIGN>."
        // "15": "Take the exit.",
        // "16": "Take exit <NUMBER_SIGN>.",
        // "17": "Take the <BRANCH_SIGN> exit.",
        // "18": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN>.",
        // "19": "Take the exit toward <TOWARD_SIGN>.",
        // "20": "Take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
        // "21": "Take the <BRANCH_SIGN> exit toward <TOWARD_SIGN>.",
        // "22": "Take exit <NUMBER_SIGN> onto <BRANCH_SIGN> toward <TOWARD_SIGN>.",
        // "23": "Take the <NAME_SIGN> exit.",
        // "25": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN>.",
        // "27": "Take the <NAME_SIGN> exit toward <TOWARD_SIGN>.",
        // "29": "Take the <NAME_SIGN> exit onto <BRANCH_SIGN> toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Determine which phrase to use
        let mut phrase_id = Self::exit_base_phrase_id(maneuver);
        let mut exit_number_sign = String::new();
        let mut exit_branch_sign = String::new();
        let mut exit_toward_sign = String::new();
        let mut exit_name_sign = String::new();

        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver.signs().get_exit_number_string(
                0,
                false,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_branch_sign() {
            phrase_id += 2;
            // Assign branch sign
            exit_branch_sign = maneuver.signs().get_exit_branch_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_toward_sign() {
            phrase_id += 4;
            // Assign toward sign
            exit_toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if maneuver.has_exit_name_sign() && !maneuver.has_exit_number_sign() {
            phrase_id += 8;
            // Assign name sign
            exit_name_sign = maneuver.signs().get_exit_name_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        let relative_dir = self.form_relative_two_direction(
            maneuver.r#type(),
            &d.exit_verbal_subset.relative_directions,
        );
        self.form_verbal_exit_instruction_phrase(
            phrase_id,
            &relative_dir,
            &exit_number_sign,
            &exit_branch_sign,
            &exit_toward_sign,
            &exit_name_sign,
        )
    }

    /// `FormVerbalExitInstruction(uint8_t phrase_id, ...)`
    pub fn form_verbal_exit_instruction_phrase(
        &mut self,
        phrase_id: u8,
        relative_dir: &str,
        exit_number_sign: &str,
        exit_branch_sign: &str,
        exit_toward_sign: &str,
        exit_name_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&self.dictionary.exit_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, relative_dir);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, exit_number_sign);
        replace_all(&mut instruction, K_BRANCH_SIGN_TAG, exit_branch_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, exit_toward_sign);
        replace_all(&mut instruction, K_NAME_SIGN_TAG, exit_name_sign);

        self.finish(instruction)
    }

    pub fn form_keep_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> at the fork.",
        // "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
        // "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
        // "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
        // "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "5": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
        // "6": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
        // "7": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward
        // <TOWARD_SIGN>."
        let d = self.dictionary;

        let mut street_names = String::new();
        let mut exit_number_sign = String::new();
        let mut toward_sign = String::new();

        // If they exist, process guide signs
        if maneuver.has_guide_sign() {
            if maneuver.has_guide_branch_sign() {
                street_names = maneuver.signs().get_guide_branch_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    "/",
                    None,
                    None,
                );
            }
            if maneuver.has_guide_toward_sign() {
                // Assign guide sign
                toward_sign = maneuver.signs().get_guide_toward_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    "/",
                    None,
                    None,
                );
            }
        } else {
            // For ramps with branch sign info - we use the sign info to match what users are seeing
            if maneuver.ramp() && maneuver.has_exit_branch_sign() {
                street_names = maneuver.signs().get_exit_branch_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    "/",
                    None,
                    None,
                );
            } else {
                street_names = self.form_street_names(
                    maneuver,
                    maneuver.street_names(),
                    Some(&d.keep_subset.empty_street_name_labels),
                    true,
                    element_max_count,
                    "/",
                    None,
                );

                // If street names string is empty and the maneuver has sign branch info
                // then assign the sign branch name to the street names string
                if street_names.is_empty() && maneuver.has_exit_branch_sign() {
                    street_names = maneuver.signs().get_exit_branch_string(
                        element_max_count,
                        limit_by_consecutive_count,
                        "/",
                        None,
                        None,
                    );
                }
            }

            // If it exists, process the exit toward sign
            if maneuver.has_exit_toward_sign() {
                // Assign toward sign
                toward_sign = maneuver.signs().get_exit_toward_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    "/",
                    None,
                    None,
                );
            }
        }

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver
                .signs()
                .get_exit_number_string(0, false, "/", None, None);
        }
        if !street_names.is_empty() {
            phrase_id += 2;
        }
        if !toward_sign.is_empty() {
            phrase_id += 4;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.keep_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir = self
            .form_relative_three_direction(maneuver.r#type(), &d.keep_subset.relative_directions);
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, &exit_number_sign);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &toward_sign);

        self.finish(instruction)
    }

    /// The street names and toward sign shared by the verbal keep instructions.
    fn verbal_keep_names(
        &mut self,
        maneuver: &Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> (String, String) {
        let d = self.dictionary;
        let mut street_names = String::new();
        let mut toward_sign = String::new();

        // If they exist, process guide signs
        if maneuver.has_guide_sign() {
            if maneuver.has_guide_branch_sign() {
                street_names = maneuver.signs().get_guide_branch_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    delim,
                    maneuver.verbal_formatter(),
                    self.markup(),
                );
            }
            if maneuver.has_guide_toward_sign() {
                // Assign guide sign
                toward_sign = maneuver.signs().get_guide_toward_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    delim,
                    maneuver.verbal_formatter(),
                    self.markup(),
                );
            }
        } else {
            // For ramps with branch sign info - we use the sign info to match what users are seeing
            if maneuver.ramp() && maneuver.has_exit_branch_sign() {
                street_names = maneuver.signs().get_exit_branch_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    delim,
                    maneuver.verbal_formatter(),
                    self.markup(),
                );
            } else {
                // Assign the street names
                street_names = self.form_street_names(
                    maneuver,
                    maneuver.street_names(),
                    Some(&d.keep_verbal_subset.empty_street_name_labels),
                    true,
                    element_max_count,
                    delim,
                    maneuver.verbal_formatter(),
                );

                // If street names string is empty and the maneuver has sign branch info
                // then assign the sign branch name to the street names string
                if street_names.is_empty() && maneuver.has_exit_branch_sign() {
                    street_names = maneuver.signs().get_exit_branch_string(
                        element_max_count,
                        limit_by_consecutive_count,
                        delim,
                        maneuver.verbal_formatter(),
                        self.markup(),
                    );
                }
            }

            // If it exists, process exit toward sign
            if maneuver.has_exit_toward_sign() {
                // Assign toward sign
                toward_sign = maneuver.signs().get_exit_toward_string(
                    element_max_count,
                    limit_by_consecutive_count,
                    delim,
                    maneuver.verbal_formatter(),
                    self.markup(),
                );
            }
        }
        (street_names, toward_sign)
    }

    pub fn form_verbal_alert_keep_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> at the fork.",
        // "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
        // "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
        // "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        let d = self.dictionary;
        let (street_names, toward_sign) = self.verbal_keep_names(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        );
        let mut exit_number_sign = String::new();

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver.signs().get_exit_number_string(
                0,
                false,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if !street_names.is_empty() {
            phrase_id += 2;
        } else if !toward_sign.is_empty() {
            phrase_id += 4;
        }

        let relative_dir = self.form_relative_three_direction(
            maneuver.r#type(),
            &d.keep_verbal_subset.relative_directions,
        );
        self.form_verbal_keep_instruction_phrase(
            phrase_id,
            &relative_dir,
            &street_names,
            &exit_number_sign,
            &toward_sign,
        )
    }

    pub fn form_verbal_keep_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> at the fork.",
        // "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN>.",
        // "2": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES>.",
        // "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES>.",
        // "4": "Keep <RELATIVE_DIRECTION> toward <TOWARD_SIGN>.",
        // "5": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>.",
        // "6": "Keep <RELATIVE_DIRECTION> to take <STREET_NAMES> toward <TOWARD_SIGN>.",
        // "7": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> onto <STREET_NAMES> toward
        // <TOWARD_SIGN>."
        let d = self.dictionary;
        let (street_names, toward_sign) = self.verbal_keep_names(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        );
        let mut exit_number_sign = String::new();

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver.signs().get_exit_number_string(
                0,
                false,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if !street_names.is_empty() {
            phrase_id += 2;
        }
        if !toward_sign.is_empty() {
            phrase_id += 4;
        }

        let relative_dir = self.form_relative_three_direction(
            maneuver.r#type(),
            &d.keep_verbal_subset.relative_directions,
        );
        self.form_verbal_keep_instruction_phrase(
            phrase_id,
            &relative_dir,
            &street_names,
            &exit_number_sign,
            &toward_sign,
        )
    }

    /// `FormVerbalKeepInstruction(uint8_t phrase_id, ...)`
    pub fn form_verbal_keep_instruction_phrase(
        &mut self,
        phrase_id: u8,
        relative_dir: &str,
        street_names: &str,
        exit_number_sign: &str,
        toward_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&self.dictionary.keep_verbal_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, relative_dir);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, exit_number_sign);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, toward_sign);

        self.finish(instruction)
    }

    pub fn form_keep_to_stay_on_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
        // "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
        // "2": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
        // "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>
        // toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.keep_to_stay_on_subset.empty_street_name_labels),
            true,
            element_max_count,
            "/",
            None,
        );

        // If they exist, process guide toward signs
        // else use exit toward signs
        let mut toward_sign = String::new();
        if maneuver.has_guide_toward_sign() {
            // Assign guide sign
            toward_sign = maneuver.signs().get_guide_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        } else if maneuver.has_exit_toward_sign() {
            toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
            );
        }

        // Determine which phrase to use
        let mut exit_number_sign = String::new();
        let mut phrase_id: u8 = 0;
        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver
                .signs()
                .get_exit_number_string(0, false, "/", None, None);
        }
        if !toward_sign.is_empty() {
            phrase_id += 2;
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.keep_to_stay_on_subset.phrases, phrase_id);

        // Replace phrase tags with values
        let relative_dir = self.form_relative_three_direction(
            maneuver.r#type(),
            &d.keep_to_stay_on_subset.relative_directions,
        );
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, &relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, &exit_number_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &toward_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_keep_to_stay_on_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.keep_to_stay_on_verbal_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        let relative_dir = self.form_relative_three_direction(
            maneuver.r#type(),
            &d.keep_to_stay_on_verbal_subset.relative_directions,
        );
        self.form_verbal_keep_to_stay_on_instruction_phrase(0, &relative_dir, &street_names, "", "")
    }

    pub fn form_verbal_keep_to_stay_on_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES>.",
        // "1": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>.",
        // "2": "Keep <RELATIVE_DIRECTION> to stay on <STREET_NAMES> toward <TOWARD_SIGN>.",
        // "3": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> to stay on <STREET_NAMES>
        // toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.keep_to_stay_on_verbal_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // If they exist, process guide toward signs
        // else use exit toward signs
        let mut toward_sign = String::new();
        if maneuver.has_guide_toward_sign() {
            // Assign guide sign
            toward_sign = maneuver.signs().get_guide_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        } else if maneuver.has_exit_toward_sign() {
            toward_sign = maneuver.signs().get_exit_toward_string(
                element_max_count,
                limit_by_consecutive_count,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }

        // Determine which phrase to use
        let mut exit_number_sign = String::new();
        let mut phrase_id: u8 = 0;
        if maneuver.has_exit_number_sign() {
            phrase_id += 1;
            // Assign number sign
            exit_number_sign = maneuver.signs().get_exit_number_string(
                0,
                false,
                delim,
                maneuver.verbal_formatter(),
                self.markup(),
            );
        }
        if !toward_sign.is_empty() {
            phrase_id += 2;
        }

        let relative_dir = self.form_relative_three_direction(
            maneuver.r#type(),
            &d.keep_to_stay_on_verbal_subset.relative_directions,
        );
        self.form_verbal_keep_to_stay_on_instruction_phrase(
            phrase_id,
            &relative_dir,
            &street_names,
            &exit_number_sign,
            &toward_sign,
        )
    }

    /// `FormVerbalKeepToStayOnInstruction(uint8_t phrase_id, ...)`; C++ defaults the last two
    /// arguments to "".
    pub fn form_verbal_keep_to_stay_on_instruction_phrase(
        &mut self,
        phrase_id: u8,
        relative_dir: &str,
        street_name: &str,
        exit_number_sign: &str,
        toward_sign: &str,
    ) -> String {
        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(
            &self.dictionary.keep_to_stay_on_verbal_subset.phrases,
            phrase_id,
        );

        // Replace phrase tags with values
        replace_all(&mut instruction, K_RELATIVE_DIRECTION_TAG, relative_dir);
        replace_all(&mut instruction, K_STREET_NAMES_TAG, street_name);
        replace_all(&mut instruction, K_NUMBER_SIGN_TAG, exit_number_sign);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, toward_sign);

        self.finish(instruction)
    }

    pub fn form_merge_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
    ) -> String {
        // "0": "Merge."
        // "1": "Merge <RELATIVE_DIRECTION>."
        // "2": "Merge onto <STREET_NAMES>."
        // "3": "Merge <RELATIVE_DIRECTION> onto <STREET_NAMES>."
        // "4": "Merge toward <TOWARD_SIGN>."
        // "5": "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.merge_subset.empty_street_name_labels),
            true,
            0,
            "/",
            None,
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if !street_names.is_empty() {
            // Street names take priority over toward phrase
            phrase_id = 2;
        } else if maneuver.has_guide_sign() {
            // Use toward phrase if street names is empty
            phrase_id = 4;
            // Assign guide sign
            guide_sign = maneuver.signs().get_guide_string(
                element_max_count,
                limit_by_consecutive_count,
                "/",
                None,
                None,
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
                &d.merge_subset.relative_directions,
            );
        }

        // Set instruction to the determined tagged phrase
        let mut instruction = phrase(&d.merge_subset.phrases, phrase_id);

        // Replace phrase tags with values
        replace_all(
            &mut instruction,
            K_RELATIVE_DIRECTION_TAG,
            &relative_direction,
        );
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }

    pub fn form_verbal_alert_merge_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Merge."
        // "1": "Merge <RELATIVE_DIRECTION>."
        // "2": "Merge onto <STREET_NAMES>."
        // "3": "Merge <RELATIVE_DIRECTION> onto <STREET_NAMES>."
        // "4": "Merge toward <TOWARD_SIGN>."
        // "5": "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        self.form_verbal_merge_instruction(
            maneuver,
            limit_by_consecutive_count,
            element_max_count,
            delim,
        )
    }

    pub fn form_verbal_merge_instruction(
        &mut self,
        maneuver: &mut Maneuver,
        limit_by_consecutive_count: bool,
        element_max_count: u32,
        delim: &str,
    ) -> String {
        // "0": "Merge."
        // "1": "Merge <RELATIVE_DIRECTION>."
        // "2": "Merge onto <STREET_NAMES>."
        // "3": "Merge <RELATIVE_DIRECTION> onto <STREET_NAMES>."
        // "4": "Merge toward <TOWARD_SIGN>."
        // "5": "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
        let d = self.dictionary;

        // Assign the street names
        let street_names = self.form_street_names(
            maneuver,
            maneuver.street_names(),
            Some(&d.merge_verbal_subset.empty_street_name_labels),
            true,
            element_max_count,
            delim,
            maneuver.verbal_formatter(),
        );

        // Determine which phrase to use
        let mut phrase_id: u8 = 0;
        let mut guide_sign = String::new();

        if !street_names.is_empty() {
            // Street names take priority over toward phrase
            phrase_id = 2;
        } else if maneuver.has_guide_sign() {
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
        replace_all(&mut instruction, K_STREET_NAMES_TAG, &street_names);
        replace_all(&mut instruction, K_TOWARD_SIGN_TAG, &guide_sign);

        self.finish(instruction)
    }
}
