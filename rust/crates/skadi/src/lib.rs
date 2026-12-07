//! Elevation (DEM) sampling from SRTM-style 1x1 degree `.hgt` tiles (raw, `.gz`, `.lz4`).
//!
//! Port of `valhalla/skadi`. [`Sample`] interpolates bilinearly within tiles provided by an
//! [`HgtSource`]; [`DirHgtSource`] reads them from a local directory tree.

mod sample;
mod source;
mod util;

pub use sample::{
    Coord, HGT_BYTES, HGT_DIM, HGT_PIXELS, NO_DATA_VALUE, Sample, TILE_COUNT, get_hgt_file_name,
    get_no_data_value, get_tile_index, parse_hgt_name,
};
pub use source::{DirHgtSource, HgtBlob, HgtFormat, HgtSource};
pub use util::{energy_weighting, weighted_grade, weighted_grade_with};
