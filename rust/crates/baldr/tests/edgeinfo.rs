// casts mirror the C++ integer conversions of the binary format
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use baldr::edge_info::{
    EdgeInfo, EdgeInfoInner, K_ELEVATION_BIN_SIZE, K_LINGUISTIC_HEADER_SIZE, K_MAX_ELEVATION,
    K_MAX_ENCODED_SHAPE_SIZE, K_MAX_NAMES_PER_EDGE, K_MAX_STORED_ELEVATION, K_MIN_ELEVATION,
    LinguisticTextHeader, NameInfo, tagged_value_size,
};
use baldr::{ConditionalSpeedLimit, TaggedValue};
use midgard::PointLL;
use midgard::encoded::ENCODE_PRECISION;
use midgard::encoded::{encode7, encode7int};

/// Test-side port of the parts of `mjolnir::EdgeInfoBuilder` the test uses.
#[derive(Default)]
struct EdgeInfoBuilder {
    ei: EdgeInfoInner,
    extended_wayid2: u8,
    extended_wayid3: u8,
    name_info_list: Vec<NameInfo>,
    encoded_shape: Vec<u8>,
    encoded_elevation: Vec<i8>,
}

impl EdgeInfoBuilder {
    fn set_wayid(&mut self, wayid: u64) {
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

    fn set_mean_elevation(&mut self, mean_elev: f32) {
        if mean_elev <= K_MIN_ELEVATION {
            self.ei.set_mean_elevation(0);
        } else {
            let elev = ((mean_elev - K_MIN_ELEVATION) / K_ELEVATION_BIN_SIZE).round() as u32;
            self.ei.set_mean_elevation(elev.min(K_MAX_STORED_ELEVATION));
        }
    }

    fn mean_elevation(&self) -> f32 {
        K_MIN_ELEVATION + (self.ei.mean_elevation() as f32 * K_ELEVATION_BIN_SIZE)
    }

    fn set_name_info_list(&mut self, list: Vec<NameInfo>) {
        if list.len() <= K_MAX_NAMES_PER_EDGE {
            self.name_info_list = list;
        }
    }

    fn set_shape(&mut self, shape: &[PointLL]) {
        self.encoded_shape = encode7(shape, ENCODE_PRECISION);
    }

    fn base_size_of(&self) -> usize {
        12 + self.name_info_list.len() * 4
            + self.encoded_shape.len()
            + self.ei.extended_wayid_size() as usize
            + self.encoded_elevation.len()
    }

    /// `operator<<`.
    fn serialize(&self) -> Vec<u8> {
        let mut ei = self.ei;
        let name_count = self.name_info_list.len().min(K_MAX_NAMES_PER_EDGE);
        ei.set_name_count(name_count as u32);
        ei.set_encoded_shape_size(self.encoded_shape.len().min(K_MAX_ENCODED_SHAPE_SIZE) as u32);
        ei.set_has_elevation(!self.encoded_elevation.is_empty());
        let mut out = bytemuck::bytes_of(&ei).to_vec();
        for n in &self.name_info_list[..name_count] {
            out.extend_from_slice(bytemuck::bytes_of(n));
        }
        out.extend_from_slice(&self.encoded_shape);
        if ei.extended_wayid_size() > 0 {
            out.push(self.extended_wayid2);
        }
        if ei.extended_wayid_size() > 1 {
            out.push(self.extended_wayid3);
        }
        out.extend(self.encoded_elevation.iter().map(|&b| b as u8));
        let padding = (4 - self.base_size_of() % 4) % 4;
        out.extend(std::iter::repeat_n(0u8, padding));
        out
    }
}

#[test]
fn edge_info_builder_test_write_read() {
    let mut eib = EdgeInfoBuilder::default();

    eib.set_mean_elevation(K_MIN_ELEVATION - 100.0);
    assert_eq!(eib.mean_elevation(), K_MIN_ELEVATION);
    eib.set_mean_elevation(K_MAX_ELEVATION + 100.0);
    assert_eq!(eib.mean_elevation(), K_MAX_ELEVATION);
    eib.set_mean_elevation(0.0);
    assert!(eib.mean_elevation().abs() <= K_ELEVATION_BIN_SIZE);
    eib.set_mean_elevation(100.0);
    assert!((eib.mean_elevation() - 100.0).abs() <= K_ELEVATION_BIN_SIZE);

    eib.set_wayid(6_472_927_700_900_931_484);

    let name_info_list = vec![
        NameInfo::new(963, 0, false, false),
        NameInfo::new(957, 0, false, false),
        NameInfo::new(862, 0, false, false),
    ];
    eib.set_name_info_list(name_info_list.clone());

    let shape = vec![
        PointLL::new(-76.3002, 40.0433),
        PointLL::new(-76.3036, 40.043),
    ];
    eib.set_shape(&shape);

    let memblock = eib.serialize();
    assert_eq!(memblock.len() % 4, 0);
    let ei = EdgeInfo::new(&memblock, &[]).unwrap();

    assert_eq!(ei.wayid(), 6_472_927_700_900_931_484);
    assert_eq!(name_info_list.len(), ei.name_count() as usize);
    let decoded = ei.shape().unwrap();
    assert_eq!(shape.len(), decoded.len());
    for i in 0..ei.name_count() as u8 {
        assert_eq!(
            name_info_list[usize::from(i)].name_offset(),
            ei.get_name_info(i).unwrap().name_offset()
        );
    }
    for (a, b) in shape.iter().zip(&decoded) {
        assert!(
            (a.lng() - b.lng()).abs() < 2e-5 && (a.lat() - b.lat()).abs() < 2e-5,
            "{a:?} vs {b:?}"
        );
    }
    assert!(ei.get_name_info(3).is_err());
}

fn tagged(tag: TaggedValue, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag.0];
    v.extend_from_slice(body);
    v.push(0);
    v
}

