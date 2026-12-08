//! Port of `test/refs.cc`.

use mjolnir::refs::get_ref;

#[test]
fn refs_basic() {
    assert_eq!(
        get_ref("US 21;US 321", "US 21|west;US 321|north"),
        "US 21 west;US 321 north"
    );
    assert_eq!(
        get_ref("I 94;US 21;US 321", "US 21|west;US 321|north"),
        "I 94;US 21 west;US 321 north"
    );
    assert_eq!(
        get_ref("I 26;US 21;US 321", "US 21;US 321"),
        "I 26;US 21;US 321"
    );
    assert_eq!(
        get_ref("US 21;I 95;US 321", "US 21|north;US 321|south"),
        "US 21 north;I 95;US 321 south"
    );
    assert_eq!(get_ref("US 21;I 95;US 321", ""), "US 21;I 95;US 321");
    assert_eq!(
        get_ref("US 21;I 95;US 321", "I 95|north"),
        "US 21;I 95 north;US 321"
    );
    assert_eq!(
        get_ref(
            "I 99;US 220;US 322",
            "US 322|west;I 99|south;US 220|south;ADHS O|south"
        ),
        "I 99 south;US 220 south;US 322 west"
    );
    assert_eq!(get_ref("", "I 95|north"), "");
}
