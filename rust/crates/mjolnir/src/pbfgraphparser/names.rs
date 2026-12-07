//! The name / language merging helpers of the C++ `graph_parser` (`ProcessName`,
//! `ProcessLRFBName`, `ProcessNameTag`, `ProcessLeftRightNameTag`, `ProcessDirection`).

use baldr::graphconstants::Language;

use crate::util::get_tag_tokens;

/// `ProcessName`.
pub(super) fn process_name(
    use_admin_db: bool,
    name_w_lang: &str,
    name: &mut String,
    language: &mut String,
) {
    if !use_admin_db {
        return;
    }
    if name.is_empty() {
        *name = name_w_lang.to_string();
    } else if !name_w_lang.is_empty() {
        let count = name.matches(';').count();
        language.insert_str(0, &";".repeat(count + 1));
        name.push(';');
        name.push_str(name_w_lang);
    }
}

/// `ProcessLRFBName`, including its quirk of overwriting `lang_lr_fb` with `";" + lang` on every
/// loop iteration instead of accumulating.
pub(super) fn process_lrfb_name(
    use_admin_db: bool,
    name_lr_fb_w_lang: &str,
    name_w_lang: &str,
    language: &str,
    name_lr_fb: &mut String,
    lang_lr_fb: &mut String,
) {
    if !use_admin_db {
        return;
    }
    if name_lr_fb.is_empty() {
        return;
    }
    if name_lr_fb_w_lang.is_empty() {
        if !name_w_lang.is_empty() {
            name_lr_fb.push(';');
            name_lr_fb.push_str(name_w_lang);
            lang_lr_fb.push(';');
            lang_lr_fb.push_str(language);
        }
    } else {
        let lang = lang_lr_fb.clone();
        let count = name_lr_fb.matches(';').count();
        for _ in 0..=count {
            *lang_lr_fb = format!(";{lang}");
        }
        if name_w_lang.is_empty() {
            name_lr_fb.push(';');
            name_lr_fb.push_str(name_lr_fb_w_lang);
        } else {
            name_lr_fb.push(';');
            name_lr_fb.push_str(name_lr_fb_w_lang);
            name_lr_fb.push(';');
            name_lr_fb.push_str(name_w_lang);
            lang_lr_fb.push(';');
            lang_lr_fb.push_str(language);
        }
    }
}

/// The key handling of `ProcessNameTag`: returns the key with `:pronunciation…` removed when it
/// applies (`None` when the tag must be ignored) and whether a pronunciation suffix was stripped.
fn strip_pronunciation(key: &str, is_lang_pronunciation: bool) -> Option<(String, bool)> {
    match key.find(":pronunciation") {
        Some(_) if !is_lang_pronunciation => None,
        Some(found) => Some((key[..found].to_string(), true)),
        None => Some((key.to_string(), false)),
    }
}

/// `ProcessNameTag`. Returns true when a `:pronunciation` suffix was stripped (the C++ then sets
/// `has_pronunciation_tags_`).
pub(super) fn process_name_tag(
    key: &str,
    value: &str,
    name_w_lang: &mut String,
    language: &mut String,
    is_lang_pronunciation: bool,
) -> bool {
    let Some((mut t, stripped)) = strip_pronunciation(key, is_lang_pronunciation) else {
        return false;
    };

    if t.starts_with("tunnel:name:") {
        t = t[7..].to_string();
    } else if t.starts_with("junction:name:") || t.starts_with("junction:ref:") {
        t = t[9..].to_string();
    } else if let Some(found) = t.find(":lang:") {
        t = t[found + 1..].to_string();
    }

    // C++ `while (t.back() == ':')` (back() of an empty string is UB; such keys cannot reach here)
    while t.ends_with(':') {
        t.pop();
    }

    let tokens = get_tag_tokens(&t, ':');
    if tokens.len() == 2 {
        let lang = &tokens[1];
        if Language::from_code(lang) != Language::None && !value.is_empty() {
            let count = value.matches(';').count();
            let mut l = lang.clone();
            for _ in 0..count {
                l.push(';');
                l.push_str(lang);
            }
            if name_w_lang.is_empty() {
                *name_w_lang = value.to_string();
                *language = l;
            } else {
                name_w_lang.push(';');
                name_w_lang.push_str(value);
                language.push(';');
                language.push_str(&l);
            }
        }
    }
    stripped
}

/// `ProcessLeftRightNameTag`. Returns true when a `:pronunciation` suffix was stripped.
pub(super) fn process_left_right_name_tag(
    use_admin_db: bool,
    key: &str,
    value: &str,
    name_left_right_w_lang: &mut String,
    lang_left_right: &mut String,
    is_lang_pronunciation: bool,
) -> bool {
    if !use_admin_db {
        return false;
    }
    let Some((mut t, stripped)) = strip_pronunciation(key, is_lang_pronunciation) else {
        return false;
    };
    if t.starts_with("tunnel:name:") {
        t = t[7..].to_string();
    }

    let tokens = get_tag_tokens(&t, ':');
    let mut lang = String::new();
    if t.contains(":lang:") {
        // destination:forward:lang:nl
        if tokens.len() == 4 {
            lang.clone_from(&tokens[3]);
        }
    } else if tokens.len() == 3 {
        lang.clone_from(&tokens[2]);
    }

    if t.contains(":to:") && tokens.len() == 5 {
        lang.clone_from(&tokens[4]);
    }

    if !lang.is_empty() && Language::from_code(&lang) != Language::None && !value.is_empty() {
        if name_left_right_w_lang.is_empty() {
            *name_left_right_w_lang = value.to_string();
            *lang_left_right = lang;
        } else {
            name_left_right_w_lang.push(';');
            name_left_right_w_lang.push_str(value);
            lang_left_right.push(';');
            lang_left_right.push_str(&lang);
        }
    }
    stripped
}

/// The ref/direction merge of `ProcessDirection` and `ProcessDirectionPronunciation`.
pub(super) fn merge_direction(refs_str: &str, direction: &str) -> String {
    if direction.is_empty() {
        return refs_str.to_string();
    }
    let refs = get_tag_tokens(refs_str, ';');
    let directions = get_tag_tokens(direction, ';');
    if refs.len() != directions.len() {
        return refs_str.to_string();
    }
    let mut tmp = String::new();
    for (r, d) in refs.iter().zip(directions.iter()) {
        if !tmp.is_empty() {
            tmp.push(';');
        }
        tmp.push_str(r);
        if !d.is_empty() {
            tmp.push(' ');
            tmp.push_str(d);
        }
    }
    tmp
}

/// Appends the tokens of `extra` that are not in `base` (both `;`-separated), as the int_ref
/// merge does.
pub(super) fn append_missing_tokens(base: &str, extra: &str) -> String {
    let mut tmp = base.to_string();
    let rs = get_tag_tokens(base, ';');
    for i in get_tag_tokens(extra, ';') {
        if !rs.contains(&i) {
            if !tmp.is_empty() {
                tmp.push(';');
            }
            tmp.push_str(&i);
        }
    }
    tmp
}
