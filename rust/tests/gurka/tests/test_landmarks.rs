//! Port of `test/gurka/test_landmarks.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::unreadable_literal,
    clippy::too_many_lines,
    clippy::cast_sign_loss,
    clippy::manual_assert_eq
)]

use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use baldr::{GraphId, Landmark, LandmarkType, TaggedValue};
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{BuildStage, Map, Relations};
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use mjolnir::graphtilebuilder::GraphTileBuilder;
use mjolnir::landmarks::{LandmarkDatabase, add_landmarks, build_landmark_from_pbf};
use proto::options::Action;
use proto::tagged_value::Type as TaggedValueType;

// the C++ suite runs these sequentially over shared work dirs
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// config for the first three tests
fn workdir() -> String {
    test_utils::resolve("test/data/landmarks/landmarks")
}
fn db_path() -> String {
    format!("{}/landmarks.sqlite", workdir())
}
fn pbf_filename() -> String {
    format!("{}/map.pbf", workdir())
}

// config for TestAddLandmarksToTiles
fn workdir_tiles() -> String {
    test_utils::resolve("test/data/landmarks/landmarks_tile")
}
fn db_path_tile_test() -> String {
    format!("{}/landmarks.sqlite", workdir_tiles())
}
fn pbf_filename_tile_test() -> String {
    format!("{}/map.pbf", workdir_tiles())
}

fn removes() -> HashSet<String> {
    [
        "additional_data",
        "mjolnir.traffic_extract",
        "mjolnir.tile_extract",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn empty_config() -> Config {
    Config::from_value(serde_json::json!({})).unwrap()
}

fn display_landmark(landmark: &Landmark) {
    eprintln!(
        "landmark: id = {}, name = {}, type = {}, lng = {}, lat = {}",
        landmark.id, landmark.name, landmark.type_ as u8, landmark.lng, landmark.lat
    );
}

fn build_pbf_landmarks() -> gurka::NodeLayout {
    let ascii_map = r"
      a-----b-----c---d
      A   B   C   D   E
    ";

    let nodes = gurka::nodes! {
        "A" => {"amenity" => "bar"},
        "B" => {"name" => "hai di lao", "amenity" => "restaurant"},
        "C" => {"name" => "ke ji lu"}, // no amenity, shouldn't be stored
        "D" => {"name" => "wan da", "amenity" => "cinema"},
        "E" => {"name" => "zhong lou", "amenity" => "monument"}, // not in list, shouldn't be stored
        // non-landmark nodes
        "a" => {"name" => "gong ce", "amenity" => "toilets"},
        "b" => {"name" => "la ji tong", "amenity" => "waste_basket"},
        "c" => {"name" => "hua yuan", "place" => "city"},
        "d" => {"traffic_signal" => "signal"},
    };

    let ways = gurka::ways! {
        "ab" => {"highway" => "residential"},
        "bc" => {"highway" => "motorway"},
        "cd" => {"highway" => "residential", "maxspeed" => "60"},
    };

    let gridsize = 100.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(-0.01, 0.0));
    std::fs::create_dir_all(workdir()).unwrap();
    build_pbf(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &pbf_filename(),
        false,
    )
    .unwrap();
    layout
}

fn build_pbf_add_landmarks_to_tiles() -> gurka::NodeLayout {
    let ascii_map = r"
      A B               E
      a------b-----c----d         K
      |        C   | D
  F   |            |
      |            |
      |            |
      |      G     |
      |            |
      |            |
      |            |
      |            |
      |            |    H
      e------------f
      I                           J
    ";

    let nodes = gurka::nodes! {
        "A" => {"name" => "lv_mo_li", "amenity" => "bar"},
        "B" => {"name" => "hai_di_lao", "amenity" => "restaurant"},
        "C" => {"name" => "McDonalds", "amenity" => "fast_food"},
        "D" => {"name" => "wan_da", "amenity" => "cinema"},
        "E" => {"name" => "sheng_ren_min_yi_yuan", "amenity" => "hospital"},
        "F" => {"name" => "gong_shang_yin_hang", "amenity" => "bank"},
        "G" => {"name" => "ju_yuan", "amenity" => "theatre"},
        "H" => {"name" => "pizza_hut", "amenity" => "restaurant"},
        "I" => {"name" => "shell", "amenity" => "fuel"},
        "J" => {"name" => "starbucks", "amenity" => "cafe"},
        "K" => {"name" => "you_zheng", "amenity" => "post_office"},
        // non-landmark nodes
        "a" => {"junction" => "yes", "name" => "you_yi_lu_kou"},
        "b" => {"traffic_signal" => "signal"},
        "c" => {"junction" => "yes", "name" => "gao_xin_lu_kou"},
        "d" => {"barrier" => "gate"},
        "e" => {"name" => "hua_yuan", "place" => "city"},
        "f" => {"name" => "gong_ce", "amenity" => "toilets"},
    };

    let ways = gurka::ways! {
        // length 55, associated with ABFI
        "ae" => {"highway" => "primary", "name" => "G999", "driving_side" => "right", "maxspeed" => "120"},
        // length 35, associated with ABCFG
        "ab" => {"highway" => "secondary", "name" => "S1", "driving_side" => "right"},
        // length 30, associated with CDG
        "bc" => {"highway" => "secondary", "name" => "S2", "lanes" => "2", "driving_side" => "right"},
        "cd" => {"highway" => "motorway", "maxspeed" => "100"}, // length 25, associated with CDEK
        "cf" => {"highway" => "residential", "maxspeed" => "30"}, // length 55, associated with CDH
        "ef" => {"highway" => "residential", "maxspeed" => "30"}, // length 65, associated with I
    };

    let gridsize = 5.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(0.0, 0.0));
    std::fs::create_dir_all(workdir_tiles()).unwrap();
    build_pbf(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &pbf_filename_tile_test(),
        false,
    )
    .unwrap();
    layout
}

