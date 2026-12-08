//! Port of `test/names.cc`.
#![allow(clippy::too_many_lines)]

use baldr::edge_info::{K_LINGUISTIC_HEADER_SIZE, LinguisticTextHeader};
use baldr::graphconstants::{PronunciationAlphabet, RoadClass};
use mjolnir::osmlinguistic::{DiffType, OSMLinguisticType};
use mjolnir::osmway::{LinguisticMap, OSMWay};
use mjolnir::uniquenames::UniqueNames;

fn test_pronunciation_key_type_value(
    pronunciation: &[u8],
    expected_key: u8,
    expected_type: PronunciationAlphabet,
    expected_value: &str,
) {
    // C++ walks the record up to its first NUL (strlen)
    let len = pronunciation
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(pronunciation.len());
    let mut pos = 0;
    while pos < len {
        let header = LinguisticTextHeader::read(&pronunciation[pos..]);
        pos += K_LINGUISTIC_HEADER_SIZE;
        assert_eq!(header.name_index(), expected_key);
        assert_eq!(
            PronunciationAlphabet(header.phonetic_alphabet()),
            expected_type
        );
        let l = usize::from(header.length());
        assert_eq!(&pronunciation[pos..pos + l], expected_value.as_bytes());
        pos += l;
    }
}

const IPA: u8 = PronunciationAlphabet::Ipa.0;
const NT_SAMPA: u8 = PronunciationAlphabet::NtSampa.0;
const KATAKANA: u8 = PronunciationAlphabet::Katakana.0;
const JEITA: u8 = PronunciationAlphabet::Jeita.0;

fn check_four(linguistics: &[Vec<u8>], start: usize, key: u8, what: &str) {
    use PronunciationAlphabet as PA;
    test_pronunciation_key_type_value(&linguistics[start], key, PA::Ipa, &format!("{what} ipa"));
    test_pronunciation_key_type_value(
        &linguistics[start + 1],
        key,
        PA::NtSampa,
        &format!("{what} sampa"),
    );
    test_pronunciation_key_type_value(
        &linguistics[start + 2],
        key,
        PA::Katakana,
        &format!("{what} katakana"),
    );
    test_pronunciation_key_type_value(
        &linguistics[start + 3],
        key,
        PA::Jeita,
        &format!("{what} jeita"),
    );
}

#[allow(clippy::too_many_arguments)]
fn get_names(
    w: &OSMWay,
    r: &str,
    names_map: &UniqueNames,
    pronunciation_map: &LinguisticMap,
    lang_map: &LinguisticMap,
    default_languages: &[(String, bool)],
    types: &mut u16,
    names: &mut Vec<String>,
    linguistics: &mut Vec<Vec<u8>>,
) {
    w.get_names(
        r,
        names_map,
        pronunciation_map,
        lang_map,
        default_languages,
        w.ref_index(),
        0,
        w.name_index(),
        0,
        w.official_name_index(),
        0,
        w.alt_name_index(),
        0,
        types,
        names,
        linguistics,
        DiffType::Right,
        false,
    );
}

