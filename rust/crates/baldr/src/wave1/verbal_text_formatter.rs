//! Port of `verbal_text_formatter.h`, `verbal_text_formatter_us.h`, `verbal_text_formatter_us_co.h`,
//! `verbal_text_formatter_us_tx.h`, `verbal_text_formatter_factory.h` (+ their `.cc`).
//!
//! Upstream uses `std::regex` (ECMAScript, `char` based, classic locale). The patterns are compiled
//! here as byte regexes with Unicode disabled, which gives the same ASCII `\d`, `\D`, `\b`,
//! `[[:alpha:]]` and case folding over the UTF-8 bytes; both engines are leftmost-first.

use std::sync::OnceLock;

use regex::bytes::{Captures, Regex};

use super::streetname::StreetName;

/// The odin markup formatter hook used for phoneme markup (`odin::MarkupFormatter`).
pub trait MarkupFormatter {
    /// Phoneme markup for a street name, if it has a pronunciation and markup is enabled.
    fn format_phoneme_element(&self, street_name: &StreetName) -> Option<String>;
}

/// Which formatter subclass this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormatterKind {
    /// `VerbalTextFormatter`
    Base,
    /// `VerbalTextFormatterUs`
    Us,
    /// `VerbalTextFormatterUsCo`
    UsCo,
    /// `VerbalTextFormatterUsTx`
    UsTx,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerbalTextFormatter {
    kind: FormatterKind,
    country_code: String,
    state_code: String,
}

fn build(pattern: &str, icase: bool) -> Regex {
    let flags = if icase { "(?i-u)" } else { "(?-u)" };
    Regex::new(&format!("{flags}{pattern}"))
        .unwrap_or_else(|e| panic!("invalid regex {pattern}: {e}"))
}

/// `$n` (ECMAScript format) to the `${n}` syntax of the regex crate.
fn fmt(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len() + 8);
    let b = pattern.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'$' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            out.push_str("${");
            out.push(b[i + 1] as char);
            out.push('}');
            i += 2;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

struct Rule {
    re: Regex,
    out: String,
}

fn rules(list: &[(&str, bool, &str)]) -> Vec<Rule> {
    list.iter()
        .map(|(p, icase, o)| Rule {
            re: build(p, *icase),
            out: fmt(o),
        })
        .collect()
}

