//! Port of `test/gurka/test_phonemes_w_langs.cc`.

#![allow(clippy::cast_possible_truncation)]

use std::collections::HashMap;
use std::sync::Mutex;

use baldr::graph_tile::LinguisticMap;
use baldr::graphconstants::{Language, PronunciationAlphabet};
use baldr::{GraphId, GraphTilePtr};
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{BuildStage, Map, Nodes, TileEdge, Ways, find_edge_with};
use midgard::pointll::PointLL;

const WORKDIR: &str = "test/data/gurka_phonemes_w_langs";
const GRIDSIZE: f64 = 100.0;
const ASCII_MAP: &str = "
\t      B----C
\t  ";

const PARAMS: [(&str, PronunciationAlphabet); 4] = [
    (":pronunciation", PronunciationAlphabet::Ipa),
    (":pronunciation:jeita", PronunciationAlphabet::Jeita),
    (":pronunciation:katakana", PronunciationAlphabet::Katakana),
    (":pronunciation:nt-sampa", PronunciationAlphabet::NtSampa),
];

// every test rebuilds the same work dir
static WORKDIR_LOCK: Mutex<()> = Mutex::new(());

fn workdir() -> String {
    test_utils::resolve(WORKDIR)
}

fn create_workdir() {
    let workdir = workdir();
    if std::path::Path::new(&workdir).is_dir() {
        std::fs::remove_dir_all(&workdir).unwrap();
    }
    std::fs::create_dir_all(&workdir).unwrap();
}

/// The fixture's `SetUpTestSuite` config.
fn config() -> Config {
    let mut pt = Config::default();
    pt.put("mjolnir.data_processing.allow_alt_name", "true")
        .unwrap();
    pt.put("mjolnir.data_processing.use_admin_db", "true")
        .unwrap();
    pt.put("mjolnir.tile_dir", &format!("{}/tiles", workdir()))
        .unwrap();
    pt.put(
        "mjolnir.admin",
        &format!(
            "{}test/data/language_admin.sqlite",
            test_utils::source_dir()
        ),
    )
    .unwrap();
    pt
}

struct Built {
    reader: GraphReader,
    bc_edge_id: GraphId,
    bc_edge: TileEdge,
    cb_edge_id: GraphId,
    cb_edge: TileEdge,
}

/// Writes the PBF, builds the tiles and finds the BC (way 101) edge pair.
fn build(ways: &Ways, nodes: &Nodes, topleft: (f64, f64)) -> Built {
    let layout = map_to_coordinates(ASCII_MAP, GRIDSIZE, PointLL::new(topleft.0, topleft.1));
    let pbf_filename = format!("{}/map.pbf", workdir());
    build_pbf(&layout, ways, nodes, &Vec::new(), &pbf_filename, true).unwrap();
    let map = Map {
        config: Config::default(),
        nodes: layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    };
    let pt = config();
    mjolnir::build_tile_set::build_tile_set(
        &pt,
        &[pbf_filename],
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    let reader = GraphReader::new(&pt.get_child("mjolnir").unwrap()).unwrap();
    let (bc_edge_id, bc_edge, cb_edge_id, cb_edge) =
        find_edge_with(&reader, &map.nodes, "", "C", GraphId::INVALID, 101, false);
    assert!(bc_edge.is_some());
    assert!(cb_edge.is_some());
    Built {
        reader,
        bc_edge_id,
        bc_edge: bc_edge.unwrap(),
        cb_edge_id,
        cb_edge: cb_edge.unwrap(),
    }
}

fn end_tile(reader: &GraphReader, edge: &TileEdge) -> GraphTilePtr {
    reader
        .get_graph_tile(edge.endnode())
        .expect("end node tile")
}

/// The language, pronunciation and alphabet of the linguistic record at `index`.
fn expect_linguistic(
    linguistics: &LinguisticMap,
    index: u8,
    language: &str,
    pronunciation: &str,
    alphabet: PronunciationAlphabet,
) {
    let (lang, alpha, pron) = linguistics
        .get(&index)
        .unwrap_or_else(|| panic!("no linguistic record at {index}"));
    assert_eq!(Language(*lang).as_str(), language, "language at {index}");
    assert_eq!(
        String::from_utf8_lossy(pron),
        pronunciation,
        "pronunciation at {index}"
    );
    assert_eq!(*alpha, alphabet.0, "alphabet at {index}");
}

/// An expected linguistic record of the name (or sign) at `index`.
struct Expected {
    index: u8,
    text: Option<&'static str>,
    language: &'static str,
    pronunciation: &'static str,
    alphabet: PronunciationAlphabet,
}

fn exp(
    index: u8,
    language: &'static str,
    pronunciation: &'static str,
    alphabet: PronunciationAlphabet,
) -> Expected {
    Expected {
        index,
        text: None,
        language,
        pronunciation,
        alphabet,
    }
}

fn exp_text(
    index: u8,
    text: &'static str,
    language: &'static str,
    pronunciation: &'static str,
    alphabet: PronunciationAlphabet,
) -> Expected {
    Expected {
        text: Some(text),
        ..exp(index, language, pronunciation, alphabet)
    }
}

/// Walks the names of `edge`: every name not `skip`ped (by index and tag) must have a
/// linguistic record, checked against `expected`; `first_only` stops after the first one.
fn check_names(
    reader: &GraphReader,
    edge: &TileEdge,
    size: usize,
    skip: impl Fn(u8, u8) -> bool,
    first_only: bool,
    expected: &[Expected],
) {
    let tile = end_tile(reader, edge);
    let edgeinfo = tile.edgeinfo(edge).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), size);
    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    for (name_index, (name, _, tag)) in names_and_types.iter().enumerate() {
        let name_index = name_index as u8;
        if skip(name_index, *tag) {
            continue;
        }
        assert!(
            linguistics.contains_key(&name_index),
            "no linguistic record at {name_index}"
        );
        if let Some(e) = expected.iter().find(|e| e.index == name_index) {
            if let Some(text) = e.text {
                assert_eq!(name, text);
            }
            expect_linguistic(
                &linguistics,
                name_index,
                e.language,
                e.pronunciation,
                e.alphabet,
            );
        }
        if first_only {
            break;
        }
    }
}

