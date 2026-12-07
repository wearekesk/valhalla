//! Port of `src/loki/street_name.cc`: street name hint scoring.
//!
//! utf8proc's `COMPAT | DECOMPOSE | CASEFOLD` per-codepoint decomposition is reproduced with
//! `caseless` (full default case folding) and `unicode-normalization` (NFKD), applied
//! recursively like `utf8proc_decompose_char`. Its general categories come from
//! `unicode-general-category`.

use std::collections::HashMap;

use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::char::decompose_compatible;

/// `(name, is route number)` as returned by `EdgeInfo::GetNames(bool)`.
pub type Names = Vec<(String, bool)>;

/// Only the diacritics of Latin, Greek and Cyrillic; the marks of other scripts carry vowels.
fn is_diacritic(codepoint: u32) -> bool {
    (0x0300..=0x036F).contains(&codepoint)
}

/// Letters, marks and numbers: `UTF8PROC_CATEGORY_LU <= category <= UTF8PROC_CATEGORY_NO`.
fn is_alphanumeric(c: char) -> bool {
    use GeneralCategory as G;
    matches!(
        get_general_category(c),
        G::UppercaseLetter
            | G::LowercaseLetter
            | G::TitlecaseLetter
            | G::ModifierLetter
            | G::OtherLetter
            | G::NonspacingMark
            | G::SpacingMark
            | G::EnclosingMark
            | G::DecimalNumber
            | G::LetterNumber
            | G::OtherNumber
    )
}

/// Lowercase ASCII forms of the Latin letters that don't decompose in utf8proc, sorted by
/// codepoint. Only lowercase forms are listed, case folding happens first.
const K_DECOMPOSE_EXTRA: [(u32, &str); 76] = [
    (0x00E6, "ae"),
    (0x00F0, "d"),
    (0x00F8, "o"),
    (0x00FE, "th"),
    (0x0111, "d"),
    (0x0127, "h"),
    (0x0131, "i"),
    (0x0138, "k"),
    (0x0142, "l"),
    (0x014B, "ng"),
    (0x0153, "oe"),
    (0x0167, "t"),
    (0x0180, "b"),
    (0x0183, "b"),
    (0x0188, "c"),
    (0x018C, "d"),
    (0x018D, "d"),
    (0x0192, "f"),
    (0x0195, "hv"),
    (0x0199, "k"),
    (0x019A, "l"),
    (0x019B, "l"),
    (0x019E, "n"),
    (0x01A3, "oi"),
    (0x01A5, "p"),
    (0x01AA, "s"),
    (0x01AB, "t"),
    (0x01AD, "t"),
    (0x01B4, "y"),
    (0x01B6, "z"),
    (0x01B9, "z"),
    (0x01BA, "z"),
    (0x01BF, "w"),
    (0x01DD, "e"),
    (0x01E5, "g"),
    (0x021D, "gh"),
    (0x0221, "d"),
    (0x0223, "ou"),
    (0x0225, "z"),
    (0x0234, "l"),
    (0x0235, "n"),
    (0x0236, "t"),
    (0x0237, "j"),
    (0x0238, "db"),
    (0x0239, "qp"),
    (0x023C, "c"),
    (0x023F, "s"),
    (0x0240, "z"),
    (0x0247, "e"),
    (0x0249, "j"),
    (0x024B, "q"),
    (0x024D, "r"),
    (0x024F, "y"),
    (0x0253, "b"),
    (0x0254, "o"),
    (0x0256, "d"),
    (0x0257, "d"),
    (0x0259, "e"),
    (0x025B, "e"),
    (0x0260, "g"),
    (0x0263, "g"),
    (0x0268, "i"),
    (0x0269, "i"),
    (0x026F, "m"),
    (0x0272, "n"),
    (0x0275, "o"),
    (0x0280, "r"),
    (0x0283, "s"),
    (0x0288, "t"),
    (0x0289, "u"),
    (0x028A, "u"),
    (0x028B, "v"),
    (0x028C, "v"),
    (0x0292, "z"),
    (0x2C65, "a"),
    (0x2C66, "t"),
];

/// `utf8proc_decompose_char(c, ..., COMPAT | DECOMPOSE | CASEFOLD)`: case fold, then
/// compatibility decompose, recursively on the results.
fn decompose_char(c: char, out: &mut Vec<char>) {
    let folded: Vec<char> = caseless::default_case_fold_str(c.encode_utf8(&mut [0u8; 4]))
        .chars()
        .collect();
    if folded.len() != 1 || folded[0] != c {
        for f in folded {
            decompose_char(f, out);
        }
        return;
    }
    let mut decomposed = Vec::new();
    decompose_compatible(c, |d| decomposed.push(d));
    if decomposed.len() == 1 && decomposed[0] == c {
        out.push(c);
        return;
    }
    for d in decomposed {
        decompose_char(d, out);
    }
}

/// `utf8proc_iterate`: decodes one codepoint, `None` for a malformed sequence.
fn utf8_iterate(bytes: &[u8]) -> Option<(char, usize)> {
    let b0 = *bytes.first()?;
    let (len, init) = match b0 {
        0x00..=0x7F => return Some((char::from(b0), 1)),
        0xC2..=0xDF => (2, u32::from(b0 & 0x1F)),
        0xE0..=0xEF => (3, u32::from(b0 & 0x0F)),
        0xF0..=0xF4 => (4, u32::from(b0 & 0x07)),
        _ => return None,
    };
    if bytes.len() < len {
        return None;
    }
    let mut cp = init;
    for &b in &bytes[1..len] {
        if b & 0xC0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | u32::from(b & 0x3F);
    }
    // overlong encodings and out of range values
    let min = match len {
        2 => 0x80,
        3 => 0x800,
        _ => 0x10000,
    };
    if cp < min {
        return None;
    }
    char::from_u32(cp).map(|c| (c, len))
}

