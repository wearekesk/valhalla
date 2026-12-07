//! Port of `test/gurka/test_use_living_streets.cc`.

use std::sync::{Mutex, MutexGuard, PoisonError};

use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles, do_action_waypoints};
use proto::options::Action;

const COSTING: [&str; 8] = [
    "auto",
    "taxi",
    "bus",
    "bicycle",
    "truck",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
];

const WORKDIR: &str = "test/data/gurka_use_living_streets";

/// The fixture map; the standalone test rebuilds the same work dir, so it clears it.
static MAP: Mutex<Option<Map>> = Mutex::new(None);

fn validate_path(result: &proto::Api, expected_names: &[&str]) {
    assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
    gurka::assert::raw::expect_path(result, expected_names, "");
}

fn fixture() -> MutexGuard<'static, Option<Map>> {
    let mut guard = MAP.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.is_none() {
        let ascii_map = r"
    A-1----B-b----e-E-----2-F
           |        |       |
           |        |       |
           |        |       3
           |        |       |
           C--------D       G
                     \
                      I
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "living_street"}, "Bb" => {"highway" => "residential"},
            "be" => {"highway" => "living_street"}, "eE" => {"highway" => "residential"},
            "EF" => {"highway" => "living_street"}, "FG" => {"highway" => "residential"},
            "BC" => {"highway" => "residential"},   "CD" => {"highway" => "residential"},
            "DE" => {"highway" => "residential"},   "DI" => {"highway" => "secondary"},
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), WORKDIR);

        // set the same historical speeds for all roads
        test_utils::customize_historical_traffic(&map.config, |e| {
            e.set_free_flow_speed(40);
            e.set_constrained_flow_speed(40);
            Some([0.0; K_BUCKETS_PER_WEEK as usize])
        });
        *guard = Some(map);
    }
    guard
}

fn route(
    map: &Map,
    from: &str,
    to: &str,
    costing: &str,
    options: &[(String, String)],
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        options.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn living_street_test_test_default_value() {
    let guard = fixture();
    let map = guard.as_ref().unwrap();
    for c in COSTING {
        if c == "bicycle" || c == "pedestrian" {
            // living_street tag shouldn't affect these costings too much
            validate_path(
                &route(map, "1", "2", c, &[]),
                &["AB", "Bb", "be", "eE", "EF"],
            );
        } else {
            // avoid living_streets by default; use living_streets only if the route starts or ends
            // at 'living_street' edge
            validate_path(
                &route(map, "1", "2", c, &[]),
                &["AB", "BC", "CD", "DE", "EF"],
            );
        }
    }
}

#[test]
fn living_street_test_test_use_living_streets() {
    let guard = fixture();
    let map = guard.as_ref().unwrap();
    // use routes with living_streets
    for c in COSTING {
        let opts = [(
            format!("/costing_options/{c}/use_living_streets"),
            "1".to_owned(),
        )];
        validate_path(
            &route(map, "1", "2", c, &opts),
            &["AB", "Bb", "be", "eE", "EF"],
        );
    }
}

#[test]
fn living_street_test_test_avoid_living_streets() {
    let guard = fixture();
    let map = guard.as_ref().unwrap();
    // avoid living_streets
    for c in COSTING {
        let opts = [(
            format!("/costing_options/{c}/use_living_streets"),
            "0".to_owned(),
        )];
        validate_path(
            &route(map, "1", "2", c, &opts),
            &["AB", "BC", "CD", "DE", "EF"],
        );
    }
}

#[test]
fn living_street_test_test_use_living_streets_if_no_other_roads() {
    let guard = fixture();
    let map = guard.as_ref().unwrap();
    // use living_street if it's needed to complete the route
    for c in COSTING {
        let opts = [(
            format!("/costing_options/{c}/use_living_streets"),
            "0".to_owned(),
        )];
        validate_path(&route(map, "D", "3", c, &opts), &["DE", "EF", "FG"]);
    }
}

#[test]
fn living_street_standalone_test_test_living_streets_cheapest_route() {
    let mut guard = MAP.lock().unwrap_or_else(PoisonError::into_inner);
    *guard = None;

    let ascii_map = r"
    A-1----B--------E-----2-F
           |        |       |
           |        |       |
           |        |       3
           |        |       |
           C--------D       G
                     \
                      I
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "living_street"}, "BE" => {"highway" => "living_street"},
        "EF" => {"highway" => "living_street"}, "FG" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},   "CD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},   "DI" => {"highway" => "secondary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), WORKDIR);

    // When both start and end locations are on living streets AND there is a relatively short path
    // between them that takes only living_street edges it may turn out to be cheaper than the one
    // that leaves and enters living street edges later, due to transition penalties.
    let opts = [(
        "/costing_options/auto/use_living_streets".to_owned(),
        "0".to_owned(),
    )];
    validate_path(&route(&map, "1", "2", "auto", &opts), &["AB", "BE", "EF"]);
}
