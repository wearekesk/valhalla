//! Port of `test/gurka/test_instructions_long_street_names.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;
        let ascii_map = r"
        A
        |
        |    J
        B--C |
        |    H----I
        |    |
        D----G----K
        |
        E
    ";

        // add speed limit
        // initial
        // pre
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "BV-5105"},
            "BC" => {"highway" => "primary", "name" => "BC"},
            "BD" => {"highway" => "primary", "name" => "BV-5105"},
            "DE" => {"highway" => "primary", "name" => "BV-5105"},
            "DG" => {"highway" => "primary", "name" => "Carretera de Santa Agnès de Malanyanes al Coll"},
            "GH" => {"highway" => "primary", "name" => "Carretera de Santa Agnès de Malanyanes al Coll"},
            "GK" => {"highway" => "primary", "name" => "GK"},
            "HI" => {"highway" => "primary", "name" => "HI"},
            "HJ" => {"highway" => "primary", "name" => "Carretera de Santa Agnès de Malanyanes al Coll"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.107_937_4, 52.088_717_4),
        );
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_long_street_name",
            [(
                "mjolnir.admin".to_owned(),
                format!(
                    "{}test/data/netherlands_admin.sqlite",
                    test_utils::source_dir()
                ),
            )],
        )
    })
}

#[test]
fn instructions_long_street_names_succinct() {
    let result = gurka::do_action_waypoints(
        Action::Route,
        map(),
        &["A", "H"],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    );

    let maneuver_index = 1;

    // Verify the same name turn left instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left onto Carretera de Santa Agnès de Malanyanes al Coll.",
        "Turn left.",
        "Turn left onto Carretera de Santa Agnès de Malanyanes al Coll.",
        "Turn left onto Carretera de Santa Agnès de Malanyanes al Coll.",
        "Continue for 300 meters.",
    );
}
