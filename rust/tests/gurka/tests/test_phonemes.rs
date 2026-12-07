//! Port of `test/gurka/test_phonemes.cc`.

#![allow(
    clippy::similar_names,
    clippy::cast_possible_truncation,
    clippy::too_many_lines
)]

use std::collections::HashMap;

use baldr::graph_tile::LinguisticMap;
use baldr::{DirectedEdge, GraphId, Language, PronunciationAlphabet, SignInfo};
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{BuildStage, Map, find_edge};
use midgard::pointll::PointLL;

fn build_pbf_map(workdir: &str) -> Map {
    let ascii_map = r"
      A----B----C
            \
             D-------E-------F-------G-------H-------I-------J-------K-------L-------M-------N
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "trunk",
            "name" => "AB",
            "ref" => "ref",
            "int_ref" => "int_ref",
            "direction" => "direction",
            "int_direction" => "int_direction",
            "alt_name" => "alt_name",
            "official_name" => "official_name",
            "name:en" => "name:en",
            "tunnel:name" => "tunnel:name",
            "name:pronunciation" => "name:pronunciation",
            "ref:pronunciation" => "ref:pronunciation",
            "int_ref:pronunciation" => "int_ref:pronunciation",
            "direction:pronunciation" => "direction:pronunciation",
            "int_direction:pronunciation" => "int_direction:pronunciation",
            "alt_name:pronunciation" => "alt_name:pronunciation",
            "official_name:pronunciation" => "official_name:pronunciation",
            "tunnel:name:pronunciation" => "tunnel:name:pronunciation",
            "name:en:pronunciation" => "name:en:pronunciation",
            "name:pronunciation:nt-sampa" => "name:pronunciation:nt-sampa",
            "ref:pronunciation:nt-sampa" => "ref:pronunciation:nt-sampa",
            "int_ref:pronunciation:nt-sampa" => "int_ref:pronunciation:nt-sampa",
            "direction:pronunciation:nt-sampa" => "direction:pronunciation:nt-sampa",
            "int_direction:pronunciation:nt-sampa" => "int_direction:pronunciation:nt-sampa",
            "alt_name:pronunciation:nt-sampa" => "alt_name:pronunciation:nt-sampa",
            "official_name:pronunciation:nt-sampa" => "official_name:pronunciation:nt-sampa",
            "tunnel:name:pronunciation:nt-sampa" => "tunnel:name:pronunciation:nt-sampa",
            "name:en:pronunciation:nt-sampa" => "name:en:pronunciation:nt-sampa",
            "name:pronunciation:katakana" => "name:pronunciation:katakana",
            "ref:pronunciation:katakana" => "ref:pronunciation:katakana",
            "int_ref:pronunciation:katakana" => "int_ref:pronunciation:katakana",
            "direction:pronunciation:katakana" => "direction:pronunciation:katakana",
            "int_direction:pronunciation:katakana" => "int_direction:pronunciation:katakana",
            "alt_name:pronunciation:katakana" => "alt_name:pronunciation:katakana",
            "official_name:pronunciation:katakana" => "official_name:pronunciation:katakana",
            "tunnel:name:pronunciation:katakana" => "tunnel:name:pronunciation:katakana",
            "name:en:pronunciation:katakana" => "name:en:pronunciation:katakana",
            "name:pronunciation:jeita" => "name:pronunciation:jeita",
            "ref:pronunciation:jeita" => "ref:pronunciation:jeita",
            "int_ref:pronunciation:jeita" => "int_ref:pronunciation:jeita",
            "direction:pronunciation:jeita" => "direction:pronunciation:jeita",
            "int_direction:pronunciation:jeita" => "int_direction:pronunciation:jeita",
            "alt_name:pronunciation:jeita" => "alt_name:pronunciation:jeita",
            "official_name:pronunciation:jeita" => "official_name:pronunciation:jeita",
            "tunnel:name:pronunciation:jeita" => "tunnel:name:pronunciation:jeita",
            "name:en:pronunciation:jeita" => "name:en:pronunciation:jeita",
            "destination" => "destination",
            "destination:pronunciation" => "destination:pronunciation",
            "destination:pronunciation:nt-sampa" => "destination:pronunciation:nt-sampa",
            "destination:pronunciation:katakana" => "destination:pronunciation:katakana",
            "destination:pronunciation:jeita" => "destination:pronunciation:jeita",
        },
        "BC" => {
            "highway" => "trunk",
            "name" => "BC",
            "alt_name" => "alt_name",
            "official_name" => "official_name",
            "name:en" => "name:en",
            "name:pronunciation" => "name:pronunciation",
            "alt_name:pronunciation:nt-sampa" => "alt_name:pronunciation:nt-sampa",
            "alt_name:pronunciation:katakana" => "alt_name:pronunciation:katakana",
            "official_name:pronunciation:katakana" => "official_name:pronunciation:katakana",
            "official_name:pronunciation:jeita" => "official_name:pronunciation:jeita",
            "name:en:pronunciation" => "name:en:pronunciation",
            "name:en:pronunciation:katakana" => "name:en:pronunciation:katakana",
            "destination:forward" => "destination:forward",
            "destination:backward" => "destination:backward",
            "destination:ref" => "destination:ref",
            "destination:ref:to" => "destination:ref:to",
            "destination:street" => "destination:street",
            "destination:street:to" => "destination:street:to",
            "junction:ref" => "junction:ref",
            "destination:forward:pronunciation" => "destination:forward:pronunciation",
            "destination:backward:pronunciation" => "destination:backward:pronunciation",
            "destination:ref:pronunciation" => "destination:ref:pronunciation",
            "destination:ref:to:pronunciation" => "destination:ref:to:pronunciation",
            "destination:street:pronunciation" => "destination:street:pronunciation",
            "destination:street:to:pronunciation" => "destination:street:to:pronunciation",
            "junction:ref:pronunciation" => "junction:ref:pronunciation",
            "destination:forward:pronunciation:katakana" => "destination:forward:pronunciation:katakana",
            "destination:backward:pronunciation:katakana" => "destination:backward:pronunciation:katakana",
            "destination:ref:pronunciation:katakana" => "destination:ref:pronunciation:katakana",
            "destination:ref:to:pronunciation:katakana" => "destination:ref:to:pronunciation:katakana",
            "destination:street:pronunciation:katakana" => "destination:street:pronunciation:katakana",
            "destination:street:to:pronunciation:katakana" => "destination:street:to:pronunciation:katakana",
            "junction:ref:pronunciation:katakana" => "junction:ref:pronunciation:katakana",
            "destination:forward:pronunciation:jeita" => "destination:forward:pronunciation:jeita",
            "destination:backward:pronunciation:jeita" => "destination:backward:pronunciation:jeita",
            "destination:ref:pronunciation:jeita" => "destination:ref:pronunciation:jeita",
            "destination:ref:to:pronunciation:jeita" => "destination:ref:to:pronunciation:jeita",
            "destination:street:pronunciation:jeita" => "destination:street:pronunciation:jeita",
            "destination:street:to:pronunciation:jeita" => "destination:street:to:pronunciation:jeita",
            "junction:ref:pronunciation:jeita" => "junction:ref:pronunciation:jeita",
        },
        "BD" => {
            "highway" => "trunk",
            "destination:forward" => "destination:forward",
            "destination:backward" => "destination:backward",
            "destination:ref" => "destination:ref",
            "destination:ref:to" => "destination:ref:to",
            "destination:street" => "destination:street",
            "destination:street:to" => "destination:street:to",
            "junction:ref" => "junction:ref",
            "destination:forward:pronunciation" => "destination:forward:pronunciation",
            "destination:backward:pronunciation" => "destination:backward:pronunciation",
            "destination:ref:pronunciation" => "destination:ref:pronunciation",
            "destination:ref:to:pronunciation" => "destination:ref:to:pronunciation",
            "destination:street:pronunciation" => "destination:street:pronunciation",
            "destination:street:to:pronunciation" => "destination:street:to:pronunciation",
            "junction:ref:pronunciation" => "junction:ref:pronunciation",
            "destination:forward:pronunciation:katakana" => "destination:forward:pronunciation:katakana",
            "destination:backward:pronunciation:katakana" => "destination:backward:pronunciation:katakana",
            "destination:ref:pronunciation:katakana" => "destination:ref:pronunciation:katakana",
            "destination:ref:to:pronunciation:katakana" => "destination:ref:to:pronunciation:katakana",
            "destination:street:pronunciation:katakana" => "destination:street:pronunciation:katakana",
            "destination:street:to:pronunciation:katakana" => "destination:street:to:pronunciation:katakana",
            "junction:ref:pronunciation:katakana" => "junction:ref:pronunciation:katakana",
        },
        "DE" => {
            "highway" => "primary",
            "name" => "DE;xyz street;abc ave",
            "name:pronunciation" => ";;name:pronunciation3",
            "destination" => "destination1;destination2",
            "destination:pronunciation" => "destination:pronunciation1;destination:pronunciation2",
        },
        "EF" => {
            "highway" => "primary_link",
            "name" => "EF;xyz street;abc ave",
            "name:pronunciation" => ";name:pronunciation2;",
            "oneway" => "yes",
            "destination" => "destination1;destination2",
            "destination:pronunciation" => ";",
        },
        "FG" => {
            "highway" => "primary",
            "oneway" => "yes",
            "name" => "FG;xyz street;abc ave",
            "name:pronunciation" => "name:pronunciation1;;",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => ";;destination:pronunciation3",
        },
        "GH" => {
            "highway" => "primary",
            "oneway" => "yes",
            "name" => "GH;xyz street;abc ave",
            "name:pronunciation" => ";name:pronunciation2;name:pronunciation3",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => ";destination:pronunciation2;",
        },
        "HI" => {
            "highway" => "primary",
            "oneway" => "yes",
            "name" => "HI;xyz street;abc ave",
            "name:pronunciation:katakana" => ";name:pronunciation2:katakana;name:pronunciation3:katakana",
            "name:pronunciation:jeita" => ";name:pronunciation2:jeita;name:pronunciation3:jeita",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => ";destination:pronunciation2;destination:pronunciation3",
        },
        "IJ" => {
            "highway" => "primary",
            "oneway" => "yes",
            "name:pronunciation:katakana" => ";name:pronunciation1;;",
            "name:pronunciation:jeita" => ";;name:pronunciation2",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => "destination:pronunciation1;;destination:pronunciation3",
        },
        "JK" => {
            "highway" => "primary",
            "oneway" => "yes",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => "destination:pronunciation1;destination:pronunciation2;",
        },
        "KL" => {
            "highway" => "primary",
            "oneway" => "yes",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation" => "destination:pronunciation1;;",
        },
        "LM" => {
            "highway" => "primary",
            "oneway" => "yes",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation:katakana" => ";destination:pronunciation2:katakana;",
            "destination:pronunciation:jeita" => ";destination:pronunciation2:jeita;",
        },
        "MN" => {
            "highway" => "primary",
            "oneway" => "yes",
            "destination" => "destination1;destination2;destination3",
            "destination:pronunciation:katakana" => ";;destination:pronunciation3:katakana",
            "destination:pronunciation:jeita" => ";destination:pronunciation2:jeita;",
        },
    };

    let nodes = gurka::nodes! {
        "B" => {
            "junction" => "named",
            "name" => "named junction",
            "highway" => "motorway_junction",
            "name:pronunciation" => "named junction:pronunciation",
            "name:pronunciation:nt-sampa" => "named junction:pronunciation:nt-sampa",
            "name:pronunciation:katakana" => "named junction:pronunciation:katakana",
            "name:pronunciation:jeita" => "named junction:pronunciation:jeita",
        },
        "E" => {
            "ref" => "node ref",
            "highway" => "motorway_junction",
            "ref:pronunciation" => "node ref:pronunciation",
            "ref:pronunciation:katakana" => "node ref:pronunciation:katakana",
        },
    };

    let gridsize = 100.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.107_937_4, 52.088_717_4));

    let pbf_filename = format!("{workdir}/map.pbf");
    build_pbf(&layout, &ways, &nodes, &Vec::new(), &pbf_filename, true).unwrap();

    Map {
        config: Config::default(),
        nodes: layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    }
}