fn check_names_with_linguistics_size(
    reader: &GraphReader,
    edge: &TileEdge,
    size: usize,
    linguistics_size: usize,
    expected: &[Expected],
) {
    let tile = end_tile(reader, edge);
    let edgeinfo = tile.edgeinfo(edge).unwrap();
    assert_eq!(edgeinfo.get_names_and_types(true).unwrap().len(), size);
    assert_eq!(
        edgeinfo.get_linguistic_map().unwrap().len(),
        linguistics_size
    );
    check_names(reader, edge, size, skip_tagged, false, expected);
}

fn skip_tagged(_: u8, tag: u8) -> bool {
    tag != 0
}

fn skip_tagged_and_first(index: u8, tag: u8) -> bool {
    tag != 0 || index == 0
}

fn skip_untagged(_: u8, tag: u8) -> bool {
    tag == 0
}

/// Every sign of `idx` must have a linguistic record, checked against `expected`.
fn check_signs(
    reader: &GraphReader,
    tile_of: &TileEdge,
    idx: u32,
    signs_on_node: bool,
    signs_size: usize,
    linguistics_size: usize,
    expected: &[Expected],
) {
    let tile = end_tile(reader, tile_of);
    let mut linguistics = LinguisticMap::new();
    let signs = tile
        .get_signs(idx, &mut linguistics, signs_on_node)
        .unwrap();
    assert_eq!(signs.len(), signs_size);
    assert_eq!(linguistics.len(), linguistics_size);
    for sign_index in 0..signs.len() {
        let sign_index = sign_index as u8;
        assert!(
            linguistics.contains_key(&sign_index),
            "no linguistic record at {sign_index}"
        );
        if let Some(e) = expected.iter().find(|e| e.index == sign_index) {
            assert_eq!(
                signs[sign_index as usize].text(),
                e.text.expect("sign text")
            );
            expect_linguistic(
                &linguistics,
                sign_index,
                e.language,
                e.pronunciation,
                e.alphabet,
            );
        }
    }
}

const BRUSSELS: (f64, f64) = (4.351_697_0, 50.846_557_3);
const TOKYO: (f64, f64) = (139.790_79, 35.691_94);
const SINGAPORE: (f64, f64) = (103.871_49, 1.325_10);

