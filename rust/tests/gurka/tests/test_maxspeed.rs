//! Port of `test/gurka/test_maxspeed.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, buildtiles, convert_to_json, do_action_waypoints};
use proto::options::{Action, Format};

#[test]
fn standalone_maxspeed() {
    let ascii_map = r"
      A----B----C----D----E----F
                               |
                               G
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxspeed" => "50"},
        "BC" => {"highway" => "motorway", "maxspeed" => "60mph"},
        "CD" => {"highway" => "motorway", "maxspeed" => ""},
        "DE" => {"highway" => "motorway"},
        "EF" => {"highway" => "motorway", "maxspeed" => "none"},
        "FG" => {"highway" => "motorway", "maxspeed" => "40"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_maxspeed",
    );
    let mut result = do_action_waypoints(
        Action::Route,
        &map,
        &["A", "G"],
        "auto",
        [
            ("/filters/action", "include"),
            ("/filters/attributes/0", "shape_attributes.speed_limit"),
        ],
        None,
        None,
        "break",
        None,
    );

    let trip = result.trip.as_ref().unwrap();
    assert_eq!(trip.routes[0].legs.len(), 1);
    let leg = &trip.routes[0].legs[0];
    let speed_limit = |i: usize| leg.node[i].edge.as_ref().unwrap().speed_limit;

    assert_eq!(speed_limit(0), 50); // AB
    assert_eq!(speed_limit(1), 97); // BC
    assert_eq!(speed_limit(2), 0); // CD
    assert_eq!(speed_limit(3), 0); // DE
    assert_eq!(speed_limit(4), 255); // EF
    assert_eq!(speed_limit(5), 40); // FG

    // Test osrm output
    //
    // "maxspeed": [
    //  {"speed":50,"unit":"km\/h"},
    //  {"speed":97,"unit":"km\/h"},
    //  {"unknown":true},
    //  {"unknown":true},
    //  {"none":true},
    //  {"speed":40,"unit":"km\/h"}
    // ]
    let d = convert_to_json(&mut result, Format::Osrm).unwrap();
    let leg = &d["routes"][0]["legs"][0];
    let maxspeed = &leg["annotation"]["maxspeed"];
    assert_eq!(maxspeed.as_array().unwrap().len(), 6);
    assert_eq!(leg["steps"].as_array().unwrap().len(), 3);

    assert_eq!(maxspeed[0]["speed"].as_i64(), Some(50));
    assert_eq!(maxspeed[0]["unit"].as_str(), Some("km/h"));
    assert_eq!(maxspeed[1]["speed"].as_i64(), Some(97));
    assert_eq!(maxspeed[1]["unit"].as_str(), Some("km/h"));
    assert_eq!(maxspeed[2]["unknown"].as_bool(), Some(true));
    assert_eq!(maxspeed[3]["unknown"].as_bool(), Some(true));
    assert_eq!(maxspeed[4]["none"].as_bool(), Some(true));
    assert_eq!(maxspeed[5]["speed"].as_i64(), Some(40));
    assert_eq!(maxspeed[5]["unit"].as_str(), Some("km/h"));

    for i in 0..3 {
        assert_eq!(leg["steps"][i]["speedLimitSign"].as_str(), Some("vienna"));
        assert_eq!(leg["steps"][i]["speedLimitUnit"].as_str(), Some("km/h"));
    }
}
