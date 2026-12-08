use baldr::*;

#[test]
fn transit_route_sizeof() {
    assert_eq!(std::mem::size_of::<TransitRoute>(), 40);
}

#[test]
fn transit_route_test_write_read() {
    let route_type = TransitType::Metro;
    let route = TransitRoute::new(route_type, 111, 222, 333, 444, 555, 666, 777, 888, 999).unwrap();
    assert_eq!(route.route_type(), route_type);
    assert_eq!(route.one_stop_offset(), 111);
    assert_eq!(route.op_by_onestop_id_offset(), 222);
    assert_eq!(route.op_by_name_offset(), 333);
    assert_eq!(route.op_by_website_offset(), 444);
    assert_eq!(route.route_color(), 555);
    assert_eq!(route.route_text_color(), 666);
    assert_eq!(route.short_name_offset(), 777);
    assert_eq!(route.long_name_offset(), 888);
    assert_eq!(route.desc_offset(), 999);

    let m = K_MAX_NAME_OFFSET + 1;
    let bad = [
        [m, 222, 333, 444, 555, 666, 777, 888, 999],
        [111, m, 333, 444, 555, 666, 777, 888, 999],
        [111, 222, m, 444, 555, 666, 777, 888, 999],
        [111, 222, 333, m, 555, 666, 777, 888, 999],
        [111, 222, 333, 444, 555, 666, m, 888, 999],
        [111, 222, 333, 444, 555, 666, 777, m, 999],
        [111, 222, 333, 444, 555, 666, 777, 888, m],
    ];
    for a in bad {
        let r = TransitRoute::new(
            route_type, a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8],
        );
        assert!(matches!(r, Err(Error::Runtime(_))), "{a:?}");
    }
}
