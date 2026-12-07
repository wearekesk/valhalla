//! Port of `test/gurka/test_languages.cc`.

#![allow(
    clippy::too_many_lines,
    clippy::unreadable_literal,
    unused_mut,
    unused_variables,
    non_snake_case
)]

use std::ops::Deref;
use std::sync::{Mutex, MutexGuard, PoisonError};

use baldr::graph_tile::LinguisticMap;
use baldr::{GraphId, Language, PronunciationAlphabet};
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{Map, Relations, find_edge_with};
use midgard::pointll::PointLL;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

type Linguistic = Option<(u8, u8, Vec<u8>)>;

fn language(entry: &Linguistic) -> &'static str {
    Language(entry.as_ref().unwrap().0).as_str()
}

fn alphabet(entry: &Linguistic) -> i32 {
    i32::from(entry.as_ref().unwrap().1)
}

fn pronunciation(entry: &Linguistic) -> String {
    String::from_utf8_lossy(&entry.as_ref().unwrap().2).into_owned()
}

fn maneuver(result: &proto::Api, index: usize) -> &proto::directions_leg::Maneuver {
    &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver[index]
}

fn sign(result: &proto::Api, index: usize) -> proto::TripSign {
    maneuver(result, index).sign.clone().unwrap_or_default()
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    )
}

/// The tiles in a work dir and the fixture that built them. Two fixtures share a work dir, so the
/// tests of a work dir hold its lock and rebuild when the other fixture built last.
type WorkDir = Mutex<Option<(&'static str, Map)>>;

struct FixtureMap(MutexGuard<'static, Option<(&'static str, Map)>>);

impl Deref for FixtureMap {
    type Target = Map;

    fn deref(&self) -> &Map {
        &self.0.as_ref().unwrap().1
    }
}