fn pronunciation(l: &(u8, u8, Vec<u8>)) -> String {
    String::from_utf8_lossy(&l.2).into_owned()
}

fn alphabet(l: &(u8, u8, Vec<u8>)) -> PronunciationAlphabet {
    PronunciationAlphabet(l.1)
}

fn language(l: &(u8, u8, Vec<u8>)) -> &'static str {
    Language(l.0).as_str()
}

/// A pronunciation that must be attached to the sign or name with `text`.
struct Pron<'a> {
    pronunciation: &'a str,
    text: &'a str,
    alphabet: PronunciationAlphabet,
    language: Option<&'a str>,
}

const fn pron<'a>(
    pronunciation: &'a str,
    text: &'a str,
    alphabet: PronunciationAlphabet,
) -> Pron<'a> {
    Pron {
        pronunciation,
        text,
        alphabet,
        language: None,
    }
}

/// The sign loop shared by every block: a sign without linguistics must be one of `bare`
/// (index, text), one with linguistics must match one of `prons` or, when `blank_ok`, be the
/// blank `nl` record.
fn check_signs(
    signs: &[SignInfo],
    linguistics: &LinguisticMap,
    expected_len: usize,
    bare: &[(u32, &str)],
    prons: &[Pron<'_>],
    blank_ok: bool,
) {
    assert_eq!(signs.len(), expected_len);
    assert_eq!(linguistics.len(), expected_len);
    for (sign_index, sign) in signs.iter().enumerate() {
        let sign_index = sign_index as u32;
        let Some(l) = linguistics.get(&(sign_index as u8)) else {
            let (_, text) = bare
                .iter()
                .find(|(i, _)| *i == sign_index)
                .unwrap_or_else(|| panic!("sign {sign_index} has no linguistics"));
            assert_eq!(sign.text(), *text);
            continue;
        };
        let p = pronunciation(l);
        if let Some(e) = prons.iter().find(|e| e.pronunciation == p) {
            assert_eq!(sign.text(), e.text);
            assert_eq!(alphabet(l), e.alphabet);
            if let Some(lang) = e.language {
                assert_eq!(language(l), lang);
            }
        } else if blank_ok && alphabet(l) == PronunciationAlphabet::None {
            assert_eq!(language(l), "nl");
            assert_eq!(p, "");
        } else {
            panic!("{p} Extra key. This should not happen.");
        }
    }
}

/// The name loop: untagged names at `blank` indexes carry the blank `nl` record, the others
/// (at `named_index` when given) must match one of `prons`.
fn check_names(
    edge: &DirectedEdge,
    tile: &baldr::GraphTile,
    expected_len: usize,
    blank: &[u8],
    named_index: Option<u8>,
    prons: &[Pron<'_>],
) {
    let edgeinfo = tile.edgeinfo(edge).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), expected_len);
    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    for (name_index, name_and_type) in names_and_types.iter().enumerate() {
        let name_index = name_index as u8;
        if name_and_type.2 != 0 {
            // Skip the tagged names
            continue;
        }
        let l = linguistics
            .get(&name_index)
            .unwrap_or_else(|| panic!("name {name_index} has no linguistics"));
        if blank.contains(&name_index) {
            assert_eq!(language(l), "nl");
            assert_eq!(pronunciation(l), "");
            assert_eq!(alphabet(l), PronunciationAlphabet::None);
            continue;
        }
        if let Some(i) = named_index {
            assert_eq!(name_index, i);
        }
        let p = pronunciation(l);
        let e = prons
            .iter()
            .find(|e| e.pronunciation == p)
            .unwrap_or_else(|| panic!("{p} Extra key. This should not happen."));
        assert_eq!(names_and_types[name_index as usize].0, e.text);
        assert_eq!(alphabet(l), e.alphabet);
    }
}

