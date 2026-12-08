//! Port of `StandAlone.Warnings` of `test/hierarchylimits.cc` (it builds its graphs with gurka).

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles, buildtiles_with, do_action, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::options::Action;

fn waypoints(map: &Map, action: Action, waypoints: &[&str]) -> proto::Api {
    do_action_waypoints(
        action,
        map,
        waypoints,
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn warnings(result: &proto::Api) -> Vec<u64> {
    result
        .info
        .as_ref()
        .map_or_else(Vec::new, |i| i.warnings.iter().map(|w| w.code).collect())
}

fn request(map: &Map, locations: &[&str], limits: &str) -> String {
    let locs: Vec<String> = locations
        .iter()
        .map(|n| {
            let p = map.nodes[*n];
            format!(r#"{{"lat":{:.6},"lon":{:.6}}}"#, p.lat(), p.lng())
        })
        .collect();
    format!(
        r#"{{
      "locations":[{}],
      "costing": "auto",
      "costing_options":{{"auto":{{"hierarchy_limits":{{"1":{{{limits}}}}}}}}}
    }}"#,
        locs.join(",")
    )
}

#[test]
fn stand_alone_warnings() {
    // test whether warnings are only added when
    //  a) modification is not allowed by the server and user tried to pass custom limits
    //  b) modification is allowed and user passed invalid limits
    let ascii_map = r"
      A---B---C---D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
    };

    let gridsize = 100.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.107_937_4, 52.088_717_4));
    let map_no_mod = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/hierarchylimits_no_mod",
    );

    // single leg route, no customization
    let result = waypoints(&map_no_mod, Action::Route, &["A", "D"]);
    assert_eq!(warnings(&result).len(), 0);

    // single leg route, disallowed customization
    let req = request(&map_no_mod, &["A", "C"], r#""max_up_transitions": 1000"#);
    let result = do_action(Action::Route, &map_no_mod, &req, None, None);
    assert_eq!(warnings(&result).len(), 1);

    // double leg route, disallowed customization
    let req = request(
        &map_no_mod,
        &["A", "B", "C"],
        r#""max_up_transitions": 1000"#,
    );
    let result = do_action(Action::Route, &map_no_mod, &req, None, None);
    assert_eq!(warnings(&result), vec![209]);

    // optimized route, disallowed customization
    let result = do_action(Action::OptimizedRoute, &map_no_mod, &req, None, None);
    assert_eq!(warnings(&result), vec![209]);

    // double leg route, no customization
    let result = waypoints(&map_no_mod, Action::Route, &["A", "B", "D"]);
    assert_eq!(warnings(&result).len(), 0);

    // single leg route, customization allowed but nothing passed
    let map_mod = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/hierarchylimits_mod",
        [("service_limits.hierarchy_limits.allow_modification", "1")],
    );
    let result = waypoints(&map_mod, Action::Route, &["A", "B"]);
    assert_eq!(warnings(&result).len(), 0);

    // double leg route, customization allowed but nothing passed
    let result = waypoints(&map_mod, Action::Route, &["A", "B", "D"]);
    assert_eq!(warnings(&result).len(), 0);

    // single leg route, clamped customization
    let req = request(&map_mod, &["A", "C"], r#""max_up_transitions": 100000"#);
    let result = do_action(Action::Route, &map_mod, &req, None, None);
    assert_eq!(warnings(&result), vec![210]);

    // double leg route, clamped customization
    let req = request(&map_mod, &["A", "B", "C"], r#""max_up_transitions": 1000"#);
    let result = do_action(Action::Route, &map_mod, &req, None, None);
    assert_eq!(warnings(&result), vec![210]);

    // optimized route, clamped customization
    let result = do_action(Action::OptimizedRoute, &map_mod, &req, None, None);
    assert_eq!(warnings(&result), vec![210]);

    // single leg route, allowed customization
    let allowed = r#""max_up_transitions": 10, "expand_within_distance": 10"#;
    let req = request(&map_mod, &["A", "C"], allowed);
    let result = do_action(Action::Route, &map_mod, &req, None, None);
    assert_eq!(warnings(&result).len(), 0);

    // double leg route, allowed customization
    let req = request(&map_mod, &["A", "B", "C"], allowed);
    let result = do_action(Action::Route, &map_mod, &req, None, None);
    assert_eq!(warnings(&result).len(), 0);
}
