//! Port of `GraphBuilder::GetRef` (`src/mjolnir/graphbuilder.cc`).

use crate::osmway::get_tag_tokens;

/// Adds the directions from route relations (`"US 51|north;I 57|north"`) to the way's refs
/// (`"US 51;I 57"`). The way's ref order wins; refs without a direction are kept as they are.
pub fn get_ref(way_ref: &str, relation_ref: &str) -> String {
    let mut refs = String::new();
    let way_refs = get_tag_tokens(way_ref, ';');
    let refdirs = get_tag_tokens(relation_ref, ';');
    let append = |refs: &mut String, s: &str| {
        if refs.is_empty() {
            *refs = s.to_string();
        } else {
            refs.push(';');
            refs.push_str(s);
        }
    };
    for r in &way_refs {
        let mut found = false;
        for refdir in &refdirs {
            let tmp = get_tag_tokens(refdir, '|');
            if tmp.len() == 2 {
                if tmp[0] == *r {
                    append(&mut refs, &format!("{r} {}", tmp[1]));
                    found = true;
                    break;
                } else if tmp[0].contains(' ') && r.contains(' ') {
                    // SR 747 vs OH 747
                    let sign1 = get_tag_tokens(&tmp[0], ' ');
                    let sign2 = get_tag_tokens(r, ' ');
                    if sign1.len() == 2 && sign2.len() == 2 && sign1[1] == sign2[1] {
                        append(&mut refs, &format!("{r} {}", tmp[1]));
                        found = true;
                        break;
                    }
                }
            }
        }
        if !found {
            append(&mut refs, r);
        }
    }
    refs
}