fn lock(workdir: &'static WorkDir) -> MutexGuard<'static, Option<(&'static str, Map)>> {
    workdir.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The `BuildPBF` + `build_tile_set` steps every fixture's first test runs; the later tests of a
/// fixture reuse its map.
fn build_map(
    workdir: &str,
    ascii_map: &str,
    gridsize_metres: f64,
    topleft: PointLL,
    ways: &gurka::Ways,
    nodes: &gurka::Nodes,
) -> Map {
    let workdir = test_utils::resolve(workdir);
    if std::path::Path::new(&workdir).exists() {
        std::fs::remove_dir_all(&workdir).unwrap();
    }
    std::fs::create_dir_all(&workdir).unwrap();

    let layout = map_to_coordinates(ascii_map, gridsize_metres, topleft);
    let pbf_filename = format!("{workdir}/map.pbf");
    build_pbf(&layout, ways, nodes, &Relations::new(), &pbf_filename, true).unwrap();

    let config = test_utils::make_config(
        &workdir,
        [
            (
                "mjolnir.admin".to_owned(),
                format!(
                    "{}test/data/language_admin.sqlite",
                    test_utils::source_dir()
                ),
            ),
            ("mjolnir.tile_dir".to_owned(), format!("{workdir}/tiles")),
        ],
        &std::collections::HashSet::new(),
    );
    mjolnir::build_tile_set::build_tile_set(
        &config,
        &[pbf_filename],
        gurka::BuildStage::Initialize,
        gurka::BuildStage::Validate,
    )
    .unwrap();

    Map {
        config,
        nodes: layout,
        node_osm_ids: std::collections::HashMap::new(),
        way_osm_ids: std::collections::HashMap::new(),
    }
}

static WORKDIR_0: WorkDir = Mutex::new(None);
static WORKDIR_1: WorkDir = Mutex::new(None);
static WORKDIR_2: WorkDir = Mutex::new(None);
static WORKDIR_3: WorkDir = Mutex::new(None);
static WORKDIR_4: WorkDir = Mutex::new(None);
static WORKDIR_5: WorkDir = Mutex::new(None);
static WORKDIR_6: WorkDir = Mutex::new(None);
static WORKDIR_7: WorkDir = Mutex::new(None);
static WORKDIR_8: WorkDir = Mutex::new(None);
static WORKDIR_9: WorkDir = Mutex::new(None);
static WORKDIR_10: WorkDir = Mutex::new(None);
static WORKDIR_11: WorkDir = Mutex::new(None);
static WORKDIR_12: WorkDir = Mutex::new(None);
static WORKDIR_13: WorkDir = Mutex::new(None);
static WORKDIR_14: WorkDir = Mutex::new(None);
static WORKDIR_15: WorkDir = Mutex::new(None);
static WORKDIR_16: WorkDir = Mutex::new(None);
static WORKDIR_17: WorkDir = Mutex::new(None);

fn route_with_streetname_and_sign_en_united_states_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_0);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_UnitedStates")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {"highway" => "motorway", "name" => "", "ref" => "I 70", "oneway" => "yes"},
            "GHKL" => {"highway" => "motorway", "name" => "", "ref" => "I 70", "oneway" => "yes"},
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "6th Avenue",
                "name:ru" => "6-я авеню",
                "ref" => "SR 37",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "126B",
                "destination" => "York;Lancaster",
                "destination:lang:ru" => "Йорк;Ланкастер",
                "destination:street" => "6th Avenue",
                "destination:street:lang:ru" => "6-я авеню",
                "destination:ref" => "SR 37",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "I 70 East",
                "destination:ref:lang:ru" => "Я 70 Восток",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "126B",
                "destination:street:to" => "Main Street",
                "destination:street:to:lang:ru" => "Главная улица",
                "destination:ref:to" => "I 80",
                "destination:ref:to:lang:ru" => "Я 80",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "I 70 West",
                "destination:ref:lang:ru" => "Я 70 Запад",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "",
                "name:en" => "West 8th Street",
                "name:ru" => "Западная 8-я стрит",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "York",
                "destination:street" => "West 8th Street",
                "destination:street:lang:ru" => "Западная 8-я стрит",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "M Junction"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_UnitedStates",
            ascii_map,
            100.0,
            PointLL::new(-82.68811, 40.22535),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_UnitedStates", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_united_states_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_en_united_states_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(&result, &["I 70", "", "6th Avenue/SR 37"], "");

    // Verify starting on I 70
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "I 70"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "SR 37"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "6th Avenue"
    );

    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "York"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Lancaster"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 5);
    assert_eq!(linguistics.len(), 5);

    assert_eq!(edge_signs[0].text(), "126B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "SR 37");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "6th Avenue");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "York");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Lancaster");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "6th Avenue"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "SR 37"
    );

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 2);

    assert_eq!(names_and_types[0].0, "6th Avenue");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "SR 37");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_united_states_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_en_united_states_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(&result, &["I 70", "", "6th Avenue/SR 37"], "");

    // Verify starting on I 70
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "I 70"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "I 80"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Main Street"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 3);

    assert_eq!(edge_signs[0].text(), "126B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "I 80");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Main Street");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_united_states_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_en_united_states_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6th Avenue/SR 37",
            "6th Avenue/SR 37",
            "6th Avenue/SR 37",
            "",
            "West 8th Street",
        ],
        "",
    );

    // Verify starting on 6th Avenue/SR 37
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "6th Avenue"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "SR 37"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 1);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "West 8th Street"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "York"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 2);

    assert_eq!(edge_signs[0].text(), "West 8th Street");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());

    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "York");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());

    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_united_states_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_en_united_states_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6th Avenue/SR 37",
            "6th Avenue/SR 37",
            "6th Avenue/SR 37",
            "6th Avenue/SR 37",
            "West 8th Street",
        ],
        "",
    );

    // Verify starting on 6th Avenue/SR 37
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "6th Avenue"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "SR 37"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "West 8th Street"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "West 8th Street");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in US
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_fr_nl_brussels_belgium_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_1);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_fr_nl_BrusselsBelgium")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {"highway" => "motorway", "name" => "", "ref" => "E40", "oneway" => "yes"},
            "GHKL" => {"highway" => "motorway", "name" => "", "ref" => "E40", "oneway" => "yes"},
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "Rue Bodenbroek - Bodenbroekstraat",
                "name:fr" => "Rue Bodenbroek",
                "name:nl" => "Bodenbroekstraat",
                "ref" => "N6",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "12",
                "destination" => "Brussel;Namen",
                "destination:street" => "Bodenbroekstraat",
                "destination:street:lang:fr" => "Rue Bodenbroek",
                "destination:street:lang:nl" => "Bodenbroekstraat",
                "destination:ref" => "N6",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E40",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "12",
                "destination:street:to" => "Koningsstraat",
                "destination:street:to:lang:fr" => "Rue Royale",
                "destination:street:to:lang:nl" => "Koningsstraat",
                "destination:ref:to" => "E19",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E40",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Rue Lebeau - Lebeaustraat",
                "name:fr" => "Rue Lebeau",
                "name:nl" => "Lebeaustraat",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Brussel",
                "destination:street" => "Lebeaustraat",
                "destination:street:lang:fr" => "Rue Lebeau",
                "destination:street:lang:nl" => "Lebeaustraat",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "Zaventem"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_fr_nl_BrusselsBelgium",
            ascii_map,
            100.0,
            PointLL::new(4.3516970, 50.8465573),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_fr_nl_BrusselsBelgium", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &["E40", "", "Rue Bodenbroek/Bodenbroekstraat/N6"],
        "",
    );

    // Verify starting on E40
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "E40"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 3);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "N6"
    );
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "Bodenbroekstraat"
    );
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[2].text,
        "Rue Bodenbroek"
    );
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "Brussel"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Namen"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Rue Bodenbroek"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Bodenbroekstraat"
    );

    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "N6");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 6);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "12");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "N6");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Bodenbroekstraat");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "nl");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Rue Bodenbroek");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Brussel");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[5].text(), "Namen");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_none());

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);

    assert_eq!(names_and_types[0].0, "Rue Bodenbroek");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "Bodenbroekstraat");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "nl");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "N6");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &["E40", "", "Rue Bodenbroek/Bodenbroekstraat/N6"],
        "",
    );

    // Verify starting on E40
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "E40"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "E19"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Koningsstraat"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "Rue Royale"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "12");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "E19");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Koningsstraat");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "nl");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Rue Royale");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "",
            "Rue Lebeau/Lebeaustraat",
        ],
        "",
    );

    // Verify starting on Rue Bodenbroek/Bodenbroekstraat/N6
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Rue Bodenbroek"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Bodenbroekstraat"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "N6");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "Lebeaustraat"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Rue Lebeau"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "Brussel"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "Lebeaustraat");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "nl");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Rue Lebeau");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Brussel");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Bodenbroek/Bodenbroekstraat/N6",
            "Rue Lebeau/Lebeaustraat",
        ],
        "",
    );

    // Verify starting on Rue Bodenbroek/Bodenbroekstraat/N6
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Rue Bodenbroek"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Bodenbroekstraat"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "N6");

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Rue Lebeau"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Lebeaustraat"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Rue Lebeau");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Lebeaustraat");
    assert_eq!(language(&lang_iter), "nl");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in Belgium
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_ru_be_minsk_belarus_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_2);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_ru_be_MinskBelarus")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {"highway" => "motorway", "name" => "", "ref" => "М2", "oneway" => "yes"},
            "GHKL" => {"highway" => "motorway", "name" => "", "ref" => "М2", "oneway" => "yes"},
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "МКАД, 1-й километр",
                "name:ru" => "МКАД, 1-й километр",
                "name:be" => "1-ы кіламетр МКАД",
                "ref" => "M9",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "12",
                "destination" => "Гомель;Слуцк",
                "destination:street" => "1-ы кіламетр МКАД",
                "destination:street:lang:ru" => "МКАД, 1-й километр",
                "destination:street:lang:be" => "1-ы кіламетр МКАД",
                "destination:ref" => "M9",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "М2",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "12",
                "destination:street:to" => "Партизанский проспект",
                "destination:street:to:lang:ru" => "Партизанский проспект",
                "destination:street:to:lang:be" => "Партызанскі праспект",
                "destination:ref:to" => "M4",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "М2",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Днепровская улица",
                "name:ru" => "Днепровская улица",
                "name:be" => "Дняпроўская вуліца",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Гомель",
                "destination:street" => "Днепровская улица",
                "destination:street:lang:ru" => "Днепровская улица",
                "destination:street:lang:be" => "Дняпроўская вуліца",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "Zaventem"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_ru_be_MinskBelarus",
            ascii_map,
            100.0,
            PointLL::new(27.56191, 53.90246),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_ru_be_MinskBelarus", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_ru_be_minsk_belarus_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_ru_be_minsk_belarus_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &["М2", "", "МКАД, 1-й километр/1-ы кіламетр МКАД/M9"],
        "",
    );

    // Verify starting on М2
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(maneuver(&result, maneuver_index).street_name[0].value, "М2");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 3);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "M9"
    );
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "1-ы кіламетр МКАД"
    );
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[2].text,
        "МКАД, 1-й километр"
    );
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "Гомель"
    );
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Слуцк"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "МКАД, 1-й километр"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "1-ы кіламетр МКАД"
    );

    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "M9");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 6);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "12");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "M9");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "1-ы кіламетр МКАД");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "be");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "МКАД, 1-й километр");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ru");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Гомель");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[5].text(), "Слуцк");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_none());

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);

    assert_eq!(names_and_types[0].0, "МКАД, 1-й километр");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "ru");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "1-ы кіламетр МКАД");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "be");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "M9");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ru_be_minsk_belarus_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_ru_be_minsk_belarus_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &["М2", "", "МКАД, 1-й километр/1-ы кіламетр МКАД/M9"],
        "",
    );

    // Verify starting on М2
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(maneuver(&result, maneuver_index).street_name[0].value, "М2");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "M4"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Партизанский проспект"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "Партызанскі праспект"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "12");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "M4");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Партизанский проспект");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ru");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Партызанскі праспект");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "be");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_ru_be_minsk_belarus_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_ru_be_minsk_belarus_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "",
            "Днепровская улица/Дняпроўская вуліца",
        ],
        "",
    );

    // Verify starting on МКАД, 1-й километр/1-ы кіламетр МКАД/M9
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "МКАД, 1-й километр"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "1-ы кіламетр МКАД"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "M9");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "Днепровская улица"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Дняпроўская вуліца"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "Гомель"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "Днепровская улица");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ru");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Дняпроўская вуліца");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "be");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Гомель");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ru_be_minsk_belarus_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_ru_be_minsk_belarus_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "МКАД, 1-й километр/1-ы кіламетр МКАД/M9",
            "Днепровская улица/Дняпроўская вуліца",
        ],
        "",
    );

    // Verify starting on МКАД, 1-й километр/1-ы кіламетр МКАД/M9
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "МКАД, 1-й километр"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "1-ы кіламетр МКАД"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "M9");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Днепровская улица");
    assert_eq!(language(&lang_iter), "ru");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Дняпроўская вуліца");
    assert_eq!(language(&lang_iter), "be");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in Belarus
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_cy_en_wales_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_3);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_cy_en_Wales")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {
                "highway" => "motorway",
                "name" => "Gwibffordd Gogledd Cymru / North Wales Expressway",
                "name:en" => "North Wales Expressway",
                "name:cy" => "Gwibffordd Gogledd Cymru",
                "ref" => "A55",
                "oneway" => "yes",
            },
            "GHKL" => {
                "highway" => "motorway",
                "name" => "Gwibffordd Gogledd Cymru / North Wales Expressway",
                "name:en" => "North Wales Expressway",
                "name:cy" => "Gwibffordd Gogledd Cymru",
                "ref" => "A55",
                "oneway" => "yes",
            },
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "Caernarfon Road",
                "name:cy" => "Ffordd Caernarfon",
                "ref" => "A4087",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination" => "Newport;",
                "destination:lang:cy" => "Casnewydd",
                "destination:street" => "Caernarfon Road",
                "destination:street:lang:cy" => "Ffordd Caernarfon",
                "destination:ref" => "A4087",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "A55",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination:street:to" => "Ainon Road",
                "destination:street:to:lang:cy" => "Ffordd Ainion",
                "destination:ref:to" => "M4",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "A55",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "North Street",
                "name:en" => "Penchwintan Road",
                "name:cy" => "Ffordd Penchwintan",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Newport",
                "destination:street" => "Penchwintan Road",
                "destination:street:lang:cy" => "Ffordd Penchwintan",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "M Junction"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_cy_en_Wales",
            ascii_map,
            100.0,
            PointLL::new(-3.73895, 52.29282),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_cy_en_Wales", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_cy_en_wales_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_cy_en_wales_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "A55/Gwibffordd Gogledd Cymru/North Wales Expressway",
            "",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
        ],
        "",
    );

    // Verify starting on A55
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "A55"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Gwibffordd Gogledd Cymru"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "North Wales Expressway"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 3);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "A4087"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "Caernarfon Road"
    );

    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "Newport"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Caernarfon Road"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Ffordd Caernarfon"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "A4087"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 6);
    assert_eq!(linguistics.len(), 4);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "A4087");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Caernarfon Road");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Ffordd Caernarfon");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "cy");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Newport");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[5].text(), "Casnewydd");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "cy");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);

    assert_eq!(names_and_types[0].0, "Caernarfon Road");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "Ffordd Caernarfon");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "cy");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "A4087");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_cy_en_wales_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_cy_en_wales_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "A55/Gwibffordd Gogledd Cymru/North Wales Expressway",
            "",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
        ],
        "",
    );

    // Verify starting on A55
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "A55"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Gwibffordd Gogledd Cymru"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "North Wales Expressway"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "M4"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Ainon Road"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "M4");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Ainon Road");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Ffordd Ainion");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "cy");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_cy_en_wales_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_cy_en_wales_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "",
            "North Street/Ffordd Penchwintan/Penchwintan Road",
        ],
        "",
    );

    // Verify starting on Caernarfon Road/A4087
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Caernarfon Road"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Ffordd Caernarfon"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "A4087"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "Penchwintan Road"
    );
    // GREG
    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Ffordd Penchwintan"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "Newport"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "Penchwintan Road");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Ffordd Penchwintan");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "cy");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Newport");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_cy_en_wales_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_cy_en_wales_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "Caernarfon Road/Ffordd Caernarfon/A4087",
            "North Street/Ffordd Penchwintan/Penchwintan Road",
        ],
        "",
    );

    // Verify starting on Caernarfon Road/A4087
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Caernarfon Road"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Ffordd Caernarfon"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "A4087"
    );

    // Verify street name language tag
    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "North Street"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Ffordd Penchwintan"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Penchwintan Road"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 3);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_none());
    assert_eq!(names_and_types[0].0, "North Street");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Ffordd Penchwintan");
    assert_eq!(language(&lang_iter), "cy");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&2).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[2].0, "Penchwintan Road");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in UK
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_fr_nl_brussels_belgium_right_left_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_4);
    if guard.as_ref().is_none_or(|(owner, _)| {
        *owner != "RouteWithStreetnameAndSign_fr_nl_BrusselsBelgiumRightLeft"
    }) {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Chaussée de Gand - Steenweg op Gent/Gentsesteenweg",
                "name:fr" => "Chaussée de Gand",
                "name:left" => "Chaussée de Gand - Gentsesteenweg",
                "name:left:nl" => "Gentsesteenweg",
                "name:right" => "Chaussée de Gand - Steenweg op Gent",
                "name:right:nl" => "Steenweg op Gent",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_fr_nl_BrusselsBelgiumRightLeft",
            ascii_map,
            100.0,
            PointLL::new(4.3516970, 50.8465573),
            &ways,
            &nodes,
        );
        *guard = Some((
            "RouteWithStreetnameAndSign_fr_nl_BrusselsBelgiumRightLeft",
            map,
        ));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_right_left_check_right_names() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_right_left_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Chaussée de Gand/Steenweg op Gent"], "");

    // Verify starting on Chaussée de Gand/Steenweg op Gent
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Chaussée de Gand"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Steenweg op Gent"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Chaussée de Gand");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Steenweg op Gent");
    assert_eq!(language(&lang_iter), "nl");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_fr_nl_brussels_belgium_right_left_check_left_names() {
    let fixture = route_with_streetname_and_sign_fr_nl_brussels_belgium_right_left_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Chaussée de Gand/Gentsesteenweg"], "");

    // Verify starting on Chaussée de Gand/Gentsesteenweg
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Chaussée de Gand"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Gentsesteenweg"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Chaussée de Gand");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Gentsesteenweg");
    assert_eq!(language(&lang_iter), "nl");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