fn landmark_names(tile: &baldr::GraphTile, e: &baldr::DirectedEdge) -> Vec<String> {
    let ei = tile.edgeinfo(e).unwrap();
    ei.get_tags()
        .unwrap()
        .into_iter()
        .filter(|(t, _)| *t == TaggedValue::Landmark)
        .map(|(_, v)| Landmark::from_bytes(&v).unwrap().name)
        .collect()
}

fn check_landmarks_in_tiles(reader: &GraphReader, graphid: GraphId) {
    eprintln!("Checking tiles of level {}...", graphid.level());

    let expected_landmarks_tiles: BTreeMap<(u32, u32), Vec<&str>> = BTreeMap::from([
        (
            (0, 55),
            vec!["gong_shang_yin_hang", "hai_di_lao", "lv_mo_li", "shell"],
        ), // ae
        (
            (0, 25),
            vec!["McDonalds", "sheng_ren_min_yi_yuan", "wan_da", "you_zheng"],
        ), // cd
        (
            (1, 35),
            vec![
                "McDonalds",
                "gong_shang_yin_hang",
                "hai_di_lao",
                "ju_yuan",
                "lv_mo_li",
            ],
        ), // ab
        ((1, 30), vec!["McDonalds", "ju_yuan", "wan_da"]), // bc
        ((2, 55), vec!["McDonalds", "pizza_hut", "wan_da"]), // cf
        ((2, 65), vec!["shell"]),                          // ef
    ]);

    let tile = reader.get_graph_tile(graphid).unwrap();
    for e in tile.directed_edges() {
        if e.is_shortcut() {
            continue;
        }
        let mut names = landmark_names(&tile, e);

        // use graph level and edge length as map key
        let Some(expected) = expected_landmarks_tiles.get(&(graphid.level(), e.length())) else {
            panic!(
                "Failed to find the edge in the expected landmarks, level = {}, edge length = {}",
                graphid.level(),
                e.length()
            );
        };

        names.sort();
        assert_eq!(*expected, names);
    }
}

fn display_landmarks_in_tiles(reader: &GraphReader, graphid: GraphId) {
    eprintln!("Checking tiles of level {}...", graphid.level());

    let tile = reader.get_graph_tile(graphid).unwrap();
    for e in tile.directed_edges() {
        let ei = tile.edgeinfo(e).unwrap();
        eprintln!("edge endnode: {}, length: {}", e.endnode().id(), e.length());
        for (t, v) in ei.get_tags().unwrap() {
            if t != TaggedValue::Landmark {
                continue;
            }
            display_landmark(&Landmark::from_bytes(&v).unwrap());
        }
    }
}

// a landmark in maneuvers in test
#[derive(Debug, Clone, PartialEq)]
struct LandmarkInManeuver {
    name: String,
    r#type: u8,
    distance: f64,
    right: bool,
}

impl LandmarkInManeuver {
    fn new(name: &str, r#type: u8, distance: f64, right: bool) -> Self {
        Self {
            name: name.to_owned(),
            r#type,
            distance,
            right,
        }
    }
}

