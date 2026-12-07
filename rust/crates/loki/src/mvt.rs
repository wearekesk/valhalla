//! A Mapbox Vector Tile writer laid out byte for byte like vtzero's `tile_builder`, used by
//! `/tile`, and decoding through the prost types of `proto/vector_tile.proto`.
//!
//! vtzero writes a layer as version (15), name (1) and extent (5), then its features (2), keys
//! (3) and values (4); a feature as type (3) and id (1) for the typed builders (id then type
//! when the geometry is copied), geometry (4) and tags (2). Layers without features are not
//! written. Values are deduplicated on their encoding, keys are not.

use std::collections::HashMap;

/// The prost types of `vector_tile.proto`, for decoding.
pub mod pb {
    include!(concat!(env!("OUT_DIR"), "/vector_tile.rs"));
}

pub use pb::tile::GeomType;

fn varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn key(out: &mut Vec<u8>, field: u32, wire: u32) {
    varint(out, u64::from((field << 3) | wire));
}

fn add_varint_field(out: &mut Vec<u8>, field: u32, v: u64) {
    key(out, field, 0);
    varint(out, v);
}

fn add_bytes_field(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    key(out, field, 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn add_packed_u32(out: &mut Vec<u8>, field: u32, values: &[u32]) {
    let mut packed = Vec::with_capacity(values.len() * 2);
    for &v in values {
        varint(&mut packed, u64::from(v));
    }
    add_bytes_field(out, field, &packed);
}

fn zigzag32(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// `vtzero::encoded_property_value`: the C++ overload picked by the argument type decides the
/// variant (unsigned ints `uint`, signed and promoted small ints `int`).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Float(f32),
    Double(f64),
    Int(i64),
    Uint(u64),
    Sint(i64),
    Bool(bool),
}

impl Value {
    /// The encoded `Value` message.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Value::String(s) => add_bytes_field(&mut out, 1, s.as_bytes()),
            Value::Float(f) => {
                key(&mut out, 2, 5);
                out.extend_from_slice(&f.to_le_bytes());
            }
            Value::Double(d) => {
                key(&mut out, 3, 1);
                out.extend_from_slice(&d.to_le_bytes());
            }
            Value::Int(i) => add_varint_field(&mut out, 4, *i as u64),
            Value::Uint(u) => add_varint_field(&mut out, 5, *u),
            Value::Sint(i) => add_varint_field(&mut out, 6, ((i << 1) ^ (i >> 63)) as u64),
            Value::Bool(b) => add_varint_field(&mut out, 7, u64::from(*b)),
        }
        out
    }
}

impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Value::Bool(v)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Value::Uint(u64::from(v))
    }
}
impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Value::Uint(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Value::Int(i64::from(v))
    }
}
impl From<f32> for Value {
    fn from(v: f32) -> Self {
        Value::Float(v)
    }
}
impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::String(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::String(v.to_string())
    }
}

/// `vtzero::point`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// `vtzero::layer_builder`.
#[derive(Debug, Clone)]
pub struct LayerBuilder {
    head: Vec<u8>,
    features: Vec<u8>,
    num_features: usize,
    keys: Vec<String>,
    values: Vec<Vec<u8>>,
    values_index: HashMap<Vec<u8>, u32>,
}

impl LayerBuilder {
    pub fn new(name: &str, version: u32, extent: u32) -> Self {
        let mut head = Vec::new();
        add_varint_field(&mut head, 15, u64::from(version));
        add_bytes_field(&mut head, 1, name.as_bytes());
        add_varint_field(&mut head, 5, u64::from(extent));
        Self {
            head,
            features: Vec::new(),
            num_features: 0,
            keys: Vec::new(),
            values: Vec::new(),
            values_index: HashMap::new(),
        }
    }

    /// `add_key_without_dup_check`.
    pub fn add_key_without_dup_check(&mut self, k: &str) -> u32 {
        self.keys.push(k.to_string());
        (self.keys.len() - 1) as u32
    }

    /// `add_value_without_dup_check` of an encoded value.
    pub fn add_value_without_dup_check(&mut self, encoded: Vec<u8>) -> u32 {
        self.values.push(encoded);
        (self.values.len() - 1) as u32
    }

    /// `add_value`: deduplicated on the encoding.
    pub fn add_value(&mut self, value: &Value) -> u32 {
        let encoded = value.encode();
        if let Some(&i) = self.values_index.get(&encoded) {
            return i;
        }
        let i = self.add_value_without_dup_check(encoded.clone());
        self.values_index.insert(encoded, i);
        i
    }

    pub fn num_features(&self) -> usize {
        self.num_features
    }

    fn add_feature_bytes(&mut self, feature: &[u8]) {
        add_bytes_field(&mut self.features, 2, feature);
        self.num_features += 1;
    }

