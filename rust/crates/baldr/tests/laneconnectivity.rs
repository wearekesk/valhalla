use baldr::lane_connectivity::LaneConnectivityLanes;
use baldr::*;

fn try_test_lane_connectivity(lanes: &str) {
    assert_eq!(
        LaneConnectivityLanes::new(lanes).unwrap().to_string(),
        lanes
    );
}

#[test]
fn lane_connectivity_test_lane_connectivity() {
    try_test_lane_connectivity("1");
    try_test_lane_connectivity("1|1");
    try_test_lane_connectivity("1|2");
    try_test_lane_connectivity("1|2|3|4|5|6|7|8|9|10|11|12|13|14|15");
    assert!(matches!(
        LaneConnectivityLanes::new("1|16"),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        LaneConnectivityLanes::new("1|1|1|1|1|1|1|1|1|1|1|1|1|1|1|1"),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        LaneConnectivityLanes::new("|1|"),
        Err(Error::Logic(_))
    ));
    assert!(matches!(
        LaneConnectivityLanes::new("|"),
        Err(Error::Logic(_))
    ));
    assert!(matches!(
        LaneConnectivityLanes::new("||"),
        Err(Error::Logic(_))
    ));
}

#[test]
fn lane_connectivity_size_of() {
    assert_eq!(std::mem::size_of::<LaneConnectivity>(), 24);
}

#[test]
fn lane_connectivity_fields() {
    let c = LaneConnectivity::new(77, 123_456_789, "1|2", "3").unwrap();
    assert_eq!(c.to(), 77);
    assert_eq!(c.from(), 123_456_789);
    assert_eq!(c.to_lanes(), "1|2");
    assert_eq!(c.from_lanes(), "3");
    assert!(matches!(
        LaneConnectivity::new(1, 1 << 42, "1", "1"),
        Err(Error::Runtime(_))
    ));
}
