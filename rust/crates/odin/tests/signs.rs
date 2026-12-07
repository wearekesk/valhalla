//! Port of `test/signs.cc`.
#![allow(non_snake_case)]

use odin::sign::Sign;
use odin::signs::Signs;

type SignItem = (&'static str, bool, u32);

fn populate_signs(sign_items: &[SignItem], sign_list: &mut Vec<Sign>) {
    for &(text, is_route_number, consecutive_count) in sign_items {
        sign_list.push(Sign::new(text, is_route_number, None));
        sign_list
            .last_mut()
            .unwrap()
            .set_consecutive_count(consecutive_count);
    }
}

fn get_exit_number_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_exit_number_list());
    signs
}

fn get_exit_branch_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_exit_branch_list());
    signs
}

fn get_exit_toward_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_exit_toward_list());
    signs
}

fn get_exit_name_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_exit_name_list());
    signs
}

fn get_guide_branch_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_guide_branch_list());
    signs
}

fn get_guide_toward_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_guide_toward_list());
    signs
}

fn get_guide_signs(branch_sign_items: &[SignItem], toward_sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(branch_sign_items, signs.mutable_guide_branch_list());
    populate_signs(toward_sign_items, signs.mutable_guide_toward_list());
    signs
}

fn get_junction_name_signs(sign_items: &[SignItem]) -> Signs {
    let mut signs = Signs::new();
    populate_signs(sign_items, signs.mutable_junction_name_list());
    signs
}

fn try_get_exit_number_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_exit_number_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_exit_branch_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_exit_branch_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_exit_toward_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_exit_toward_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_exit_name_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_exit_name_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_guide_branch_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_guide_branch_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_guide_toward_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_guide_toward_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_guide_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_guide_string(max_count, limit, "/", None, None),
        expected
    );
}

fn try_get_guide_signs(signs: &Signs, max_count: u32, limit: bool, sign_items: &[SignItem]) {
    let mut expected_signs = Vec::new();
    populate_signs(sign_items, &mut expected_signs);
    assert_eq!(signs.get_guide_signs(max_count, limit), expected_signs);
}

fn try_trim_signs(signs: &[Sign], sign_items: &[SignItem]) {
    let mut expected_signs = Vec::new();
    populate_signs(sign_items, &mut expected_signs);
    assert_eq!(signs, expected_signs.as_slice());
}

fn try_get_junction_name_string(signs: &Signs, max_count: u32, limit: bool, expected: &str) {
    assert_eq!(
        signs.get_junction_name_string(max_count, limit, "/", None, None),
        expected
    );
}

#[test]
fn signs_test_get_exit_toward_string_pa283_onto_pa743() {
    // Create toward sign
    // Specify input in descending consecutive count order
    let signs = get_exit_toward_signs(&[("Elizabethtown", false, 1), ("Hershey", false, 0)]);

    try_get_exit_toward_string(&signs, 4, false, "Elizabethtown/Hershey");
    try_get_exit_toward_string(&signs, 2, false, "Elizabethtown/Hershey");
    try_get_exit_toward_string(&signs, 1, false, "Elizabethtown");

    try_get_exit_toward_string(&signs, 2, true, "Elizabethtown");
    try_get_exit_toward_string(&signs, 1, true, "Elizabethtown");
}

#[test]
fn signs_test_get_exit_number_string_i81_s_onto_us322_w() {
    // Create number sign
    // Specify input in descending consecutive count order
    let signs = get_exit_number_signs(&[("67B", false, 1), ("67A", false, 0)]);

    try_get_exit_number_string(&signs, 4, false, "67B/67A");
    try_get_exit_number_string(&signs, 2, false, "67B/67A");
    try_get_exit_number_string(&signs, 1, false, "67B");

    try_get_exit_number_string(&signs, 4, true, "67B");
    try_get_exit_number_string(&signs, 2, true, "67B");
    try_get_exit_number_string(&signs, 1, true, "67B");
}

