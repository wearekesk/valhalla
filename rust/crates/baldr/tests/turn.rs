use baldr::TurnType;

#[test]
fn turn_test_get_type() {
    let cases: [(u32, TurnType); 27] = [
        (350, TurnType::Straight),
        (0, TurnType::Straight),
        (360, TurnType::Straight),
        (10, TurnType::Straight),
        (11, TurnType::SlightRight),
        (28, TurnType::SlightRight),
        (44, TurnType::SlightRight),
        (45, TurnType::Right),
        (90, TurnType::Right),
        (450, TurnType::Right),
        (810, TurnType::Right),
        (135, TurnType::Right),
        (136, TurnType::SharpRight),
        (148, TurnType::SharpRight),
        (159, TurnType::SharpRight),
        (160, TurnType::Reverse),
        (180, TurnType::Reverse),
        (200, TurnType::Reverse),
        (201, TurnType::SharpLeft),
        (213, TurnType::SharpLeft),
        (224, TurnType::SharpLeft),
        (225, TurnType::Left),
        (270, TurnType::Left),
        (315, TurnType::Left),
        (316, TurnType::SlightLeft),
        (333, TurnType::SlightLeft),
        (349, TurnType::SlightLeft),
    ];
    for (deg, expected) in cases {
        assert_eq!(TurnType::from_degree(deg), expected, "{deg}");
    }
}
