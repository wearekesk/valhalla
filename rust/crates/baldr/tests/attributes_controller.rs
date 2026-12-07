//! Port of `test/attributes_controller.cc`.

use baldr::wave1::attributes_controller::*;

fn options(action: FilterAction, attrs: &[&str], strict: bool) -> AttributesController {
    AttributesController::from_options(action, attrs, 0.0, strict)
}

fn try_category_attribute_enabled(
    controller: &AttributesController,
    category: &str,
    expected_response: bool,
) {
    assert_eq!(
        controller.category_attribute_enabled(category),
        expected_response,
        "Failed on {category}"
    );
}

#[test]
fn attr_controller_test_ctor_default_attributes() {
    let controller = AttributesController::default();
    for (key, value) in AttributesController::default_attributes() {
        assert_eq!(controller.get(key), Some(value));
    }
}

#[test]
fn attr_controller_test_arg_ctor() {
    let controller = AttributesController::default();
    let expected_size = AttributesController::default_attributes().len();
    let actual_size = AttributesController::default_attributes()
        .keys()
        .filter(|k| controller.get(k).is_some())
        .count();
    assert_eq!(actual_size, expected_size);
}

#[test]
fn attr_controller_test_node_attribute_enabled() {
    let controller1 = AttributesController::default();
    try_category_attribute_enabled(&controller1, K_NODE_CATEGORY, true);
}

#[test]
fn attr_controller_test_admin_attribute_enabled() {
    let controller1 = AttributesController::default();
    try_category_attribute_enabled(&controller1, K_ADMIN_CATEGORY, true);
}

#[test]
fn attr_controller_test_exclude_filter() {
    let controller = options(FilterAction::Exclude, &[K_NODE_TYPE, K_EDGE_NAMES], false);
    assert_eq!(controller.get(K_NODE_TYPE), Some(false));
    assert_eq!(controller.get(K_EDGE_NAMES), Some(false));
    assert_eq!(controller.get(K_NODE_ELAPSED_TIME), Some(true));
    assert_eq!(controller.get(K_EDGE_LENGTH), Some(true));
    try_category_attribute_enabled(&controller, K_NODE_CATEGORY, true);
}

#[test]
fn attr_controller_test_include_filter() {
    let controller = options(FilterAction::Include, &[K_NODE_TYPE, K_EDGE_NAMES], false);
    assert_eq!(controller.get(K_NODE_TYPE), Some(true));
    assert_eq!(controller.get(K_EDGE_NAMES), Some(true));
    assert_eq!(controller.get(K_NODE_ELAPSED_TIME), Some(true));
    assert_eq!(controller.get(K_EDGE_LENGTH), Some(true));
}

#[test]
fn attr_controller_test_include_filter_strict() {
    let controller = options(
        FilterAction::Include,
        &[K_NODE_TYPE, K_NODE_ELAPSED_TIME],
        true,
    );
    assert_eq!(controller.get(K_NODE_TYPE), Some(true));
    assert_eq!(controller.get(K_NODE_ELAPSED_TIME), Some(true));
    assert_eq!(controller.get(K_EDGE_NAMES), Some(false));
    assert_eq!(controller.get(K_EDGE_LENGTH), Some(false));
    assert_eq!(controller.get(K_NODE_FORK), Some(false));
    try_category_attribute_enabled(&controller, K_NODE_CATEGORY, true);
}

