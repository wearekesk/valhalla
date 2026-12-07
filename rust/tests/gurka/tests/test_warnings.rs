//! Port of `test/gurka/test_warnings.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, buildtiles_with, do_action_waypoints};
use proto::Api;
use proto::options::Action;

// NOTE, lots of warnings are also tested in other tests where they make more sense

#[test]
fn stand_alone_deprecated_params() {
    for costing in ["auto_shorter", "hov", "auto_data_fix"] {
        let mut request = Api::default();
        let request_str = format!(
            r#"{{"best_paths": 2, "locations": [{{"lat": 0.0, "lon": 0.0}},{{"lat": 1.0, "lon": 1.0}}], "costing": "{costing}"}}"#
        );
        worker::parse_api(&request_str, Action::Route, &mut request).unwrap();
        // 2 because of best_path
        assert_eq!(request.info.as_ref().unwrap().warnings.len(), 2);
    }
}

#[test]
fn stand_alone_clamped_parameters() {
    // std::to_string(float max)
    let value_to_clamp = format!("{:.6}", f64::from(f32::MAX));

    // just test a few options, can't test them all..
    let options = [
        "maneuver_penalty",
        "alley_penalty",
        "destination_only_penalty",
    ];
    for option in options {
        let mut request = Api::default();
        let request_str = format!(
            r#"{{"costing":"auto","locations":[{{"lat":0,"lon":0}},{{"lat":1,"lon": 1}}],"costing_options":{{"auto":{{"{option}":{value_to_clamp}}}}}}}"#
        );
        worker::parse_api(&request_str, Action::Route, &mut request).unwrap();
        let warnings = &request.info.as_ref().unwrap().warnings;
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, 500);
        assert!(
            warnings[0].description.contains(option),
            "{}",
            warnings[0].description
        );
    }
}

#[test]
fn standalone_bidir_astar_fallback() {
    let gridsize = 1000.0;

    let ascii_map = r"
      A-----B-----C
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let tz = test_utils::resolve("test/data/tz.sqlite");
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/warnings_bidir_fallback",
        [
            ("service_limits.max_timedep_distance", "1000"),
            ("mjolnir.timezone", tz.as_str()),
        ],
    );

    // depart_at: falling back to bidir a* with time set
    {
        let api = do_action_waypoints(
            Action::Route,
            &map,
            &["A", "C"],
            "auto",
            [
                ("/date_time/type", "1"),
                ("/date_time/value", "2020-10-30T09:00"),
            ],
            None,
            None,
            "break",
            None,
        );
        let warnings = &api.info.as_ref().unwrap().warnings;
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, 402);
        assert!(
            warnings[0]
                .description
                .contains("max_timedep_distance for depart_at"),
            "{}",
            warnings[0].description
        );
    }

    // arrive_by: falling back to bidir a* with time ignored
    {
        let api = do_action_waypoints(
            Action::Route,
            &map,
            &["A", "C"],
            "auto",
            [
                ("/date_time/type", "2"),
                ("/date_time/value", "2020-10-30T09:00"),
            ],
            None,
            None,
            "break",
            None,
        );
        let warnings = &api.info.as_ref().unwrap().warnings;
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].code, 214);
        assert!(
            warnings[0]
                .description
                .contains("max_timedep_distance for arrive_by"),
            "{}",
            warnings[0].description
        );
    }
}