#[test]
fn edge_info_tagged_value_size_layer() {
    let v = tagged(TaggedValue::Layer, &[(-3i8) as u8]);
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 3);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_tunnel() {
    let name = "Fort McHenry Tunnel";
    let v = tagged(TaggedValue::Tunnel, name.as_bytes());
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + name.len() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_bridge() {
    let name = "Golden Gate Bridge";
    let v = tagged(TaggedValue::Bridge, name.as_bytes());
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + name.len() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_level() {
    let v = tagged(TaggedValue::Level, b"2");
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + 1 + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_level_ref() {
    let s = "Ground Floor";
    let v = tagged(TaggedValue::LevelRef, s.as_bytes());
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + s.len() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_bss_info() {
    let s = "station_123";
    let v = tagged(TaggedValue::BssInfo, s.as_bytes());
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + s.len() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_osm_node_ids() {
    let node_ids: Vec<u64> = vec![987_653, 987_654, 987_655, 987_656];
    let encoded_ids = encode7int(&node_ids);
    let mut body = encode7int(&[encoded_ids.len() as i32]);
    body.extend_from_slice(&encoded_ids);
    let v = tagged(TaggedValue::OSMNodeIds, &body);
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, v.len());
    assert!(size > 1);
}

#[test]
fn edge_info_tagged_value_size_levels() {
    let levels_data: Vec<u8> = [
        encode7int(&[5i32]),
        encode7int(&[10i32]),
        encode7int(&[100i32]),
    ]
    .concat();
    let mut body = encode7int(&[levels_data.len() as i32]);
    body.extend_from_slice(&levels_data);
    let v = tagged(TaggedValue::Levels, &body);
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, v.len());
    assert!(size > 1);
}

#[test]
fn edge_info_tagged_value_size_conditional_speed_limits() {
    let v = tagged(
        TaggedValue::ConditionalSpeedLimits,
        &[0u8; std::mem::size_of::<ConditionalSpeedLimit>()],
    );
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + std::mem::size_of::<ConditionalSpeedLimit>() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_linguistic() {
    let mut header = LinguisticTextHeader::default();
    header.set_language(1);
    header.set_length(5);
    header.set_phonetic_alphabet(1);
    header.set_name_index(0);
    let mut body = header.stored_bytes()[..K_LINGUISTIC_HEADER_SIZE].to_vec();
    body.extend_from_slice(b"hello");
    let v = tagged(TaggedValue::Linguistic, &body);
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, v.len());
    assert!(size > 1);
}

#[test]
fn edge_info_tagged_value_size_empty_string() {
    let v = tagged(TaggedValue::Tunnel, &[]);
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 2);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_multiple_layer_values() {
    for layer in -5i8..=5 {
        if layer == 0 {
            continue;
        }
        let v = tagged(TaggedValue::Layer, &[layer as u8]);
        let size = tagged_value_size(&v).unwrap();
        assert_eq!(size, 3, "layer {layer}");
        assert_eq!(size, v.len());
    }
}

#[test]
fn edge_info_tagged_value_size_long_strings() {
    let name = "x".repeat(100);
    let v = tagged(TaggedValue::Tunnel, name.as_bytes());
    let size = tagged_value_size(&v).unwrap();
    assert_eq!(size, 1 + name.len() + 1);
    assert_eq!(size, v.len());
}

#[test]
fn edge_info_tagged_value_size_unknown_tag() {
    assert!(tagged_value_size(&[200, 0]).is_err());
}
