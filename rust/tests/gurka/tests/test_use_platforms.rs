//! Port of `test/gurka/test_use_platforms.cc`.

use std::sync::{Mutex, MutexGuard, OnceLock};

use baldr::{GraphId, K_PEDESTRIAN_ACCESS, K_VEHICULAR_ACCESS, RoadClass, Use};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{NodeLayout, Nodes, Relations, Ways, buildtiles_with, do_action_waypoints, find_edge};
use proto::options::Action;

struct IncludePlatformTest {
    layout: NodeLayout,
    ways: Ways,
}

/// `SetUpTestSuite` once; the guard serializes the tests sharing the work dir.
fn fixture() -> MutexGuard<'static, IncludePlatformTest> {
    static SUITE: OnceLock<Mutex<IncludePlatformTest>> = OnceLock::new();
    SUITE
        .get_or_init(|| {
            let ascii_map = r"
      A---------B--------C
                         |
                         D
    ";
            let ways = gurka::ways! {
                "AB" => {"highway" => "residential"},
                "BC" => {"highway" => "platform"},
                "CD" => {"highway" => "residential"},
            };
            let layout = map_to_coordinates_default(ascii_map, 100.0);
            Mutex::new(IncludePlatformTest { layout, ways })
        })
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(t: &IncludePlatformTest, include_platforms: &str) -> gurka::Map {
    buildtiles_with(
        &t.layout,
        &t.ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/platforms",
        [("mjolnir.include_platforms", include_platforms)],
    )
}

#[test]
fn include_platform_test_check_platforms_excluded() {
    let t = fixture();
    // exclude roads under construction
    let map = build(&t, "false");

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

    let cd = find_edge(&reader, &t.layout, "BC", "C");
    assert_eq!(cd.0, GraphId::default(), "platforms should be excluded");
}

#[test]
fn include_platform_test_check_platforms_included() {
    let t = fixture();
    // include roads under construction
    let map = build(&t, "true");

    let result = do_action_waypoints(
        Action::Route,
        &map,
        &["A", "D"],
        "pedestrian",
        std::iter::empty::<(&str, &str)>(),
        None,
        None,
        "break",
        None,
    );
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], "");
}

#[test]
fn include_platform_test_check_included_platform_properties() {
    let t = fixture();
    let map = build(&t, "true");

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let (_bc_id, bc_edge, _cb_id, cb_edge) = find_edge(&reader, &map.nodes, "BC", "C");

    let bc_edge = bc_edge.expect("BC edge");
    let cb_edge = cb_edge.expect("CB edge");
    assert_eq!(bc_edge.use_type(), Use::Platform);
    assert_eq!(cb_edge.use_type(), Use::Platform);
    // Test that the platform is classified as low-priority road
    assert_eq!(bc_edge.classification(), RoadClass::ServiceOther);
    assert_eq!(cb_edge.classification(), RoadClass::ServiceOther);

    let ped = u32::from(K_PEDESTRIAN_ACCESS);
    let veh = u32::from(K_VEHICULAR_ACCESS);
    // check pedestrian is able to access the platform
    assert!(bc_edge.forwardaccess() & ped != 0);
    assert!(cb_edge.forwardaccess() & ped != 0);
    assert!(bc_edge.reverseaccess() & ped != 0);
    assert!(cb_edge.reverseaccess() & ped != 0);
    // check vehicle is not able to access the platform
    assert_eq!(bc_edge.forwardaccess() & veh, 0);
    assert_eq!(cb_edge.forwardaccess() & veh, 0);
    assert_eq!(bc_edge.reverseaccess() & veh, 0);
    assert_eq!(cb_edge.reverseaccess() & veh, 0);
}