fn replace(re: &Regex, source: &str, out: &str) -> String {
    let r = re.replace_all(source.as_bytes(), out.as_bytes());
    String::from_utf8(r.into_owned())
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

struct Patterns {
    number_split: Regex,
    us_number_split: Regex,
    interstate: Rule,
    us_highway: Rule,
    leading_oh: Rule,
    thousand: Vec<Rule>,
    hundred: Vec<Rule>,
    states: Vec<Rule>,
    counties: Vec<Rule>,
    colorado: Rule,
    fm: Rule,
    rm: Rule,
}

#[allow(clippy::too_many_lines)]
fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| {
        let one = |p: &str, icase: bool, o: &str| Rule {
            re: build(p, icase),
            out: fmt(o),
        };
        Patterns {
            number_split: build(r"(\D*)(\d+)(\D*)", false),
            us_number_split: build(r"(\D*)(\d+)(st|nd|rd|th)?(\D*)", true),
            interstate: one(r"(\bI)([ -])(H)?(\d{1,3})", true, "Interstate $3$4"),
            us_highway: one(r"(\bUS)([ -])(Highway )?(\d{1,3})", true, "U.S. $3$4"),
            leading_oh: one(r"( )(0)([1-9])", false, "$1o$3"),
            thousand: rules(&[
                (r"(^|\D)([1-9]{1,2})(000$)", false, "$1$2 thousand"),
                (r"(^|\D)([1-9]{1,2})(000th)", true, "$1$2 thousandth"),
                (r"(^|\D)([1-9]{1,2})(000)( |-)", false, "$1$2 thousand "),
                (r"(^|\D)([1-9]{1,2})(000)(\D)", false, "$1$2 thousand $4"),
            ]),
            hundred: rules(&[
                (r"(^|\D)([1-9]{1,2})(00$)", false, "$1$2 hundred"),
                (r"(^|\D)([1-9]{1,2})(00th)", true, "$1$2 hundredth"),
                (r"(^|\D)([1-9]{1,2})(00)( |-)", false, "$1$2 hundred "),
                (r"(^|\D)([1-9]{1,2})(00)(\D)", false, "$1$2 hundred $4"),
            ]),
            states: rules(&[
                (r"(\bSR)([ -])?(\d{1,4})", true, "State Route $3"),
                (r"(\bSH)([ -])?(\d{1,4})", true, "State Highway $3"),
                (r"(\bCA)([ -])(\d{1,3})", true, "California $3"),
                (r"(\bTX)([ -])(\d{1,3})", true, "Texas $3"),
                (r"(\bFL)([ -])(A)?(\d{1,3})", true, "Florida $3$4"),
                (r"(\bNY)([ -])(\d{1,3})", true, "New York $3"),
                (r"(\bIL)([ -])(\d{1,3})", true, "Illinois $3"),
                (r"(\bPA)([ -])(\d{1,3})", true, "Pennsylvania $3"),
                (r"(\bOH)([ -])(\d{1,3})", true, "Ohio $3"),
                (r"(\bGA)([ -])(\d{1,3})", true, "Georgia $3"),
                (r"(\bNC)([ -])(\d{1,3})", true, "North Carolina $3"),
                (r"(\bM)([ -])(\d{1,3})", true, "Michigan $3"),
                (r"(\bNJ)([ -])(\d{1,3})", true, "New Jersey $3"),
                (r"(\bVA)([ -])(\d{1,3})", true, "Virginia $3"),
                (r"(\bWA)([ -])(\d{1,3})", true, "Washington $3"),
                (r"(\bMA)([ -])(\d{1,3})", true, "Massachusetts $3"),
                (r"(\bAZ)([ -])(\d{1,3})", true, "Arizona $3"),
                (r"(\bIN)([ -])(\d{1,3})", true, "Indiana $3"),
                (r"(\bTN)([ -])(\d{1,3})", true, "Tennessee $3"),
                (r"(\bMO)([ -])(\d{1,3})", true, "Missouri $3"),
                (r"(\bMO)([ -])([[:alpha:]]{1,2}\b)", true, "Missouri $3"),
                (r"(\bMD)([ -])(\d{1,3})", true, "Maryland $3"),
                (r"(\bWI)([ -])(\d{1,3})", true, "Wisconsin $3"),
                (r"(\bMN)([ -])(\d{1,3})", true, "Minnesota $3"),
                (r"(\bAL)([ -])(\d{1,3})", true, "Alabama $3"),
                (r"(\bSC)([ -])(\d{1,3})", true, "South Carolina $3"),
                (r"(\bLA)([ -])(\d{1,4})", true, "Louisiana $3"),
                (r"(\bKY)([ -])(\d{1,4})", true, "Kentucky $3"),
                (r"(\bOR)([ -])(\d{1,3})", true, "Oregon $3"),
                (r"(\bOK)([ -])(\d{1,3})", true, "Oklahoma $3"),
                (r"(\bCT)([ -])(\d{1,3})", true, "Connecticut $3"),
                (r"(\bIA)([ -])(\d{1,3})", true, "Iowa $3"),
                (r"(\bMS)([ -])(\d{1,3})", true, "Mississippi $3"),
                (r"(\bAR)([ -])(\d{1,3})", true, "Arkansas $3"),
                (r"(\bUT)([ -])(\d{1,3})", true, "Utah $3"),
                (r"(\bKS)([ -])(\d{1,3})", true, "Kansas $3"),
                (r"(\bNV)([ -])(\d{1,3})", true, "Nevada $3"),
                (r"(\bNM)([ -])(\d{1,4})", true, "New Mexico $3"),
                (r"(\bNE)([ -])(\d{1,3})", true, "Nebraska $3"),
                (r"(\bWV)([ -])(\d{1,3})", true, "West Virginia $3"),
                (r"(\bID)([ -])(\d{1,3})", true, "Idaho $3"),
                (r"(\bHI)([ -])(\d{1,4})", true, "Hawaii $3"),
                (r"(\bME)([ -])(\d{1,3})", true, "Maine $3"),
                (r"(\bNH)([ -])(\d{1,3})", true, "New Hampshire $3"),
                (r"(\bRI)([ -])(\d{1,3})", true, "Rhode Island $3"),
                (r"(\bMT)([ -])(\d{1,3})", true, "Montana $3"),
                (r"(\bDE)([ -])(\d{1,3})", true, "Delaware $3"),
                (r"(\bSD)([ -])(\d{1,4})", true, "South Dakota $3"),
                (r"(\bND)([ -])(\d{1,4})", true, "North Dakota $3"),
                (r"(\bAK)([ -])(\d{1,3})", true, "Alaska $3"),
                (r"(\bDC)([ -])(\d{1,3})", true, "D C $3"),
                (r"(\bVT)([ -])(\d{1,3})", true, "Vermont $3"),
                (r"(\bWY)([ -])(\d{1,3})", true, "Wyoming $3"),
            ]),
            counties: rules(&[
                (
                    r"(\bCR)(\d{1,4})([[:alpha:]]{1,2})?\b",
                    true,
                    "County Route $2$3",
                ),
                (
                    r"(\bCR)([ -])([[:alpha:]]{1,2})?(\d{1,4})([[:alpha:]]{1,2})?\b",
                    true,
                    "County Route $3$4$5",
                ),
                (r"(\bCR)([ -])([[:alpha:]]{1,2})\b", true, "County Route $3"),
                (
                    r"(\bC R)(\d{1,4})([[:alpha:]]{1,2})?\b",
                    true,
                    "County Route $2$3",
                ),
                (
                    r"(\bC R)([ -])([[:alpha:]]{1,2})?(\d{1,4})([[:alpha:]]{1,2})?\b",
                    true,
                    "County Route $3$4$5",
                ),
                (
                    r"(\bC R)([ -])([[:alpha:]]{1,2})\b",
                    true,
                    "County Route $3",
                ),
                (
                    r"(\bCO)([ -])?(\d{1,4})([[:alpha:]]{1,2})?\b",
                    true,
                    "County Road $3$4",
                ),
            ]),
            colorado: one(r"(\bCO)([ -])(\d{1,3})", true, "Colorado $3"),
            fm: one(
                r"(\bF[ -]?M)([ -])?(\d{1,4})",
                true,
                "Farm to Market Road $3",
            ),
            rm: one(
                r"(\bR[ -]?M)([ -])?(\d{1,4})",
                true,
                "Ranch to Market Road $3",
            ),
        }
    })
}