fn route_with_streetname_and_sign_en_us_forward_backward_with_name_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_5);
    if guard.as_ref().is_none_or(|(owner, _)| {
        *owner != "RouteWithStreetnameAndSign_en_USForwardBackwardWithName"
    }) {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Waltonville Road",
                "name:forward" => "Waltonville Road",
                "name:backward" => "Quarry Road",
                "ref" => "C-1;A",
                "ref:right" => "C-1",
                "ref:left" => "A",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_USForwardBackwardwithName",
            ascii_map,
            100.0,
            PointLL::new(-76.69980, 40.25882),
            &ways,
            &nodes,
        );
        *guard = Some((
            "RouteWithStreetnameAndSign_en_USForwardBackwardWithName",
            map,
        ));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_us_forward_backward_with_name_check_forward_names() {
    let fixture = route_with_streetname_and_sign_en_us_forward_backward_with_name_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Waltonville Road/C-1"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Waltonville Road");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "C-1");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_us_forward_backward_with_name_check_backward_names() {
    let fixture = route_with_streetname_and_sign_en_us_forward_backward_with_name_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Quarry Road/A"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Quarry Road");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "A");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

fn route_with_streetname_and_sign_en_us_forward_backward_no_name_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_5);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_USForwardBackwardNoName")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "",
                "name:forward" => "Waltonville Road",
                "name:backward" => "Quarry Road",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_USForwardBackwardwithName",
            ascii_map,
            100.0,
            PointLL::new(-76.69980, 40.25882),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_USForwardBackwardNoName", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_us_forward_backward_no_name_check_forward_names() {
    let fixture = route_with_streetname_and_sign_en_us_forward_backward_no_name_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Waltonville Road"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Waltonville Road");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_us_forward_backward_no_name_check_backward_names() {
    let fixture = route_with_streetname_and_sign_en_us_forward_backward_no_name_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Quarry Road"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Quarry Road");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

fn route_with_streetname_and_sign_fr_nl_mesen_belgium_right_left_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_6);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_fr_nl_MesenBelgiumRightLeft")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "QMPO" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Komenstraat - Chemin des Quatre Rois",
                "name:left" => "Chemin des Quatre Rois",
                "name:left:fr" => "Chemin des Quatre Rois",
                "name:left:nl" => "Vier Koningenweg",
                "name:right" => "Komenstraat",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_fr_nl_MesenBelgiumRightLeft",
            ascii_map,
            100.0,
            PointLL::new(2.9305333, 50.7672572),
            &ways,
            &nodes,
        );
        *guard = Some((
            "RouteWithStreetnameAndSign_fr_nl_MesenBelgiumRightLeft",
            map,
        ));
    }
    FixtureMap(guard)
}

#[test]
#[ignore = "commented out upstream: TODO  Fix this edge case. This works while using degrees (boost) for points but it is too slow."]
fn route_with_streetname_and_sign_fr_nl_mesen_belgium_right_left_check_right_names() {
    let fixture = route_with_streetname_and_sign_fr_nl_mesen_belgium_right_left_map();
    let the_map: &Map = &fixture;

    // Supports name:left when traveling O to Q.  Supports name:right when traveling Q to O
    // See https://www.openstreetmap.org/relation/90348#map=15/50.7660/2.9469 and
    // https://www.openstreetmap.org/way/30126046#map=17/50.76759/2.93026 note the way has been flipped.
    // starts at O and ends at Q Bail on language as the way left and right and name info is not 100%
    // correct and we are traversing on the polygon perimeters

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Komenstraat"], "");

    // Verify starting on Komenstraat
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Komenstraat"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_none());
    assert_eq!(names_and_types[0].0, "Komenstraat");
}

