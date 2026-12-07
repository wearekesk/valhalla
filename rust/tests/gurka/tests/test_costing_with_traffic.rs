//! Port of `test/gurka/test_costing_with_traffic.cc`.

#![allow(clippy::too_many_lines)]

use baldr::GraphId;
use baldr::traffic_tile::TrafficSpeed;
use gurka::detail::map_to_coordinates;
use gurka::{Relations, buildtiles_with, do_action, do_action_waypoints, find_edge};
use midgard::pointll::PointLL;
use proto::options::Action;

const COSTING: [&str; 6] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "motor_scooter",
    "motorcycle",
];

fn set_live_speed(live_speed: &mut TrafficSpeed, speed: u32) {
    live_speed.set_breakpoint1(255);
    live_speed.set_overall_encoded_speed(speed >> 1);
    live_speed.set_encoded_speed1(speed >> 1);
}

const TERTIARY_PATH: [&str; 14] = [
    "pN", "NO", "OP", "PQ", "QR", "RS", "ST", "TU", "UV", "VW", "WX", "XY", "YZ", "bZA",
];
const PRIMARY_PATH: [&str; 17] = [
    "pN", "oNM", "LM", "KL", "JK", "IJ", "HI", "GH", "FG", "EF", "DE", "CD", "BC", "ByYc", "ByYc",
    "YZ", "bZA",
];

