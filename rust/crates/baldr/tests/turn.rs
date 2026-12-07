//! Port of `test/turn.cc`.

use baldr::wave1::turn::{Turn, TurnType};

#[test]
fn turn_test_get_type() {
    // Straight lower bound
    assert_eq!(Turn::get_type(350), TurnType::Straight);
    // Straight middle
    assert_eq!(Turn::get_type(0), TurnType::Straight);
    assert_eq!(Turn::get_type(360), TurnType::Straight);
    // Straight upper bound
    assert_eq!(Turn::get_type(10), TurnType::Straight);

    // Slight right lower bound
    assert_eq!(Turn::get_type(11), TurnType::SlightRight);
    // Slight right middle
    assert_eq!(Turn::get_type(28), TurnType::SlightRight);
    // Slight right upper bound
    assert_eq!(Turn::get_type(44), TurnType::SlightRight);

    // Right lower bound
    assert_eq!(Turn::get_type(45), TurnType::Right);
    // Right middle
    assert_eq!(Turn::get_type(90), TurnType::Right);
    assert_eq!(Turn::get_type(450), TurnType::Right);
    assert_eq!(Turn::get_type(810), TurnType::Right);
    // Right upper bound
    assert_eq!(Turn::get_type(135), TurnType::Right);

    // Sharp right lower bound
    assert_eq!(Turn::get_type(136), TurnType::SharpRight);
    // Sharp right middle
    assert_eq!(Turn::get_type(148), TurnType::SharpRight);
    // Sharp right upper bound
    assert_eq!(Turn::get_type(159), TurnType::SharpRight);

    // Reverse lower bound
    assert_eq!(Turn::get_type(160), TurnType::Reverse);
    // Reverse middle
    assert_eq!(Turn::get_type(180), TurnType::Reverse);
    // Reverse upper bound
    assert_eq!(Turn::get_type(200), TurnType::Reverse);

    // Sharp left lower bound
    assert_eq!(Turn::get_type(201), TurnType::SharpLeft);
    // Sharp left middle
    assert_eq!(Turn::get_type(213), TurnType::SharpLeft);
    // Sharp left upper bound
    assert_eq!(Turn::get_type(224), TurnType::SharpLeft);

    // Left lower bound
    assert_eq!(Turn::get_type(225), TurnType::Left);
    // Left middle
    assert_eq!(Turn::get_type(270), TurnType::Left);
    // Left upper bound
    assert_eq!(Turn::get_type(315), TurnType::Left);

    // Slight left lower bound
    assert_eq!(Turn::get_type(316), TurnType::SlightLeft);
    // Slight left middle
    assert_eq!(Turn::get_type(333), TurnType::SlightLeft);
    // Slight left upper bound
    assert_eq!(Turn::get_type(349), TurnType::SlightLeft);
}