fn sort_landmarks(v: &mut [LandmarkInManeuver]) {
    v.sort_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then(a.distance.partial_cmp(&b.distance).unwrap())
    });
}

fn landmark_eq(a: &Landmark, b: &Landmark) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.type_ == b.type_
        && PointLL::new(a.lng, a.lat).approximately_equal(&PointLL::new(b.lng, b.lat))
}

#[test]
fn landmark_test_test_build_database() {
    let _guard = lock();
    // insert test data
    {
        let mut db_ini = LandmarkDatabase::new(db_path(), false).unwrap();

        db_ini
            .insert_landmark(
                "Statue of Liberty",
                LandmarkType::Theatre,
                -74.044548,
                40.689253,
            )
            .unwrap();
        db_ini
            .insert_landmark("Eiffel Tower", LandmarkType::Cafe, 2.294481, 48.858370)
            .unwrap();
        db_ini
            .insert_landmark("A", LandmarkType::Bank, 40., 40.)
            .unwrap();
        db_ini
            .insert_landmark("B", LandmarkType::FireStation, 30., 30.)
            .unwrap();
    }

    // test
    let db = LandmarkDatabase::new(db_path(), true).unwrap();

    let mut landmarks = db.get_landmarks_by_bbox(30., 30., 40., 40.);
    assert_eq!(landmarks.len(), 2); // A and B

    eprintln!("Get {} rows", landmarks.len());

    landmarks.clear();
    landmarks = db.get_landmarks_by_bbox(0., 0., 50., 50.);
    assert_eq!(landmarks.len(), 3); // A, B, Eiffel Tower
}

#[test]
fn landmark_test_test_parse_landmarks() {
    let _guard = lock();
    std::fs::create_dir_all(workdir()).unwrap();

    // parse and store
    build_pbf_landmarks();
    let mut pt = empty_config();
    pt.put("mjolnir.landmarks", &db_path()).unwrap();

    let input_files = vec![format!("{}/map.pbf", workdir())];

    assert!(build_landmark_from_pbf(&pt.get_child("mjolnir").unwrap(), &input_files).unwrap());

    // check
    let db = LandmarkDatabase::new(db_path(), true).unwrap();

    let mut landmarks = db.get_landmarks_by_bbox(-0.1, -5., 10., 0.);
    assert_eq!(landmarks.len(), 3); // A, B, D

    eprintln!("Get {} rowsmjolnir", landmarks.len());

    assert!(landmarks[0].type_ == LandmarkType::Bar); // A
    assert!(landmarks[0].name == "A");
    assert!(landmarks[1].type_ == LandmarkType::Restaurant); // B
    assert!(landmarks[1].name == "hai di lao");
    assert!(landmarks[2].type_ == LandmarkType::Cinema); // D
    assert!(landmarks[2].name == "wan da");

    // check getting multiple landmarks by ids
    landmarks = db.get_landmarks_by_ids(&[1, 2, 3, 4]);
    assert_eq!(landmarks.len(), 3);

    landmarks = db.get_landmarks_by_ids(&[0, 937, 45, 15, 200, 353, 2386]);
    assert_eq!(landmarks.len(), 0);

    landmarks = db.get_landmarks_by_ids(&[2, 3, 5, 7, 11, 13, 17, 19, 23, 29]);
    assert_eq!(landmarks.len(), 2);

    landmarks = db.get_landmarks_by_ids(&[4]);
    assert_eq!(landmarks.len(), 0);

    landmarks = db.get_landmarks_by_ids(&[3, 2, 1]);
    assert_eq!(landmarks.len(), 3);

    // test round trip encoding
    for expected in &mut landmarks {
        expected.id = 0;
        let actual = Landmark::from_bytes(&expected.to_bytes()).unwrap();
        assert!(landmark_eq(expected, &actual));
    }
}

