use baldr::*;

#[test]
fn transit_schedule_sizeof() {
    assert_eq!(std::mem::size_of::<TransitSchedule>(), 16);
}

#[test]
fn transit_schedule_test_write_read() {
    let sched = TransitSchedule::new(15, 0x15, 30).unwrap();
    assert_eq!(sched.days(), 15);
    assert_eq!(sched.days_of_week(), 0x15);
    assert_eq!(sched.end_day(), 30);
    assert!(!sched.is_valid(5, 4, false));
    assert!(sched.is_valid(35, 16, false));
    assert!(sched.is_valid(35, 4, false));

    let sched1 = TransitSchedule::new(11_111_001, 0x15, K_MAX_END_DAY + 1).unwrap();
    assert_eq!(sched1.end_day(), K_MAX_END_DAY);

    assert!(matches!(
        TransitSchedule::new(11_111_001, u32::from(K_ALL_DAYS_OF_WEEK) + 1, 31),
        Err(Error::Runtime(_))
    ));
}

#[test]
fn transit_schedule_test_sort() {
    let s1 = TransitSchedule::new(15, 0x15, 10).unwrap();
    let s2 = TransitSchedule::new(15, 0x15, 30).unwrap();
    assert!(s1 < s2);
    let s3 = TransitSchedule::new(15, 15, 10).unwrap();
    let s4 = TransitSchedule::new(15, 20, 30).unwrap();
    assert!(s3 < s4);
    let s5 = TransitSchedule::new(15, 15, 10).unwrap();
    let s6 = TransitSchedule::new(25, 20, 30).unwrap();
    assert!(s5 < s6);
}
