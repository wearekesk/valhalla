// Gridded data for 2D spatial lookups. Migrated from valhalla/midgard/gridded_data.h.
//
/// A 2D gridded data structure for fast spatial queries.
/// Used for elevation data, density maps, and similar 2D lookups.
use crate::constants::NODATA_VALUE;
use crate::geometry::pointll::GeoPoint;
use crate::tiling::TileCoord;

/// Maximum value sentinel for gridded data.
#[derive(Debug, Clone, PartialEq)]
pub struct GriddedData {
    max_value: f32,
    data: Vec<f32>,
    width: usize,
    height: usize,
    min_lon: f64,
    min_lat: f64,
    lon_step: f64,
    lat_step: f64,
}

impl GriddedData {
    /// Create a new gridded data structure.
    ///
    /// `width` and `height` define the grid dimensions.
    /// `min_lon`, `min_lat` define the bottom-left corner.
    /// `lon_step`, `lat_step` define the cell size in degrees.
    pub fn new(
        width: usize,
        height: usize,
        min_lon: f64,
        min_lat: f64,
        lon_step: f64,
        lat_step: f64,
    ) -> Self {
        let size = width * height;
        Self {
            max_value: NODATA_VALUE,
            data: vec![NODATA_VALUE; size],
            width,
            height,
            min_lon,
            min_lat,
            lon_step,
            lat_step,
        }
    }

    /// Set a value at grid index, only if it's less than the current value.
    pub fn set_if_less_than(&mut self, index: usize, value: f32) {
        if index < self.data.len() {
            let current = self.data[index];
            if value < current {
                self.data[index] = value;
            }
        }
    }

    /// Get the value at grid index.
    pub fn data_at(&self, index: usize) -> f32 {
        if index < self.data.len() {
            self.data[index]
        } else {
            NODATA_VALUE
        }
    }

    /// Get the maximum value stored.
    pub fn max_value(&self) -> f32 {
        self.max_value
    }

    /// Get the grid width.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Get the grid height.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Get the minimum longitude.
    pub fn min_lon(&self) -> f64 {
        self.min_lon
    }

    /// Get the minimum latitude.
    pub fn min_lat(&self) -> f64 {
        self.min_lat
    }

    /// Get the longitude step size.
    pub fn lon_step(&self) -> f64 {
        self.lon_step
    }

    /// Get the latitude step size.
    pub fn lat_step(&self) -> f64 {
        self.lat_step
    }

    /// Get the grid index for a geographic point.
    pub fn index_for_point(&self, point: &GeoPoint) -> Option<usize> {
        let col = ((point.lng() - self.min_lon) / self.lon_step) as isize;
        let row = ((point.lat() - self.min_lat) / self.lat_step) as isize;

        if col >= 0 && col < self.width as isize && row >= 0 && row < self.height as isize {
            Some((row * self.width as isize + col) as usize)
        } else {
            None
        }
    }

    /// Set a value at a geographic point.
    pub fn set_at_point(&mut self, point: &GeoPoint, value: f32) -> bool {
        if let Some(index) = self.index_for_point(point) {
            self.data[index] = value;
            if value > self.max_value {
                self.max_value = value;
            }
            true
        } else {
            false
        }
    }

    /// Get the extent of each tile in the grid.
    pub fn min_extent(&self) -> [i32; 4] {
        [
            self.min_lon as i32,
            self.min_lat as i32,
            (self.min_lon + self.width as f64 * self.lon_step) as i32,
            (self.min_lat + self.height as f64 * self.lat_step) as i32,
        ]
    }

    /// Get a mutable reference to the data.
    pub fn data_mut(&mut self) -> &mut Vec<f32> {
        &mut self.data
    }

    /// Get a reference to the data.
    pub fn data(&self) -> &[f32] {
        &self.data
    }
}

impl Default for GriddedData {
    fn default() -> Self {
        Self::new(0, 0, 0.0, 0.0, 0.0, 0.0)
    }
}