fn group(m: &Captures<'_>, i: usize) -> Option<String> {
    m.get(i)
        .map(|g| String::from_utf8_lossy(g.as_bytes()).into_owned())
}

fn split_digits(num: &str) -> String {
    let mut num: Vec<u8> = num.as_bytes().to_vec();
    let step = 2;
    let mut i = if num.len().is_multiple_of(2) {
        step
    } else {
        step - 1
    };
    while i < num.len() {
        num.insert(i, b' ');
        i += step + 1;
    }
    String::from_utf8(num).unwrap_or_default()
}

impl VerbalTextFormatter {
    #[must_use]
    pub fn new(kind: FormatterKind, country_code: &str, state_code: &str) -> Self {
        Self {
            kind,
            country_code: country_code.to_string(),
            state_code: state_code.to_string(),
        }
    }

    #[must_use]
    pub fn kind(&self) -> FormatterKind {
        self.kind
    }

    #[must_use]
    pub fn country_code(&self) -> &str {
        &self.country_code
    }

    #[must_use]
    pub fn state_code(&self) -> &str {
        &self.state_code
    }

    fn is_us(&self) -> bool {
        self.kind != FormatterKind::Base
    }

    /// `Format(street_name, markup_formatter)`
    #[must_use]
    pub fn format_street_name(
        &self,
        street_name: &StreetName,
        markup_formatter: Option<&dyn MarkupFormatter>,
    ) -> String {
        if let Some(markup) = markup_formatter {
            if let Some(phoneme) = markup.format_phoneme_element(street_name) {
                return phoneme;
            }
        }
        self.format(street_name.value())
    }

    /// `Format(sign, markup_formatter)`: `phoneme_markup` is the markup formatter's result for the
    /// sign (odin owns the sign type).
    #[must_use]
    pub fn format_sign(&self, sign_text: &str, phoneme_markup: Option<String>) -> String {
        phoneme_markup.unwrap_or_else(|| self.format(sign_text))
    }

    /// `Format(text)`
    #[must_use]
    pub fn format(&self, text: &str) -> String {
        match self.kind {
            FormatterKind::Base => text.to_string(),
            FormatterKind::Us | FormatterKind::UsCo => self.format_us(text),
            FormatterKind::UsTx => {
                let verbal_text = self.form_fm_tts(text);
                let verbal_text = self.form_rm_tts(&verbal_text);
                self.format_us(&verbal_text)
            }
        }
    }

