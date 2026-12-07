//! Port of `test/gurka/test_admin.cc`.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use gurka::detail::{build_pbf, map_to_coordinates};
use gurka::{
    Map, Nodes, Relation, RelationMember, Relations, buildtiles_with, do_action_waypoints,
    way_member,
};
use midgard::pointll::PointLL;
use proto::options::Action;
use serde_json::Value;

/// `AdminCrossingsCountry` and `AdminCrossingsNone` build into the same work dir.
static ADMIN_COUNTRY_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    ADMIN_COUNTRY_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn language_admin() -> String {
    format!("{}test/data/language_admin.sqlite", test_utils::source_dir())
}

fn motorway_ways() -> gurka::Ways {
    gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "motorway"},
        "CD" => {"highway" => "motorway"},
        "DE" => {"highway" => "motorway"},
        "EF" => {"highway" => "motorway"},
        "FG" => {"highway" => "motorway"},
    }
}

fn build(ascii_map: &str, topleft: PointLL, workdir: &str) -> Map {
    let layout = map_to_coordinates(ascii_map, 100.0, topleft);
    let admin = language_admin();
    buildtiles_with(
        &layout,
        &motorway_ways(),
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [
            ("mjolnir.concurrency", "1"),
            ("mjolnir.admin", admin.as_str()),
        ],
    )
}

/// The route from `from` to `to` with `/admin_crossings`, as the parsed json response.
fn route_json(map: &Map, from: &str, to: &str) -> Value {
    let mut result_json = String::new();
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        [("/admin_crossings", "1")],
        None,
        Some(&mut result_json),
        "",
        None,
    );
    serde_json::from_str(&result_json).unwrap()
}

fn summary(result: &Value) -> &serde_json::Map<String, Value> {
    assert_eq!(result["trip"]["legs"].as_array().unwrap().len(), 1);
    result["trip"]["legs"][0]["summary"].as_object().unwrap()
}

fn expect_admin(summary: &serde_json::Map<String, Value>, i: usize, fields: [&str; 4]) {
    let admin = &summary["admins"][i];
    assert_eq!(admin["country_code"], fields[0]);
    assert_eq!(admin["state_code"], fields[1]);
    assert_eq!(admin["country_text"], fields[2]);
    assert_eq!(admin["state_text"], fields[3]);
}

fn expect_crossing(crossing: &Value, from: u64, to: u64, begin: u64, end: u64) {
    assert_eq!(crossing["from_admin_index"], from);
    assert_eq!(crossing["to_admin_index"], to);
    assert_eq!(crossing["begin_shape_index"].as_u64().unwrap(), begin);
    assert_eq!(crossing["end_shape_index"].as_u64().unwrap(), end);
}

#[test]
fn standalone_admin_crossings_country() {
    let _guard = lock();
    // Border between C and D
    let ascii_map = r"
   A
   |
   B
   |
   C
  --\--
     D
      \
       E
       |
       F
       |
       G
  ";
    let map = build(
        ascii_map,
        PointLL::new(-111.962_238_354, 49.003_392_362),
        "test/data/gurka_admin_country",
    );
    let result = route_json(&map, "A", "G");

    // Expect admin list at leg level
    let summary = summary(&result);
    assert_eq!(summary["admins"].as_array().unwrap().len(), 2);
    assert!(summary.contains_key("admins"));
    expect_admin(summary, 0, ["CA", "", "Canada", ""]);
    expect_admin(summary, 1, ["US", "", "United States", ""]);
    let crossings = summary["admin_crossings"].as_array().unwrap();

    // Total of 1 crossing
    assert_eq!(crossings.len(), 1);
    expect_crossing(&crossings[0], 0, 1, 2, 3);
}

#[test]
fn standalone_admin_crossings_state() {
    // border between E and F
    let ascii_map = r"
            |
   A-B-C-D-E+F-G
            |
  ";
    let map = build(
        ascii_map,
        PointLL::new(-80.527_768_076, 41.934_220_471),
        "test/data/gurka_admin_state",
    );
    let result = route_json(&map, "A", "G");

    let summary = summary(&result);
    assert_eq!(summary["admins"].as_array().unwrap().len(), 2);
    assert!(summary.contains_key("admins"));
    expect_admin(summary, 0, ["US", "OH", "United States", "Ohio"]);
    expect_admin(summary, 1, ["US", "PA", "United States", "Pennsylvania"]);
    let crossings = summary["admin_crossings"].as_array().unwrap();

    // Total of 1 crossing
    assert_eq!(crossings.len(), 1);
    expect_crossing(&crossings[0], 0, 1, 4, 5);
}

#[test]
fn standalone_admin_crossings_multiple() {
    // Borders between AB, DE and FG
    let ascii_map = r"
  A       G
  |       |
  |  ---+-+
  | /   | F
 -+-    | |
  B     | |
  C---D-+-E
        |
  ";
    let map = build(
        ascii_map,
        PointLL::new(-80.528_267_838, 42.3255),
        "test/data/gurka_admin_state_country",
    );
    let result = route_json(&map, "A", "G");

    let summary = summary(&result);
    assert_eq!(summary["admins"].as_array().unwrap().len(), 3);
    assert!(summary.contains_key("admins"));
    expect_admin(summary, 0, ["CA", "ON", "Canada", "Ontario"]);
    expect_admin(summary, 1, ["US", "OH", "United States", "Ohio"]);
    expect_admin(summary, 2, ["US", "PA", "United States", "Pennsylvania"]);
    let crossings = summary["admin_crossings"].as_array().unwrap();

    // Total of 3 crossings
    assert_eq!(crossings.len(), 3);
    expect_crossing(&crossings[0], 0, 1, 0, 1);
    expect_crossing(&crossings[1], 1, 2, 3, 4);
    expect_crossing(&crossings[2], 2, 0, 5, 6);
}