    fn build(&self, out: &mut Vec<u8>) {
        if self.num_features == 0 {
            return;
        }
        let mut layer = self.head.clone();
        layer.extend_from_slice(&self.features);
        for k in &self.keys {
            add_bytes_field(&mut layer, 3, k.as_bytes());
        }
        for v in &self.values {
            add_bytes_field(&mut layer, 4, v);
        }
        add_bytes_field(out, 3, &layer);
    }
}

/// A feature under construction (`point_feature_builder`, `linestring_feature_builder`,
/// `geometry_feature_builder`).
#[derive(Debug, Clone, Default)]
pub struct FeatureBuilder {
    data: Vec<u8>,
    tags: Vec<u32>,
}

impl FeatureBuilder {
    /// A typed builder: the geometry type is written first.
    pub fn typed(geom_type: GeomType) -> Self {
        let mut data = Vec::new();
        add_varint_field(&mut data, 3, geom_type as u64);
        Self {
            data,
            tags: Vec::new(),
        }
    }

    /// `geometry_feature_builder`: nothing written until the id and geometry are copied.
    pub fn untyped() -> Self {
        Self::default()
    }

    pub fn set_id(&mut self, id: u64) {
        add_varint_field(&mut self.data, 1, id);
    }

    /// `add_point`.
    pub fn add_point(&mut self, p: Point) {
        add_packed_u32(
            &mut self.data,
            4,
            &[(1 << 3) | 1, zigzag32(p.x), zigzag32(p.y)],
        );
    }

    /// `add_linestring_from_container`. Zero length segments are dropped (vtzero refuses them).
    pub fn add_linestring(&mut self, points: &[Point]) {
        let mut pts: Vec<Point> = Vec::with_capacity(points.len());
        for p in points {
            if pts.last() != Some(p) {
                pts.push(*p);
            }
        }
        let mut geom = Vec::with_capacity(pts.len() * 2 + 2);
        let mut cursor = Point::default();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                geom.push((1 << 3) | 1);
            } else if i == 1 {
                geom.push(((pts.len() as u32 - 1) << 3) | 2);
            }
            geom.push(zigzag32(p.x.wrapping_sub(cursor.x)));
            geom.push(zigzag32(p.y.wrapping_sub(cursor.y)));
            cursor = *p;
        }
        add_packed_u32(&mut self.data, 4, &geom);
    }

    /// `set_geometry`: copies a decoded geometry.
    pub fn set_geometry(&mut self, geom_type: i32, geometry: &[u32]) {
        add_varint_field(&mut self.data, 3, geom_type as u64);
        add_packed_u32(&mut self.data, 4, geometry);
    }

    /// `add_property(key, value)`: the value is added to the layer's values.
    pub fn add_property(&mut self, layer: &mut LayerBuilder, key: u32, value: &Value) {
        let v = layer.add_value(value);
        self.tags.push(key);
        self.tags.push(v);
    }

    /// `add_property(index_value_pair)`: already mapped key and value indexes.
    pub fn add_property_indexes(&mut self, key: u32, value: u32) {
        self.tags.push(key);
        self.tags.push(value);
    }

    /// `commit`.
    pub fn commit(mut self, layer: &mut LayerBuilder) {
        if !self.tags.is_empty() {
            let tags = std::mem::take(&mut self.tags);
            add_packed_u32(&mut self.data, 2, &tags);
        }
        layer.add_feature_bytes(&self.data);
    }
}

/// `vtzero::tile_builder`.
#[derive(Debug, Clone, Default)]
pub struct TileBuilder {
    pub layers: Vec<LayerBuilder>,
}

impl TileBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a layer (version 2, extent 4096) and returns its index.
    pub fn add_layer(&mut self, name: &str) -> usize {
        self.add_layer_with(name, 2, 4096)
    }

    pub fn add_layer_with(&mut self, name: &str, version: u32, extent: u32) -> usize {
        self.layers.push(LayerBuilder::new(name, version, extent));
        self.layers.len() - 1
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for layer in &self.layers {
            layer.build(&mut out);
        }
        out
    }
}

/// Decodes a tile.
pub fn decode(bytes: &[u8]) -> Result<pb::Tile, prost::DecodeError> {
    prost::Message::decode(bytes)
}

/// The encoding of a decoded value (`property_value::data()`).
pub fn encode_pb_value(v: &pb::tile::Value) -> Vec<u8> {
    let value = if let Some(s) = &v.string_value {
        Value::String(s.clone())
    } else if let Some(f) = v.float_value {
        Value::Float(f)
    } else if let Some(d) = v.double_value {
        Value::Double(d)
    } else if let Some(i) = v.int_value {
        Value::Int(i)
    } else if let Some(u) = v.uint_value {
        Value::Uint(u)
    } else if let Some(s) = v.sint_value {
        Value::Sint(s)
    } else {
        Value::Bool(v.bool_value.unwrap_or(false))
    };
    value.encode()
}