fn lr_ways(key: &str, tag: &str) -> Ways {
    gurka::ways! {
        "BC" => {
            "highway" => "trunk",
            "osm_id" => "101",
            key => "Chaussée de Gand - Steenweg op Gent/Gentsesteenweg",
            format!("{key}:fr") => "Chaussée de Gand",
            format!("{key}:left") => "Chaussée de Gand - Gentsesteenweg",
            format!("{key}:left:nl") => "Gentsesteenweg",
            format!("{key}:right") => "Chaussée de Gand - Steenweg op Gent",
            format!("{key}:right:nl") => "Steenweg op Gent",

            format!("{key}{tag}") => "Chaussée de Gand P - Steenweg op Gent P/Gentsesteenweg P",
            format!("{key}:fr{tag}") => "Chaussée de Gand P",
            format!("{key}:left{tag}") => "Chaussée de Gand P - Gentsesteenweg P",
            format!("{key}:left:nl{tag}") => "Gentsesteenweg P",
            format!("{key}:right{tag}") => "Chaussée de Gand P - Steenweg op Gent P",
            format!("{key}:right:nl{tag}") => "Steenweg op Gent P",
        },
    }
}

#[test]
fn phonemes_with_langs_test_names() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let b = build(&lr_ways("name", tag), &Nodes::new(), BRUSSELS);
        check_names(
            &b.reader,
            &b.bc_edge,
            2,
            skip_tagged,
            false,
            &[
                exp(0, "fr", "Chaussée de Gand P", alphabet),
                exp(1, "nl", "Steenweg op Gent P", alphabet),
            ],
        );
        check_names(
            &b.reader,
            &b.cb_edge,
            2,
            skip_tagged,
            false,
            &[
                exp(0, "fr", "Chaussée de Gand P", alphabet),
                exp(1, "nl", "Gentsesteenweg P", alphabet),
            ],
        );
    }
}

fn check_lr_three_names(b: &Built, alphabet: PronunciationAlphabet, skip: fn(u8, u8) -> bool) {
    check_names(
        &b.reader,
        &b.bc_edge,
        3,
        skip,
        false,
        &[
            exp(1, "fr", "Chaussée de Gand P", alphabet),
            exp(2, "nl", "Steenweg op Gent P", alphabet),
        ],
    );
    check_names(
        &b.reader,
        &b.cb_edge,
        3,
        skip,
        false,
        &[
            exp(1, "fr", "Chaussée de Gand P", alphabet),
            exp(2, "nl", "Gentsesteenweg P", alphabet),
        ],
    );
}

#[test]
fn phonemes_with_langs_test_alts() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let b = build(&lr_ways("alt_name", tag), &Nodes::new(), BRUSSELS);
        check_lr_three_names(&b, alphabet, skip_tagged_and_first);
    }
}

#[test]
fn phonemes_with_langs_test_official() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let b = build(&lr_ways("official_name", tag), &Nodes::new(), BRUSSELS);
        check_lr_three_names(&b, alphabet, skip_tagged_and_first);
    }
}

#[test]
fn phonemes_with_langs_test_tunnel() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let b = build(&lr_ways("tunnel:name", tag), &Nodes::new(), BRUSSELS);
        check_lr_three_names(&b, alphabet, skip_untagged);
    }
}

#[test]
fn phonemes_with_langs_test_names_fb() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "name" => "Gentsesteenweg;Chaussée de Gand",
                "name:forward" => "Gentsesteenweg",
                "name:forward:nl" => "Gentsesteenweg",
                "name:backward" => "Chaussée de Gand",
                "name:backward:fr" => "Chaussée de Gand",

                format!("name{tag}") => "Gentsesteenweg P;Chaussée de Gand P",
                format!("name:forward{tag}") => "Gentsesteenweg P",
                format!("name:forward:nl{tag}") => "Gentsesteenweg P",
                format!("name:backward{tag}") => "Chaussée de Gand P",
                format!("name:backward:fr{tag}") => "Chaussée de Gand P",
            },
        };
        let b = build(&ways, &Nodes::new(), BRUSSELS);
        check_names(
            &b.reader,
            &b.bc_edge,
            1,
            skip_tagged,
            false,
            &[exp(0, "nl", "Gentsesteenweg P", alphabet)],
        );
        check_names(
            &b.reader,
            &b.cb_edge,
            1,
            skip_tagged,
            false,
            &[exp(0, "fr", "Chaussée de Gand P", alphabet)],
        );
    }
}