#[test]
fn standalone_admin_crossings_none() {
    let _guard = lock();
    // No borders, just one admin
    let ascii_map = r"
   A
   |
   B
   |
   C
    \
     D
      \
       E
       |
       F
       |
       G
  ";
    let map = build(
        ascii_map,
        PointLL::new(-111.96, 50.0),
        "test/data/gurka_admin_country",
    );
    let result = route_json(&map, "A", "G");

    let summary = summary(&result);
    assert!(summary.contains_key("admins"));
    assert_eq!(summary["admins"].as_array().unwrap().len(), 1);
    expect_admin(summary, 0, ["CA", "", "Canada", ""]);

    // But no admin_crossings
    assert!(!summary.contains_key("admin_crossings"));
}

// Crossing from no admin into an admin
#[test]
fn standalone_admin_crossings_enter() {
    // From no admin to GB at DE
    let ascii_map = r"
  A-B-C-D+E-F-G
  ";
    let map = build(
        ascii_map,
        PointLL::new(-4.96381, 53.437_069),
        "test/data/gurka_admin_enter",
    );
    let result = route_json(&map, "A", "G");

    let summary = summary(&result);
    assert!(summary.contains_key("admins"));
    assert_eq!(summary["admins"].as_array().unwrap().len(), 2);
    expect_admin(summary, 0, ["", "", "None", "None"]);
    expect_admin(summary, 1, ["GB", "WLS", "United Kingdom", "Cymru / Wales"]);

    let crossings = summary["admin_crossings"].as_array().unwrap();
    assert_eq!(crossings.len(), 1);
    expect_crossing(&crossings[0], 0, 1, 3, 4);
}

fn boundary(members: &[&str], admin_level: &str, name: &str) -> Relation {
    Relation {
        members: members
            .iter()
            .map(|m| RelationMember::new(way_member, m, "outer"))
            .collect(),
        tags: gurka::tags! {
            "type" => "boundary",
            "boundary" => "administrative",
            "admin_level" => admin_level,
            "name" => name,
        },
    }
}

// A border runs colinearly with a way
#[test]
fn standalone_admin_along_edge() {
    let gridsize_metres = 100.0;
    let ascii_map = r"
        A-------B-------C
        |       |       |
        |       |       |
        |   G---X       |
        |       |       |
        |       Y---H   |
        |       |       |
        F-------E-------D
  ";

    let ways = gurka::ways! {
        "AB" => {},
        "AF" => {},
        "EF" => {},
        "XB" => {},
        "EY" => {},
        "YX" => {},
        "BCDE" => {},
        "GX" => {"highway" => "primary"},
        "XY" => {"highway" => "primary"},
        "YH" => {"highway" => "primary"},
    };

    let relations = vec![
        boundary(&["AB", "EY", "YX", "XB", "EF", "AF"], "4", "Colorado"),
        boundary(&["BCDE", "EY", "YX", "XB"], "4", "Utah"),
        boundary(&["AB", "BCDE", "EF", "AF"], "2", "USA"),
    ];

    // build the PBF
    let layout = map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(0.0, 0.0));
    let workdir = test_utils::resolve("test/data/gurka_admin_along");
    if !std::path::Path::new(&workdir).exists() {
        std::fs::create_dir_all(&workdir).unwrap();
    }
    let pbf_fname = format!("{workdir}/map.pbf");
    let input_files = vec![pbf_fname.clone()];
    build_pbf(
        &layout,
        &ways,
        &Nodes::new(),
        &relations,
        &pbf_fname,
        false,
    )
    .unwrap();

    // build the admin
    let tile_dir = format!("{workdir}/tiles");
    let admin = format!("{workdir}/admin.sqlite");
    let timezone = format!("{workdir}/not_needed.sqlite");
    let options = [
        ("mjolnir.concurrency", "1"),
        ("mjolnir.tile_dir", tile_dir.as_str()),
        ("mjolnir.id_table_size", "1000"),
        ("mjolnir.admin", admin.as_str()),
        ("mjolnir.timezone", timezone.as_str()),
    ];
    let config = test_utils::make_config(&workdir, options, &HashSet::new());
    let map = Map {
        config,
        nodes: layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    };
    let ret = mjolnir::adminbuilder::build_admin_from_pbf(
        &map.config.get_child("mjolnir").unwrap(),
        &input_files,
    )
    .unwrap();
    assert!(ret);

    // and finally the graph
    mjolnir::build_tile_set::build_tile_set(
        &map.config,
        &input_files,
        gurka::BuildStage::Initialize,
        gurka::BuildStage::Validate,
    )
    .unwrap();

    // get a test route
    let api_result = route_json(&map, "G", "H");

    let summary = summary(&api_result);
    assert!(summary.contains_key("admins"));
    assert_eq!(summary["admins"].as_array().unwrap().len(), 2);
    assert_eq!(summary["admins"][0]["country_text"], "USA");
    assert_eq!(summary["admins"][0]["state_text"], "Colorado");
    assert_eq!(summary["admins"][1]["country_text"], "USA");
    assert_eq!(summary["admins"][1]["state_text"], "Utah");

    let crossings = summary["admin_crossings"].as_array().unwrap();
    assert_eq!(crossings.len(), 1);
    expect_crossing(&crossings[0], 0, 1, 2, 3);
}
