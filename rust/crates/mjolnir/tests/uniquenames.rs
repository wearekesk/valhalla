//! Port of `test/uniquenames.cc`.

use mjolnir::uniquenames::UniqueNames;

#[test]
fn unique_names_size() {
    let mut names = UniqueNames::new();
    names.index("Main Street");
    names.index("I-95");
    names.index("MD-32");
    names.index("I-95 S");
    assert_eq!(names.size(), 4);

    // Add a duplicate name and a unique name. Make sure Size reflects only one name added
    names.index("MD-32");
    names.index("First Avenue");
    assert_eq!(names.size(), 5);
}

#[test]
fn unique_names_test_add_and_index() {
    let mut names = UniqueNames::new();
    let index1 = names.index("I-95");
    let index2 = names.index("I-95 S");
    let index3 = names.index("I-95 N");
    let index4 = names.index("Interstate 95");
    let index5 = names.index("I-95");
    let index6 = names.index("I-95 N");

    assert_eq!(
        index3, index6,
        "UniqueNames: indexes for common name are not equal"
    );
    assert_eq!(
        index1, index5,
        "UniqueNames: indexes for common name are not equal"
    );

    // Test getting the name given the index
    assert_eq!(names.name(index1), "I-95");
    assert_eq!(names.name(index2), "I-95 S");
    assert_eq!(names.name(index3), "I-95 N");
    assert_eq!(names.name(index4), "Interstate 95");
    assert_eq!(names.name(index5), "I-95");
    assert_eq!(names.name(index6), "I-95 N");
}

#[test]
fn raw_bytes_and_defaults() {
    let mut names = UniqueNames::new();
    assert_eq!(names.name(0), "");
    assert_eq!(names.name(99), "");
    let bin = [0xffu8, 0x00, 0x80];
    let i = names.index_bytes(&bin);
    assert_eq!(names.name_bytes(i), &bin);
    assert_eq!(names.index_bytes(&bin), i);
}
