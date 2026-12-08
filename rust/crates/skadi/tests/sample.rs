//! Port of `test/sample.cc`.
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::identity_op
)]

mod common;

use std::fs;
use std::path::Path;

use common::{create_tiles, data_dir, path_str, tile_bytes, write_raw};
use skadi::{Sample, get_hgt_file_name, get_no_data_value};

#[test]
fn sample_no_data() {
    // check the no data value
    let s = Sample::new("test/data/this_is_not_a_directory");
    assert_eq!(
        get_no_data_value(),
        -32768.0,
        "No data value should be -32768"
    );

    assert_eq!(
        s.get(&(0.0, 0.0)),
        get_no_data_value(),
        "Asked for point with no data should be no data value"
    );

    assert_eq!(
        s.get(&(200.0, 200.0)),
        get_no_data_value(),
        "Asked for point outside of valid range"
    );
}

#[test]
fn sample_create_tile() {
    let dir = tempfile::tempdir().unwrap();
    create_tiles(dir.path());
    let raw = fs::read(dir.path().join("sample/N40/N40W077.hgt")).unwrap();
    assert_eq!(raw.len(), skadi::HGT_BYTES);
    assert!(
        fs::metadata(dir.path().join("samplegz/N40/N40W077.hgt.gz"))
            .unwrap()
            .len()
            > 0,
        "Can't write gzipped elevation tile"
    );
    assert!(
        fs::metadata(dir.path().join("samplelz4/N40/N40W077.hgt.lz4"))
            .unwrap()
            .len()
            > 0,
        "Can't write lz4 elevation tile"
    );
}

fn assert_near(expected: f64, actual: f64, tolerance: f64, msg: &str) {
    assert!(
        (expected - actual).abs() <= tolerance,
        "{msg}: expected {expected} got {actual}"
    );
}

fn check_get(location: &Path) {
    // check a single point
    let s = Sample::new(path_str(location));
    assert_near(
        490.0,
        s.get(&(-76.503_915, 40.678_783)),
        1.0,
        "single point",
    );

    // check a point near the edge of a tile
    assert_near(134.0, s.get(&(-76.9, 40.0)), 1.0, "edge of a tile");

    // check a bunch
    let postings = std::collections::LinkedList::from([
        (-76.537_011, 40.723_872), // 300m
        (-76.537_011, 40.726_872), // 350m
        (-76.537_011, 40.729_872), // 450m
        (-76.537_011, 40.732_872), // 325m
        (-76.537_011, 40.735_872), // 250m
    ]);
    let mut riemann_sum = 0.0;
    let heights = s.get_all(&postings);
    for height in heights {
        assert_ne!(
            height,
            get_no_data_value(),
            "Should have heights for all of these points"
        );
        riemann_sum += height;
    }
    assert_near(
        riemann_sum,
        1675.0,
        100.0,
        "Area under discretized curve isn't right",
    );
}

#[test]
fn sample_get() {
    check_get(&data_dir().join("sample"));
}

#[test]
fn sample_getgz() {
    check_get(&data_dir().join("samplegz"));
}

#[test]
fn sample_getlz4() {
    check_get(&data_dir().join("samplelz4"));
}

/// C++ `testable_sample_t`: a sample with a synthetic tile registered as tile index 0.
fn testable_sample(dir: &str, blah: &Path) -> Sample {
    let s = Sample::new(dir);
    // first row is 1's second is 2's
    let mut bytes = Vec::with_capacity(skadi::HGT_BYTES);
    for i in 0..3601 * 2 {
        bytes.extend_from_slice(&((((i / 3601 + 1) & 0xFF) << 8) as i16).to_le_bytes());
    }
    let void = (((-32768i32 & 0xFF) << 8) | ((-32768i32 >> 8) & 0xFF)) as i16;
    for _ in 0..3601 * (3601 - 2) {
        bytes.extend_from_slice(&void.to_le_bytes());
    }
    write_raw(blah, &bytes);
    s.add_single_tile(path_str(blah));
    s
}

#[test]
fn sample_edges() {
    let dir = tempfile::tempdir().unwrap();
    let s = testable_sample("", &dir.path().join("blah.hgt"));

    // check 4 pixels
    let n = 0.5f32 / 3600.0;
    let v = s.get(&(-180.0f32 + n, -89.0f32 - n)) as f32;
    assert!((v - 1.5).abs() <= 0.1, "{v}");

    // check 2 pixels
    let v = s.get(&(-180.0f32 + n, -89.0f32 - n * 3.0)) as f32;
    assert!((v - 2.0).abs() <= 0.1, "{v}");

    // check 0 pixels
    let v = s.get(&(-180.0f32 + n, -89.0f32 - n * 5.0)) as f32;
    assert_eq!(f64::from(v), get_no_data_value(), "Wrong value at location");
}

#[test]
fn sample_lazy_load() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("sample");
    // make sure there is no data there
    write_raw(&root.join("N00/N00E000.hgt"), &[]);
    let s = Sample::new(path_str(&root));
    assert_eq!(
        s.get(&(0.503_915, 0.678_783)),
        get_no_data_value(),
        "Asked for point with no data should be no data value"
    );

    // put data there
    write_raw(&root.join("N00/N00E000.hgt"), &tile_bytes());

    // make sure there is now data there
    assert_near(
        490.0,
        s.get(&(1.0 - 0.503_915, 0.678_783)),
        1.0,
        "lazy loaded",
    );
}

#[test]
fn sample_hgt_file_name() {
    // a mix of coordinates in each hemisphere and indices above and below 32767
    let long_island_index = Sample::get_tile_index(&midgard::PointLL::new(-73.512_143, 40.646_556));
    assert_eq!(get_hgt_file_name(long_island_index), "/N40/N40W074.hgt");

    let equador_index = Sample::get_tile_index(&(-78.504_476, -0.212_297));
    assert_eq!(get_hgt_file_name(equador_index), "/S01/S01W079.hgt");

    let brisbane_index = Sample::get_tile_index(&(152.967_888, -27.533_658));
    assert_eq!(get_hgt_file_name(brisbane_index), "/S28/S28E152.hgt");

    let tokyo_index = Sample::get_tile_index(&midgard::Point2d::new(139.737_345, 35.628_096));
    assert_eq!(get_hgt_file_name(tokyo_index), "/N35/N35E139.hgt");

    let amsterdam_index = Sample::get_tile_index(&(4.898_484, 52.380_697));
    assert_eq!(get_hgt_file_name(amsterdam_index), "/N52/N52E004.hgt");
}

#[test]
fn sample_store() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("sample");
    // create tiles
    write_raw(&root.join("N00/N00E005.hgt"), &tile_bytes());

    {
        let s = testable_sample(path_str(&root), &dir.path().join("blah.hgt"));

        assert!(s.store("/N00/N00E005.hgt", &[]));
        assert!(s.store("/N00/N00E005.hgt.gz", &[]));

        // can be archived only with ".gz" format.
        assert!(!s.store("/N00/N00E005.hgt.tar", &[]));

        // empty file
        assert!(!s.store("/N00/N00E009.hgt", &[]));
    }
}
