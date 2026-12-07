//! Port of `test/gurka/test_instructions_sharp_bend.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, Ways, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

const ASCII_MAP: &str = r"
          A----------B----------
                                 >C--------F
          E----------D----------
    ";

fn build(ways: &Ways, workdir: &str) -> Map {
    let gridsize_metres = 100.0;
    let layout = map_to_coordinates(
        ASCII_MAP,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    let admin = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    buildtiles_with(
        &layout,
        ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.admin", admin.as_str())],
    )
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

/// Verify the single maneuver prior to the right turn.
fn expect_single_maneuver(result: &proto::Api, text: &str, verbal_pre: &str) {
    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        result,
        &[ManeuverType::KStart, ManeuverType::KDestination],
    );
    let maneuver_index = 0;

    gurka::assert::raw::expect_instructions_at_maneuver_index(
        result,
        maneuver_index,
        text,
        "Drive east.",
        "",
        verbal_pre,
        "Continue for 3 kilometers.",
    );
}

fn track_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "下田石廊松崎線", "ref" => "16"},
            "BC" => {"highway" => "primary", "name" => "下田石廊松崎線", "ref" => "16"},
            "CD" => {"highway" => "primary", "name" => "下田石廊松崎線", "ref" => "16"},
            "DE" => {"highway" => "primary", "name" => "下田石廊松崎線", "ref" => "16"},
            "CF" => {"highway" => "track", "name" => ""},
        };
        build(&ways, "test/data/gurka_instructions_sharp_bend_track")
    })
}

#[test]
fn instructions_sharp_bend_track_ignore_left() {
    let result = route(track_map(), "A", "E");
    expect_single_maneuver(
        &result,
        "Drive east on 下田石廊松崎線/16.",
        "Drive east on 下田石廊松崎線, 16.",
    );
}

#[test]
fn instructions_sharp_bend_track_ignore_right() {
    let result = route(track_map(), "E", "A");
    expect_single_maneuver(
        &result,
        "Drive east on 下田石廊松崎線/16.",
        "Drive east on 下田石廊松崎線, 16.",
    );
}

fn path_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ways = gurka::ways! {
            "AB" => {"highway" => "secondary", "name" => "船原西浦高原線", "ref" => "127"},
            "BC" => {"highway" => "secondary", "name" => "船原西浦高原線", "ref" => "127"},
            "CD" => {"highway" => "secondary", "name" => "船原西浦高原線", "ref" => "127"},
            "DE" => {"highway" => "secondary", "name" => "船原西浦高原線", "ref" => "127"},
            "CF" => {"highway" => "path", "name" => ""},
        };
        build(&ways, "test/data/gurka_instructions_sharp_bend_path")
    })
}

#[test]
fn instructions_sharp_bend_path_ignore_left() {
    let result = route(path_map(), "A", "E");
    expect_single_maneuver(
        &result,
        "Drive east on 船原西浦高原線/127.",
        "Drive east on 船原西浦高原線, 127.",
    );
}

#[test]
fn instructions_sharp_bend_path_ignore_right() {
    let result = route(path_map(), "E", "A");
    expect_single_maneuver(
        &result,
        "Drive east on 船原西浦高原線/127.",
        "Drive east on 船原西浦高原線, 127.",
    );
}

fn footway_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ways = gurka::ways! {
            "AB" => {"highway" => "tertiary", "name" => "富士見パークウェイ"},
            "BC" => {"highway" => "tertiary", "name" => "富士見パークウェイ"},
            "CD" => {"highway" => "tertiary", "name" => "富士見パークウェイ"},
            "DE" => {"highway" => "tertiary", "name" => "富士見パークウェイ"},
            "CF" => {"highway" => "footway", "name" => ""},
        };
        build(&ways, "test/data/gurka_instructions_sharp_bend_footway")
    })
}

#[test]
fn instructions_sharp_bend_footway_ignore_left() {
    let result = route(footway_map(), "A", "E");
    expect_single_maneuver(
        &result,
        "Drive east on 富士見パークウェイ.",
        "Drive east on 富士見パークウェイ.",
    );
}

#[test]
fn instructions_sharp_bend_footway_ignore_right() {
    let result = route(footway_map(), "E", "A");
    expect_single_maneuver(
        &result,
        "Drive east on 富士見パークウェイ.",
        "Drive east on 富士見パークウェイ.",
    );
}