#[test]
fn names_names_test() {
    let mut w1 = OSMWay::new(1234);
    let mut w2 = OSMWay::new(1234);
    let mut w3 = OSMWay::new(1234);

    let mut linguistics: Vec<Vec<u8>> = Vec::new();
    let mut name_offset_map = UniqueNames::new();
    let r = "I 79 North";

    w1.set_name_index(name_offset_map.index("William Flynn Highway"));
    w2.set_name_index(name_offset_map.index("Mon/Fayette Expressway"));
    w3.set_name_index(name_offset_map.index("Lancaster Pike"));

    w2.set_ref_index(name_offset_map.index("PA 43"));
    w3.set_ref_index(name_offset_map.index("PA 272"));

    let mut pronunciation_map = LinguisticMap::new();
    let lang_map = LinguisticMap::new();

    let mut t = OSMLinguisticType::Name as u8;
    pronunciation_map.insert((t, IPA), name_offset_map.index("test name ipa"));
    pronunciation_map.insert((t, NT_SAMPA), name_offset_map.index("test name sampa"));
    pronunciation_map.insert((t, KATAKANA), name_offset_map.index("test name katakana"));
    pronunciation_map.insert((t, JEITA), name_offset_map.index("test name jeita"));

    t = OSMLinguisticType::Ref as u8;
    pronunciation_map.insert((t, IPA), name_offset_map.index("test ref ipa"));
    pronunciation_map.insert((t, NT_SAMPA), name_offset_map.index("test ref sampa"));
    pronunciation_map.insert((t, KATAKANA), name_offset_map.index("test ref katakana"));
    pronunciation_map.insert((t, JEITA), name_offset_map.index("test ref jeita"));

    w1.set_road_class(RoadClass::Motorway);
    w2.set_road_class(RoadClass::Trunk);
    w3.set_road_class(RoadClass::Primary);

    let mut types: u16 = 0;
    let mut w1_names = Vec::new();
    let default_languages: Vec<(String, bool)> = Vec::new();

    get_names(
        &w1,
        r,
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        &mut types,
        &mut w1_names,
        &mut linguistics,
    );

    // if road class = kTrunk or kMotorway, then ref comes first. ref from relation overrides
    // ref from name_offset_map
    assert_eq!(w1_names[0], "I 79 North");
    assert_eq!(w1_names[1], "William Flynn Highway");
    check_four(&linguistics, 0, 0, "test ref");
    check_four(&linguistics, 4, 1, "test name");

    let mut w2_names = Vec::new();
    linguistics.clear();
    get_names(
        &w2,
        "",
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        &mut types,
        &mut w2_names,
        &mut linguistics,
    );

    // if road class = kTrunk or kMotorway, then ref comes first. use ref from name_offset_map
    assert_eq!(w2_names[0], "PA 43");
    assert_eq!(w2_names[1], "Mon/Fayette Expressway");
    check_four(&linguistics, 0, 0, "test ref");
    check_four(&linguistics, 4, 1, "test name");
    assert_eq!(types, 1, "ref_map failed.  ref not in correct position.");

    let mut w3_names = Vec::new();
    linguistics.clear();
    get_names(
        &w3,
        "",
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        &mut types,
        &mut w3_names,
        &mut linguistics,
    );

    // if Road class < kTrunk, then name first then ref using ref from name_offset_map
    assert_eq!(
        w3_names[0], "Lancaster Pike",
        "Road class < kTrunk test failed."
    );
    assert_eq!(w3_names[1], "PA 272", "Road class < kTrunk test failed.");
    check_four(&linguistics, 0, 0, "test name");
    check_four(&linguistics, 4, 1, "test ref");
    assert_eq!(
        types, 2,
        "Road class < kTrunk test failed.  ref not in correct position."
    );

    w3_names.clear();
    linguistics.clear();
    get_names(
        &w3,
        "PA 555",
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        &mut types,
        &mut w3_names,
        &mut linguistics,
    );

    // if Road class < kTrunk, then name first then ref using ref from relations
    assert_eq!(w3_names[0], "Lancaster Pike", "ref from relations");
    assert_eq!(w3_names[1], "PA 555", "ref from relations");
    check_four(&linguistics, 0, 0, "test name");
    check_four(&linguistics, 4, 1, "test ref");
    assert_eq!(
        types, 2,
        "Road class < kTrunk test failed(ref from relations).  ref not in correct position."
    );

    w3.set_alt_name_index(name_offset_map.index("Lanc Pike"));
    w3.set_official_name_index(name_offset_map.index("LP"));

    t = OSMLinguisticType::AltName as u8;
    pronunciation_map.insert((t, IPA), name_offset_map.index("test alt name ipa"));
    pronunciation_map.insert((t, NT_SAMPA), name_offset_map.index("test alt name sampa"));
    pronunciation_map.insert(
        (t, KATAKANA),
        name_offset_map.index("test alt name katakana"),
    );
    pronunciation_map.insert((t, JEITA), name_offset_map.index("test alt name jeita"));

    t = OSMLinguisticType::OfficialName as u8;
    pronunciation_map.insert((t, IPA), name_offset_map.index("test official name ipa"));
    pronunciation_map.insert(
        (t, NT_SAMPA),
        name_offset_map.index("test official name sampa"),
    );
    pronunciation_map.insert(
        (t, KATAKANA),
        name_offset_map.index("test official name katakana"),
    );
    pronunciation_map.insert(
        (t, JEITA),
        name_offset_map.index("test official name jeita"),
    );

    w3_names.clear();
    linguistics.clear();
    get_names(
        &w3,
        "",
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        &mut types,
        &mut w3_names,
        &mut linguistics,
    );

    assert_eq!(
        types, 2,
        "all other names test failed.  ref not in correct position."
    );

    // all other names should be last.
    assert_eq!(w3_names[2], "Lanc Pike", "Alt name failed.");
    assert_eq!(w3_names[3], "LP", "official name failed.");

    check_four(&linguistics, 0, 0, "test name");
    check_four(&linguistics, 4, 1, "test ref");
    check_four(&linguistics, 8, 2, "test alt name");
    check_four(&linguistics, 12, 3, "test official name");
}

