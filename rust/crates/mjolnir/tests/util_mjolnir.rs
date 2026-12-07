//! Port of `test/util_mjolnir.cc`, plus checks of the `BuildStage` and `build_stats` tables.
#![allow(clippy::unreadable_literal)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use baldr::GraphId;
use mjolnir::util::{
    BuildStage, BuildStats, Counter, K_COUNT, TileManifest, get_tag_tokens, get_tag_tokens_str,
    string_to_buildstage, to_string,
};

fn source_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

#[test]
#[ignore = "needs Wave 3 graph build"]
fn build_tile_set() {
    // C++: build_tile_set(config{mjolnir.tile_dir=test/data/util_mjolnir_test_tiles,
    // mjolnir.concurrency=1}, {test/data/harrisburg.osm.pbf}, kInitialize, kCleanup) returns
    // true, then the tile dir is removed. build_tile_set is ported with the graph build stages.
    panic!("build_tile_set is not part of the parse stage");
}

#[test]
fn tile_manifest_read_from_file() {
    let filename = source_dir().join("test/data/tile_manifest0.json");
    let read = TileManifest::read_from_file(&filename).unwrap();
    assert_eq!(read.tileset.len(), 3);
    assert_eq!(read.tileset[&GraphId::from_value(5970538)], 0);
    assert_eq!(read.tileset[&GraphId::from_value(5970546)], 54);
    assert_eq!(read.tileset[&GraphId::from_value(5970554)], 450);
}

#[test]
fn empty_tile_manifest_to_string() {
    let manifest = TileManifest::default();
    assert_eq!(manifest.to_json_string(), "{\"tiles\":[]}");
}

#[test]
fn non_empty_tile_manifest_to_string() {
    let manifest = TileManifest {
        tileset: BTreeMap::from([(GraphId::from_value(5970538), 0)]),
    };
    let json: serde_json::Value = serde_json::from_str(&manifest.to_json_string()).unwrap();
    // Check for expected:
    // {"tiles":[{"node_index":0,"graphid":{"value":5970538,"id":0,"tile_id":746317,"level":2}}]}
    let tiles = json["tiles"].as_array().unwrap();
    for tile_info in tiles {
        assert_eq!(tile_info["node_index"].as_u64(), Some(0));
        let graph_id = &tile_info["graphid"];
        assert_eq!(graph_id["value"].as_u64(), Some(5970538));
        assert_eq!(graph_id["tile_id"].as_u64(), Some(746317));
        assert_eq!(graph_id["id"].as_u64(), Some(0));
        assert_eq!(graph_id["level"].as_u64(), Some(2));
    }
    // Only one element is present
    assert_eq!(tiles.len(), 1);
    // byte layout of rapidjson's writer with GraphId::json's key order
    assert_eq!(
        manifest.to_json_string(),
        "{\"tiles\":[{\"graphid\":{\"level\":2,\"tile_id\":746317,\"id\":0,\"value\":5970538},\"node_index\":0}]}"
    );
}

#[test]
fn get_tag_tokens_string_delim() {
    let delim = " - ";
    let v = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    assert_eq!(get_tag_tokens_str("", delim), v(&[]));
    assert_eq!(get_tag_tokens_str(" - ", delim), v(&[""]));
    assert_eq!(
        get_tag_tokens_str("Chaussée de Gand", delim),
        v(&["Chaussée de Gand"])
    );
    assert_eq!(
        get_tag_tokens_str("Chaussée de Gand - Steenweg op Gent", delim),
        v(&["Chaussée de Gand", "Steenweg op Gent"])
    );
    assert_eq!(get_tag_tokens_str("a - b - c", delim), v(&["a", "b", "c"]));
    // leading and intermediate empty tokens are kept, trailing ones are dropped
    assert_eq!(get_tag_tokens_str(" - a", delim), v(&["", "a"]));
    assert_eq!(get_tag_tokens_str("a - ", delim), v(&["a"]));
    assert_eq!(get_tag_tokens_str("a -  - b", delim), v(&["a", "", "b"]));
    // delimiter must match exactly
    assert_eq!(get_tag_tokens_str("a-b", delim), v(&["a-b"]));
    assert_eq!(get_tag_tokens_str("a / b", " / "), v(&["a", "b"]));

    // the char overload keeps every token (boost::split, token_compress_off)
    assert_eq!(get_tag_tokens("", ';'), v(&[""]));
    assert_eq!(get_tag_tokens("a;;b;", ';'), v(&["a", "", "b", ""]));
}

#[test]
fn tile_manifest_log_to_file() {
    let src = BTreeMap::from([
        (GraphId::from_value(5970538), 0),
        (GraphId::from_value(5970546), 54),
        (GraphId::from_value(5970554), 450),
    ]);
    let manifest = TileManifest { tileset: src };
    let dir = tempfile::tempdir().unwrap();
    let filename = dir.path().join("dummy_tile_manifest0.json");
    manifest.log_to_file(&filename).unwrap();
    let read = TileManifest::read_from_file(&filename).unwrap();
    assert_eq!(read.tileset.len(), 3);
    for id in [5970538, 5970546, 5970554] {
        let id = GraphId::from_value(id);
        assert_eq!(read.tileset[&id], manifest.tileset[&id]);
    }
}

#[test]
fn build_stage_names_round_trip() {
    assert_eq!(BuildStage::ALL.len(), 18);
    for (i, stage) in BuildStage::ALL.into_iter().enumerate() {
        assert_eq!(stage as i8, i8::try_from(i).unwrap());
        assert_eq!(string_to_buildstage(&to_string(stage)), stage);
    }
    assert_eq!(string_to_buildstage("parseways"), BuildStage::ParseWays);
    assert_eq!(string_to_buildstage("ParseWays"), BuildStage::Invalid);
    assert_eq!(to_string(BuildStage::Invalid), "null");
    assert_eq!(BuildStage::Invalid as i8, -1);
}

#[test]
fn build_stats_meta_matches_counters() {
    assert_eq!(BuildStats::META.len(), K_COUNT);
    assert_eq!(
        BuildStats::META[Counter::FailedOSMTimeRange as usize].statsd_key,
        "failed_osm_time_range"
    );
    assert_eq!(
        BuildStats::META[Counter::UnsupportedOSMTimeRange as usize].statsd_key,
        "failed_osm_time_range_unknown"
    );
    assert_eq!(
        BuildStats::META[Counter::CountTiles as usize].statsd_key,
        "count_tiles"
    );
    let stats = BuildStats::get();
    let before = stats.count(Counter::CountShortcutsLevel1);
    stats.increment_shortcuts(1, 2, 5);
    assert_eq!(stats.count(Counter::CountShortcutsLevel1), before + 2);
}
