//! Port of `test/street_name_hint.cc`.

use loki::street_name::{Names, normalize_name, normalize_name_bytes, score_candidates};

fn u(s: &str) -> Vec<char> {
    s.chars().collect()
}

#[test]
fn street_name_normalize_drops_non_alphanumerics() {
    let hyphen = normalize_name("Primus-Truber Straße");
    assert_eq!(hyphen, u("primustruberstrasse"));
    assert_eq!(normalize_name("Primus Truber Straße"), hyphen);
    assert_eq!(normalize_name("Primus-Truber-Straße"), hyphen);
    assert_eq!(normalize_name("St. John's (Rd)/2"), u("stjohnsrd2"));
}

#[test]
fn street_name_normalize_ignores_compounding() {
    assert_eq!(
        normalize_name("Hermannstraße"),
        normalize_name("Hermann Straße")
    );
}

#[test]
fn street_name_normalize_transliterates() {
    assert_eq!(normalize_name("Łąkowa"), u("lakowa"));
    assert_eq!(normalize_name("Nørregade"), u("norregade"));
    assert_eq!(normalize_name("Þingholtsstræti"), u("thingholtsstraeti"));
    assert_eq!(
        normalize_name("Ulica Świętokrzyska"),
        u("ulicaswietokrzyska")
    );
    assert_eq!(normalize_name("Çarşı Caddesi"), u("carsicaddesi"));
}

#[test]
fn street_name_normalize_folds_case() {
    assert_eq!(
        normalize_name("УЛИЦА Ленина"),
        normalize_name("улица ленина")
    );
    assert_eq!(normalize_name("ΟΔΟΣ"), normalize_name("οδος"));
    assert_eq!(normalize_name("Ɛɓɔ"), normalize_name("ƐƁƆ"));
}

#[test]
fn street_name_normalize_strips_diacritics_across_scripts() {
    assert_eq!(normalize_name("Οδός"), normalize_name("οδος"));
    assert_eq!(normalize_name("Ёлочная"), normalize_name("елочная"));
}

#[test]
fn street_name_normalize_keeps_vowel_marks() {
    assert_eq!(normalize_name("กิ"), u("กิ"));
    assert_eq!(normalize_name("चि"), u("चि"));
    assert_eq!(normalize_name("中山路"), u("中山路"));
}

#[test]
fn street_name_normalize_compatibility_forms() {
    assert_eq!(normalize_name("Ｍａｉｎ"), u("main"));
    assert_eq!(normalize_name("ﬁeld"), u("field"));
}

#[test]
fn street_name_normalize_drops_unicode_punctuation() {
    assert_eq!(normalize_name("Hans–Sachs"), u("hanssachs"));
    assert_eq!(normalize_name("Hans’Sachs"), u("hanssachs"));
    assert_eq!(normalize_name("Hans\u{00A0}Sachs"), u("hanssachs"));
}

#[test]
fn street_name_normalize_empty() {
    assert_eq!(normalize_name(""), [] as [char; 0]);
    assert_eq!(normalize_name(" - / "), [] as [char; 0]);
}

#[test]
fn street_name_normalize_malformed_utf8() {
    assert_eq!(normalize_name_bytes(b"a\xFFb"), u("ab"));
    // truncated two byte sequence at the end
    assert_eq!(normalize_name_bytes(b"a\xC3"), u("a"));
}

#[test]
fn street_name_normalize_keeps_digraphs() {
    // an umlaut loses its diacritic, a typed digraph stays as it is
    assert_eq!(normalize_name("Müller"), u("muller"));
    assert_eq!(normalize_name("Mueller"), u("mueller"));
    assert_eq!(normalize_name("Österbergstraße"), u("osterbergstrasse"));
}

fn names(names: &[&str]) -> Names {
    names.iter().map(|n| ((*n).to_string(), false)).collect()
}