#[test]
fn landmark_test_test_tile_store_landmarks() {
    let _guard = lock();
    build_pbf_landmarks();
    let config = test_utils::make_config(
        &workdir(),
        [("mjolnir.landmarks_db", db_path())],
        &removes(),
    );

    // build regular graph tiles from the pbf that we have already made, there wont be landmarks in
    // them
    mjolnir::build_tile_set::build_tile_set(
        &config,
        &[pbf_filename()],
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    // load one of the graphtiles
    let tile_id: GraphId = "2/519119/0".parse().unwrap();
    let mut edge_id = tile_id;
    let mut tb = GraphTileBuilder::new(workdir(), tile_id, true, false).unwrap();

    let invalid_landmark = u32::from(LandmarkType::Casino as u8) + 1;
    let landmark_type = |id: GraphId| {
        LandmarkType::from_u8(((id.id() + 1) % invalid_landmark) as u8).expect("valid type")
    };
    // add flexible landmarks for the edges
    let edges: Vec<baldr::DirectedEdge> = tb.directededges_ref().to_vec();
    for e in &edges {
        let shape = tb.tile().unwrap().edgeinfo(e).unwrap().shape().unwrap();
        let point = shape[shape.len() / 2];
        let landmark = Landmark::new(
            0,
            &edge_id.to_string(),
            landmark_type(edge_id),
            point.lng(),
            point.lat(),
        );
        tb.add_landmark(edge_id, &landmark).unwrap();
        edge_id.increment();
    }

    tb.store_tile_data().unwrap();

    // instantiate a graphreader using the config
    let gr = GraphReader::new(&config.get_child("mjolnir").unwrap()).unwrap();
    let tile = gr.get_graph_tile(tile_id).unwrap();

    // we support up to 6 decimal precision for landmark lng/lat, so max rounding error is 5e-7
    let check_landmark = |landmark: &Landmark, point: &PointLL, edge_id: GraphId| {
        let ltype = landmark_type(edge_id);

        let rounding_error = 5e-7;
        // we dont store this in the tile
        assert_eq!(landmark.id, 0);
        // opposing edges will have a copy of the edge we associated it to so we need to check it
        let mut skip = false;
        if landmark.name != edge_id.to_string() {
            let opp = gr.get_opposing_edge_id(edge_id, &mut None);
            assert_eq!(
                landmark.name,
                opp.to_string(),
                "Unexpected landmark name or edge/opp_edge"
            );
            skip = true;
        }
        // we dont do deep check on opposing edge records
        if !skip {
            assert_eq!(landmark.type_, ltype);
            assert!((landmark.lng - point.lng()).abs() <= rounding_error);
            assert!((landmark.lat - point.lat()).abs() <= rounding_error);
        }
    };

    edge_id.set_id(0);
    for e in tile.directed_edges() {
        let ei = tile.edgeinfo(e).unwrap();
        let shape = ei.shape().unwrap();
        let point = shape[shape.len() / 2];

        // test EdgeInfo:GetTags
        for (t, v) in ei.get_tags().unwrap() {
            if t != TaggedValue::Landmark {
                continue;
            }
            check_landmark(&Landmark::from_bytes(&v).unwrap(), &point, edge_id);
        }

        // test EdgeInfo:GetTaggedValues
        for v in ei.get_tagged_values().unwrap() {
            if TaggedValue(v[0]) != TaggedValue::Landmark {
                continue;
            }
            check_landmark(&Landmark::from_bytes(&v[1..]).unwrap(), &point, edge_id);
        }

        edge_id.increment();
    }
}

fn build_landmark_tiles() -> Map {
    std::fs::create_dir_all(workdir_tiles()).unwrap();

    let layout = build_pbf_add_landmarks_to_tiles();

    let config = test_utils::make_config(
        &workdir_tiles(),
        [("mjolnir.landmarks_db", db_path_tile_test())],
        &removes(),
    );

    // build regular graph tiles from the pbf that we have already made, there wont be landmarks in
    // them
    mjolnir::build_tile_set::build_tile_set(
        &config,
        &[pbf_filename_tile_test()],
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    // build landmark database and parse landmarks
    assert!(
        build_landmark_from_pbf(
            &config.get_child("mjolnir").unwrap(),
            &[pbf_filename_tile_test()]
        )
        .unwrap()
    );

    // add landmarks from db to tiles
    add_landmarks(&config.get_child("mjolnir").unwrap()).unwrap();

    Map {
        config,
        nodes: layout,
        node_osm_ids: std::collections::HashMap::new(),
        way_osm_ids: std::collections::HashMap::new(),
    }
}

#[test]
fn landmark_test_test_add_landmarks_to_tiles() {
    let _guard = lock();
    let map = build_landmark_tiles();

    // check data
    let gr = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

    check_landmarks_in_tiles(&gr, "0/002025/0".parse().unwrap());
    check_landmarks_in_tiles(&gr, "1/032220/0".parse().unwrap());
    check_landmarks_in_tiles(&gr, "2/517680/0".parse().unwrap());
}

// TODO: This is an example test to show the underlying bugs or problems in the current code.
// Right now the problem is we cannot add landmarks to a graph tile twice.
#[test]
#[ignore = "DISABLED upstream"]
fn landmark_test_disabled_error_test() {
    let _guard = lock();
    let map = build_landmark_tiles();

    // add again, but this will result in errors
    add_landmarks(&map.config.get_child("mjolnir").unwrap()).unwrap();

    // check data (cannot reach here yet)
    let gr = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

    display_landmarks_in_tiles(&gr, "0/002025/0".parse().unwrap());
    display_landmarks_in_tiles(&gr, "1/032220/0".parse().unwrap());
    display_landmarks_in_tiles(&gr, "2/517680/0".parse().unwrap());
}

#[test]
fn landmark_test_test_landmarks_in_maneuvers() {
    let ascii_map = r"
    A B           C         D
    a-------b-------c------d
          E |    F  |G
            |       |
            e       |    I   J
              H     f-------g
                      K
  ";

    let nodes = gurka::nodes! {
        // landmarks
        "A" => {"name" => "lv_mo_li", "amenity" => "bar"},
        "B" => {"name" => "hai_di_lao", "amenity" => "restaurant"},
        "C" => {"name" => "McDonalds", "amenity" => "fast_food"},
        "D" => {"name" => "wan_da", "amenity" => "cinema"},
        "E" => {"name" => "sheng_ren_min_yi_yuan", "amenity" => "hospital"},
        "F" => {"name" => "gong_shang_yin_hang", "amenity" => "bank"},
        "G" => {"name" => "ju_yuan", "amenity" => "theatre"},
        "H" => {"name" => "pizza_hut", "amenity" => "restaurant"},
        "I" => {"name" => "shell", "amenity" => "fuel"},
        "J" => {"name" => "starbucks", "amenity" => "cafe"},
        "K" => {"name" => "you_zheng", "amenity" => "post_office"},
        // non-landmark nodes
        "a" => {"junction" => "yes", "name" => "you_yi_lu_kou"},
        "b" => {"traffic_signal" => "signal"},
        "c" => {"junction" => "yes", "name" => "gao_xin_lu_kou"},
        "d" => {"barrier" => "gate"},
        "e" => {"name" => "hua_yuan", "place" => "city"},
        "f" => {"name" => "gong_ce", "amenity" => "toilets"},
        "g" => {"barrier" => "gate", "access" => "yes"},
    };

    let ways = gurka::ways! {
        "ab" => {"highway" => "secondary", "name" => "S1", "maxspeed" => "80"},
        "bc" => {"highway" => "secondary", "name" => "S2", "driving_side" => "right"},
        "cd" => {"highway" => "secondary", "lanes" => "2", "driving_side" => "right"},
        "be" => {"highway" => "secondary", "maxspeed" => "60"},
        "cf" => {"highway" => "secondary", "maxspeed" => "50"},
        "fg" => {"highway" => "secondary", "maxspeed" => "50"},
    };

    let workdir = test_utils::resolve("test/data/landmarks/maneuvers");
    let db_path = format!("{workdir}/landmarks.sqlite");
    let pbf = format!("{workdir}/map.pbf");

    std::fs::create_dir_all(&workdir).unwrap();

    let layout = map_to_coordinates(ascii_map, 10.0, PointLL::new(0.0, 0.0));
    build_pbf(&layout, &ways, &nodes, &Relations::new(), &pbf, false).unwrap();

    let config = test_utils::make_config(&workdir, [("mjolnir.landmarks_db", db_path)], &removes());

    // build regular graph tiles from the pbf, and add landmarks to it
    mjolnir::build_tile_set::build_tile_set(
        &config,
        std::slice::from_ref(&pbf),
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();
    // build landmark database and import landmarks to it
    assert!(build_landmark_from_pbf(&config.get_child("mjolnir").unwrap(), &[pbf]).unwrap());
    // add landmarks to graphtile from the landmark database
    add_landmarks(&config.get_child("mjolnir").unwrap()).unwrap();

    let map = Map {
        config,
        nodes: layout,
        node_osm_ids: std::collections::HashMap::new(),
        way_osm_ids: std::collections::HashMap::new(),
    };

    // get routing result from point a to g
    let result = gurka::do_action_waypoints(
        Action::Route,
        &map,
        &["a", "g"],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    );

    let trip = result.trip.as_ref().unwrap();
    assert_eq!(trip.routes.len(), 1);
    assert_eq!(trip.routes[0].legs.len(), 1);
    let leg = &trip.routes[0].legs[0];

    let expected_landmarks_tripleg: BTreeMap<&str, Vec<&str>> = BTreeMap::from([
        (
            "S1",
            vec!["hai_di_lao", "lv_mo_li", "sheng_ren_min_yi_yuan"],
        ),
        (
            "S2",
            vec![
                "McDonalds",
                "gong_shang_yin_hang",
                "ju_yuan",
                "sheng_ren_min_yi_yuan",
            ],
        ),
        ("cf", vec!["McDonalds", "ju_yuan", "you_zheng"]),
        ("fg", vec!["shell", "starbucks", "you_zheng"]),
    ]);

    // Check tripLeg
    for node in &leg.node {
        // skip the point in trip leg, check edges
        let Some(edge) = node.edge.as_ref().filter(|e| !e.name.is_empty()) else {
            continue;
        };
        // get edge name
        assert_eq!(edge.name.len(), 1);
        let edge_name = edge.name[0].value.as_str();

        // get landmarks in the edge
        let mut landmark_names: Vec<String> = edge
            .tagged_value
            .iter()
            .filter(|tag| tag.r#type() == TaggedValueType::KLandmark)
            .map(|tag| Landmark::from_bytes(&tag.value).unwrap().name)
            .collect();
        // compare landmarks with expected results
        let Some(expected) = expected_landmarks_tripleg.get(edge_name) else {
            panic!("Failed to find the edge in the expected landmarks, edge name = {edge_name}");
        };

        landmark_names.sort();
        assert_eq!(*expected, landmark_names);
    }

    // Check maneuver
    let directions = result.directions.as_ref().unwrap();
    assert_eq!(directions.routes.len(), 1);
    assert_eq!(directions.routes[0].legs.len(), 1);
    let directions_leg = &directions.routes[0].legs[0];

    // expected landmark results in the maneuvers
    let mut cf_maneuver = vec![
        LandmarkInManeuver::new("hai_di_lao", 6, 140., false),
        LandmarkInManeuver::new("lv_mo_li", 12, 160., false),
        LandmarkInManeuver::new("sheng_ren_min_yi_yuan", 13, 100., true),
        LandmarkInManeuver::new("gong_shang_yin_hang", 9, 30., true),
        LandmarkInManeuver::new("ju_yuan", 16, 0., true),
        LandmarkInManeuver::new("sheng_ren_min_yi_yuan", 13, 80., true),
        LandmarkInManeuver::new("McDonalds", 7, 20., false),
    ];
    let mut fg_maneuver = vec![
        LandmarkInManeuver::new("ju_yuan", 16, 30., false),
        LandmarkInManeuver::new("you_zheng", 2, 0., false),
        LandmarkInManeuver::new("McDonalds", 7, 40., true),
    ];
    let mut end_point_maneuver = vec![
        LandmarkInManeuver::new("shell", 1, 30., false),
        LandmarkInManeuver::new("you_zheng", 2, 60., true),
        LandmarkInManeuver::new("starbucks", 8, 0., false),
    ];
    sort_landmarks(&mut cf_maneuver);
    sort_landmarks(&mut fg_maneuver);
    sort_landmarks(&mut end_point_maneuver);

    let expected_landmarks_maneuver: BTreeMap<&str, Vec<LandmarkInManeuver>> = BTreeMap::from([
        ("S1", vec![]),
        ("cf", cf_maneuver),
        ("fg", fg_maneuver),
        ("end_point", end_point_maneuver),
    ]);

    // check landmarks with expectations one by one
    for man in &directions_leg.maneuver {
        let street_name = if man.street_name.len() == 1 {
            man.street_name[0].value.as_str()
        } else {
            "end_point"
        };

        let mut result_landmarks: Vec<LandmarkInManeuver> = man
            .landmarks
            .iter()
            .map(|l| LandmarkInManeuver::new(&l.name, l.r#type as u8, l.distance.round(), l.right))
            .collect();
        sort_landmarks(&mut result_landmarks);

        let Some(expected) = expected_landmarks_maneuver.get(street_name) else {
            panic!(
                "Checking landmarks in maneuver failed: cannot find the maneuver in the expected result!"
            );
        };
        assert_eq!(result_landmarks.len(), expected.len());
        for (actual, expected) in result_landmarks.iter().zip(expected) {
            assert_eq!(actual, expected);
        }
    }
}
