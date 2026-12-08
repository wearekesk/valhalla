use baldr::*;

#[test]
fn transit_stop_sizeof() {
    assert_eq!(std::mem::size_of::<TransitStop>(), 8);
}

#[test]
fn transit_stop_test_write_read() {
    let trav = u32::from(Traversability::Forward.0);
    let stop = TransitStop::new(555, 777, false, trav).unwrap();
    assert_eq!(stop.one_stop_offset(), 555);
    assert_eq!(stop.name_offset(), 777);
    assert!(!stop.generated());
    assert_eq!(stop.traversability(), Traversability::Forward);

    assert!(matches!(
        TransitStop::new(K_MAX_NAME_OFFSET + 1, 777, false, trav),
        Err(Error::Runtime(_))
    ));
    assert!(matches!(
        TransitStop::new(123, K_MAX_NAME_OFFSET + 1, false, trav),
        Err(Error::Runtime(_))
    ));
}
