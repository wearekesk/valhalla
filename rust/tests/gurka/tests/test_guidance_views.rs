//! Port of `test/gurka/test_guidance_views.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles_with, do_action_waypoints};
use proto::directions_leg::guidance_view::Type as GuidanceViewType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        // A--B-BASE-C--D-OVERLAY-E--F
        let ascii_map = r"
      A----B----C----X
                 \
                  D
                   \
               E----F----G
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 1"},
            "BC" => {
                "highway" => "motorway",
                "oneway" => "yes",
                "name" => "National Route 1",
                "guidance_view:jct:base" => "PA717;1",
            },
            "CX" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 1"},
            "CD" => {"highway" => "motorway_link", "oneway" => "yes", "name" => "xyz ramp"},
            "DF" => {
                "highway" => "motorway_link",
                "oneway" => "yes",
                "name" => "xyz ramp",
                "guidance_view:jct:overlay" => "PA717;E",
            },
            "EFG" => {"highway" => "motorway", "oneway" => "yes", "name" => "National Route 2"},
        };
        let nodes = gurka::nodes! {"C" => {"highway" => "motorway_junction", "ref" => "10"}};
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/guidance_views",
            std::iter::empty::<(&str, &str)>(),
        )
    })
}

#[test]
fn guidance_views_check_guidance_views() {
    let result = do_action_waypoints(
        Action::Route,
        map(),
        &["A", "G"],
        "auto",
        std::iter::empty::<(&str, &str)>(),
        None,
        None,
        "break",
        None,
    );
    let maneuver = &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver[1];
    assert_eq!(maneuver.guidance_views.len(), 1);
    let view = &maneuver.guidance_views[0];
    assert_eq!(view.r#type(), GuidanceViewType::KJunction);
    assert_eq!(view.base_id, "PA7171");
    assert_eq!(view.overlay_ids[0], "PA717E");
    assert_eq!(view.data_id, "1001");
}