#[test]
#[ignore = "commented out upstream: TODO  Fix this edge case. This works while using degrees (boost) for points but it is too slow."]
fn route_with_streetname_and_sign_fr_nl_mesen_belgium_right_left_check_left_names() {
    let fixture = route_with_streetname_and_sign_fr_nl_mesen_belgium_right_left_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Chemin des Quatre Rois"], "");

    // Verify starting on Chaussée de Gand/Steenweg op Gent
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 1);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Chemin des Quatre Rois"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_none());
    assert_eq!(names_and_types[0].0, "Chemin des Quatre Rois");
}

fn route_with_streetname_and_sign_fr_de_fribourg_switzerland_multi_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_7);
    if guard.as_ref().is_none_or(|(owner, _)| {
        *owner != "RouteWithStreetnameAndSign_fr_de_FribourgSwitzerlandMulti"
    }) {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "QMPO" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Route des Alpes / Alpenstrasse",
                "name:de" => "Alpenstrasse",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_fr_de_FribourgSwitzerlandMulti",
            ascii_map,
            100.0,
            PointLL::new(7.159328, 46.805244),
            &ways,
            &nodes,
        );
        *guard = Some((
            "RouteWithStreetnameAndSign_fr_de_FribourgSwitzerlandMulti",
            map,
        ));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_fr_de_fribourg_switzerland_multi_check_forward_names() {
    let fixture = route_with_streetname_and_sign_fr_de_fribourg_switzerland_multi_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Route des Alpes/Alpenstrasse"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[0].0, "Route des Alpes");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[1].0, "Alpenstrasse");
}

#[test]
fn route_with_streetname_and_sign_fr_de_fribourg_switzerland_multi_check_backward_names() {
    let fixture = route_with_streetname_and_sign_fr_de_fribourg_switzerland_multi_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Route des Alpes/Alpenstrasse"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[0].0, "Route des Alpes");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[1].0, "Alpenstrasse");
}

fn route_with_streetname_and_sign_rm_de_bivio_switzerland_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_8);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_rm_de_BivioSwitzerland")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Vea del Giulia",
                "name:it" => "Vea del Giulia",
                "name:de" => "Julierstrasse",
                "name:rm" => "Via digl Gelgia",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_rm_de_BivioSwitzerland",
            ascii_map,
            100.0,
            PointLL::new(9.65035, 46.46977),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_rm_de_BivioSwitzerland", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_rm_de_bivio_switzerland_check_forward_names() {
    let fixture = route_with_streetname_and_sign_rm_de_bivio_switzerland_map();
    let the_map: &Map = &fixture;

    // language IT should be dropped, but since in name tag we don't toss.
    // Lingustic polys/default linguistics in this area is rm and de.
    // actual hotel address:
    // Hotel Post, Julierstrasse 64 CH-7457 Bivio

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &["Vea del Giulia/Via digl Gelgia/Julierstrasse"],
        "",
    );
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 3);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_none());
    assert_eq!(names_and_types[0].0, "Vea del Giulia");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "rm");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[1].0, "Via digl Gelgia");

    let lang_iter = linguistics.get(&2).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[2].0, "Julierstrasse");
}

#[test]
fn route_with_streetname_and_sign_rm_de_bivio_switzerland_check_backward_names() {
    let fixture = route_with_streetname_and_sign_rm_de_bivio_switzerland_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(
        &result,
        &["Vea del Giulia/Via digl Gelgia/Julierstrasse"],
        "",
    );
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 3);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_none());
    assert_eq!(names_and_types[0].0, "Vea del Giulia");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "rm");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[1].0, "Via digl Gelgia");

    let lang_iter = linguistics.get(&2).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[2].0, "Julierstrasse");
}

fn route_with_streetname_and_sign_de_zurich_switzerland_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_9);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_de_ZurichSwitzerland")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {"highway" => "secondary", "osm_id" => "103", "name" => "Werdstrasse"},
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_de_ZurichSwitzerland",
            ascii_map,
            100.0,
            PointLL::new(8.5355, 47.3726),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_de_ZurichSwitzerland", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_de_zurich_switzerland_check_forward_names() {
    let fixture = route_with_streetname_and_sign_de_zurich_switzerland_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Werdstrasse"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[0].0, "Werdstrasse");
}

#[test]
fn route_with_streetname_and_sign_de_zurich_switzerland_check_backward_names() {
    let fixture = route_with_streetname_and_sign_de_zurich_switzerland_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Werdstrasse"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 1);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[0].0, "Werdstrasse");
}

fn route_with_streetname_and_sign_fr_nl_eupen_belgium_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_10);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_fr_nl_EupenBelgium")
    {
        let ascii_map = r"
                       D
               O------PM------Q

    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Bergstraße",
                "name:de" => "Bergstraße",
                "name:fr" => "Rue de la Montagne",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Eupen",
                "destination:street" => "Bergstraße",
                "destination:street:lang:fr" => "Rue de la Montagne",
                "destination:street:lang:nl" => "Lebeaustraat",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_fr_nl_EupenBelgium",
            ascii_map,
            100.0,
            PointLL::new(6.03475, 50.62766),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_fr_nl_EupenBelgium", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_fr_nl_eupen_belgium_check_lingustic_poly() {
    let fixture = route_with_streetname_and_sign_fr_nl_eupen_belgium_map();
    let the_map: &Map = &fixture;

    // Supports DE and FR.  DE is a higher priority as it is a German community
    // See https://www.openstreetmap.org/relation/2425209#map=10/50.4440/6.1805 and
    // https://www.openstreetmap.org/relation/90348

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Bergstraße/Rue de la Montagne",
            "Bergstraße/Rue de la Montagne",
        ],
        "",
    );

    // Verify starting on Chaussée de Gand/Steenweg op Gent
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Bergstraße"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Rue de la Montagne"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Bergstraße");
    assert_eq!(language(&lang_iter), "de");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Rue de la Montagne");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut sign_linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut sign_linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(sign_linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "Bergstraße");
    let iter = sign_linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "de");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Rue de la Montagne");
    let iter = sign_linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Eupen");
    let iter = sign_linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

