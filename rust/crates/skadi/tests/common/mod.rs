//! Fixture generation shared by the skadi tests (C++ `test_directories` target + `create_tile`).
#![allow(dead_code)]

pub mod pixels;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;

use skadi::HGT_PIXELS;

/// The N40W077 sample tile: zeros except the recorded real-world pixels, stored exactly as
/// the C++ test writes its native (little-endian) `int16_t` buffer.
pub fn tile_bytes() -> Vec<u8> {
    let mut tile = vec![0i16; HGT_PIXELS];
    for &(i, v) in pixels::PIXELS {
        tile[i] = v;
    }
    tile.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn write_raw(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

pub fn write_gz(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(bytes).unwrap();
    fs::write(path, enc.finish().unwrap()).unwrap();
}

pub fn write_lz4(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut enc = lz4_flex::frame::FrameEncoder::new(Vec::new());
    enc.write_all(bytes).unwrap();
    fs::write(path, enc.finish().unwrap()).unwrap();
}

/// `sample/N40/N40W077.hgt`, `samplegz/N40/N40W077.hgt.gz`, `samplelz4/N40/N40W077.hgt.lz4`
/// plus the empty `sample/N00` directory, created once per test binary.
pub fn data_dir() -> &'static Path {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        create_tiles(dir.path());
        dir
    })
    .path()
}

pub fn create_tiles(root: &Path) {
    let tile = tile_bytes();
    fs::create_dir_all(root.join("sample/N00")).unwrap();
    write_raw(&root.join("sample/N40/N40W077.hgt"), &tile);
    write_gz(&root.join("samplegz/N40/N40W077.hgt.gz"), &tile);
    write_lz4(&root.join("samplelz4/N40/N40W077.hgt.lz4"), &tile);
}

pub fn path_str(path: &Path) -> &str {
    path.to_str().unwrap()
}
