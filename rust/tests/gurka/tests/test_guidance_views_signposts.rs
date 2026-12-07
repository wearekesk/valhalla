//! Port of `test/gurka/test_guidance_views_signposts.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles_with};
use proto::directions_leg::guidance_view::Type as GuidanceViewType;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        // A--B-C-SIGNBOARD-D-E--F
        let ascii_map = r"
      A----B----C----X
                 \
                  D
                   \
               E----F----G
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 1"},
            "BC" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 1"},
            "CX" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 1"},
            "CD" => {
                "highway" => "motorway_link",
                "oneway" => "yes",
                "name" => "xyz ramp",
                "guidance_view:signboard:base" => "SI_53271604;A1"
            },
            "DF" => {"highway" => "motorway_link", "oneway" => "yes", "name" => "xyz ramp"},
            "EFG" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 2"},
        };

        let nodes = gurka::nodes! {"C" => {"highway" => "motorway_junction", "ref" => "A1"}};
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/guidance_views_signboards",
            NO_OPTIONS,
        )
    })
}

fn route(to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map(),
        &["A", to],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    )
}

fn maneuvers(result: &proto::Api) -> &[proto::directions_leg::Maneuver] {
    &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver
}

#[test]
fn guidance_views_signboards_check_guidance_views() {
    let result = route("G");

    let maneuver = &maneuvers(&result)[1];
    assert_eq!(maneuver.guidance_views.len(), 1);
    assert_eq!(
        maneuver.guidance_views[0].r#type(),
        GuidanceViewType::KSignboard
    );
    assert_eq!(maneuver.guidance_views[0].base_id, "SI_53271604A1");
    assert_eq!(maneuver.guidance_views[0].data_id, "1001");

    let result = route("X");
    // should be no guidance views
    for maneuver in maneuvers(&result) {
        assert_eq!(maneuver.guidance_views.len(), 0);
    }
}
