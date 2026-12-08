//! Port of `test/idtable.cc`.
#![allow(clippy::unreadable_literal)]

use std::collections::HashSet;

use mjolnir::idtable::UnorderedIdTable;

const K_TABLE_SIZE: u64 = 40000;

#[test]
fn unordered_id_table_set_get() {
    let mut t = UnorderedIdTable::new(K_TABLE_SIZE);

    // set them all and check them all
    for i in 0..K_TABLE_SIZE {
        assert!(!t.get(i));
        t.set(i);
        assert!(t.get(i));
    }

    for i in 0..K_TABLE_SIZE {
        assert!(t.get(i));
    }
}

#[test]
fn unordered_id_table_random() {
    // randomly set and then go get some (a fixed-seed LCG stands in for rand())
    let mut seed: u64 = 1;
    let mut rand = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        seed >> 33
    };
    let mut t = UnorderedIdTable::new(K_TABLE_SIZE);
    let mut ids = HashSet::new();
    for _ in 0..K_TABLE_SIZE {
        let r = rand() % K_TABLE_SIZE;
        if rand() % 2 != 0 {
            ids.insert(r);
            t.set(r);
        }
    }

    for i in 0..K_TABLE_SIZE {
        assert_eq!(ids.contains(&i), t.get(i));
    }
}

#[test]
fn unordered_id_table_serialize_deserialize() {
    let node_count: u64 = 1000;

    let mut a = UnorderedIdTable::new(node_count);
    for i in 0..node_count {
        a.set(i * 2);
        // C++ computes `i * 2 - 1` in uint64_t, so i == 0 asks for u64::MAX
        assert!(!a.get((i * 2).wrapping_sub(1)));
        assert!(a.get(i * 2));
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("foo.bar");
    let file = file.to_str().unwrap();
    assert!(a.serialize(file));
    let mut b = UnorderedIdTable::new(node_count);
    assert!(b.deserialize(file));
    assert_eq!(a, b);
}