#[test]
fn phonemes_with_langs_test_ref_lr() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10;11",
                "ref:right" => "10",
                "ref:right:nl" => "10",
                "ref:left" => "11",
                "ref:left:fr" => "11",

                format!("ref{tag}") => "10 P;11 P",
                format!("ref:right{tag}") => "10 P",
                format!("ref:right:nl{tag}") => "10 P",
                format!("ref:left{tag}") => "11 P",
                format!("ref:left:fr{tag}") => "11 P",
            },
        };
        let b = build(&ways, &Nodes::new(), BRUSSELS);
        check_names(
            &b.reader,
            &b.bc_edge,
            2,
            skip_tagged,
            true,
            &[exp(0, "nl", "10 P", alphabet)],
        );
        check_names(
            &b.reader,
            &b.cb_edge,
            2,
            skip_tagged,
            true,
            &[exp(0, "fr", "11 P", alphabet)],
        );
    }
}

/// A single destination sign on BC: `key` holds the text and `{key}:lang:nl{tag}` its
/// pronunciation.
fn single_dutch_sign(key: &str, highway: &str, text: &'static str, pronunciation: &'static str) {
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let lang_key = if key == "junction:ref" {
            format!("{key}:nl{tag}")
        } else {
            format!("{key}:lang:nl{tag}")
        };
        let ways = gurka::ways! {
            "BC" => {
                "highway" => highway,
                "osm_id" => "101",
                "ref" => "10",
                key => text,
                lang_key => pronunciation,
            },
        };
        let b = build(&ways, &Nodes::new(), BRUSSELS);
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            1,
            1,
            &[exp_text(0, text, "nl", pronunciation, alphabet)],
        );
    }
}

#[test]
fn phonemes_with_langs_test_destinations() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "destination",
        "trunk",
        "destination:lang:nl",
        "destination:lang:nl:pronunciation",
    );
}

#[test]
fn phonemes_with_langs_test_destination_street() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "destination:street",
        "trunk",
        "destination:lang:nl",
        "destination:lang:nl:pronunciation",
    );
}

#[test]
fn phonemes_with_langs_test_destination_street_to() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "destination:street:to",
        "trunk",
        "destination:lang:nl",
        "destination:lang:nl:pronunciation",
    );
}

fn destinations_fb(with_optional_tag: bool) {
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let mut ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10",
                "destination:forward" => "destination:forward:nl",
                "destination:backward" => "destination:backward:fr",
                format!("destination:forward:lang:nl{tag}") => "destination:forward:lang:nl:pronunciation",
                format!("destination:backward:lang:fr{tag}") => "destination:backward:lang:fr:pronunciation",
            },
        };
        if with_optional_tag {
            let bc = ways.get_mut("BC").unwrap();
            bc.insert(
                format!("destination:forward{tag}"),
                "destination:forward:lang:nl:pronunciation".into(),
            );
            bc.insert(
                format!("destination:backward{tag}"),
                "destination:backward:lang:fr:pronunciation".into(),
            );
        }
        let b = build(&ways, &Nodes::new(), BRUSSELS);
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            1,
            1,
            &[exp_text(
                0,
                "destination:forward:nl",
                "nl",
                "destination:forward:lang:nl:pronunciation",
                alphabet,
            )],
        );
        check_signs(
            &b.reader,
            &b.cb_edge,
            b.cb_edge_id.id(),
            false,
            1,
            1,
            &[exp_text(
                0,
                "destination:backward:fr",
                "fr",
                "destination:backward:lang:fr:pronunciation",
                alphabet,
            )],
        );
    }
}

#[test]
fn phonemes_with_langs_test_destinations_fb() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    destinations_fb(true);
}

#[test]
fn phonemes_with_langs_test_destinations_multi_langs() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10",
                "destination:lang:nl" => "destination in dutch",
                "destination:lang:fr" => "destination in french",
                format!("destination:lang:nl{tag}") => "destination pronunciation in dutch",
                format!("destination:lang:fr{tag}") => "destination pronunciation in french",
            },
        };
        let b = build(&ways, &Nodes::new(), (4.349_99, 50.846_43));
        let expected = [
            exp_text(
                0,
                "destination in french",
                "fr",
                "destination pronunciation in french",
                alphabet,
            ),
            exp_text(
                1,
                "destination in dutch",
                "nl",
                "destination pronunciation in dutch",
                alphabet,
            ),
        ];
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            2,
            2,
            &expected,
        );
        check_signs(
            &b.reader,
            &b.cb_edge,
            b.cb_edge_id.id(),
            false,
            2,
            2,
            &expected,
        );
    }
}

#[test]
fn phonemes_with_langs_test_destinations_fb_no_optional_tag() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    destinations_fb(false);
}

#[test]
fn phonemes_with_langs_test_destination_ref() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "destination:ref",
        "trunk",
        "destination:lang:nl",
        "destination:lang:nl:pronunciation",
    );
}