fn route_with_streetname_and_sign_ja_en_japan_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_11);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_ja_en_Japan")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {
                "highway" => "motorway",
                "name" => "首都高速6号向島線",
                "name:en" => "Shuto Expressway Route 6 Mukojima Line",
                "name:es" => "Ruta 6 Mukojima de la Autopista Shuto",
                "name:ja" => "首都高速6号向島線",
                "name:ru" => "Шоссе Мукодзима",
                "ref" => "6",
                "oneway" => "yes",
            },
            "GHKL" => {
                "highway" => "motorway",
                "name" => "首都高速6号向島線",
                "name:en" => "Shuto Expressway Route 6 Mukojima Line",
                "name:es" => "Ruta 6 Mukojima de la Autopista Shuto",
                "name:ja" => "首都高速6号向島線",
                "name:ru" => "Шоссе Мукодзима",
                "ref" => "6",
                "oneway" => "yes",
            },
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "常磐道;東北道",
                "name:en" => "Joban Expressway;Tohoku Expressway",
                "ref" => "E6;E4",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination" => "常磐道;東北道;",
                "destination:lang:en" => "Joban Expressway;Tohoku Expressway",
                "destination:street" => "清洲橋通り",
                "destination:street:lang:en" => "Kiyosubashi-dori Avenue",
                "destination:street:lang:es" => "Calle Kiyosubashi",
                "destination:street:lang:ja" => "清洲橋通り",
                "destination:street:lang:ja_rm" => "Kiyosubashi Dōri",
                "destination:ref" => "E6;E4",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E6;E4",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination:street:to" => "清澄通り",
                "destination:street:to:lang:en" => "Kiyosumi-dori",
                "destination:street:to:lang:es" => "Calle Kiyosumi",
                "destination:street:to:lang:ja_kana" => "きよすみどおり",
                "destination:ref:to" => "M4",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E6;E4",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "国技館通り",
                "name:en" => "Kokugikan-dori",
                "name:es" => "Calle Kokugikan",
                "name:ja_kana" => "こくぎかんどおり",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "大和街道",
                "destination:street" => "国技館通り",
                "destination:street:lang:en" => "Kokugikan-dori",
                "destination:street:lang:es" => "Calle Kokugikan",
                "destination:street:lang:ja_kana" => "こくぎかんどおり",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {
                "highway" => "traffic_signals",
                "name" => "両国二丁目",
                "name:en" => "Ryogoku 2-chome",
            },
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_ja_en_Japan",
            ascii_map,
            100.0,
            PointLL::new(139.79079, 35.69194),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_ja_en_Japan", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6/首都高速6号向島線/Shuto Expressway Route 6 Mukojima Line",
            "",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
        ],
        "",
    );

    // Verify starting on 6
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(maneuver(&result, maneuver_index).street_name[0].value, "6");
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "首都高速6号向島線"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Shuto Expressway Route 6 Mukojima Line"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 4);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "E6"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "E4"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[2].text,
        "清洲橋通り"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[3].text,
        "Kiyosubashi-dori Avenue"
    );

    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 4);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "常磐道"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "東北道"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "Joban Expressway"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[3].text,
        "Tohoku Expressway"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 6);

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "常磐道"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "東北道"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Joban Expressway"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[3].value,
        "Tohoku Expressway"
    );

    assert_eq!(maneuver(&result, maneuver_index).street_name[4].value, "E6");

    assert_eq!(maneuver(&result, maneuver_index).street_name[5].value, "E4");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 9);
    assert_eq!(linguistics.len(), 6);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "E6");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "E4");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[3].text(), "清洲橋通り");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Kiyosubashi-dori Avenue");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[5].text(), "常磐道");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[6].text(), "東北道");
    let iter = linguistics.get(&6).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[7].text(), "Joban Expressway");
    let iter = linguistics.get(&7).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[8].text(), "Tohoku Expressway");
    let iter = linguistics.get(&8).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 6);

    assert_eq!(names_and_types[0].0, "常磐道");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "東北道");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "Joban Expressway");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[3].0, "Tohoku Expressway");
    let lang_iter = name_linguistics.get(&3).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[4].0, "E6");
    let lang_iter = name_linguistics.get(&4).cloned();
    assert!(lang_iter.is_none());

    assert_eq!(names_and_types[5].0, "E4");
    let lang_iter = name_linguistics.get(&5).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6/首都高速6号向島線/Shuto Expressway Route 6 Mukojima Line",
            "",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
        ],
        "",
    );

    // Verify starting on 6
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(maneuver(&result, maneuver_index).street_name[0].value, "6");
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "首都高速6号向島線"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Shuto Expressway Route 6 Mukojima Line"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "M4"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "清澄通り"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "Kiyosumi-dori"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "M4");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "清澄通り");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Kiyosumi-dori");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "",
            "国技館通り/Kokugikan-dori",
        ],
        "",
    );

    // Verify starting on 常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 6);
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 6);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "常磐道"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "東北道"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Joban Expressway"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[3].value,
        "Tohoku Expressway"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[4].value, "E6");
    assert_eq!(maneuver(&result, maneuver_index).street_name[5].value, "E4");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "国技館通り"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Kokugikan-dori"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "大和街道"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "国技館通り");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Kokugikan-dori");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "大和街道");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "国技館通り/Kokugikan-dori",
        ],
        "",
    );

    // Verify starting on 常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 6);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "常磐道"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "東北道"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Joban Expressway"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[3].value,
        "Tohoku Expressway"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[4].value, "E6");
    assert_eq!(maneuver(&result, maneuver_index).street_name[5].value, "E4");

    // Verify street name language tag
    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "国技館通り"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Kokugikan-dori"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "国技館通り");
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Kokugikan-dori");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // Junction should exist here.  Named junctions are allowed in JP
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).junction_names[0].text,
        "両国二丁目"
    );

    assert_eq!(
        sign(&result, maneuver_index).junction_names[1].text,
        "Ryogoku 2-chome"
    );

    let (DM_edge_id, DM_edge, MD_edge_id, MD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "M",
        GraphId::default(),
        100,
        false,
    );
    assert!(DM_edge.is_some());
    assert!(MD_edge.is_some());

    let node_id = DM_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();

    let mut sign_linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(node_id.id(), &mut sign_linguistics, true)
        .unwrap();

    assert_eq!(edge_signs.len(), 2);
    assert_eq!(sign_linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "両国二丁目");
    let iter = sign_linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Ryogoku 2-chome");
    let iter = sign_linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