/// (index, score) of the first best scored candidate
fn best(hint: &str, pool: &[Names]) -> (usize, f32) {
    let scores = score_candidates(hint, pool);
    assert_eq!(scores.len(), pool.len());
    let mut idx = 0;
    for (i, s) in scores.iter().enumerate() {
        if *s > scores[idx] {
            idx = i;
        }
    }
    (idx, scores[idx])
}

fn near(a: f32, b: f32, tol: f32) {
    assert!((a - b).abs() <= tol, "{a} vs {b}");
}

#[test]
fn street_name_score_exact_name() {
    // the fixture of the design notes
    let candidates = [
        names(&["Burgstraße"]),
        names(&["Bergstraße"]),
        names(&["Bahnhofstraße"]),
        names(&["Schulweg"]),
    ];
    let (idx, score) = best("Bergstr", &candidates);
    assert_eq!(idx, 1);
    near(score, 1.0, 0.005);
}

#[test]
fn street_name_score_weighs_by_rarity() {
    // the alleys share 3 grams with the hint but so does everyone else, Bahnhofstraße shares 1 rare
    let candidates = [
        names(&["Lindenallee"]),
        names(&["Bahnhofstraße"]),
        names(&["Parkallee"]),
        names(&["Schlossallee"]),
        names(&["Rosenallee"]),
    ];
    let (idx, score) = best("Hofallee", &candidates);
    assert_eq!(idx, 1);
    near(score, 0.27, 0.005);
}

#[test]
fn street_name_score_counts_names_not_edges() {
    // more edges of Bahnhofstraße must not make its grams look common, nor does a name without
    // grams count towards the corpus
    let single = best(
        "Bergstr",
        &[
            names(&["Burgstraße"]),
            names(&["Bahnhofstraße"]),
            names(&["Schulweg"]),
        ],
    );
    let repeated = best(
        "Bergstr",
        &[
            names(&["Burgstraße"]),
            names(&["Bahnhofstraße"]),
            names(&["Bahnhofstraße"]),
            names(&["Bahnhofstraße"]),
            names(&["Schulweg"]),
            names(&["B 1"]),
        ],
    );
    assert_eq!(single.0, 0);
    assert_eq!(repeated.0, 0);
    // EXPECT_FLOAT_EQ: within 4 ulps
    near(single.1, repeated.1, f32::EPSILON * 4.0);
}

#[test]
fn street_name_score_takes_best_name() {
    let candidates = [names(&["Burgstraße"]), names(&["Schulweg", "Bergstraße"])];
    let (idx, score) = best("Bergstr", &candidates);
    assert_eq!(idx, 1);
    near(score, 1.0, 0.005);
}

#[test]
fn street_name_score_equal_names_equally() {
    let candidates = [
        names(&["Burgstraße"]),
        names(&["Bergstraße"]),
        names(&["Bergstraße"]),
    ];
    let scores = score_candidates("Bergstr", &candidates);
    assert_eq!(scores[1], scores[2]);
    assert!(scores[1] > scores[0]);
}

#[test]
fn street_name_score_single_name() {
    // smoothing keeps a lone name scorable, it's plain containment then
    near(
        best("Primus-Truber-Str", &[names(&["Primus-Truber-Straße"])]).1,
        1.0,
        0.005,
    );
}

#[test]
fn street_name_score_unseen_grams_weigh_most() {
    // `mozartstr` shares only the generic with them, the unseen core has to outweigh it
    let candidates = [
        names(&["Bergstraße"]),
        names(&["Burgstraße"]),
        names(&["Bahnhofstraße"]),
    ];
    assert!(best("Mozartstr", &candidates).1 < 0.2);
}

#[test]
fn street_name_score_without_grams() {
    let candidates = [names(&["B"]), names(&[]), names(&["Bergstraße"])];
    assert_eq!(best("Be", &candidates).1, 0.0);
    assert_eq!(best("Xyz", &candidates).1, 0.0);
    assert_eq!(best("Bergstr", &candidates).0, 2);
}