#[test]
fn phonemes_with_langs_test_destination_ref_to() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "destination:ref:to",
        "trunk",
        "destination:lang:nl",
        "destination:lang:nl:pronunciation",
    );
}

#[test]
fn phonemes_with_langs_test_destination_junction_ref() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    single_dutch_sign(
        "junction:ref",
        "trunk_link",
        "junction:nl",
        "junction:nl:pronunciation",
    );
}

#[test]
fn phonemes_with_langs_test_node_ref() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! { "BC" => {"highway" => "trunk_link", "osm_id" => "101"} };
        let nodes = gurka::nodes! {
            "B" => {
                "ref" => "node ref",
                "highway" => "motorway_junction",
                format!("ref:nl{tag}") => "ref:nl:pronunciation",
            },
        };
        let b = build(&ways, &nodes, BRUSSELS);
        let tile = end_tile(&b.reader, &b.bc_edge);
        let mut linguistics = LinguisticMap::new();
        let signs = tile
            .get_signs(b.bc_edge_id.id(), &mut linguistics, false)
            .unwrap();
        assert_eq!(signs.len(), 2);
        assert_eq!(linguistics.len(), 1);
        for (sign_index, sign) in signs.iter().enumerate() {
            let found = linguistics.contains_key(&(sign_index as u8));
            if sign_index == 1 {
                assert!(!found);
            } else if sign_index == 0 {
                assert!(found);
                assert_eq!(sign.text(), "node ref");
                expect_linguistic(&linguistics, 0, "nl", "ref:nl:pronunciation", alphabet);
            }
        }
    }
}

#[test]
fn phonemes_with_langs_test_node_name() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! { "BC" => {"highway" => "trunk", "osm_id" => "101"} };
        let nodes = gurka::nodes! {
            "C" => {
                "highway" => "traffic_signals",
                "name" => "両国二丁目",
                "name:ja" => "両国二丁目",
                "name:en" => "Ryogoku 2-chome",
                format!("name:ja{tag}") => "両国二丁目 pronunciation",
                format!("name:en{tag}") => "Ryogoku 2-chome pronunciation",
            },
        };
        let b = build(&ways, &nodes, TOKYO);
        let node_id = b.bc_edge.endnode();
        check_signs(
            &b.reader,
            &b.bc_edge,
            node_id.id(),
            true,
            2,
            2,
            &[
                exp_text(0, "両国二丁目", "ja", "両国二丁目 pronunciation", alphabet),
                exp_text(
                    1,
                    "Ryogoku 2-chome",
                    "en",
                    "Ryogoku 2-chome pronunciation",
                    alphabet,
                ),
            ],
        );
    }
}

#[test]
fn phonemes_with_langs_test_names_part2() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                format!("name:en{tag}") => "dV|fi \"lek *\"rod",
                format!("name{tag}") => "dV|fi \"lek *\"rod",
                "name:en" => "Duffy Lake Road",
                "name" => "Duffy Lake Road",
                format!("ref{tag}") => "haI|%we \"naIn|ti *\"naIn \"nORt",
                "ref" => "HWY-99",
            },
        };
        // note:  In Canada which is multilingual.  Must specify the lang
        let b = build(&ways, &Nodes::new(), (-121.9281, 50.6827));
        let expected = [
            exp(0, "none", "haI|%we \"naIn|ti *\"naIn \"nORt", alphabet),
            exp(1, "en", "dV|fi \"lek *\"rod", alphabet),
        ];
        check_names_with_linguistics_size(&b.reader, &b.bc_edge, 2, 2, &expected);
        check_names_with_linguistics_size(&b.reader, &b.cb_edge, 2, 2, &expected);
    }
}

#[test]
fn phonemes_with_langs_test_old_data_destination() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, _) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10",
                "destination" => "destination in ja",
                "destination:en" => "destination in en",
                format!("destination{tag}") => "ipa phoneme",
            },
        };
        let b = build(&ways, &Nodes::new(), TOKYO);
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            2,
            2,
            &[
                exp_text(
                    0,
                    "destination in ja",
                    "ja",
                    "",
                    PronunciationAlphabet::None,
                ),
                exp_text(
                    1,
                    "destination in en",
                    "en",
                    "",
                    PronunciationAlphabet::None,
                ),
            ],
        );
    }
}