#[test]
fn signs_test_get_exit_branch_string_i81_s_onto_us322_w() {
    // Create branch sign
    // Specify input in descending consecutive count order
    let signs = get_exit_branch_signs(&[
        ("US 322 West", true, 2),
        ("US 22 West", true, 1),
        ("US 22 East", true, 0),
        ("PA 230 East", true, 0),
        ("Cameron Street", false, 0),
    ]);

    try_get_exit_branch_string(
        &signs,
        0,
        false,
        "US 322 West/US 22 West/US 22 East/PA 230 East/Cameron Street",
    );
    try_get_exit_branch_string(
        &signs,
        5,
        false,
        "US 322 West/US 22 West/US 22 East/PA 230 East/Cameron Street",
    );
    try_get_exit_branch_string(
        &signs,
        4,
        false,
        "US 322 West/US 22 West/US 22 East/PA 230 East",
    );
    try_get_exit_branch_string(&signs, 2, false, "US 322 West/US 22 West");
    try_get_exit_branch_string(&signs, 1, false, "US 322 West");

    try_get_exit_branch_string(&signs, 0, true, "US 322 West");
    try_get_exit_branch_string(&signs, 5, true, "US 322 West");
    try_get_exit_branch_string(&signs, 4, true, "US 322 West");
    try_get_exit_branch_string(&signs, 2, true, "US 322 West");
    try_get_exit_branch_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_exit_toward_string_i81_s_onto_us322_w() {
    // Create toward sign
    // Specify input in descending consecutive count order
    let signs = get_exit_toward_signs(&[
        ("Lewistown", false, 1),
        ("State College", false, 1),
        ("Harrisburg", false, 0),
    ]);

    try_get_exit_toward_string(&signs, 4, false, "Lewistown/State College/Harrisburg");
    try_get_exit_toward_string(&signs, 2, false, "Lewistown/State College");
    try_get_exit_toward_string(&signs, 1, false, "Lewistown");

    try_get_exit_toward_string(&signs, 4, true, "Lewistown/State College");
    try_get_exit_toward_string(&signs, 2, true, "Lewistown/State College");
    try_get_exit_toward_string(&signs, 1, true, "Lewistown");
}

#[test]
fn signs_test_get_exit_name_string() {
    // Create name sign
    // Specify input in descending consecutive count order
    let signs =
        get_exit_name_signs(&[("Gettysburg Pike", false, 1), ("Harrisburg Pike", false, 0)]);

    try_get_exit_name_string(&signs, 4, false, "Gettysburg Pike/Harrisburg Pike");
    try_get_exit_name_string(&signs, 2, false, "Gettysburg Pike/Harrisburg Pike");
    try_get_exit_name_string(&signs, 1, false, "Gettysburg Pike");

    try_get_exit_name_string(&signs, 4, true, "Gettysburg Pike");
    try_get_exit_name_string(&signs, 2, true, "Gettysburg Pike");
    try_get_exit_name_string(&signs, 1, true, "Gettysburg Pike");
}

#[test]
fn signs_test_get_guide_branch_string_linglestown_road_onto_us322_w() {
    // Create branch sign
    // Specify input in descending consecutive count order
    let signs = get_guide_branch_signs(&[("US 322 West", true, 1), ("US 22 West", true, 0)]);

    try_get_guide_branch_string(&signs, 0, false, "US 322 West/US 22 West");
    try_get_guide_branch_string(&signs, 4, false, "US 322 West/US 22 West");
    try_get_guide_branch_string(&signs, 2, false, "US 322 West/US 22 West");
    try_get_guide_branch_string(&signs, 1, false, "US 322 West");

    try_get_guide_branch_string(&signs, 0, true, "US 322 West");
    try_get_guide_branch_string(&signs, 4, true, "US 322 West");
    try_get_guide_branch_string(&signs, 2, true, "US 322 West");
    try_get_guide_branch_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_guide_toward_string_roundabout_toward_a1() {
    // Create toward sign
    // Specify input in descending consecutive count order
    let signs = get_guide_toward_signs(&[
        ("A 1", true, 1),
        ("Remscheid", false, 1),
        ("Wermelskirchen", false, 0),
    ]);

    try_get_guide_toward_string(&signs, 4, false, "A 1/Remscheid/Wermelskirchen");
    try_get_guide_toward_string(&signs, 2, false, "A 1/Remscheid");
    try_get_guide_toward_string(&signs, 1, false, "A 1");

    try_get_guide_toward_string(&signs, 4, true, "A 1/Remscheid");
    try_get_guide_toward_string(&signs, 2, true, "A 1/Remscheid");
    try_get_guide_toward_string(&signs, 1, true, "A 1");
}

#[test]
fn signs_test_get_guide_string_branch_only() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let signs = get_guide_signs(
        &[
            ("US 322 West", true, 1),
            ("US 22 West", true, 0),
            ("Freedom Highway", false, 0),
            ("Valhalla Highway", false, 0),
        ],
        &[],
    );

    try_get_guide_string(
        &signs,
        0,
        false,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway",
    );
    try_get_guide_string(
        &signs,
        4,
        false,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway",
    );
    try_get_guide_string(&signs, 3, false, "US 322 West/US 22 West/Freedom Highway");
    try_get_guide_string(&signs, 2, false, "US 322 West/US 22 West");
    try_get_guide_string(&signs, 1, false, "US 322 West");

    try_get_guide_string(&signs, 0, true, "US 322 West");
    try_get_guide_string(&signs, 4, true, "US 322 West");
    try_get_guide_string(&signs, 2, true, "US 322 West");
    try_get_guide_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_guide_string_toward_only() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let signs = get_guide_signs(
        &[],
        &[
            ("A 1", true, 1),
            ("Remscheid", false, 1),
            ("Wermelskirchen", false, 0),
            ("Hückeswagen", false, 0),
        ],
    );

    try_get_guide_string(&signs, 0, false, "A 1/Remscheid/Wermelskirchen/Hückeswagen");
    try_get_guide_string(&signs, 4, false, "A 1/Remscheid/Wermelskirchen/Hückeswagen");
    try_get_guide_string(&signs, 3, false, "A 1/Remscheid/Wermelskirchen");
    try_get_guide_string(&signs, 2, false, "A 1/Remscheid");
    try_get_guide_string(&signs, 1, false, "A 1");

    try_get_guide_string(&signs, 0, true, "A 1/Remscheid");
    try_get_guide_string(&signs, 4, true, "A 1/Remscheid");
    try_get_guide_string(&signs, 2, true, "A 1/Remscheid");
    try_get_guide_string(&signs, 1, true, "A 1");
}

#[test]
fn signs_test_get_guide_string_no_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let signs = get_guide_signs(
        &[
            ("US 322 West", true, 0),
            ("US 22 West", true, 0),
            ("Freedom Highway", false, 0),
            ("Valhalla Highway", false, 0),
        ],
        &[
            ("A 1", true, 0),
            ("Remscheid", false, 0),
            ("Wermelskirchen", false, 0),
            ("Hückeswagen", false, 0),
        ],
    );

    try_get_guide_string(
        &signs,
        0,
        false,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway/A 1/Remscheid/Wermelskirchen/Hückeswagen",
    );
    try_get_guide_string(&signs, 4, false, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 3, false, "US 322 West/US 22 West/A 1");
    try_get_guide_string(&signs, 2, false, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, false, "US 322 West");

    try_get_guide_string(
        &signs,
        0,
        true,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway/A 1/Remscheid/Wermelskirchen/Hückeswagen",
    );
    try_get_guide_string(&signs, 4, true, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 3, true, "US 322 West/US 22 West/A 1");
    try_get_guide_string(&signs, 2, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_guide_string_single_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let signs = get_guide_signs(
        &[
            ("US 322 West", true, 1),
            ("US 22 West", true, 0),
            ("Freedom Highway", false, 0),
            ("Valhalla Highway", false, 0),
        ],
        &[
            ("A 1", true, 1),
            ("Remscheid", false, 0),
            ("Wermelskirchen", false, 0),
            ("Hückeswagen", false, 0),
        ],
    );

    try_get_guide_string(
        &signs,
        0,
        false,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway/A 1/Remscheid/Wermelskirchen/Hückeswagen",
    );
    try_get_guide_string(&signs, 4, false, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 3, false, "US 322 West/US 22 West/A 1");
    try_get_guide_string(&signs, 2, false, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, false, "US 322 West");

    try_get_guide_string(&signs, 0, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 4, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 3, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 2, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_guide_string_multiple_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let signs = get_guide_signs(
        &[
            ("US 322 West", true, 2),
            ("US 22 West", true, 2),
            ("Freedom Highway", false, 1),
            ("Valhalla Highway", false, 0),
        ],
        &[
            ("A 1", true, 2),
            ("Remscheid", false, 2),
            ("Wermelskirchen", false, 1),
            ("Hückeswagen", false, 0),
        ],
    );

    try_get_guide_string(
        &signs,
        0,
        false,
        "US 322 West/US 22 West/Freedom Highway/Valhalla Highway/A 1/Remscheid/Wermelskirchen/Hückeswagen",
    );
    try_get_guide_string(&signs, 4, false, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 3, false, "US 322 West/US 22 West/A 1");
    try_get_guide_string(&signs, 2, false, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, false, "US 322 West");

    try_get_guide_string(&signs, 0, true, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 4, true, "US 322 West/US 22 West/A 1/Remscheid");
    try_get_guide_string(&signs, 3, true, "US 322 West/US 22 West/A 1");
    try_get_guide_string(&signs, 2, true, "US 322 West/A 1");
    try_get_guide_string(&signs, 1, true, "US 322 West");
}

#[test]
fn signs_test_get_junction_name_string() {
    // Create named junction sign
    // Specify input in descending consecutive count order
    let signs = get_junction_name_signs(&[("万年橋東", false, 1), ("Mannenbashi East", false, 0)]);

    try_get_junction_name_string(&signs, 4, false, "万年橋東/Mannenbashi East");
    try_get_junction_name_string(&signs, 2, false, "万年橋東/Mannenbashi East");
    try_get_junction_name_string(&signs, 1, false, "万年橋東");

    try_get_junction_name_string(&signs, 4, true, "万年橋東");
    try_get_junction_name_string(&signs, 2, true, "万年橋東");
    try_get_junction_name_string(&signs, 1, true, "万年橋東");
}

#[test]
fn signs_test_get_guide_signs_branch_only() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let US_322_West = ("US 322 West", true, 1);
    let US_22_West = ("US 22 West", true, 0);
    let Freedom_Highway = ("Freedom Highway", false, 0);
    let Valhalla_Highway = ("Valhalla Highway", false, 0);

    let signs = get_guide_signs(
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
        &[],
    );

    try_get_guide_signs(
        &signs,
        0,
        false,
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    // Try with max_count > length of branch list
    try_get_guide_signs(
        &signs,
        10,
        false,
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    try_get_guide_signs(
        &signs,
        4,
        false,
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    try_get_guide_signs(
        &signs,
        3,
        false,
        &[US_322_West, US_22_West, Freedom_Highway],
    );
    try_get_guide_signs(&signs, 2, false, &[US_322_West, US_22_West]);
    try_get_guide_signs(&signs, 1, false, &[US_322_West]);

    try_get_guide_signs(&signs, 0, true, &[US_322_West]);
    try_get_guide_signs(&signs, 4, true, &[US_322_West]);
    try_get_guide_signs(&signs, 3, true, &[US_322_West]);
    try_get_guide_signs(&signs, 2, true, &[US_322_West]);
    try_get_guide_signs(&signs, 1, true, &[US_322_West]);
}

#[test]
fn signs_test_get_guide_signs_toward_only() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let A_1 = ("A 1", true, 1);
    let Remscheid = ("Remscheid", false, 1);
    let Wermelskirchen = ("Wermelskirchen", false, 0);
    let Huckeswagen = ("Hückeswagen", false, 0);

    let signs = get_guide_signs(&[], &[A_1, Remscheid, Wermelskirchen, Huckeswagen]);

    try_get_guide_signs(
        &signs,
        0,
        false,
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );
    // Try with max_count > length of toward list
    try_get_guide_signs(
        &signs,
        10,
        false,
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );
    try_get_guide_signs(
        &signs,
        4,
        false,
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );
    try_get_guide_signs(&signs, 3, false, &[A_1, Remscheid, Wermelskirchen]);
    try_get_guide_signs(&signs, 2, false, &[A_1, Remscheid]);
    try_get_guide_signs(&signs, 1, false, &[A_1]);

    try_get_guide_signs(&signs, 0, true, &[A_1, Remscheid]);
    try_get_guide_signs(&signs, 4, true, &[A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, true, &[A_1, Remscheid]);
    try_get_guide_signs(&signs, 2, true, &[A_1, Remscheid]);
    try_get_guide_signs(&signs, 1, true, &[A_1]);
}

#[test]
fn signs_test_get_guide_signs_no_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let US_322_West = ("US 322 West", true, 0);
    let US_22_West = ("US 22 West", true, 0);
    let Freedom_Highway = ("Freedom Highway", false, 0);
    let Valhalla_Highway = ("Valhalla Highway", false, 0);
    let A_1 = ("A 1", true, 0);
    let Remscheid = ("Remscheid", false, 0);
    let Wermelskirchen = ("Wermelskirchen", false, 0);
    let Huckeswagen = ("Hückeswagen", false, 0);

    let signs = get_guide_signs(
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );

    try_get_guide_signs(
        &signs,
        0,
        false,
        &[
            US_322_West,
            US_22_West,
            Freedom_Highway,
            Valhalla_Highway,
            A_1,
            Remscheid,
            Wermelskirchen,
            Huckeswagen,
        ],
    );
    try_get_guide_signs(&signs, 4, false, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, false, &[US_322_West, US_22_West, A_1]);
    try_get_guide_signs(&signs, 2, false, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, false, &[US_322_West]);

    try_get_guide_signs(
        &signs,
        0,
        true,
        &[
            US_322_West,
            US_22_West,
            Freedom_Highway,
            Valhalla_Highway,
            A_1,
            Remscheid,
            Wermelskirchen,
            Huckeswagen,
        ],
    );
    try_get_guide_signs(&signs, 4, true, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, true, &[US_322_West, US_22_West, A_1]);
    try_get_guide_signs(&signs, 2, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, true, &[US_322_West]);
}

#[test]
fn signs_test_get_guide_signs_single_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let US_322_West = ("US 322 West", true, 1);
    let US_22_West = ("US 22 West", true, 0);
    let Freedom_Highway = ("Freedom Highway", false, 0);
    let Valhalla_Highway = ("Valhalla Highway", false, 0);
    let A_1 = ("A 1", true, 1);
    let Remscheid = ("Remscheid", false, 0);
    let Wermelskirchen = ("Wermelskirchen", false, 0);
    let Huckeswagen = ("Hückeswagen", false, 0);

    let signs = get_guide_signs(
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );

    try_get_guide_signs(
        &signs,
        0,
        false,
        &[
            US_322_West,
            US_22_West,
            Freedom_Highway,
            Valhalla_Highway,
            A_1,
            Remscheid,
            Wermelskirchen,
            Huckeswagen,
        ],
    );
    try_get_guide_signs(&signs, 4, false, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, false, &[US_322_West, US_22_West, A_1]);
    try_get_guide_signs(&signs, 2, false, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, false, &[US_322_West]);

    try_get_guide_signs(&signs, 0, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 4, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 3, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 2, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, true, &[US_322_West]);
}

#[test]
fn signs_test_get_guide_signs_multiple_consecutive_count() {
    // Create guide sign
    // Specify input in descending consecutive count order
    let US_322_West = ("US 322 West", true, 2);
    let US_22_West = ("US 22 West", true, 2);
    let Freedom_Highway = ("Freedom Highway", false, 1);
    let Valhalla_Highway = ("Valhalla Highway", false, 0);
    let A_1 = ("A 1", true, 2);
    let Remscheid = ("Remscheid", false, 2);
    let Wermelskirchen = ("Wermelskirchen", false, 1);
    let Huckeswagen = ("Hückeswagen", false, 0);

    let signs = get_guide_signs(
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
        &[A_1, Remscheid, Wermelskirchen, Huckeswagen],
    );

    try_get_guide_signs(
        &signs,
        0,
        false,
        &[
            US_322_West,
            US_22_West,
            Freedom_Highway,
            Valhalla_Highway,
            A_1,
            Remscheid,
            Wermelskirchen,
            Huckeswagen,
        ],
    );
    try_get_guide_signs(&signs, 4, false, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, false, &[US_322_West, US_22_West, A_1]);
    try_get_guide_signs(&signs, 2, false, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, false, &[US_322_West]);

    try_get_guide_signs(&signs, 0, true, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 4, true, &[US_322_West, US_22_West, A_1, Remscheid]);
    try_get_guide_signs(&signs, 3, true, &[US_322_West, US_22_West, A_1]);
    try_get_guide_signs(&signs, 2, true, &[US_322_West, A_1]);
    try_get_guide_signs(&signs, 1, true, &[US_322_West]);
}

#[test]
fn signs_test_trim_signs() {
    let US_322_West = ("US 322 West", true, 2);
    let US_22_West = ("US 22 West", true, 2);
    let Freedom_Highway = ("Freedom Highway", false, 1);
    let Valhalla_Highway = ("Valhalla Highway", false, 0);

    let mut signs: Vec<Sign> = Vec::new();
    populate_signs(
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
        &mut signs,
    );

    // Test defaults (max_count = 0, limit_by_consecutive_count = false)
    try_trim_signs(
        &Signs::trim_signs(&signs, 0, false),
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    // max_count > input list size
    try_trim_signs(
        &Signs::trim_signs(&signs, 10, false),
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 0, false),
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 4, false),
        &[US_322_West, US_22_West, Freedom_Highway, Valhalla_Highway],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 3, false),
        &[US_322_West, US_22_West, Freedom_Highway],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 2, false),
        &[US_322_West, US_22_West],
    );
    try_trim_signs(&Signs::trim_signs(&signs, 1, false), &[US_322_West]);

    try_trim_signs(
        &Signs::trim_signs(&signs, 10, true),
        &[US_322_West, US_22_West],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 4, true),
        &[US_322_West, US_22_West],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 3, true),
        &[US_322_West, US_22_West],
    );
    try_trim_signs(
        &Signs::trim_signs(&signs, 2, true),
        &[US_322_West, US_22_West],
    );
    try_trim_signs(&Signs::trim_signs(&signs, 1, false), &[US_322_West]);
}