fn edge(
    reader: &GraphReader,
    map: &Map,
    name: &str,
    end: &str,
) -> (GraphId, DirectedEdge, GraphId, DirectedEdge) {
    let (id, e, opp_id, opp) = find_edge(reader, &map.nodes, name, end);
    assert!(e.is_some());
    assert!(opp.is_some());
    (id, *e.unwrap(), opp_id, *opp.unwrap())
}

fn edge_signs(
    reader: &GraphReader,
    e: &DirectedEdge,
    id: GraphId,
) -> (Vec<SignInfo>, LinguisticMap) {
    let tile = reader.get_graph_tile(e.endnode()).unwrap();
    let mut linguistics = LinguisticMap::new();
    let signs = tile.get_signs(id.id(), &mut linguistics, false).unwrap();
    (signs, linguistics)
}

fn build(workdir: &str, alt_and_direction: bool) -> (Map, GraphReader) {
    let workdir = test_utils::resolve(workdir);
    if !std::path::Path::new(&workdir).exists() {
        std::fs::create_dir_all(&workdir).unwrap();
    }
    let mut map = build_pbf_map(&workdir);

    let pt = &mut map.config;
    let flag = if alt_and_direction { "true" } else { "false" };
    pt.put("mjolnir.data_processing.allow_alt_name", flag)
        .unwrap();
    pt.put("mjolnir.data_processing.use_direction_on_ways", flag)
        .unwrap();
    pt.put("mjolnir.tile_dir", &format!("{workdir}/tiles"))
        .unwrap();
    if alt_and_direction {
        let sqlite = format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        );
        pt.put("mjolnir.admin", &sqlite).unwrap();
    }

    let input_files = vec![format!("{workdir}/map.pbf")];
    mjolnir::build_tile_set::build_tile_set(
        pt,
        &input_files,
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    let reader = GraphReader::new(&pt.get_child("mjolnir").unwrap()).unwrap();
    (map, reader)
}