#[test]
fn phonemes_with_langs_test_forward_destination() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for _ in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10",
                "destination:forward:lang:en" => "Koriyama",
                "destination:forward" => "郡山",
            },
        };
        let b = build(&ways, &Nodes::new(), TOKYO);
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            2,
            2,
            &[
                exp_text(0, "郡山", "ja", "", PronunciationAlphabet::None),
                exp_text(1, "Koriyama", "en", "", PronunciationAlphabet::None),
            ],
        );
        // signs are only in the forward direction
        check_signs(&b.reader, &b.cb_edge, b.cb_edge_id.id(), false, 0, 0, &[]);
    }
}

#[test]
fn phonemes_with_langs_test_junction() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk_link",
                "osm_id" => "101",
                "oneway" => "yes",
                "ref" => "10",
                "junction:name:en" => "Iwakimiwa IC",
                "junction:name" => "いわき三和ＩＣ",
                format!("junction:name:ja{tag}") => "ja ipa",
                "junction:name:ja" => "いわき三和ＩＣ",
            },
        };
        let b = build(&ways, &Nodes::new(), TOKYO);
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            2,
            2,
            &[
                exp_text(0, "いわき三和ＩＣ", "ja", "ja ipa", alphabet),
                exp_text(1, "Iwakimiwa IC", "en", "", PronunciationAlphabet::None),
            ],
        );
        // signs are only in the forward direction due to trunk_link and oneway
        check_signs(&b.reader, &b.cb_edge, b.cb_edge_id.id(), false, 0, 0, &[]);
    }
}

#[test]
fn phonemes_with_langs_test_multi_phonemes() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "secondary",
                "osm_id" => "101",
                "name" => "Rochor",
                "name:en" => "Rochor",
                "name:ms" => "Rochor",
                "name:ta" => "ரோச்சோர்",
                "name:zh" => "梧槽",
                format!("name:en{tag}") => "English Language pronunciation",
                format!("name:zh{tag}") => "Native zh Language pronunciation",
                // removed for testing dropping of phonemes
                // format!("name:ms{tag}") => "Native ms Language pronunciation",
                format!("name:ta{tag}") => "Native ta Language pronunciation",
                format!("name{tag}") => "English Language pronunciation",
            },
        };
        let b = build(&ways, &Nodes::new(), SINGAPORE);
        let expected = [
            exp_text(
                0,
                "Rochor",
                "en",
                "English Language pronunciation",
                alphabet,
            ),
            exp_text(
                1,
                "梧槽",
                "zh",
                "Native zh Language pronunciation",
                alphabet,
            ),
            exp_text(2, "Rochor", "ms", "", PronunciationAlphabet::None),
            exp_text(
                3,
                "ரோச்சோர்",
                "ta",
                "Native ta Language pronunciation",
                alphabet,
            ),
        ];
        check_names(&b.reader, &b.bc_edge, 4, skip_tagged, false, &expected);
        check_names(&b.reader, &b.cb_edge, 4, skip_tagged, false, &expected);
    }
}

#[test]
fn phonemes_with_langs_test_multi_phonemes2() {
    let _lock = WORKDIR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (tag, alphabet) in PARAMS {
        create_workdir();
        let ways = gurka::ways! {
            "BC" => {
                "highway" => "trunk",
                "osm_id" => "101",
                "ref" => "10",
                "destination" => "Rochor",
                "destination:lang:en" => "Rochor",
                "destination:lang:ms" => "Rochor",
                "destination:lang:ta" => "ரோச்சோர்",
                "destination:lang:zh" => "梧槽",
                format!("destination:lang:en{tag}") => "Rochor ipa",
                // removed for testing dropping of phonems
                // format!("destination:lang:ms{tag}") => "Rochor ipa",
                format!("destination:lang:ta{tag}") => "ரோச்சோர் ipa",
                format!("destination:lang:zh{tag}") => "梧槽 ipa",
            },
        };
        let b = build(&ways, &Nodes::new(), SINGAPORE);
        let expected = [
            exp_text(0, "Rochor", "en", "Rochor ipa", alphabet),
            exp_text(1, "梧槽", "zh", "梧槽 ipa", alphabet),
            exp_text(2, "Rochor", "ms", "", PronunciationAlphabet::None),
            exp_text(3, "ரோச்சோர்", "ta", "ரோச்சோர் ipa", alphabet),
        ];
        check_signs(
            &b.reader,
            &b.bc_edge,
            b.bc_edge_id.id(),
            false,
            4,
            4,
            &expected,
        );
        check_signs(
            &b.reader,
            &b.cb_edge,
            b.cb_edge_id.id(),
            false,
            4,
            4,
            &expected,
        );
    }
}
