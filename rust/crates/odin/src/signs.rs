//! Port of `valhalla/odin/signs.h` / `src/odin/signs.cc`.
//!
//! The C++ `const MarkupFormatter*` parameters take any [`MarkupFormatter`] (odin's
//! `MarkupFormatter` implements it); a sign is formatted through its street-name form, which is
//! the same `(text, pronunciation)` path C++ uses for signs.

use baldr::verbal_text_formatter::{MarkupFormatter, VerbalTextFormatter};

use crate::sign::Sign;

/// The number of guide sign types (i.e. branch and toward)
const K_NUMBER_OF_GUIDE_SIGN_TYPES: u32 = 2;

/// The exit and guide signs of a maneuver.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signs {
    exit_number_list: Vec<Sign>,
    exit_branch_list: Vec<Sign>,
    exit_toward_list: Vec<Sign>,
    exit_name_list: Vec<Sign>,
    guide_branch_list: Vec<Sign>,
    guide_toward_list: Vec<Sign>,
    junction_name_list: Vec<Sign>,
}

fn format_sign(
    sign: &Sign,
    verbal_formatter: Option<&VerbalTextFormatter>,
    markup_formatter: Option<&dyn MarkupFormatter>,
) -> String {
    match verbal_formatter {
        Some(vf) => vf.format_sign(
            sign.text(),
            markup_formatter.and_then(|m| m.format_phoneme_element(&sign.as_street_name())),
        ),
        None => sign.text().to_string(),
    }
}

