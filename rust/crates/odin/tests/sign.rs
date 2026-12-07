//! Port of `test/sign.cc`.

use odin::sign::Sign;

// Expected size is 8 bytes. We want to alert if somehow any change grows
// this structure size as that indicates incompatible tiles.
const K_SIGN_EXPECTED_SIZE: usize = 8;

#[test]
fn sign_test_sizeof() {
    assert_eq!(
        std::mem::size_of::<baldr::sign::Sign>(),
        K_SIGN_EXPECTED_SIZE
    );
}

fn try_ctor(text: &str, is_route_number: bool) {
    let sign = Sign::new(text, is_route_number, None);
    let consecutive_count: u32 = 0;
    assert_eq!(text, sign.text());
    assert_eq!(is_route_number, sign.is_route_number());
    assert_eq!(consecutive_count, sign.consecutive_count());
}

#[test]
fn sign_test_ctor() {
    // Exit number
    try_ctor("51A", false);
    // Exit branch
    try_ctor("I 81 South", true);
    // Exit toward
    try_ctor("Carlisle", false);
    // Exit name
    try_ctor("Harrisburg East", false);
}

fn try_descending_sort_by_consecutive_count(signs: &mut [Sign], expected_signs: &[Sign]) {
    assert_eq!(
        signs.len(),
        expected_signs.len(),
        "DescendingSortByConsecutiveCount size mismatch"
    );
    signs.sort_by_key(|lhs| std::cmp::Reverse(lhs.consecutive_count()));
    for (sign, expected) in signs.iter().zip(expected_signs) {
        assert_eq!(
            sign.consecutive_count(),
            expected.consecutive_count(),
            "Incorrect DescendingSortByConsecutiveCount"
        );
    }
}

fn sign_with_count(text: &str, is_route_number: bool, count: u32) -> Sign {
    let mut sign = Sign::new(text, is_route_number, None);
    sign.set_consecutive_count(count);
    sign
}

#[test]
fn sign_test_descending_sort_by_consecutive_count_0_1() {
    let sign_consecutive_count0 = Sign::new("Elizabethtown", false, None);
    let sign_consecutive_count1 = sign_with_count("Hershey", false, 1);
    let mut signs = vec![
        sign_consecutive_count0.clone(),
        sign_consecutive_count1.clone(),
    ];
    try_descending_sort_by_consecutive_count(
        &mut signs,
        &[sign_consecutive_count1, sign_consecutive_count0],
    );
}

#[test]
fn sign_test_descending_sort_by_consecutive_count_1_2() {
    let sign_consecutive_count1 = sign_with_count("I 81 South", true, 1);
    let sign_consecutive_count2 = sign_with_count("I 81 North", true, 2);
    let mut signs = vec![
        sign_consecutive_count1.clone(),
        sign_consecutive_count2.clone(),
    ];
    try_descending_sort_by_consecutive_count(
        &mut signs,
        &[sign_consecutive_count2, sign_consecutive_count1],
    );
}

#[test]
fn sign_test_descending_sort_by_consecutive_count_2_4() {
    let sign_consecutive_count2 = sign_with_count("51A", false, 2);
    let sign_consecutive_count4 = sign_with_count("51B", false, 4);
    let mut signs = vec![
        sign_consecutive_count2.clone(),
        sign_consecutive_count4.clone(),
    ];
    try_descending_sort_by_consecutive_count(
        &mut signs,
        &[sign_consecutive_count4, sign_consecutive_count2],
    );
}

#[test]
fn sign_test_descending_sort_by_consecutive_count_0_1_2() {
    let c0 = Sign::new("Towson", false, None);
    let c1 = sign_with_count("Baltimore", false, 1);
    let c2 = sign_with_count("New York", false, 2);
    let expected = [c2.clone(), c1.clone(), c0.clone()];

    // Reverse order
    let mut signs = vec![c0.clone(), c1.clone(), c2.clone()];
    try_descending_sort_by_consecutive_count(&mut signs, &expected);

    // In order
    let mut signs = vec![c2.clone(), c1.clone(), c0.clone()];
    try_descending_sort_by_consecutive_count(&mut signs, &expected);

    // Mixed order
    let mut signs = vec![c0, c2, c1];
    try_descending_sort_by_consecutive_count(&mut signs, &expected);
}
