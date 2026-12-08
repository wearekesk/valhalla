//! Port of `test/filesystem_utils.cc`.

use std::collections::{HashMap, LinkedList};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use midgard::filesystem_utils::{self as vfs, HasData};

#[test]
fn filesystem_concurrent_folder_create_delete() {
    let tmp = std::env::temp_dir().join(format!("valhalla_fs_test_{}", std::process::id()));
    let nested_subdir: PathBuf = tmp.join("test/k/l/m/n/o/p/q/r/s/t");
    let base_subdir: PathBuf = tmp.join("test/k");

    if base_subdir.is_dir() {
        std::fs::remove_dir_all(&base_subdir).unwrap();
    }

    // Use half the available cores so we don't place too much extra pressure
    // on the CI test runs which are already run in parallel.
    let num_threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get) / 2;

    // There's no point in running this test if it will be single threaded.
    if num_threads < 2 {
        return;
    }

    let num_iters = 50;
    for _ in 0..num_iters {
        // all threads queue up at the barrier and race to create the folder
        let start_race = Arc::new(Barrier::new(num_threads));
        let threads: Vec<_> = (0..num_threads)
            .map(|_| {
                let start_race = Arc::clone(&start_race);
                let nested_subdir = nested_subdir.clone();
                std::thread::spawn(move || {
                    start_race.wait();
                    std::fs::create_dir_all(&nested_subdir).unwrap_or_else(|e| {
                        panic!("Had trouble creating path {nested_subdir:?}: {e}")
                    });
                    assert!(nested_subdir.exists());
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert!(nested_subdir.exists());
    }

    std::fs::remove_dir_all(&tmp).unwrap();
}

/// `has_data<T>`: whether `T` implements [`HasData`], resolved by autoref specialization.
macro_rules! has_data {
    ($t:ty) => {{
        struct Probe<T>(std::marker::PhantomData<T>);
        #[allow(dead_code)]
        trait Yes {
            fn has_data(&self) -> bool {
                true
            }
        }
        impl<T: HasData> Yes for Probe<T> {}
        #[allow(dead_code)]
        trait No {
            fn has_data(&self) -> bool {
                false
            }
        }
        impl<T> No for &Probe<T> {}
        (&Probe::<$t>(std::marker::PhantomData)).has_data()
    }};
}

#[test]
fn filesystem_has_data_member_type() {
    assert!(has_data!([i32; 3]));
    assert!(has_data!(Vec<i32>));
    assert!(has_data!(String));
    assert!(!has_data!(HashMap<i32, i32>));
    assert!(!has_data!(i32));
    assert!(!has_data!(LinkedList<i32>));
}

#[test]
fn filesystem_save_file_valid_input() {
    let base = std::env::temp_dir().join(format!("save_file_input_{}", std::process::id()));
    let tests = [
        base.join("utrecht_tiles")
            .join("0")
            .join("003")
            .join("196.gp"),
        base.join("utrecht_tiles")
            .join("1")
            .join("051")
            .join("305.gph"),
        base.join("utrecht_tiles")
            .join("2")
            .join("000")
            .join("818")
            .join("660.gph"),
    ];

    for test in &tests {
        assert!(vfs::save(test, &String::new()));
    }

    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn filesystem_save_file_invalid_input() {
    let tests = ["", "/etc/", "/tmp/", "/var/"];

    for test in tests {
        assert!(!vfs::save(Path::new(test), &String::new()), "FAILED {test}");
    }
}