fn route_with_streetname_and_sign_en_fr_ottawa_canada_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_12);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_fr_OttawaCanada")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {
                "highway" => "motorway",
                "name" => "Highway 417",
                "name:en" => "Highway 417",
                "name:fr" => "Route 417",
                "ref" => "417",
                "nat_name" => "Trans-Canada Highway",
                "nat_name:en" => "Trans-Canada Highway",
                "nat_name:fr" => "   Route Transcanadienne",
                "oneway" => "yes",
            },
            "GHKL" => {
                "highway" => "motorway",
                "name" => "Highway 417",
                "name:en" => "Highway 417",
                "name:fr" => "Route 417",
                "ref" => "417",
                "nat_name" => "Trans-Canada Highway",
                "nat_name:en" => "Trans-Canada Highway",
                "nat_name:fr" => "   Route Transcanadienne",
                "oneway" => "yes",
            },
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "",
                "name:en" => "Vanier Parkway",
                "name:fr" => "promenade Vanier",
                "ref" => "19",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination" => "Sandy Hill;",
                "destination:lang:fr" => "Colline de sable",
                "destination:street" => "Vanier Parkway;Riverside Drive",
                "destination:street:lang:fr" => "Promenade Vanier;Promenade Riverside",
                "destination:street:lang:en" => "Vanier Parkway;Riverside Drive",
                "destination:ref" => "19",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "417",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination:street:to" => "Queen Street",
                "destination:street:to:lang:fr" => "rue Queen",
                "destination:ref:to" => "19",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "417",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Albert Street",
                "name:en" => "Albert Street",
                "name:fr" => "rue Albert",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Centretown",
                "destination:street" => "rue Albert",
                "destination:street:lang:en" => "Albert Street",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "M Junction"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_fr_OttawaCanada",
            ascii_map,
            100.0,
            PointLL::new(-75.6625, 45.3940),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_fr_OttawaCanada", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_fr_ottawa_canada_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_en_fr_ottawa_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "417/Highway 417/Route 417",
            "",
            "Vanier Parkway/promenade Vanier/19",
        ],
        "",
    );

    // Verify starting on 417
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Highway 417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Route 417"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 5);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "19"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "Vanier Parkway"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[2].text,
        "Riverside Drive"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[3].text,
        "Promenade Vanier"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[4].text,
        "Promenade Riverside"
    );

    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "Sandy Hill"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Colline de sable"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Vanier Parkway"
    );

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "promenade Vanier"
    );

    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 8);
    assert_eq!(linguistics.len(), 6);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "19");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Vanier Parkway");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Riverside Drive");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Promenade Vanier");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[5].text(), "Promenade Riverside");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[6].text(), "Sandy Hill");
    let iter = linguistics.get(&6).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[7].text(), "Colline de sable");
    let iter = linguistics.get(&7).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);

    assert_eq!(names_and_types[0].0, "Vanier Parkway");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "promenade Vanier");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "19");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_en_fr_ottawa_canada_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_en_fr_ottawa_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "417/Highway 417/Route 417",
            "",
            "Vanier Parkway/promenade Vanier/19",
        ],
        "",
    );

    // Verify starting on 417
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Highway 417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Route 417"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "19"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Queen Street"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "rue Queen"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "19");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Queen Street");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "rue Queen");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_fr_ottawa_canada_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_en_fr_ottawa_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Vanier Parkway/promenade Vanier/19",
            "Vanier Parkway/promenade Vanier/19",
            "Vanier Parkway/promenade Vanier/19",
            "",
            "Albert Street/rue Albert",
        ],
        "",
    );

    // Verify starting on Vanier Parkway/promenade Vanier/19
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Vanier Parkway"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "promenade Vanier"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "rue Albert"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Albert Street"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "Centretown"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    // note flipped on purpose
    assert_eq!(edge_signs[0].text(), "rue Albert");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Albert Street");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Centretown");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_en_fr_ottawa_canada_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_en_fr_ottawa_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "Vanier Parkway/promenade Vanier/19",
            "Vanier Parkway/promenade Vanier/19",
            "Vanier Parkway/promenade Vanier/19",
            "Vanier Parkway/promenade Vanier/19",
            "Albert Street/rue Albert",
        ],
        "",
    );

    // Verify starting on Vanier Parkway/promenade Vanier/19
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Vanier Parkway"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "promenade Vanier"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    // Verify street name language tag
    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Albert Street"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "rue Albert"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();

    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Albert Street");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "rue Albert");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in CA
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_en_fr_quebec_canada_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_13);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_fr_QuebecCanada")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {
                "highway" => "motorway",
                "name" => "Highway 417",
                "name:en" => "Highway 417",
                "name:fr" => "Route 417",
                "ref" => "417",
                "nat_name" => "Trans-Canada Highway",
                "nat_name:en" => "Trans-Canada Highway",
                "nat_name:fr" => "   Route Transcanadienne",
                "oneway" => "yes",
            },
            "GHKL" => {
                "highway" => "motorway",
                "name" => "Highway 417",
                "name:en" => "Highway 417",
                "name:fr" => "Route 417",
                "ref" => "417",
                "nat_name" => "Trans-Canada Highway",
                "nat_name:en" => "Trans-Canada Highway",
                "nat_name:fr" => "   Route Transcanadienne",
                "oneway" => "yes",
            },
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "",
                "name:en" => "Vanier Parkway",
                "name:fr" => "promenade Vanier",
                "ref" => "19",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination" => "Sandy Hill;",
                "destination:lang:fr" => "Colline de sable",
                "destination:street" => "Vanier Parkway;Riverside Drive",
                "destination:street:lang:fr" => "Promenade Vanier;Promenade Riverside",
                "destination:street:lang:en" => "Vanier Parkway;Riverside Drive",
                "destination:ref" => "19",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "417",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination:street:to" => "Queen Street",
                "destination:street:to:lang:fr" => "rue Queen",
                "destination:ref:to" => "19",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "417",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Albert Street",
                "name:en" => "Albert Street",
                "name:fr" => "rue Albert",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Centretown",
                "destination:street" => "rue Albert",
                "destination:street:lang:en" => "Albert Street",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {"highway" => "traffic_signals", "name" => "M Junction"},
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_fr_QuebecCanada",
            ascii_map,
            100.0,
            PointLL::new(-71.2593, 46.8111),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_fr_QuebecCanada", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_fr_quebec_canada_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_en_fr_quebec_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "417/Highway 417/Route 417",
            "",
            "promenade Vanier/Vanier Parkway/19",
        ],
        "",
    );

    // Verify starting on 417
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Highway 417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Route 417"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_onto_streets.len(), 5);
    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[0].text,
        "19"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[1].text,
        "Vanier Parkway"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_onto_streets[2].text,
        "Riverside Drive"
    );

    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 2);
    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "Sandy Hill"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Colline de sable"
    );

    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);

    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "promenade Vanier"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Vanier Parkway"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 8);
    assert_eq!(linguistics.len(), 6);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "19");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Vanier Parkway");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Riverside Drive");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Promenade Vanier");
    let iter = linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[5].text(), "Promenade Riverside");
    let iter = linguistics.get(&5).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[6].text(), "Sandy Hill");
    let iter = linguistics.get(&6).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[7].text(), "Colline de sable");
    let iter = linguistics.get(&7).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);

    assert_eq!(names_and_types[0].0, "promenade Vanier");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "Vanier Parkway");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "19");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_en_fr_quebec_canada_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_en_fr_quebec_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "417/Highway 417/Route 417",
            "",
            "promenade Vanier/Vanier Parkway/19",
        ],
        "",
    );

    // Verify starting on 417
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Highway 417"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[2].value,
        "Route 417"
    );

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).exit_toward_locations.len(), 3);

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[0].text,
        "19"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[1].text,
        "Queen Street"
    );

    assert_eq!(
        sign(&result, maneuver_index).exit_toward_locations[2].text,
        "rue Queen"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "19");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "Queen Street");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "rue Queen");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_fr_quebec_canada_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_en_fr_quebec_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "promenade Vanier/Vanier Parkway/19",
            "promenade Vanier/Vanier Parkway/19",
            "promenade Vanier/Vanier Parkway/19",
            "",
            "Albert Street/rue Albert",
        ],
        "",
    );

    // Verify starting on Vanier Parkway/promenade Vanier/19
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "promenade Vanier"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Vanier Parkway"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    maneuver_index += 1;
    assert_eq!(sign(&result, maneuver_index).guide_onto_streets.len(), 2);

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "rue Albert"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[1].text,
        "Albert Street"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_onto_streets[0].text,
        "rue Albert"
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations.len(),
        1
    );

    assert_eq!(
        sign(&result, maneuver_index).guide_toward_locations[0].text,
        "Centretown"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    // note flipped on purpose
    assert_eq!(edge_signs[0].text(), "rue Albert");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "fr");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Albert Street");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "Centretown");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_en_fr_quebec_canada_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_en_fr_quebec_canada_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "promenade Vanier/Vanier Parkway/19",
            "promenade Vanier/Vanier Parkway/19",
            "promenade Vanier/Vanier Parkway/19",
            "promenade Vanier/Vanier Parkway/19",
            "Albert Street/rue Albert",
        ],
        "",
    );

    // Verify starting on Vanier Parkway/promenade Vanier/19
    let mut maneuver_index = 0;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 3);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "promenade Vanier"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "Vanier Parkway"
    );
    assert_eq!(maneuver(&result, maneuver_index).street_name[2].value, "19");

    // Verify street name language tag
    maneuver_index += 1;
    assert_eq!(maneuver(&result, maneuver_index).street_name.len(), 2);
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[0].value,
        "Albert Street"
    );
    assert_eq!(
        maneuver(&result, maneuver_index).street_name[1].value,
        "rue Albert"
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Albert Street");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "rue Albert");
    assert_eq!(language(&lang_iter), "fr");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    // No junction should exist here.  Named junctions are not allowed in CA
    assert_eq!(sign(&result, maneuver_index).junction_names.len(), 0);
}

fn route_with_streetname_and_sign_en_ms_ta_zh_singapore_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_14);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_ms_ta_zh_Singapore")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Rochor",
                "name:en" => "Rochor",
                "name:ms" => "Rochor",
                "name:ta" => "ரோச்சோர்",
                "name:zh" => "梧槽",
                "name:en:pronunciation:jeita" => "English Language pronunciation",
                "name:zh:pronunciation:jeita" => "Native zh Language pronunciation",
                "name:pronunciation:jeita" => "Native Language pronunciation",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_ms_ta_zh_Singapore",
            ascii_map,
            100.0,
            PointLL::new(103.87149, 1.32510),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_ms_ta_zh_Singapore", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_ms_ta_zh_singapore_check_forward_names() {
    let fixture = route_with_streetname_and_sign_en_ms_ta_zh_singapore_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Rochor/梧槽/Rochor/ரோச்சோர்"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 4);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    assert_eq!(linguistics.len(), 4);
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::Jeita.0)
    );
    assert_eq!(pronunciation(&lang_iter), "English Language pronunciation");
    assert_eq!(names_and_types[0].0, "Rochor");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "zh");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::Jeita.0)
    );
    assert_eq!(
        pronunciation(&lang_iter),
        "Native zh Language pronunciation"
    );
    assert_eq!(names_and_types[1].0, "梧槽");

    let lang_iter = linguistics.get(&2).cloned();
    assert_eq!(language(&lang_iter), "ms");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[2].0, "Rochor");

    let lang_iter = linguistics.get(&3).cloned();
    assert_eq!(language(&lang_iter), "ta");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[3].0, "ரோச்சோர்");
}