    fn format_us(&self, text: &str) -> String {
        let t = self.form_interstate_tts(text);
        let t = self.form_us_highway_tts(&t);
        let t = self.process_states_tts(&t);
        let t = self.process_countys_tts(&t);
        let t = self.process_thousand_tts(&t);
        let t = self.process_hundred_tts(&t);
        let t = self.form_number_split_tts(&t);
        self.form_leading_oh_tts(&t)
    }

    #[must_use]
    pub fn process_number_split_match(&self, m: &Captures<'_>) -> String {
        let mut tts = String::new();
        if self.is_us() {
            if let Some(g) = group(m, 1) {
                tts.push_str(&g);
            }
            // a number with st, nd, rd, th appended is not split
            if let Some(suffix) = group(m, 3) {
                tts.push_str(&group(m, 2).unwrap_or_default());
                tts.push_str(&suffix);
            } else {
                tts.push_str(&split_digits(&group(m, 2).unwrap_or_default()));
            }
            if let Some(g) = group(m, 4) {
                tts.push_str(&g);
            }
        } else {
            if let Some(g) = group(m, 1) {
                tts.push_str(&g);
            }
            tts.push_str(&split_digits(&group(m, 2).unwrap_or_default()));
            if let Some(g) = group(m, 3) {
                tts.push_str(&g);
            }
        }
        tts
    }

    #[must_use]
    pub fn form_number_split_tts(&self, source: &str) -> String {
        let p = patterns();
        let re = if self.is_us() {
            &p.us_number_split
        } else {
            &p.number_split
        };
        let mut tts = String::new();
        for m in re.captures_iter(source.as_bytes()) {
            tts.push_str(&self.process_number_split_match(&m));
        }
        if tts.is_empty() {
            source.to_string()
        } else {
            tts
        }
    }

    #[must_use]
    pub fn form_interstate_tts(&self, source: &str) -> String {
        let r = &patterns().interstate;
        replace(&r.re, source, &r.out)
    }

    #[must_use]
    pub fn form_us_highway_tts(&self, source: &str) -> String {
        let r = &patterns().us_highway;
        replace(&r.re, source, &r.out)
    }

    #[must_use]
    pub fn process_states_tts(&self, source: &str) -> String {
        let p = patterns();
        if self.kind == FormatterKind::UsCo {
            if let Some(tts) = Self::form_state_tts(source, &p.colorado) {
                return tts;
            }
        }
        for rule in &p.states {
            if let Some(tts) = Self::form_state_tts(source, rule) {
                return tts;
            }
        }
        source.to_string()
    }

    fn form_state_tts(source: &str, rule: &Rule) -> Option<String> {
        let tts = replace(&rule.re, source, &rule.out);
        (tts != source).then_some(tts)
    }

    #[must_use]
    pub fn process_countys_tts(&self, source: &str) -> String {
        for rule in &patterns().counties {
            let tts = replace(&rule.re, source, &rule.out);
            if tts != source {
                return tts;
            }
        }
        source.to_string()
    }

    #[must_use]
    pub fn process_thousand_tts(&self, source: &str) -> String {
        patterns()
            .thousand
            .iter()
            .fold(source.to_string(), |tts, r| replace(&r.re, &tts, &r.out))
    }

    #[must_use]
    pub fn process_hundred_tts(&self, source: &str) -> String {
        patterns()
            .hundred
            .iter()
            .fold(source.to_string(), |tts, r| replace(&r.re, &tts, &r.out))
    }

    #[must_use]
    pub fn form_leading_oh_tts(&self, source: &str) -> String {
        let r = &patterns().leading_oh;
        replace(&r.re, source, &r.out)
    }

    #[must_use]
    pub fn form_fm_tts(&self, source: &str) -> String {
        let r = &patterns().fm;
        replace(&r.re, source, &r.out)
    }

    #[must_use]
    pub fn form_rm_tts(&self, source: &str) -> String {
        let r = &patterns().rm;
        replace(&r.re, source, &r.out)
    }
}

/// `VerbalTextFormatterFactory`
pub struct VerbalTextFormatterFactory;

impl VerbalTextFormatterFactory {
    #[must_use]
    pub fn create(country_code: &str, state_code: &str) -> VerbalTextFormatter {
        let kind = if country_code == "US" {
            match state_code {
                "TX" => FormatterKind::UsTx,
                "CO" => FormatterKind::UsCo,
                _ => FormatterKind::Us,
            }
        } else {
            FormatterKind::Base
        };
        VerbalTextFormatter::new(kind, country_code, state_code)
    }
}