impl Signs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sort signs by descending consecutive count. libstdc++'s `std::sort` is an insertion sort
    /// (stable) for the short sign lists odin produces, so a stable sort keeps the same order.
    pub fn sort(signs: &mut [Sign]) {
        signs.sort_by_key(|s| std::cmp::Reverse(s.consecutive_count()));
    }

    pub fn count_and_sort(prev_signs: &mut [Sign], curr_signs: &mut [Sign]) {
        // Increment count for consecutive exit signs
        for curr_sign in curr_signs.iter_mut() {
            for prev_sign in prev_signs.iter_mut() {
                if curr_sign.text() == prev_sign.text() {
                    curr_sign.set_consecutive_count(curr_sign.consecutive_count() + 1);
                    prev_sign.set_consecutive_count(curr_sign.consecutive_count());
                }
            }
        }

        Self::sort(prev_signs);
        Self::sort(curr_signs);
    }

    pub fn trim_signs(
        signs: &[Sign],
        max_count: u32,
        limit_by_consecutive_count: bool,
    ) -> Vec<Sign> {
        let mut trimmed_signs = Vec::new();
        let mut count: u32 = 0;
        let mut consecutive_count: u32 = 0;

        for sign in signs {
            // If supplied, limit by max count
            if (max_count > 0) && (count == max_count) {
                break;
            }

            if limit_by_consecutive_count {
                if count == 0 {
                    consecutive_count = sign.consecutive_count();
                } else if sign.consecutive_count() != consecutive_count {
                    // Only the most consistent information is displayed
                    break;
                }
            }

            trimmed_signs.push(sign.clone());
            count += 1;
        }
        trimmed_signs
    }

    pub fn exit_number_list(&self) -> &Vec<Sign> {
        &self.exit_number_list
    }

    pub fn mutable_exit_number_list(&mut self) -> &mut Vec<Sign> {
        &mut self.exit_number_list
    }

    pub fn get_exit_number_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.exit_number_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn exit_branch_list(&self) -> &Vec<Sign> {
        &self.exit_branch_list
    }

    pub fn mutable_exit_branch_list(&mut self) -> &mut Vec<Sign> {
        &mut self.exit_branch_list
    }

    pub fn get_exit_branch_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.exit_branch_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn exit_toward_list(&self) -> &Vec<Sign> {
        &self.exit_toward_list
    }

    pub fn mutable_exit_toward_list(&mut self) -> &mut Vec<Sign> {
        &mut self.exit_toward_list
    }

    pub fn get_exit_toward_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.exit_toward_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn exit_name_list(&self) -> &Vec<Sign> {
        &self.exit_name_list
    }

    pub fn mutable_exit_name_list(&mut self) -> &mut Vec<Sign> {
        &mut self.exit_name_list
    }

    pub fn get_exit_name_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.exit_name_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn guide_branch_list(&self) -> &Vec<Sign> {
        &self.guide_branch_list
    }

    pub fn mutable_guide_branch_list(&mut self) -> &mut Vec<Sign> {
        &mut self.guide_branch_list
    }

    pub fn get_guide_branch_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.guide_branch_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn guide_toward_list(&self) -> &Vec<Sign> {
        &self.guide_toward_list
    }

    pub fn mutable_guide_toward_list(&mut self) -> &mut Vec<Sign> {
        &mut self.guide_toward_list
    }

    pub fn get_guide_toward_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.guide_toward_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    /// Like [`Self::get_guide_string`] but returns the merged guide signs; keep the two in sync.
    pub fn get_guide_signs(&self, max_count: u32, limit_by_consecutive_count: bool) -> Vec<Sign> {
        // With both branch and toward and a max count other than 1, split between the two
        if self.has_guide_branch() && self.has_guide_toward() && (max_count != 1) {
            // Round using floating point division
            let mut guide_signs = Self::trim_signs(
                &self.guide_branch_list,
                (max_count as f32 / K_NUMBER_OF_GUIDE_SIGN_TYPES as f32).round() as u32,
                limit_by_consecutive_count,
            );
            // Truncate using integer division
            guide_signs.extend(Self::trim_signs(
                &self.guide_toward_list,
                max_count / K_NUMBER_OF_GUIDE_SIGN_TYPES,
                limit_by_consecutive_count,
            ));
            guide_signs
        } else if self.has_guide_branch() {
            Self::trim_signs(
                &self.guide_branch_list,
                max_count,
                limit_by_consecutive_count,
            )
        } else if self.has_guide_toward() {
            Self::trim_signs(
                &self.guide_toward_list,
                max_count,
                limit_by_consecutive_count,
            )
        } else {
            Vec::new()
        }
    }

    pub fn get_guide_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        // With both branch and toward and an unlimited or >1 max count, split between the two
        if self.has_guide_branch()
            && self.has_guide_toward()
            && ((max_count == 0) || (max_count > 1))
        {
            // Round using floating point division
            let guide_branch = self.get_guide_branch_string(
                (max_count as f32 / K_NUMBER_OF_GUIDE_SIGN_TYPES as f32).round() as u32,
                limit_by_consecutive_count,
                delim,
                verbal_formatter,
                markup_formatter,
            );
            // Truncate using integer division
            let guide_toward = self.get_guide_toward_string(
                max_count / K_NUMBER_OF_GUIDE_SIGN_TYPES,
                limit_by_consecutive_count,
                delim,
                verbal_formatter,
                markup_formatter,
            );
            format!("{guide_branch}{delim}{guide_toward}")
        } else if self.has_guide_branch() {
            self.get_guide_branch_string(
                max_count,
                limit_by_consecutive_count,
                delim,
                verbal_formatter,
                markup_formatter,
            )
        } else if self.has_guide_toward() {
            self.get_guide_toward_string(
                max_count,
                limit_by_consecutive_count,
                delim,
                verbal_formatter,
                markup_formatter,
            )
        } else {
            String::new()
        }
    }

    pub fn junction_name_list(&self) -> &Vec<Sign> {
        &self.junction_name_list
    }

    pub fn mutable_junction_name_list(&mut self) -> &mut Vec<Sign> {
        &mut self.junction_name_list
    }

    pub fn get_junction_name_string(
        &self,
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        Self::list_to_string(
            &self.junction_name_list,
            max_count,
            limit_by_consecutive_count,
            delim,
            verbal_formatter,
            markup_formatter,
        )
    }

    pub fn has_exit(&self) -> bool {
        self.has_exit_number()
            || self.has_exit_branch()
            || self.has_exit_toward()
            || self.has_exit_name()
    }

    pub fn has_exit_number(&self) -> bool {
        !self.exit_number_list.is_empty()
    }

    pub fn has_exit_branch(&self) -> bool {
        !self.exit_branch_list.is_empty()
    }

    pub fn has_exit_toward(&self) -> bool {
        !self.exit_toward_list.is_empty()
    }

    pub fn has_exit_name(&self) -> bool {
        !self.exit_name_list.is_empty()
    }

    pub fn has_guide(&self) -> bool {
        self.has_guide_branch() || self.has_guide_toward()
    }

    pub fn has_guide_branch(&self) -> bool {
        !self.guide_branch_list.is_empty()
    }

    pub fn has_guide_toward(&self) -> bool {
        !self.guide_toward_list.is_empty()
    }

    pub fn has_junction_name(&self) -> bool {
        !self.junction_name_list.is_empty()
    }

    pub fn to_parameter_string(&self) -> String {
        [
            &self.exit_number_list,
            &self.exit_branch_list,
            &self.exit_toward_list,
            &self.exit_name_list,
            &self.guide_branch_list,
            &self.guide_toward_list,
            &self.junction_name_list,
        ]
        .iter()
        .map(|l| Self::list_to_parameter_string(l))
        .collect::<Vec<_>>()
        .join(", ")
    }

    /// Like [`Self::trim_signs`] but joins the text; keep the two in sync.
    fn list_to_string(
        signs: &[Sign],
        max_count: u32,
        limit_by_consecutive_count: bool,
        delim: &str,
        verbal_formatter: Option<&VerbalTextFormatter>,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        let mut sign_string = String::new();
        let mut count: u32 = 0;
        let mut consecutive_count: u32 = u32::MAX;

        for sign in signs {
            // If supplied, limit by max count
            if (max_count > 0) && (count == max_count) {
                break;
            }

            if limit_by_consecutive_count {
                if count == 0 {
                    consecutive_count = sign.consecutive_count();
                } else if sign.consecutive_count() != consecutive_count {
                    // Only the most consistent information is displayed
                    break;
                }
            }

            if !sign_string.is_empty() {
                sign_string.push_str(delim);
            }

            sign_string.push_str(&format_sign(sign, verbal_formatter, markup_formatter));
            count += 1;
        }

        sign_string
    }

    fn list_to_parameter_string(signs: &[Sign]) -> String {
        let param_list = signs
            .iter()
            .map(Sign::to_parameter_string)
            .collect::<Vec<_>>()
            .join(", ");
        format!("{{ {param_list} }}")
    }
}

impl std::fmt::Display for Signs {
    /// `Signs::ToString`
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exit_numbers={} | exit_onto_streets={} | exit_toward_locations={} | exit_names={} \
             | guide_onto_streets={} | guide_toward_locations={} | junction_names={}",
            self.get_exit_number_string(0, false, "/", None, None),
            self.get_exit_branch_string(0, false, "/", None, None),
            self.get_exit_toward_string(0, false, "/", None, None),
            self.get_exit_name_string(0, false, "/", None, None),
            self.get_guide_branch_string(0, false, "/", None, None),
            self.get_guide_toward_string(0, false, "/", None, None),
            self.get_junction_name_string(0, false, "/", None, None),
        )
    }
}