#[test]
fn route_with_streetname_and_sign_en_ms_ta_zh_singapore_check_backward_names() {
    let fixture = route_with_streetname_and_sign_en_ms_ta_zh_singapore_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Rochor/梧槽/Rochor/ரோச்சோர்"], "");
    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 4);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    assert_eq!(linguistics.len(), 4);
    let lang_iter = linguistics.get(&0).cloned();
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::Jeita.0)
    );
    assert_eq!(pronunciation(&lang_iter), "English Language pronunciation");
    assert_eq!(names_and_types[0].0, "Rochor");

    let lang_iter = linguistics.get(&1).cloned();
    assert_eq!(language(&lang_iter), "zh");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::Jeita.0)
    );
    assert_eq!(
        pronunciation(&lang_iter),
        "Native zh Language pronunciation"
    );
    assert_eq!(names_and_types[1].0, "梧槽");

    let lang_iter = linguistics.get(&2).cloned();
    assert_eq!(language(&lang_iter), "ms");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[2].0, "Rochor");

    let lang_iter = linguistics.get(&3).cloned();
    assert_eq!(language(&lang_iter), "ta");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
    assert_eq!(names_and_types[3].0, "ரோச்சோர்");
}

fn route_with_streetname_and_sign_ja_en_japan_pronunciations_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_15);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_ja_en_JapanPronunciations")
    {
        let ascii_map = r"
                       J
                       |
                       |
                       |
                       I
                      /|\
                    /  |  \
                  /    |    \
           L----K-------------H----G
           A----B-------------E----F
                  \    |    /
                    \  |  /
                      \|/
                       C
                       |
                       |
                       |
                       D
               O------PM------Q
                       |
                       |
                       |
                       N

    ";

        let ways = gurka::ways! {
            "ABEF" => {
                "highway" => "motorway",
                "osm_id" => "98",
                "name" => "首都高速6号向島線",
                "name:ja:pronunciation" => "ja_name_pronunciation",
                "name:pronunciation" => "ja_name_pronunciation",
                "name:en" => "Shuto Expressway Route 6 Mukojima Line",
                "name:es" => "Ruta 6 Mukojima de la Autopista Shuto",
                "name:ja" => "首都高速6号向島線",
                "name:ru" => "Шоссе Мукодзима",
                "ref" => "6",
                "oneway" => "yes",
            },
            "GHKL" => {
                "highway" => "motorway",
                "osm_id" => "99",
                "name" => "首都高速6号向島線",
                "name:pronunciation" => "ja_name_pronunciation",
                "name:en" => "Shuto Expressway Route 6 Mukojima Line",
                "name:es" => "Ruta 6 Mukojima de la Autopista Shuto",
                "name:ja" => "首都高速6号向島線",
                "name:ru" => "Шоссе Мукодзима",
                "ref" => "6",
                "oneway" => "yes",
            },
            "JICDMN" => {
                "highway" => "primary",
                "osm_id" => "100",
                "name" => "常磐道;東北道",
                "name:en" => "Joban Expressway;Tohoku Expressway",
                "ref" => "E6;E4",
            },
            "BC" => {
                "highway" => "motorway_link",
                "osm_id" => "101",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination" => "常磐道;東北道",
                "destination:lang:ja" => "常磐道;東北道",
                "destination:pronunciation" => "ja_destination_pronunciation_1;ja_destination_pronunciation_2",
                "destination:lang:ja:pronunciation" => "ja_destination_pronunciation_1;ja_destination_pronunciation_2",
                "destination:lang:en:pronunciation" => "en_destination_pronunciation_1;en_destination_pronunciation_2",
                "destination:lang:en" => "Joban Expressway;Tohoku Expressway",
                "destination:street" => "清洲橋通り",
                "destination:street:lang:en" => "Kiyosubashi-dori Avenue",
                "destination:street:lang:es" => "Calle Kiyosubashi",
                "destination:street:lang:ja" => "清洲橋通り",
                "destination:street:lang:ja_rm" => "Kiyosubashi Dōri",
                "destination:ref" => "E6;E4",
            },
            "CE" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E6;E4",
            },
            "HI" => {
                "highway" => "motorway_link",
                "osm_id" => "102",
                "name" => "",
                "oneway" => "yes",
                "junction:ref" => "26B",
                "destination:street:to" => "清澄通り",
                "destination:street:to:lang:en" => "Kiyosumi-dori",
                "destination:street:to:lang:es" => "Calle Kiyosumi",
                "destination:street:to:lang:ja_kana" => "きよすみどおり",
                "destination:ref:to" => "M4",
            },
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination:ref" => "E6;E4",
            },
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "国技館通り",
                "name:en" => "Kokugikan-dori",
                "name:es" => "Calle Kokugikan",
                "name:ja_kana" => "こくぎかんどおり",
                "name:pronunciation" => "ja_name_pronunciation_1;ja_name_pronunciation_2",
            },
            "DP" => {
                "highway" => "secondary_link",
                "osm_id" => "104",
                "name" => "",
                "oneway" => "yes",
                "destination" => "大和街道",
                "destination:street" => "国技館通り",
                "destination:street:lang:en" => "Kokugikan-dori",
                "destination:street:lang:es" => "Calle Kokugikan",
                "destination:street:lang:ja_kana" => "こくぎかんどおり",
            },
        };

        let nodes = gurka::nodes! {
            "M" => {
                "highway" => "traffic_signals",
                "name" => "両国二丁目",
                "name:en" => "Ryogoku 2-chome",
            },
        };

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_ja_en_JapanPronunciations",
            ascii_map,
            100.0,
            PointLL::new(139.79079, 35.69194),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_ja_en_JapanPronunciations", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_pronunciations_check_street_names_and_signs1() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_pronunciations_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "A", "D");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6/首都高速6号向島線/Shuto Expressway Route 6 Mukojima Line",
            "",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
        ],
        "",
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (ABEF_edge_id, ABEF_edge, FEBA_edge_id, FEBA_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "F",
        GraphId::default(),
        98,
        false,
    );
    assert!(ABEF_edge.is_some());
    assert!(FEBA_edge.is_some());

    let (BC_edge_id, BC_edge, CB_edge_id, CB_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "C",
        GraphId::default(),
        101,
        false,
    );
    assert!(BC_edge.is_some());
    assert!(CB_edge.is_some());

    let (JICDMN_edge_id, JICDMN_edge, NMDCIJ_edge_id, NMDCIJ_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "N",
        GraphId::default(),
        100,
        false,
    );
    assert!(JICDMN_edge.is_some());
    assert!(NMDCIJ_edge.is_some());

    let node_id = ABEF_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(ABEF_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(names_and_types[0].0, "6");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(names_and_types[1].0, "首都高速6号向島線");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(pronunciation(&iter), "ja_name_pronunciation");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::Ipa.0));

    assert_eq!(
        names_and_types[2].0,
        "Shuto Expressway Route 6 Mukojima Line"
    );
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(pronunciation(&iter), "");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));

    let node_id = BC_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(BC_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut sign_linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(BC_edge_id.id(), &mut sign_linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 9);
    assert_eq!(sign_linguistics.len(), 6);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = sign_linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "E6");
    let iter = sign_linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "E4");
    let iter = sign_linguistics.get(&2).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[3].text(), "清洲橋通り");
    let iter = sign_linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[4].text(), "Kiyosubashi-dori Avenue");
    let iter = sign_linguistics.get(&4).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[5].text(), "常磐道");
    let iter = sign_linguistics.get(&5).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(pronunciation(&iter), "ja_destination_pronunciation_1");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::Ipa.0));

    assert_eq!(edge_signs[6].text(), "東北道");
    let iter = sign_linguistics.get(&6).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(pronunciation(&iter), "ja_destination_pronunciation_2");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::Ipa.0));

    assert_eq!(edge_signs[7].text(), "Joban Expressway");
    let iter = sign_linguistics.get(&7).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(pronunciation(&iter), "en_destination_pronunciation_1");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::Ipa.0));

    assert_eq!(edge_signs[8].text(), "Tohoku Expressway");
    let iter = sign_linguistics.get(&8).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(pronunciation(&iter), "en_destination_pronunciation_2");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::Ipa.0));
    let node_id = JICDMN_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(JICDMN_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    let name_linguistics = edgeinfo.get_linguistic_map().unwrap();

    assert_eq!(names_and_types.len(), 6);

    assert_eq!(names_and_types[0].0, "常磐道");
    let lang_iter = name_linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[1].0, "東北道");
    let lang_iter = name_linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[2].0, "Joban Expressway");
    let lang_iter = name_linguistics.get(&2).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[3].0, "Tohoku Expressway");
    let lang_iter = name_linguistics.get(&3).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(names_and_types[4].0, "E6");
    let lang_iter = name_linguistics.get(&4).cloned();
    assert!(lang_iter.is_none());

    assert_eq!(names_and_types[5].0, "E4");
    let lang_iter = name_linguistics.get(&5).cloned();
    assert!(lang_iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_pronunciations_check_street_names_and_signs2() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_pronunciations_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "G", "J");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "6/首都高速6号向島線/Shuto Expressway Route 6 Mukojima Line",
            "",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
        ],
        "",
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (HI_edge_id, HI_edge, IH_edge_id, IH_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "I",
        GraphId::default(),
        102,
        false,
    );
    assert!(HI_edge.is_some());
    assert!(IH_edge.is_some());

    let node_id = HI_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(HI_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(HI_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 4);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "26B");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[1].text(), "M4");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_none());

    assert_eq!(edge_signs[2].text(), "清澄通り");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[3].text(), "Kiyosumi-dori");
    let iter = linguistics.get(&3).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_pronunciations_check_guide_signs() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_pronunciations_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "O");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "",
            "国技館通り/Kokugikan-dori",
        ],
        "",
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (DP_edge_id, DP_edge, PD_edge_id, PD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "P",
        GraphId::default(),
        104,
        false,
    );
    assert!(DP_edge.is_some());
    assert!(PD_edge.is_some());

    let node_id = PD_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(PD_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 0);

    let mut linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(DP_edge_id.id(), &mut linguistics, false)
        .unwrap();

    assert_eq!(edge_signs.len(), 3);
    assert_eq!(linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "国技館通り");
    let iter = linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[1].text(), "Kokugikan-dori");
    let iter = linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(alphabet(&iter), i32::from(PronunciationAlphabet::None.0));
    assert_eq!(pronunciation(&iter), "");

    assert_eq!(edge_signs[2].text(), "大和街道");
    let iter = linguistics.get(&2).cloned();
    assert!(iter.is_none());
}

