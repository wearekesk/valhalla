//! Port of `valhalla/mjolnir/edgeinfobuilder.h` / `src/mjolnir/edgeinfobuilder.cc`.

use baldr::edge_info::{
    EdgeInfoInner, K_ELEVATION_BIN_SIZE, K_MAX_ENCODED_SHAPE_SIZE, K_MAX_NAMES_PER_EDGE,
    K_MAX_STORED_ELEVATION, K_MIN_ELEVATION, NameInfo,
};
use baldr::graphconstants::{K_MAX_ASSUMED_SPEED, K_UNLIMITED_SPEED_LIMIT};
use midgard::PointLL;

use crate::util::{BuildStats, Counter};

/// Builds an edge info record: shared attributes, name offsets, shape and elevation.
#[derive(Debug, Clone, Default)]
pub struct EdgeInfoBuilder {
    ei: EdgeInfoInner,
    extended_wayid2: u8,
    extended_wayid3: u8,
    name_info_list: Vec<NameInfo>,
    encoded_shape: Vec<u8>,
    encoded_elevation: Vec<i8>,
}

impl EdgeInfoBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_wayid(&mut self, wayid: u64) {
        self.ei.set_wayid((wayid & 0xFFFF_FFFF) as u32);
        self.ei.set_extended_wayid0(((wayid >> 32) & 0xFF) as u8);
        self.ei.set_extended_wayid1(((wayid >> 40) & 0xFF) as u8);
        self.extended_wayid2 = ((wayid >> 48) & 0xFF) as u8;
        self.extended_wayid3 = ((wayid >> 56) & 0xFF) as u8;
        let size = if self.extended_wayid3 > 0 {
            2
        } else {
            u32::from(self.extended_wayid2 > 0)
        };
        self.ei.set_extended_wayid_size(size);
    }

    pub fn mean_elevation(&self) -> f32 {
        K_MIN_ELEVATION + (self.ei.mean_elevation() as f32 * K_ELEVATION_BIN_SIZE)
    }

    pub fn set_mean_elevation(&mut self, mean_elev: f32) {
        if mean_elev <= K_MIN_ELEVATION {
            self.ei.set_mean_elevation(0);
        } else {
            let elev = ((mean_elev - K_MIN_ELEVATION) / K_ELEVATION_BIN_SIZE).round() as u32;
            self.ei.set_mean_elevation(elev.min(K_MAX_STORED_ELEVATION));
        }
    }

    pub fn set_speed_limit(&mut self, speed_limit: u32) {
        let v = if speed_limit == u32::from(K_UNLIMITED_SPEED_LIMIT) {
            u32::from(K_UNLIMITED_SPEED_LIMIT)
        } else if speed_limit > u32::from(K_MAX_ASSUMED_SPEED) {
            u32::from(K_MAX_ASSUMED_SPEED)
        } else {
            speed_limit
        };
        self.ei.set_speed_limit(v);
    }

    pub fn set_has_elevation(&mut self, elevation: bool) {
        self.ei.set_has_elevation(elevation);
    }

    pub fn bike_network(&self) -> u32 {
        self.ei.bike_network()
    }

    pub fn set_bike_network(&mut self, bike_network: u32) {
        self.ei.set_bike_network(bike_network);
    }

    pub fn set_name_info_list(&mut self, name_info_list: Vec<NameInfo>) {
        if name_info_list.len() > K_MAX_NAMES_PER_EDGE {
            BuildStats::get().increment(Counter::ExceededMaxNames);
        } else {
            self.name_info_list = name_info_list;
        }
    }

    pub fn add_name_info(&mut self, info: NameInfo) {
        if self.name_info_list.len() == K_MAX_NAMES_PER_EDGE {
            BuildStats::get().increment(Counter::ExceededMaxNames);
        } else {
            self.name_info_list.push(info);
        }
    }

    pub fn name_info_list(&self) -> &[NameInfo] {
        &self.name_info_list
    }

    /// Encodes the shape with 7-bit varints at 6 digits of precision.
    pub fn set_shape(&mut self, shape: &[PointLL]) {
        self.encoded_shape = midgard::encoded::encode7_default(shape);
    }

    /// Appends the already encoded shape bytes.
    pub fn set_encoded_shape(&mut self, encoded_shape: &[u8]) {
        self.encoded_shape.extend_from_slice(encoded_shape);
    }

    pub fn encoded_shape(&self) -> &[u8] {
        &self.encoded_shape
    }

    pub fn set_encoded_elevation(&mut self, encoded_elevation: Vec<i8>) {
        if !encoded_elevation.is_empty() {
            self.encoded_elevation = encoded_elevation;
        }
    }

    pub fn encoded_elevation(&self) -> &[i8] {
        &self.encoded_elevation
    }

    pub fn has_name_info(&self, offset: u32) -> bool {
        self.name_info_list
            .iter()
            .any(|n| n.name_offset() == offset)
    }

    /// Size without the trailing 4-byte padding.
    pub fn base_size_of(&self) -> usize {
        std::mem::size_of::<EdgeInfoInner>()
            + self.name_info_list.len() * std::mem::size_of::<NameInfo>()
            + self.encoded_shape.len()
            + self.ei.extended_wayid_size() as usize
            + self.encoded_elevation.len()
    }

    /// Serialized size, padded to 4 bytes.
    pub fn size_of(&self) -> usize {
        let size = self.base_size_of();
        size.div_ceil(4) * 4
    }

    /// `operator<<`: appends the serialized record to `out`.
    pub fn write_to(&self, out: &mut Vec<u8>) {
        let mut ei = self.ei;
        let name_count = self.name_info_list.len().min(K_MAX_NAMES_PER_EDGE);
        ei.set_name_count(name_count as u32);
        if self.encoded_shape.len() > K_MAX_ENCODED_SHAPE_SIZE {
            BuildStats::get().increment(Counter::ExceededMaxShapeSize);
            ei.set_encoded_shape_size(K_MAX_ENCODED_SHAPE_SIZE as u32);
        } else {
            ei.set_encoded_shape_size(self.encoded_shape.len() as u32);
        }
        ei.set_has_elevation(!self.encoded_elevation.is_empty());

        out.extend_from_slice(bytemuck::bytes_of(&ei));
        out.extend_from_slice(bytemuck::cast_slice(&self.name_info_list[..name_count]));
        out.extend_from_slice(&self.encoded_shape);
        if ei.extended_wayid_size() > 0 {
            out.push(self.extended_wayid2);
        }
        if ei.extended_wayid_size() > 1 {
            out.push(self.extended_wayid3);
        }
        out.extend_from_slice(bytemuck::cast_slice(&self.encoded_elevation));
        let rem = self.base_size_of() % 4;
        if rem > 0 {
            out.extend(std::iter::repeat_n(0u8, 4 - rem));
        }
    }
}