#[test]
fn attr_controller_test_all_node_attributes_disabled() {
    let all_node = [
        K_NODE_INTERSECTING_EDGE_BEGIN_HEADING,
        K_NODE_INTERSECTING_EDGE_FROM_EDGE_NAME_CONSISTENCY,
        K_NODE_INTERSECTING_EDGE_TO_EDGE_NAME_CONSISTENCY,
        K_NODE_INTERSECTING_EDGE_DRIVEABILITY,
        K_NODE_INTERSECTING_EDGE_CYCLABILITY,
        K_NODE_INTERSECTING_EDGE_WALKABILITY,
        K_NODE_INTERSECTING_EDGE_USE,
        K_NODE_INTERSECTING_EDGE_ROAD_CLASS,
        K_NODE_INTERSECTING_EDGE_LANE_COUNT,
        K_NODE_INTERSECTING_EDGE_SIGN_INFO,
        K_NODE_ELAPSED_TIME,
        K_NODE_ADMIN_INDEX,
        K_NODE_TYPE,
        K_NODE_TRAFFIC_SIGNAL,
        K_NODE_FORK,
        K_NODE_TRANSIT_PLATFORM_INFO_TYPE,
        K_NODE_TRANSIT_PLATFORM_INFO_ONESTOP_ID,
        K_NODE_TRANSIT_PLATFORM_INFO_NAME,
        K_NODE_TRANSIT_PLATFORM_INFO_STATION_ONESTOP_ID,
        K_NODE_TRANSIT_PLATFORM_INFO_STATION_NAME,
        K_NODE_TRANSIT_PLATFORM_INFO_ARRIVAL_DATE_TIME,
        K_NODE_TRANSIT_PLATFORM_INFO_DEPARTURE_DATE_TIME,
        K_NODE_TRANSIT_PLATFORM_INFO_IS_PARENT_STOP,
        K_NODE_TRANSIT_PLATFORM_INFO_ASSUMED_SCHEDULE,
        K_NODE_TRANSIT_PLATFORM_INFO_LAT_LON,
        K_NODE_TRANSIT_STATION_INFO_ONESTOP_ID,
        K_NODE_TRANSIT_STATION_INFO_NAME,
        K_NODE_TRANSIT_STATION_INFO_LAT_LON,
        K_NODE_TRANSIT_EGRESS_INFO_ONESTOP_ID,
        K_NODE_TRANSIT_EGRESS_INFO_NAME,
        K_NODE_TRANSIT_EGRESS_INFO_LAT_LON,
        K_NODE_TIME_ZONE,
        K_NODE_TRANSITION_TIME,
    ];
    let controller = options(FilterAction::Exclude, &all_node, false);
    assert_eq!(controller.get(K_NODE_TYPE), Some(false));
    assert_eq!(controller.get(K_NODE_ELAPSED_TIME), Some(false));
    assert_eq!(controller.get(K_NODE_FORK), Some(false));
    try_category_attribute_enabled(&controller, K_NODE_CATEGORY, false);
    try_category_attribute_enabled(&controller, K_ADMIN_CATEGORY, true);
}

#[test]
fn attr_controller_test_some_node_attributes_enabled() {
    let controller = options(
        FilterAction::Include,
        &[
            K_NODE_TYPE,
            K_NODE_INTERSECTING_EDGE_BEGIN_HEADING,
            K_NODE_TRANSIT_PLATFORM_INFO_TYPE,
            K_NODE_ELAPSED_TIME,
            K_NODE_FORK,
        ],
        true,
    );
    assert_eq!(controller.get(K_NODE_TYPE), Some(true));
    assert_eq!(
        controller.get(K_NODE_INTERSECTING_EDGE_BEGIN_HEADING),
        Some(true)
    );
    assert_eq!(
        controller.get(K_NODE_TRANSIT_PLATFORM_INFO_TYPE),
        Some(true)
    );
    assert_eq!(controller.get(K_NODE_ELAPSED_TIME), Some(true));
    assert_eq!(controller.get(K_NODE_FORK), Some(true));
    assert_eq!(controller.get(K_NODE_ADMIN_INDEX), Some(false));
    try_category_attribute_enabled(&controller, K_NODE_CATEGORY, true);
    try_category_attribute_enabled(&controller, K_ADMIN_CATEGORY, false);
}

#[test]
fn attr_controller_test_admin_category_with_mixed_attributes() {
    let controller = options(
        FilterAction::Include,
        &[
            K_ADMIN_COUNTRY_CODE,
            K_ADMIN_COUNTRY_TEXT,
            K_ADMIN_STATE_TEXT,
        ],
        true,
    );
    assert_eq!(controller.get(K_ADMIN_COUNTRY_CODE), Some(true));
    assert_eq!(controller.get(K_ADMIN_COUNTRY_TEXT), Some(true));
    assert_eq!(controller.get(K_ADMIN_STATE_TEXT), Some(true));
    assert_eq!(controller.get(K_ADMIN_STATE_CODE), Some(false));
    try_category_attribute_enabled(&controller, K_ADMIN_CATEGORY, true);
}