#[test]
fn route_with_streetname_and_sign_ja_en_japan_pronunciations_check_non_junction_name() {
    let fixture = route_with_streetname_and_sign_ja_en_japan_pronunciations_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "J", "Q");
    gurka::assert::raw::expect_path(
        &result,
        &[
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "常磐道/東北道/Joban Expressway/Tohoku Expressway/E6/E4",
            "国技館通り/Kokugikan-dori",
        ],
        "",
    );

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "国技館通り");
    assert_eq!(language(&lang_iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Kokugikan-dori");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let (DM_edge_id, DM_edge, MD_edge_id, MD_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "M",
        GraphId::default(),
        100,
        false,
    );
    assert!(DM_edge.is_some());
    assert!(MD_edge.is_some());

    let node_id = DM_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();

    let mut sign_linguistics = LinguisticMap::new();

    let edge_signs = tile
        .get_signs(node_id.id(), &mut sign_linguistics, true)
        .unwrap();

    assert_eq!(edge_signs.len(), 2);
    assert_eq!(sign_linguistics.len(), 2);

    assert_eq!(edge_signs[0].text(), "両国二丁目");
    let iter = sign_linguistics.get(&0).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "ja");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    assert_eq!(edge_signs[1].text(), "Ryogoku 2-chome");
    let iter = sign_linguistics.get(&1).cloned();
    assert!(iter.is_some());
    assert_eq!(language(&iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

fn route_with_streetname_and_sign_en_us_multi_with_name_dash_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_16);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_USMultiWithNameDash")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Pamplona South - Airport",
                "name:en" => "Pamplona South - Airport",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_USMultiWithNameDash",
            ascii_map,
            100.0,
            PointLL::new(-76.69980, 40.25882),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_USMultiWithNameDash", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_us_multi_with_name_dash_check_forward_names() {
    let fixture = route_with_streetname_and_sign_en_us_multi_with_name_dash_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Pamplona South/Airport"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Pamplona South");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Airport");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_us_multi_with_name_dash_check_backward_names() {
    let fixture = route_with_streetname_and_sign_en_us_multi_with_name_dash_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Pamplona South/Airport"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Pamplona South");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Airport");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

fn route_with_streetname_and_sign_en_us_multi_with_name_slash_map() -> FixtureMap {
    let mut guard = lock(&WORKDIR_17);
    if guard
        .as_ref()
        .is_none_or(|(owner, _)| *owner != "RouteWithStreetnameAndSign_en_USMultiWithNameSlash")
    {
        let ascii_map = r"
               O------PM------Q
    ";

        let ways = gurka::ways! {
            "OPMQ" => {
                "highway" => "secondary",
                "osm_id" => "103",
                "name" => "Pamplona South / Airport",
                "name:en" => "Pamplona South / Airport",
            },
        };
        let nodes = gurka::Nodes::new();

        let map = build_map(
            "test/data/gurka_language_with_streetname_and_sign_en_USMultiWithNameSlash",
            ascii_map,
            100.0,
            PointLL::new(-76.69980, 40.25882),
            &ways,
            &nodes,
        );
        *guard = Some(("RouteWithStreetnameAndSign_en_USMultiWithNameSlash", map));
    }
    FixtureMap(guard)
}

#[test]
fn route_with_streetname_and_sign_en_us_multi_with_name_slash_check_forward_names() {
    let fixture = route_with_streetname_and_sign_en_us_multi_with_name_slash_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "O", "Q");
    gurka::assert::raw::expect_path(&result, &["Pamplona South/Airport"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = OPMQ_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(OPMQ_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Pamplona South");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Airport");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}

#[test]
fn route_with_streetname_and_sign_en_us_multi_with_name_slash_check_backward_names() {
    let fixture = route_with_streetname_and_sign_en_us_multi_with_name_slash_map();
    let the_map: &Map = &fixture;

    let result = route(the_map, "Q", "O");
    gurka::assert::raw::expect_path(&result, &["Pamplona South/Airport"], "");

    let graph_reader = GraphReader::new(&the_map.config.get_child("mjolnir").unwrap()).unwrap();

    let (OPMQ_edge_id, OPMQ_edge, QMPO_edge_id, QMPO_edge) = find_edge_with(
        &graph_reader,
        &the_map.nodes,
        "",
        "Q",
        GraphId::default(),
        103,
        false,
    );
    assert!(OPMQ_edge.is_some());
    assert!(QMPO_edge.is_some());

    let node_id = QMPO_edge.as_ref().unwrap().endnode();
    let tile = graph_reader.get_graph_tile(node_id).unwrap();
    let edgeinfo = tile.edgeinfo(QMPO_edge.as_deref().unwrap()).unwrap();
    let names_and_types = edgeinfo.get_names_and_types(true).unwrap();
    assert_eq!(names_and_types.len(), 2);

    let linguistics = edgeinfo.get_linguistic_map().unwrap();
    let lang_iter = linguistics.get(&0).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[0].0, "Pamplona South");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");

    let lang_iter = linguistics.get(&1).cloned();
    assert!(lang_iter.is_some());
    assert_eq!(names_and_types[1].0, "Airport");
    assert_eq!(language(&lang_iter), "en");
    assert_eq!(
        alphabet(&lang_iter),
        i32::from(PronunciationAlphabet::None.0)
    );
    assert_eq!(pronunciation(&lang_iter), "");
}