#[test]
fn names_tagged_names_test() {
    use PronunciationAlphabet as PA;
    let mut w1 = OSMWay::new(1234);
    let mut w2 = OSMWay::new(1234);

    let mut pronunciation_map = LinguisticMap::new();
    let lang_map = LinguisticMap::new();
    let mut linguistics: Vec<Vec<u8>> = Vec::new();
    let default_languages: Vec<(String, bool)> = Vec::new();

    let mut name_offset_map = UniqueNames::new();

    w1.set_tunnel_name_index(name_offset_map.index("Ted Williams Tunnel"));
    w2.set_tunnel_name_index(name_offset_map.index("Fort McHenry Tunnel"));
    w1.set_road_class(RoadClass::Motorway);
    w2.set_road_class(RoadClass::Motorway);

    let t = OSMLinguisticType::TunnelName as u8;
    pronunciation_map.insert((t, IPA), name_offset_map.index("tɛd ˈwɪljəmz ˈtʌnl"));
    pronunciation_map.insert((t, NT_SAMPA), name_offset_map.index("tEd wIly@mz t@n@l"));
    pronunciation_map.insert(
        (t, KATAKANA),
        name_offset_map.index("テッド ウィリャムズ タネル"),
    );
    pronunciation_map.insert(
        (t, JEITA),
        name_offset_map.index("チバダ'イガ&ク% セーモンマ'エ."),
    );

    let mut w1_tagged_names: Vec<Vec<u8>> = Vec::new();
    w1.get_tagged_values(
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        w1.tunnel_name_index(),
        0,
        0,
        &mut w1_tagged_names,
        &mut linguistics,
        DiffType::Right,
        false,
    );
    assert_eq!(w1_tagged_names[0], b"1Ted Williams Tunnel");
    test_pronunciation_key_type_value(&linguistics[0], 0, PA::Ipa, "tɛd ˈwɪljəmz ˈtʌnl");
    test_pronunciation_key_type_value(&linguistics[1], 0, PA::NtSampa, "tEd wIly@mz t@n@l");
    test_pronunciation_key_type_value(
        &linguistics[2],
        0,
        PA::Katakana,
        "テッド ウィリャムズ タネル",
    );
    test_pronunciation_key_type_value(
        &linguistics[3],
        0,
        PA::Jeita,
        "チバダ'イガ&ク% セーモンマ'エ.",
    );

    linguistics.clear();
    pronunciation_map.clear();
    pronunciation_map.insert((t, IPA), name_offset_map.index("fɔːt McHenry ˈtʌnl"));
    pronunciation_map.insert((t, NT_SAMPA), name_offset_map.index("fOrt m@kEnri t@n@l"));
    pronunciation_map.insert(
        (t, KATAKANA),
        name_offset_map.index("フォート ムケンリー タネル"),
    );
    pronunciation_map.insert(
        (t, JEITA),
        name_offset_map.index("チバダ'イガ&ク% セーモンマ'エ."),
    );

    let mut w2_tagged_names: Vec<Vec<u8>> = vec![b"test name".to_vec()];
    // testing pronunciation index
    w2.get_tagged_values(
        &name_offset_map,
        &pronunciation_map,
        &lang_map,
        &default_languages,
        w2.tunnel_name_index(),
        0,
        0,
        &mut w2_tagged_names,
        &mut linguistics,
        DiffType::Right,
        false,
    );
    assert_eq!(w2_tagged_names[1], b"1Fort McHenry Tunnel");
    test_pronunciation_key_type_value(&linguistics[0], 1, PA::Ipa, "fɔːt McHenry ˈtʌnl");
    test_pronunciation_key_type_value(&linguistics[1], 1, PA::NtSampa, "fOrt m@kEnri t@n@l");
    test_pronunciation_key_type_value(
        &linguistics[2],
        1,
        PA::Katakana,
        "フォート ムケンリー タネル",
    );
    test_pronunciation_key_type_value(
        &linguistics[3],
        1,
        PA::Jeita,
        "チバダ'イガ&ク% セーモンマ'エ.",
    );
}