/// `normalize_name`: lowercases, decomposes and strips non-alphanumeric characters. Malformed
/// UTF-8 bytes are dropped one at a time.
pub fn normalize_name_bytes(name: &[u8]) -> Vec<char> {
    let mut normalized = Vec::new();
    let mut decomposed = Vec::with_capacity(32);
    let mut i = 0usize;
    while i < name.len() {
        let Some((codepoint, read)) = utf8_iterate(&name[i..]) else {
            i += 1;
            continue;
        };
        decomposed.clear();
        decompose_char(codepoint, &mut decomposed);
        // the C++ buffer holds at most 32 codepoints
        if decomposed.len() > 32 {
            i += read;
            continue;
        }
        for &d in &decomposed {
            if !is_alphanumeric(d) || is_diacritic(u32::from(d)) {
                continue;
            }
            match K_DECOMPOSE_EXTRA.binary_search_by_key(&u32::from(d), |e| e.0) {
                Ok(found) => normalized.extend(K_DECOMPOSE_EXTRA[found].1.chars()),
                Err(_) => normalized.push(d),
            }
        }
        i += read;
    }
    normalized
}

/// `normalize_name` over a `&str`.
pub fn normalize_name(name: &str) -> Vec<char> {
    normalize_name_bytes(name.as_bytes())
}

/// Three codepoints of 21 bits each.
type Gram = u64;
const K_GRAM_SIZE: usize = 3;

fn get_trigrams(text: &[char]) -> Vec<Gram> {
    let mut grams = Vec::new();
    let mut i = 0;
    while i + K_GRAM_SIZE <= text.len() {
        grams.push(
            (u64::from(text[i]) << 42) | (u64::from(text[i + 1]) << 21) | u64::from(text[i + 2]),
        );
        i += 1;
    }
    grams.sort_unstable();
    grams
}

/// Inverse document frequency in log space: `ln((N + 1) / max(df, 1))`.
struct GramWeights {
    pool_count_ln: f32,
    pool_gram_frequency: HashMap<Gram, u32>,
}

impl GramWeights {
    fn new(pool_grams: &[Vec<Gram>]) -> Self {
        let mut count = 0usize;
        let mut pool_gram_frequency: HashMap<Gram, u32> = HashMap::new();
        for grams in pool_grams {
            // ignore names too short for a gram
            if grams.is_empty() {
                continue;
            }
            count += 1;
            for i in 0..grams.len() {
                // dedupe grams within a single document
                if i == 0 || grams[i] != grams[i - 1] {
                    *pool_gram_frequency.entry(grams[i]).or_insert(0) += 1;
                }
            }
        }
        Self {
            pool_count_ln: ((count + 1) as f32).ln(),
            pool_gram_frequency,
        }
    }

    fn weight(&self, hint_gram: Gram) -> f32 {
        match self.pool_gram_frequency.get(&hint_gram) {
            None => self.pool_count_ln,
            Some(&df) => self.pool_count_ln - (df as f32).ln(),
        }
    }
}

/// The share of the hint's weight the name covers.
fn score_candidate(hint_grams: &[Gram], hint_weights: &[f32], name_grams: &[Gram]) -> f32 {
    let mut total = 0.0f32;
    let mut shared = 0.0f32;
    let mut it = 0usize;
    for (i, &g) in hint_grams.iter().enumerate() {
        total += hint_weights[i];
        // both are sorted, only hint grams missing from the name are penalized
        it += name_grams[it..].partition_point(|&x| x < g);
        if it < name_grams.len() && name_grams[it] == g {
            shared += hint_weights[i];
            it += 1;
        }
    }
    // total can be 0 if no valid grams in the whole pool
    if total > 0.0 { shared / total } else { 0.0 }
}

/// `score_candidates`: the hint score of each candidate in pool order, 0 meaning nothing shared.
pub fn score_candidates(hint: &str, pool: &[Names]) -> Vec<f32> {
    let mut scores = vec![0.0f32; pool.len()];
    let hint_grams = get_trigrams(&normalize_name(hint));
    if hint_grams.is_empty() {
        return scores;
    }

    // dedupe the names of all candidate edges before building the weights
    let mut document_by_name: HashMap<&str, u32> = HashMap::new();
    let mut pool_grams_unique: Vec<Vec<Gram>> = Vec::new();
    let mut cands_to_grams: Vec<(usize, u32)> = Vec::new();
    for (i, names) in pool.iter().enumerate() {
        for (name, is_ref) in names {
            // refs like A1 need extra logic
            if *is_ref {
                continue;
            }
            let idx = *document_by_name.entry(name.as_str()).or_insert_with(|| {
                pool_grams_unique.push(get_trigrams(&normalize_name(name)));
                (pool_grams_unique.len() - 1) as u32
            });
            cands_to_grams.push((i, idx));
        }
    }

    // define the hint's weights wrt the whole names pool
    let gram_weights = GramWeights::new(&pool_grams_unique);
    let hint_weights: Vec<f32> = hint_grams.iter().map(|&g| gram_weights.weight(g)).collect();

    // for each candidate name in the pool, determine its hint score
    let pool_grams_scores: Vec<f32> = pool_grams_unique
        .iter()
        .map(|grams| score_candidate(&hint_grams, &hint_weights, grams))
        .collect();

    // a candidate scores its best name
    for (cand_idx, grams_idx) in cands_to_grams {
        scores[cand_idx] = scores[cand_idx].max(pool_grams_scores[grams_idx as usize]);
    }
    scores
}
