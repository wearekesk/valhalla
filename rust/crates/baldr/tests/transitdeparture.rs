use baldr::transit::{K_FIXED_SCHEDULE, K_FREQUENCY_SCHEDULE};
use baldr::*;

fn fixed(a: [u32; 8], wc: bool, bc: bool) -> Result<TransitDeparture> {
    TransitDeparture::new_fixed(a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], wc, bc)
}

fn freq(a: [u32; 10], wc: bool, bc: bool) -> Result<TransitDeparture> {
    TransitDeparture::new_frequency(
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], wc, bc,
    )
}

#[test]
fn transit_departure_test_sizeof() {
    assert_eq!(std::mem::size_of::<TransitDeparture>(), 24);
}

#[test]
fn transit_departure_test_write_read_fixed() {
    let dep = fixed([111, 222, 333, 444, 555, 9000, 90, 23], false, true).unwrap();
    assert_eq!(dep.departure_type(), K_FIXED_SCHEDULE);
    assert_eq!(dep.lineid(), 111);
    assert_eq!(dep.tripid(), 222);
    assert_eq!(dep.routeindex(), 333);
    assert_eq!(dep.blockid(), 444);
    assert_eq!(dep.headsign_offset(), 555);
    assert_eq!(dep.departure_time(), 9000);
    assert_eq!(dep.elapsed_time(), 90);
    assert_eq!(dep.schedule_index(), 23);
    assert!(!dep.wheelchair_accessible());
    assert!(dep.bicycle_accessible());

    let bad = [
        [
            K_MAX_TRANSIT_LINE_ID + 100,
            222,
            333,
            444,
            555,
            9000,
            90,
            23,
        ],
        [111, K_MAX_TRIP_ID + 10, 333, 444, 555, 9000, 90, 23],
        [111, 222, K_MAX_TRANSIT_ROUTES + 10, 444, 555, 9000, 90, 23],
        [
            111,
            222,
            333,
            K_MAX_TRANSIT_BLOCK_ID + 10,
            555,
            9000,
            90,
            23,
        ],
        [111, 222, 333, 444, K_MAX_NAME_OFFSET + 10, 9000, 90, 23],
        [
            111,
            222,
            333,
            444,
            555,
            K_MAX_TRANSIT_DEPARTURE_TIME + 10,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            444,
            555,
            9000,
            90,
            K_MAX_TRANSIT_SCHEDULES + 10,
        ],
    ];
    for a in bad {
        assert!(
            matches!(fixed(a, false, true), Err(Error::Runtime(_))),
            "{a:?}"
        );
    }

    let dep1 = fixed(
        [
            111,
            222,
            333,
            444,
            555,
            9000,
            K_MAX_TRANSIT_ELAPSED_TIME + 10,
            23,
        ],
        false,
        true,
    )
    .unwrap();
    assert_eq!(dep1.elapsed_time(), K_MAX_TRANSIT_ELAPSED_TIME);
}

#[test]
#[allow(clippy::too_many_lines)]
fn transit_departure_test_write_read_freq() {
    let dep = freq(
        [111, 222, 333, 444, 555, 9000, 18000, 600, 90, 23],
        false,
        true,
    )
    .unwrap();
    assert_eq!(dep.departure_type(), K_FREQUENCY_SCHEDULE);
    assert_eq!(dep.lineid(), 111);
    assert_eq!(dep.tripid(), 222);
    assert_eq!(dep.routeindex(), 333);
    assert_eq!(dep.blockid(), 444);
    assert_eq!(dep.headsign_offset(), 555);
    assert_eq!(dep.departure_time(), 9000);
    assert_eq!(dep.end_time(), 18000);
    assert_eq!(dep.frequency(), 600);
    assert_eq!(dep.elapsed_time(), 90);
    assert_eq!(dep.schedule_index(), 23);
    assert!(!dep.wheelchair_accessible());
    assert!(dep.bicycle_accessible());

    let bad = [
        [
            K_MAX_TRANSIT_LINE_ID + 10,
            222,
            333,
            444,
            555,
            9000,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            K_MAX_TRIP_ID + 10,
            333,
            444,
            555,
            9000,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            K_MAX_TRANSIT_ROUTES + 10,
            444,
            555,
            9000,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            K_MAX_TRANSIT_BLOCK_ID + 10,
            555,
            9000,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            444,
            K_MAX_NAME_OFFSET + 10,
            9000,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            444,
            555,
            K_MAX_TRANSIT_DEPARTURE_TIME + 10,
            18000,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            444,
            555,
            9000,
            K_MAX_END_TIME + 10,
            600,
            90,
            23,
        ],
        [
            111,
            222,
            333,
            444,
            555,
            9000,
            18000,
            K_MAX_FREQUENCY + 10,
            90,
            23,
        ],
    ];
    for a in bad {
        assert!(
            matches!(freq(a, false, true), Err(Error::Runtime(_))),
            "{a:?}"
        );
    }

    let dep1 = fixed(
        [
            111,
            222,
            333,
            444,
            555,
            9000,
            K_MAX_TRANSIT_ELAPSED_TIME + 10,
            23,
        ],
        false,
        true,
    )
    .unwrap();
    assert_eq!(dep1.elapsed_time(), K_MAX_TRANSIT_ELAPSED_TIME);
}

#[test]
fn transit_departure_test_sort() {
    let dep1 = fixed([111, 222, 333, 444, 555, 9000, 90, 23], false, true).unwrap();
    let dep2 = fixed([111, 222, 333, 444, 555, 10000, 90, 23], false, true).unwrap();
    assert!(dep1 < dep2);
    let dep3 = fixed([111, 222, 333, 444, 555, 9000, 90, 23], false, true).unwrap();
    let dep4 = fixed([111, 2222, 333, 444, 555, 9000, 90, 23], false, true).unwrap();
    assert!(dep3 < dep4);
    let dep5 = fixed([111, 222, 333, 444, 555, 9000, 90, 23], false, true).unwrap();
    let dep6 = freq(
        [111, 222, 333, 444, 555, 9000, 18000, 600, 90, 23],
        false,
        true,
    )
    .unwrap();
    assert!(dep5 < dep6);
    let dep7 = freq(
        [111, 222, 333, 444, 555, 9000, 18000, 600, 90, 23],
        false,
        true,
    )
    .unwrap();
    let dep8 = freq(
        [1111, 222, 333, 444, 555, 9000, 18000, 600, 90, 23],
        false,
        true,
    )
    .unwrap();
    assert!(dep7 < dep8);
}