#[test]
fn standalone_costing_with_traffic() {
    let gridsize_metres = 10.0;

    let ascii_map = r"
       r---A---B---C---D---E
       |   1   |   |   |   | \
       |   |   |   |   |   |  \
       |   |   y---x   |   |   F
       |   |   |   |   |   |   |\
       |   |   |   |   w---v   |  G---H---I---J---K---L---M
       |   |   |   |   |   |   |  |   |   |   |   |   |   |
       s---Z---Y---X---W---V---U--T---S---R---Q---P---O---N-2-p
       |   |   |   |   |   |   |  |   |   |   |   |   |   |
       |   |   |   |   |   |   |  |   |   |   |   |   |   |
       |   |   |   |   |   |   |  |   |   |   |   |   |   |
       a---b---c---d---e---f---g--h---i---j---k---l---m---o
    ";

    let ways = gurka::ways! {
        "rA" => {"highway" => "primary"},
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "DE" => {"highway" => "primary"},
        "EF" => {"highway" => "primary"},
        "FG" => {"highway" => "primary"},
        "GH" => {"highway" => "primary"},
        "HI" => {"highway" => "primary"},
        "IJ" => {"highway" => "primary"},
        "JK" => {"highway" => "primary"},
        "KL" => {"highway" => "primary"},
        "LM" => {"highway" => "primary"},
        "pN" => {"highway" => "tertiary"},
        "NO" => {"highway" => "tertiary"},
        "OP" => {"highway" => "tertiary"},
        "PQ" => {"highway" => "tertiary"},
        "QR" => {"highway" => "tertiary"},
        "RS" => {"highway" => "tertiary"},
        "ST" => {"highway" => "tertiary"},
        "TU" => {"highway" => "tertiary"},
        "UV" => {"highway" => "tertiary"},
        "VW" => {"highway" => "tertiary"},
        "WX" => {"highway" => "tertiary"},
        "XY" => {"highway" => "tertiary"},
        "YZ" => {"highway" => "tertiary"},
        "Zs" => {"highway" => "tertiary"},
        "ab" => {"highway" => "tertiary"},
        "bc" => {"highway" => "tertiary"},
        "cd" => {"highway" => "tertiary"},
        "de" => {"highway" => "tertiary"},
        "ef" => {"highway" => "tertiary"},
        "fg" => {"highway" => "tertiary"},
        "gh" => {"highway" => "tertiary"},
        "hi" => {"highway" => "tertiary"},
        "ij" => {"highway" => "tertiary"},
        "jk" => {"highway" => "tertiary"},
        "kl" => {"highway" => "tertiary"},
        "lm" => {"highway" => "tertiary"},
        "mo" => {"highway" => "tertiary"},
        "oNM" => {"highway" => "residential", "oneway" => "yes"},
        "LOm" => {"highway" => "residential", "oneway" => "yes"},
        "lPK" => {"highway" => "residential", "oneway" => "yes"},
        "JQk" => {"highway" => "residential", "oneway" => "yes"},
        "jRI" => {"highway" => "residential", "oneway" => "yes"},
        "HSi" => {"highway" => "residential", "oneway" => "yes"},
        "hTG" => {"highway" => "residential", "oneway" => "yes"},
        "FUg" => {"highway" => "residential", "oneway" => "yes"},
        "fVvE" => {"highway" => "residential", "oneway" => "yes"},
        "DwWe" => {"highway" => "residential", "oneway" => "yes"},
        "dXxC" => {"highway" => "residential", "oneway" => "yes"},
        "ByYc" => {"highway" => "residential", "oneway" => "yes"},
        "bZA" => {"highway" => "residential", "oneway" => "yes"},
        "rsa" => {"highway" => "residential", "oneway" => "yes"},
        "wv" => {"highway" => "residential"},
        "yx" => {"highway" => "residential"},
    };

    let mut nodes = gurka::Nodes::new();
    for n in [
        "p", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "s", "r", "A", "B",
        "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "a", "b", "c", "d", "e", "f", "g",
        "h", "i", "j", "k", "l", "m", "o",
    ] {
        nodes.insert(n.into(), gurka::tags! {"highway" => "traffic_signals"});
    }

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    let admin = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    let mut map = buildtiles_with(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/gurka_costing_with_traffic",
        [("mjolnir.admin", admin.as_str())],
    );

    for c in COSTING {
        let result = do_action_waypoints(
            Action::Route,
            &map,
            &["2", "1"],
            c,
            Vec::<(String, String)>::new(),
            None,
            None,
            "break",
            None,
        );
        if c == "truck" || c == "motor_scooter" {
            // favor tertiary road - no traffic in the data
            gurka::assert::raw::expect_path(&result, &TERTIARY_PATH, c);
        } else {
            // favor primary road - no traffic in the data
            gurka::assert::raw::expect_path(&result, &PRIMARY_PATH, c);
        }
    }

    {
        map.config
            .put(
                "mjolnir.traffic_extract",
                &test_utils::resolve("test/data/gurka_costing_with_traffic/traffic.tar"),
            )
            .unwrap();
        test_utils::build_live_traffic_data_default(&map.config);
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());

        // update speeds on primary road
        let primary = [
            "rA", "AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ", "JK", "KL", "LM",
        ];
        // update speeds on tertiary road
        let tertiary = [
            "pN", "NO", "OP", "PQ", "QR", "RS", "ST", "TU", "UV", "VW", "WX", "XY", "YZ", "Zs",
        ];
        // `update_bidir_edges`: the edge ending at either end node of each way gets the speed
        let mut updates: Vec<(GraphId, u32)> = Vec::new();
        for (names, speed) in [(&primary[..], 35), (&tertiary[..], 27)] {
            for name in names {
                for end_node in [&name[..1], &name[name.len() - 1..]] {
                    let edge = find_edge(&reader, &map.nodes, name, end_node).0;
                    updates.push((edge, speed));
                }
            }
        }
        test_utils::customize_live_traffic_data(&map.config, |_, header, index, current| {
            let tile_id = GraphId::from_value(header.tile_id);
            for (edge, speed) in &updates {
                if edge.tile_base() == tile_id && edge.id() == index {
                    set_live_speed(current, *speed);
                }
            }
        });

        let ll = |n: &str| map.nodes[n];
        for c in COSTING {
            let req_no_traffic = format!(
                r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"{c}"}}"#,
                ll("2").lat(),
                ll("2").lng(),
                ll("1").lat(),
                ll("1").lng(),
            );
            let result = do_action(
                Action::Route,
                &map,
                &req_no_traffic,
                Some(reader.clone()),
                None,
            );

            if c == "truck" || c == "motor_scooter" {
                // favor tertiary road - traffic added but not requested
                gurka::assert::raw::expect_path(&result, &TERTIARY_PATH, c);
            } else {
                // favor primary road - traffic added but not requested
                gurka::assert::raw::expect_path(&result, &PRIMARY_PATH, c);
            }
        }

        for c in COSTING {
            let req_with_traffic = format!(
                r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"{c}", "costing_options": {{"{c}": {{"speed_types":["freeflow","constrained","predicted","current"]}}}}, "date_time":{{"type":3, "value": "current"}}}}"#,
                ll("2").lat(),
                ll("2").lng(),
                ll("1").lat(),
                ll("1").lng(),
            );
            let result = do_action(
                Action::Route,
                &map,
                &req_with_traffic,
                Some(reader.clone()),
                None,
            );

            // favor tertiary road - traffic in use
            gurka::assert::raw::expect_path(&result, &TERTIARY_PATH, c);
        }
    }
}
