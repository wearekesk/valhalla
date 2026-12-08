//! Port of `test/gurka/test_deadend.cc`.

use gurka::assert::raw;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles, do_action_waypoints};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn route(map: &Map, waypoints: &[&str], options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        options.iter().copied(),
        None,
        None,
        "break",
        None,
    )
}

fn algorithm(result: &proto::Api, leg: usize) -> &str {
    &result.trip.as_ref().unwrap().routes[0].legs[leg].algorithms[0]
}

#[test]
#[allow(clippy::too_many_lines)]
fn standalone_birectional_deadend() {
    let gridsize = 100.0;
    let ascii_map = r"
    A-B-C-D-E
        |
        |1
        F···G
        |
        |2
        H
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"}, "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"}, "DE" => {"highway" => "primary"},
        "CF" => {"highway" => "service"}, "FH" => {"highway" => "service"},
        "FG" => {"highway" => "footway"},
    };

    let nodes = gurka::nodes! { "E" => {"barrier" => "block"} };

    let layout = map_to_coordinates_default(ascii_map, gridsize);

    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/deadend",
    );

    // NOTE: Origin and destination edges should not be connected, otherwise it will be considered a
    // trivial route and handled by a* instead of bidirectional.

    let break_through = [
        ("/locations/1/type", "break_through"),
        ("/locations/1/radius", "0"),
    ];

    // Go into the first edge of the deadend with break_through
    {
        let result = route(&map, &["A", "1", "E"], &break_through);

        // Ensure bidirectional a* was used
        assert_eq!(algorithm(&result, 0), "bidirectional_a*");
        assert_eq!(algorithm(&result, 1), "bidirectional_a*");

        // Verify path
        raw::expect_path(&result, &["AB", "BC", "CF", "CF", "CF", "CD", "DE"], "");

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStart,
                ManeuverType::KRight,
                ManeuverType::KDestinationLeft,
                ManeuverType::KStartLeft,
                ManeuverType::KUturnRight,
                ManeuverType::KRight,
                ManeuverType::KDestination,
            ],
        );
    }

    // Go into the last edge of the deadend with break_through
    {
        let result = route(&map, &["A", "2", "E"], &break_through);

        // Ensure bidirectional a* was used
        assert_eq!(algorithm(&result, 0), "bidirectional_a*");
        assert_eq!(algorithm(&result, 1), "bidirectional_a*");

        // Verify path
        raw::expect_path(
            &result,
            &["AB", "BC", "CF", "FH", "FH", "FH", "CF", "CD", "DE"],
            "",
        );

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStart,
                ManeuverType::KRight,
                ManeuverType::KDestinationLeft,
                ManeuverType::KStartLeft,
                ManeuverType::KUturnRight,
                ManeuverType::KRight,
                ManeuverType::KDestination,
            ],
        );
    }

    // // Come out of the deadend from 1
    {
        let result = route(&map, &["1", "A"], &[]);

        // Ensure bidirectional a* was used
        assert_eq!(algorithm(&result, 0), "bidirectional_a*");

        // Verify path
        raw::expect_path(&result, &["CF", "BC", "AB"], "");

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStartRight,
                ManeuverType::KLeft,
                ManeuverType::KDestination,
            ],
        );
    }

    // Come out of the deadend from 2
    {
        let result = route(&map, &["2", "E"], &[]);

        // Ensure bidirectional a* was used
        assert_eq!(algorithm(&result, 0), "bidirectional_a*");

        // Verify path
        raw::expect_path(&result, &["FH", "CF", "CD", "DE"], "");

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStartRight,
                ManeuverType::KRight,
                ManeuverType::KDestination,
            ],
        );
    }

    // U-turn at a barrier on E
    {
        let result = route(&map, &["H", "D", "H"], &break_through);

        // Ensure bidirectional a* was used
        assert_eq!(algorithm(&result, 0), "bidirectional_a*");
        assert_eq!(algorithm(&result, 1), "bidirectional_a*");

        // Verify path
        raw::expect_path(
            &result,
            &["FH", "CF", "CD", "CD", "DE", "DE", "CD", "CF", "FH"],
            "",
        );

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStart,
                ManeuverType::KRight,
                ManeuverType::KDestination,
                ManeuverType::KStart,
                ManeuverType::KUturnRight,
                ManeuverType::KLeft,
                ManeuverType::KDestination,
            ],
        );
    }
}