#[test]
fn standalone_phonemes_with_altand_direction() {
    use PronunciationAlphabet as A;

    let (map, graph_reader) = build("test/data/gurka_phonemes_alt_dir", true);

    let (_, ab_edge, _, _) = edge(&graph_reader, &map, "AB", "B");
    let (bc_edge_id, bc_edge, _, _) = edge(&graph_reader, &map, "BC", "C");
    let (bd_edge_id, bd_edge, db_edge_id, db_edge) = edge(&graph_reader, &map, "BD", "D");
    let (de_edge_id, de_edge, ed_edge_id, _) = edge(&graph_reader, &map, "DE", "E");
    let (ef_edge_id, ef_edge, _, _) = edge(&graph_reader, &map, "EF", "F");
    let (fg_edge_id, fg_edge, _, _) = edge(&graph_reader, &map, "FG", "G");
    let (gh_edge_id, gh_edge, _, _) = edge(&graph_reader, &map, "GH", "H");
    let (hi_edge_id, hi_edge, _, _) = edge(&graph_reader, &map, "HI", "I");
    let (ij_edge_id, ij_edge, _, _) = edge(&graph_reader, &map, "IJ", "J");
    let (jk_edge_id, jk_edge, _, _) = edge(&graph_reader, &map, "JK", "K");
    let (kl_edge_id, kl_edge, _, _) = edge(&graph_reader, &map, "KL", "L");
    let (lm_edge_id, lm_edge, _, _) = edge(&graph_reader, &map, "LM", "M");
    let (mn_edge_id, mn_edge, _, _) = edge(&graph_reader, &map, "MN", "N");

    // Test the named junction on the node.  nt-sampa wins
    {
        let node_id = ab_edge.endnode();
        let tile = graph_reader.get_graph_tile(node_id).unwrap();
        let mut linguistics = LinguisticMap::new();
        let signs = tile
            .get_signs(node_id.id(), &mut linguistics, true)
            .unwrap();
        check_signs(
            &signs,
            &linguistics,
            1,
            &[],
            &[
                pron(
                    "named junction:pronunciation:nt-sampa",
                    "named junction",
                    A::NtSampa,
                ),
                pron(
                    "destination:pronunciation:nt-sampa",
                    "destination",
                    A::NtSampa,
                ),
            ],
            false,
        );
    }

    // Test the ref on the node katakana wins.  Also, test empty linguistics
    {
        let tile = graph_reader.get_graph_tile(ef_edge.endnode()).unwrap();
        let (signs, linguistics) = edge_signs(&graph_reader, &ef_edge, ef_edge_id);
        check_signs(
            &signs,
            &linguistics,
            4,
            &[(1, "destination1"), (2, "destination2")],
            &[Pron {
                pronunciation: "node ref:pronunciation:katakana",
                text: "node ref",
                alphabet: A::Katakana,
                language: Some("nl"),
            }],
            true,
        );

        // blank linguistics for names.
        // first and last name is missing in the name field
        check_names(
            &ef_edge,
            &tile,
            3,
            &[0, 2],
            Some(1),
            &[pron("name:pronunciation2", "xyz street", A::Ipa)],
        );
    }

    // Test 2 empty linguistics
    {
        let tile = graph_reader.get_graph_tile(fg_edge.endnode()).unwrap();
        let (signs, linguistics) = edge_signs(&graph_reader, &fg_edge, fg_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(0, "destination1"), (1, "destination2")],
            &[pron("destination:pronunciation3", "destination3", A::Ipa)],
            true,
        );

        // blank linguistics for names.
        // first and last name is missing in the name field
        check_names(
            &fg_edge,
            &tile,
            3,
            &[1, 2],
            Some(0),
            &[pron("name:pronunciation1", "FG", A::Ipa)],
        );
    }

    // Test 2 empty linguistics
    {
        let tile = graph_reader.get_graph_tile(gh_edge.endnode()).unwrap();
        let (signs, linguistics) = edge_signs(&graph_reader, &gh_edge, gh_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(0, "destination1"), (2, "destination3")],
            &[pron("destination:pronunciation2", "destination2", A::Ipa)],
            true,
        );

        // blank linguistics for names.
        check_names(
            &gh_edge,
            &tile,
            3,
            &[0],
            None,
            &[
                pron("name:pronunciation2", "xyz street", A::Ipa),
                pron("name:pronunciation3", "abc ave", A::Ipa),
            ],
        );
    }

    // Test 1 empty pronunciation
    {
        let tile = graph_reader.get_graph_tile(hi_edge.endnode()).unwrap();
        let (signs, linguistics) = edge_signs(&graph_reader, &hi_edge, hi_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(0, "destination1")],
            &[
                pron("destination:pronunciation2", "destination2", A::Ipa),
                pron("destination:pronunciation3", "destination3", A::Ipa),
            ],
            true,
        );

        // blank linguistics for names.
        check_names(
            &hi_edge,
            &tile,
            3,
            &[0],
            None,
            &[
                pron("name:pronunciation2:jeita", "xyz street", A::Jeita),
                pron("name:pronunciation3:jeita", "abc ave", A::Jeita),
            ],
        );
    }

    // Test 1 empty pronunciation
    {
        let tile = graph_reader.get_graph_tile(ij_edge.endnode()).unwrap();
        let (signs, linguistics) = edge_signs(&graph_reader, &ij_edge, ij_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(1, "destination2")],
            &[
                pron("destination:pronunciation1", "destination1", A::Ipa),
                pron("destination:pronunciation3", "destination3", A::Ipa),
            ],
            true,
        );

        // blank linguistics for names.
        check_names(
            &ij_edge,
            &tile,
            1,
            &[0],
            None,
            &[
                pron("name:pronunciation1:katakana", "xyz street", A::Katakana),
                pron("name:pronunciation2:jeita", "abc ave", A::Jeita),
            ],
        );
    }

    // Test 1 empty pronunciation
    {
        let (signs, linguistics) = edge_signs(&graph_reader, &jk_edge, jk_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(2, "destination3")],
            &[
                pron("destination:pronunciation1", "destination1", A::Ipa),
                pron("destination:pronunciation2", "destination2", A::Ipa),
            ],
            true,
        );
    }

    // Test 2 empty linguistics
    {
        let (signs, linguistics) = edge_signs(&graph_reader, &kl_edge, kl_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(1, "destination2"), (2, "destination3")],
            &[pron("destination:pronunciation1", "destination1", A::Ipa)],
            true,
        );
    }

    // Test 2 empty linguistics and jeita wins
    {
        let (signs, linguistics) = edge_signs(&graph_reader, &lm_edge, lm_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(0, "destination1"), (2, "destination3")],
            &[pron(
                "destination:pronunciation2:jeita",
                "destination2",
                A::Jeita,
            )],
            true,
        );
    }

    // Test 2 empty linguistics.  Should have katakanna and jeita
    {
        let (signs, linguistics) = edge_signs(&graph_reader, &mn_edge, mn_edge_id);
        check_signs(
            &signs,
            &linguistics,
            3,
            &[(0, "destination1")],
            &[
                pron(
                    "destination:pronunciation3:katakana",
                    "destination3",
                    A::Katakana,
                ),
                pron("destination:pronunciation2:jeita", "destination2", A::Jeita),
            ],
            true,
        );
    }

    // Test the names.  nt-sampa wins.
    {
        let tile = graph_reader.get_graph_tile(ab_edge.endnode()).unwrap();
        // all should have a pronunciation
        check_names(
            &ab_edge,
            &tile,
            6,
            &[],
            None,
            &[
                pron("name:pronunciation:nt-sampa", "AB", A::NtSampa),
                pron(
                    "tunnel:name:pronunciation:nt-sampa",
                    "tunnel:name",
                    A::NtSampa,
                ),
                pron(
                    "int_ref:pronunciation:nt-sampa int_direction:pronunciation:nt-sampa",
                    "int_ref int_direction",
                    A::NtSampa,
                ),
                pron(
                    "ref:pronunciation:nt-sampa direction:pronunciation:nt-sampa",
                    "ref direction",
                    A::NtSampa,
                ),
                pron("alt_name:pronunciation:nt-sampa", "alt_name", A::NtSampa),
                pron(
                    "official_name:pronunciation:nt-sampa",
                    "official_name",
                    A::NtSampa,
                ),
                pron("name:en:pronunciation:nt-sampa", "name:en", A::NtSampa),
            ],
        );
    }

    // Test the signs.  katakana wins.
    {
        let (signs, linguistics) = edge_signs(&graph_reader, &bd_edge, bd_edge_id);
        check_signs(
            &signs,
            &linguistics,
            6,
            &[],
            &[
                pron(
                    "destination:forward:pronunciation:katakana",
                    "destination:forward",
                    A::Katakana,
                ),
                pron(
                    "destination:street:to:pronunciation:katakana",
                    "destination:street:to",
                    A::Katakana,
                ),
                pron(
                    "destination:ref:to:pronunciation:katakana",
                    "destination:ref:to",
                    A::Katakana,
                ),
                pron(
                    "destination:ref:pronunciation:katakana",
                    "destination:ref",
                    A::Katakana,
                ),
                pron(
                    "destination:street:pronunciation:katakana",
                    "destination:street",
                    A::Katakana,
                ),
                pron(
                    "junction:ref:pronunciation:katakana",
                    "junction:ref",
                    A::Katakana,
                ),
            ],
            false,
        );

        let (signs, linguistics) = edge_signs(&graph_reader, &db_edge, db_edge_id);
        check_signs(
            &signs,
            &linguistics,
            6,
            &[],
            &[
                pron(
                    "destination:backward:pronunciation:katakana",
                    "destination:backward",
                    A::Katakana,
                ),
                pron(
                    "destination:street:to:pronunciation:katakana",
                    "destination:street:to",
                    A::Katakana,
                ),
                pron(
                    "destination:ref:to:pronunciation:katakana",
                    "destination:ref:to",
                    A::Katakana,
                ),
                pron(
                    "destination:ref:pronunciation:katakana",
                    "destination:ref",
                    A::Katakana,
                ),
                pron(
                    "destination:street:pronunciation:katakana",
                    "destination:street",
                    A::Katakana,
                ),
                pron(
                    "junction:ref:pronunciation:katakana",
                    "junction:ref",
                    A::Katakana,
                ),
            ],
            false,
        );

        // more signs.  jeita wins.
        let tile = graph_reader.get_graph_tile(bc_edge.endnode()).unwrap();
        let mut linguistics = LinguisticMap::new();
        let signs = tile
            .get_signs(bc_edge_id.id(), &mut linguistics, false)
            .unwrap();
        check_signs(
            &signs,
            &linguistics,
            6,
            &[],
            &[
                pron(
                    "destination:forward:pronunciation:jeita",
                    "destination:forward",
                    A::Jeita,
                ),
                pron(
                    "destination:street:to:pronunciation:jeita",
                    "destination:street:to",
                    A::Jeita,
                ),
                pron(
                    "destination:ref:to:pronunciation:jeita",
                    "destination:ref:to",
                    A::Jeita,
                ),
                pron(
                    "destination:ref:pronunciation:jeita",
                    "destination:ref",
                    A::Jeita,
                ),
                pron(
                    "destination:street:pronunciation:jeita",
                    "destination:street",
                    A::Jeita,
                ),
                pron("junction:ref:pronunciation:jeita", "junction:ref", A::Jeita),
            ],
            false,
        );

        // ipa wins for the name.
        // nt-sampa wins for the alt_name
        // jeita wins for official_name
        // katakana wins for name:en
        check_names(
            &bc_edge,
            &tile,
            3,
            &[],
            None,
            &[
                pron("name:pronunciation", "BC", A::Ipa),
                pron("alt_name:pronunciation:nt-sampa", "alt_name", A::NtSampa),
                pron(
                    "official_name:pronunciation:jeita",
                    "official_name",
                    A::Jeita,
                ),
                pron("name:en:pronunciation:katakana", "name:en", A::Katakana),
            ],
        );

        // more signs.  should all be ipa
        let mut linguistics = LinguisticMap::new();
        let signs = tile
            .get_signs(de_edge_id.id(), &mut linguistics, false)
            .unwrap();
        let ipa_destinations = [
            pron("destination:pronunciation1", "destination1", A::Ipa),
            pron("destination:pronunciation2", "destination2", A::Ipa),
        ];
        check_signs(&signs, &linguistics, 2, &[], &ipa_destinations, false);

        // blank linguistics for names.
        check_names(
            &de_edge,
            &tile,
            3,
            &[0, 1],
            Some(2),
            &[pron("name:pronunciation3", "abc ave", A::Ipa)],
        );

        // more signs.  should all be ipa
        let mut linguistics = LinguisticMap::new();
        let signs = tile
            .get_signs(ed_edge_id.id(), &mut linguistics, false)
            .unwrap();
        check_signs(&signs, &linguistics, 2, &[], &ipa_destinations, false);
    } // end test the signs
}

#[test]
fn standalone_phonemes_with_no_altand_direction() {
    use PronunciationAlphabet as A;

    let (map, graph_reader) = build("test/data/gurka_phonemes", false);

    let (_, ab_edge, _, _) = edge(&graph_reader, &map, "AB", "B");

    // Test the names.  nt-sampa wins.
    {
        let tile = graph_reader.get_graph_tile(ab_edge.endnode()).unwrap();
        // all should have a pronunciation
        check_names(
            &ab_edge,
            &tile,
            5,
            &[],
            None,
            &[
                pron("name:pronunciation:nt-sampa", "AB", A::NtSampa),
                pron(
                    "tunnel:name:pronunciation:nt-sampa",
                    "tunnel:name",
                    A::NtSampa,
                ),
                pron("int_ref:pronunciation:nt-sampa", "int_ref", A::NtSampa),
                pron("ref:pronunciation:nt-sampa", "ref", A::NtSampa),
                pron(
                    "official_name:pronunciation:nt-sampa",
                    "official_name",
                    A::NtSampa,
                ),
                pron("name:en:pronunciation:nt-sampa", "name:en", A::NtSampa),
            ],
        );
    }
}
