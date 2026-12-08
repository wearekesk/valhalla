//! Port of `valhalla/baldr/edgeinfo.h` / `src/baldr/edgeinfo.cc`.
//!
//! An edge info record is `EdgeInfoInner` (12 bytes), `name_count` `NameInfo`s, the shape7 bytes,
//! up to two extra way-id bytes and the encoded elevation, padded to 4 bytes.

use std::collections::HashMap;

use crate::bitfield;
use crate::conditional_speed_limit::ConditionalSpeedLimit;
use crate::error::{Error, Result};
use crate::graphconstants::{K_LEVEL_RANGE_SEPARATOR, PronunciationAlphabet, TaggedValue};
use midgard::MidgardError;
use midgard::PointLL;
use midgard::encoded::{DECODE_PRECISION, Shape7Decoder};

/// Name index -> (language, phonetic alphabet, pronunciation).
pub type LinguisticMap = HashMap<u8, (u8, u8, Vec<u8>)>;

pub const K_MAX_NAMES_PER_EDGE: usize = 15;
pub const K_MAX_ENCODED_SHAPE_SIZE: usize = 65535;
pub const K_MAX_STORED_ELEVATION: u32 = 4095;
pub const K_ELEVATION_BIN_SIZE: f32 = 2.0;
pub const K_MIN_ELEVATION: f32 = -500.0;
pub const K_MAX_ELEVATION: f32 =
    K_MIN_ELEVATION + (K_ELEVATION_BIN_SIZE * K_MAX_STORED_ELEVATION as f32);

pub const K_LINGUISTIC_MAP_TUPLE_LANGUAGE_INDEX: usize = 0;
pub const K_LINGUISTIC_MAP_TUPLE_PHONETIC_ALPHABET_INDEX: usize = 1;
pub const K_LINGUISTIC_MAP_TUPLE_PRONUNCIATION_INDEX: usize = 2;
/// Only the first 3 bytes of `linguistic_text_header_t` are stored in the text list.
pub const K_LINGUISTIC_HEADER_SIZE: usize = 3;

/// Offset of a name in the text list plus flags (4 bytes).
#[derive(Clone, Copy, Default, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct NameInfo {
    w0: u32,
}

const _: () = assert!(std::mem::size_of::<NameInfo>() == 4);

bitfield! { NameInfo {
    w0: u32 {
        pub name_offset -> u32, pub set_name_offset: 24,
        pub additional_fields -> u32, pub set_additional_fields: 4,
        pub is_route_num -> bool, pub set_is_route_num: 1,
        pub tagged -> bool, pub set_tagged: 1,
        spare -> u32, set_spare: 2,
    }
}}

impl NameInfo {
    /// Aggregate initialisation `{name_offset, additional_fields, is_route_num, tagged, spare}`.
    #[must_use]
    pub fn new(name_offset: u32, additional_fields: u32, is_route_num: bool, tagged: bool) -> Self {
        let mut n = Self { w0: 0 };
        n.set_name_offset(name_offset);
        n.set_additional_fields(additional_fields);
        n.set_is_route_num(is_route_num);
        n.set_tagged(tagged);
        n
    }
}

/// Equality and ordering compare only the name offset, as in C++.
impl PartialEq for NameInfo {
    fn eq(&self, other: &Self) -> bool {
        self.name_offset() == other.name_offset()
    }
}
impl Eq for NameInfo {}
impl PartialOrd for NameInfo {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for NameInfo {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.name_offset().cmp(&other.name_offset())
    }
}

/// `linguistic_text_header_t`; the in-memory struct is 4 bytes but only 3 are stored.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct LinguisticTextHeader {
    w0: u32,
}

bitfield! { LinguisticTextHeader {
    w0: u32 {
        pub language -> u8, pub set_language: 8,
        pub length -> u8, pub set_length: 8,
        pub phonetic_alphabet -> u8, pub set_phonetic_alphabet: 3,
        pub name_index -> u8, pub set_name_index: 4,
        spare -> u32, set_spare: 1,
        do_not_use -> u32, set_do_not_use: 8,
    }
}}

impl LinguisticTextHeader {
    /// Reads the 3 stored bytes (the 4th byte is never stored and reads as 0).
    #[must_use]
    pub fn read(bytes: &[u8]) -> Self {
        let mut b = [0u8; 4];
        let n = bytes.len().min(K_LINGUISTIC_HEADER_SIZE);
        b[..n].copy_from_slice(&bytes[..n]);
        Self {
            w0: u32::from_le_bytes(b),
        }
    }

    /// The 3 stored bytes.
    #[must_use]
    pub fn stored_bytes(&self) -> [u8; K_LINGUISTIC_HEADER_SIZE] {
        let b = self.w0.to_le_bytes();
        [b[0], b[1], b[2]]
    }
}

/// The fixed 12-byte head of an edge info record.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct EdgeInfoInner {
    w0: u32,
    w1: u32,
    w2: u32,
}

const _: () = assert!(std::mem::size_of::<EdgeInfoInner>() == 12);

bitfield! { EdgeInfoInner {
    w0: u32 {
        pub wayid -> u32, pub set_wayid: 32,
    }
    w1: u32 {
        pub mean_elevation -> u32, pub set_mean_elevation: 12,
        pub bike_network -> u32, pub set_bike_network: 4,
        pub speed_limit -> u32, pub set_speed_limit: 8,
        pub extended_wayid0 -> u8, pub set_extended_wayid0: 8,
    }
    w2: u32 {
        pub name_count -> u32, pub set_name_count: 4,
        pub encoded_shape_size -> u32, pub set_encoded_shape_size: 16,
        pub extended_wayid1 -> u8, pub set_extended_wayid1: 8,
        pub extended_wayid_size -> u32, pub set_extended_wayid_size: 2,
        pub has_elevation -> bool, pub set_has_elevation: 1,
        spare0 -> u32, set_spare0: 1,
    }
}}

/// The `parse_varint` helper of edgeinfo.cc: 7-bit varint, zigzag-decoded through an
/// arithmetic shift.
fn parse_varint(encoded: &mut &[u8]) -> i32 {
    let mut byte: i32 = 0;
    let mut shift: i32 = 0;
    let mut result: i32 = 0;
    while byte & 0x80 != 0 || shift == 0 {
        let Some((&b, rest)) = encoded.split_first() else {
            break;
        };
        // `char` is signed: the sign extension keeps bit 7 set for continuation bytes.
        byte = i32::from(b as i8);
        result |= (byte & 0x7f).wrapping_shl(shift as u32);
        shift += 7;
        *encoded = rest;
    }
    (if result & 1 != 0 { !result } else { result }) >> 1
}

fn cstr(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

/// Port of `decode_levels`: returns the level ranges and the precision.
#[must_use]
pub fn decode_levels(encoded: &[u8]) -> (Vec<(f32, f32)>, u32) {
    let mut precision: u32 = 0;
    let mut decoded: Vec<(f32, f32)> = Vec::with_capacity(4);
    let mut ptr = encoded;
    let size = usize::try_from(parse_varint(&mut ptr)).unwrap_or(0);
    let consumed = encoded.len() - ptr.len();
    let end = (consumed + size).min(encoded.len());
    // The C++ reads `int32_t prec_power = parse_varint(ptr) > 0`, i.e. a bool, so any positive
    // precision exponent yields a precision of 10.
    let prec_power = i32::from(parse_varint(&mut ptr) > 0);
    if prec_power > 0 {
        precision = 10u32.pow(prec_power as u32);
    }
    let mut prev = false;
    while encoded.len() - ptr.len() < end {
        let val = parse_varint(&mut ptr);
        if val as f32 == K_LEVEL_RANGE_SEPARATOR {
            prev = false;
            continue;
        }
        let f = if precision == 0 {
            val as f32
        } else {
            val as f32 / precision as f32
        };
        if prev {
            if let Some(last) = decoded.last_mut() {
                last.1 = f;
            }
        } else {
            decoded.push((f, f));
            prev = true;
        }
        if ptr.is_empty() {
            break;
        }
    }
    (decoded, precision)
}

/// Port of `EdgeInfo::TaggedValueSize`: total bytes of the tagged value at the start of `ptr`,
/// including the tag byte and the trailing NUL.
pub fn tagged_value_size(ptr: &[u8]) -> Result<usize> {
    let tag = *ptr
        .first()
        .ok_or_else(|| Error::runtime("Unknown tag type: 0"))?;
    match TaggedValue(tag) {
        TaggedValue::Layer
        | TaggedValue::BssInfo
        | TaggedValue::Level
        | TaggedValue::LevelRef
        | TaggedValue::Tunnel
        | TaggedValue::Bridge => Ok(cstr(ptr).len() + 1),
        TaggedValue::Landmark => {
            let name = cstr(ptr.get(10..).unwrap_or(&[]));
            Ok(name.len() + 10 + 1)
        }
        TaggedValue::Levels | TaggedValue::OSMNodeIds => {
            let mut start = &ptr[1..];
            let size = parse_varint(&mut start);
            let header = ptr.len() - start.len();
            Ok((header as i64 + i64::from(size) + 1) as usize)
        }
        TaggedValue::ConditionalSpeedLimits => {
            Ok(1 + std::mem::size_of::<ConditionalSpeedLimit>() + 1)
        }
        TaggedValue::Linguistic => {
            let mut current = 1usize;
            while current < ptr.len() && ptr[current] != 0 {
                let header = LinguisticTextHeader::read(&ptr[current..]);
                current += usize::from(header.length()) + K_LINGUISTIC_HEADER_SIZE;
            }
            Ok(current + 1)
        }
        _ => Err(Error::runtime(format!(
            "Unknown tag type: {}",
            i32::from(tag as i8)
        ))),
    }
}

/// The contents of a non-linguistic tagged value, tag byte included (`get_tagged_value`).
fn get_tagged_value(ptr: &[u8]) -> Result<Option<&[u8]>> {
    if ptr.first() == Some(&TaggedValue::Linguistic.0) {
        return Ok(None);
    }
    let size = tagged_value_size(ptr)?;
    if size > 0 {
        Ok(Some(&ptr[..(size - 1).min(ptr.len())]))
    } else {
        Ok(None)
    }
}

/// Zero-copy view over one edge info record and the tile's text list.
#[derive(Clone, Copy)]
pub struct EdgeInfo<'a> {
    ei: EdgeInfoInner,
    name_info: &'a [u8],
    encoded_shape: &'a [u8],
    extended_wayid2: u8,
    extended_wayid3: u8,
    encoded_elevation: &'a [u8],
    names_list: &'a [u8],
}

impl std::fmt::Debug for EdgeInfo<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EdgeInfo")
            .field("wayid", &self.wayid())
            .field("name_count", &self.name_count())
            .field("encoded_shape_size", &self.encoded_shape_size())
            .finish_non_exhaustive()
    }
}

impl<'a> EdgeInfo<'a> {
    /// Parses the record at the start of `record`. `names_list` is the tile's text list.
    pub fn new(record: &'a [u8], names_list: &'a [u8]) -> Result<Self> {
        let truncated = || Error::runtime("EdgeInfo record exceeds the edge info section");
        let head = record.get(..12).ok_or_else(truncated)?;
        let ei: EdgeInfoInner = bytemuck::pod_read_unaligned(head);
        let mut pos = 12usize;
        let names_len = ei.name_count() as usize * 4;
        let name_info = record.get(pos..pos + names_len).ok_or_else(truncated)?;
        pos += names_len;
        let shape_len = ei.encoded_shape_size() as usize;
        let encoded_shape = record.get(pos..pos + shape_len).ok_or_else(truncated)?;
        pos += shape_len;
        let mut extended_wayid2 = 0;
        let mut extended_wayid3 = 0;
        if ei.extended_wayid_size() > 0 {
            extended_wayid2 = *record.get(pos).ok_or_else(truncated)?;
            pos += 1;
        }
        if ei.extended_wayid_size() > 1 {
            extended_wayid3 = *record.get(pos).ok_or_else(truncated)?;
            pos += 1;
        }
        Ok(Self {
            ei,
            name_info,
            encoded_shape,
            extended_wayid2,
            extended_wayid3,
            encoded_elevation: &record[pos..],
            names_list,
        })
    }

    #[must_use]
    pub fn inner(&self) -> &EdgeInfoInner {
        &self.ei
    }

    /// The OSM way id (up to 64 bits).
    #[must_use]
    pub fn wayid(&self) -> u64 {
        (u64::from(self.extended_wayid3) << 56)
            | (u64::from(self.extended_wayid2) << 48)
            | (u64::from(self.ei.extended_wayid1()) << 40)
            | (u64::from(self.ei.extended_wayid0()) << 32)
            | u64::from(self.ei.wayid())
    }

    #[must_use]
    pub fn mean_elevation(&self) -> f32 {
        K_MIN_ELEVATION + (self.ei.mean_elevation() as f32 * K_ELEVATION_BIN_SIZE)
    }

    #[must_use]
    pub fn bike_network(&self) -> u32 {
        self.ei.bike_network()
    }

    #[must_use]
    pub fn speed_limit(&self) -> u32 {
        self.ei.speed_limit()
    }

    #[must_use]
    pub fn has_elevation(&self) -> bool {
        self.ei.has_elevation()
    }

    #[must_use]
    pub fn name_count(&self) -> u32 {
        self.ei.name_count()
    }

    #[must_use]
    pub fn encoded_shape_size(&self) -> u32 {
        self.ei.encoded_shape_size()
    }

    fn name_info_at(&self, i: usize) -> NameInfo {
        bytemuck::pod_read_unaligned(&self.name_info[i * 4..i * 4 + 4])
    }

    fn name_infos(&self) -> impl Iterator<Item = NameInfo> + '_ {
        (0..self.name_count() as usize).map(|i| self.name_info_at(i))
    }

    /// `GetNameInfo`.
    pub fn get_name_info(&self, index: u8) -> Result<NameInfo> {
        if u32::from(index) < self.name_count() {
            Ok(self.name_info_at(usize::from(index)))
        } else {
            Err(Error::runtime("StreetNameOffset index was out of bounds"))
        }
    }

    fn text_at(&self, offset: u32, err: &'static str) -> Result<&'a [u8]> {
        let off = offset as usize;
        if off < self.names_list.len() {
            Ok(cstr(&self.names_list[off..]))
        } else {
            Err(Error::runtime(err))
        }
    }

    fn raw_at(&self, offset: u32, err: &'static str) -> Result<&'a [u8]> {
        let off = offset as usize;
        if off < self.names_list.len() {
            Ok(&self.names_list[off..])
        } else {
            Err(Error::runtime(err))
        }
    }

    /// `GetNames()`: untagged names only.
    pub fn get_names(&self) -> Result<Vec<String>> {
        let mut names = Vec::with_capacity(self.name_count() as usize);
        for ni in self.name_infos() {
            if ni.tagged() {
                continue;
            }
            let t = self.text_at(
                ni.name_offset(),
                "GetNames: offset exceeds size of text list",
            )?;
            names.push(String::from_utf8_lossy(t).into_owned());
        }
        Ok(names)
    }

    /// `GetNames(include_tagged_values)`: (name, is_route_number); tagged values lose their tag
    /// byte and report `false`.
    pub fn get_names_with_tagged(
        &self,
        include_tagged_values: bool,
    ) -> Result<Vec<(String, bool)>> {
        const ERR: &str = "GetNames: offset exceeds size of text list";
        let mut out = Vec::with_capacity(self.name_count() as usize);
        for ni in self.name_infos() {
            if ni.tagged() && !include_tagged_values {
                continue;
            }
            let t = self.text_at(ni.name_offset(), ERR)?;
            if ni.tagged() {
                if t.first().copied() != Some(TaggedValue::Linguistic.0) {
                    out.push((
                        String::from_utf8_lossy(t.get(1..).unwrap_or(&[])).into_owned(),
                        false,
                    ));
                }
            } else {
                out.push((String::from_utf8_lossy(t).into_owned(), ni.is_route_num()));
            }
        }
        Ok(out)
    }

    /// `GetLinguisticTaggedValues`: each entry is the 3 header bytes followed by the
    /// pronunciation.
    pub fn get_linguistic_tagged_values(&self) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for ni in self.name_infos() {
            if !ni.tagged() {
                continue;
            }
            let raw = self.raw_at(
                ni.name_offset(),
                "GetTaggedNames: offset exceeds size of text list",
            )?;
            if raw.first() == Some(&TaggedValue::Linguistic.0) {
                let mut p = 1usize;
                while p < raw.len() && raw[p] != 0 {
                    let header = LinguisticTextHeader::read(&raw[p..]);
                    let start = p + K_LINGUISTIC_HEADER_SIZE;
                    let end = (start + usize::from(header.length())).min(raw.len());
                    let mut v = header.stored_bytes().to_vec();
                    v.extend_from_slice(&raw[start.min(raw.len())..end]);
                    out.push(v);
                    p = start + usize::from(header.length());
                }
            }
        }
        Ok(out)
    }

    /// `GetNamesAndTypes`: (name, is_route_number, tag byte or 0).
    pub fn get_names_and_types(
        &self,
        include_tagged_values: bool,
    ) -> Result<Vec<(String, bool, u8)>> {
        const ERR: &str = "GetNamesAndTypes: offset exceeds size of text list";
        let mut out = Vec::with_capacity(self.name_count() as usize);
        for ni in self.name_infos() {
            if ni.tagged() && !include_tagged_values {
                continue;
            }
            let t = self.text_at(ni.name_offset(), ERR)?;
            if ni.tagged() {
                let tag = t.first().copied().unwrap_or(0);
                if tag != TaggedValue::Linguistic.0 {
                    out.push((
                        String::from_utf8_lossy(t.get(1..).unwrap_or(&[])).into_owned(),
                        false,
                        tag,
                    ));
                }
            } else {
                out.push((
                    String::from_utf8_lossy(t).into_owned(),
                    ni.is_route_num(),
                    0,
                ));
            }
        }
        Ok(out)
    }

    /// `GetTaggedValues`: raw tagged values including their tag byte (linguistic ones excluded).
    pub fn get_tagged_values(&self) -> Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        for ni in self.name_infos() {
            if !ni.tagged() {
                continue;
            }
            let raw = self.raw_at(
                ni.name_offset(),
                "GetTaggedNames: offset exceeds size of text list",
            )?;
            if let Ok(Some(contents)) = get_tagged_value(raw) {
                out.push(contents.to_vec());
            }
        }
        Ok(out)
    }

    /// `GetTags`: the `std::multimap<TaggedValue, std::string>`, as (tag, value-without-tag-byte)
    /// pairs ordered by tag, equal tags in name order.
    pub fn get_tags(&self) -> Result<Vec<(TaggedValue, Vec<u8>)>> {
        let mut tags = Vec::new();
        for ni in self.name_infos() {
            if !ni.tagged() {
                continue;
            }
            let raw = self.raw_at(
                ni.name_offset(),
                "GetTags: offset exceeds size of text list",
            )?;
            if let Ok(Some(contents)) = get_tagged_value(raw) {
                tags.push((
                    TaggedValue(raw[0]),
                    contents.get(1..).unwrap_or(&[]).to_vec(),
                ));
            }
        }
        tags.sort_by_key(|(t, _)| *t);
        Ok(tags)
    }

    /// `GetLinguisticMap`: name index -> (language, phonetic alphabet, pronunciation).
    pub fn get_linguistic_map(&self) -> Result<LinguisticMap> {
        let mut map: LinguisticMap = HashMap::with_capacity(self.name_count() as usize);
        for ni in self.name_infos() {
            if !ni.tagged() {
                continue;
            }
            let raw = self.raw_at(
                ni.name_offset(),
                "GetLinguisticMap: offset exceeds size of text list",
            )?;
            if raw.first() != Some(&TaggedValue::Linguistic.0) {
                continue;
            }
            let mut p = 1usize;
            while p < raw.len() && raw[p] != 0 {
                let header = LinguisticTextHeader::read(&raw[p..]);
                let start = p + K_LINGUISTIC_HEADER_SIZE;
                let end = (start + usize::from(header.length())).min(raw.len());
                let attrs = (
                    header.language(),
                    header.phonetic_alphabet(),
                    raw[start.min(raw.len())..end].to_vec(),
                );
                p = start + usize::from(header.length());
                match map.get_mut(&header.name_index()) {
                    None => {
                        map.insert(header.name_index(), attrs);
                    }
                    Some(existing) => {
                        if attrs.1 > existing.1
                            && attrs.1 != PronunciationAlphabet::None.0
                            && attrs.0 == existing.0
                        {
                            *existing = attrs;
                        }
                    }
                }
            }
        }
        Ok(map)
    }

    /// `GetTypes`: bit `i` set when name `i` is a route number.
    #[must_use]
    pub fn get_types(&self) -> u16 {
        let mut types: u64 = 0;
        for (i, ni) in self.name_infos().enumerate() {
            types |= u64::from(ni.is_route_num()) << i;
        }
        types as u16
    }

    /// The decoded shape.
    pub fn shape(&self) -> std::result::Result<Vec<PointLL>, MidgardError> {
        midgard::encoded::decode7(self.encoded_shape, DECODE_PRECISION)
    }

    #[must_use]
    pub fn lazy_shape(&self) -> Shape7Decoder<'a, PointLL> {
        Shape7Decoder::new(self.encoded_shape)
    }

    #[must_use]
    pub fn encoded_shape(&self) -> &'a [u8] {
        self.encoded_shape
    }

    /// `encoded_elevation(length, interval)`: returns the samples and the sampling interval.
    #[must_use]
    pub fn encoded_elevation(&self, length: u32) -> (Vec<i8>, f64) {
        if !self.has_elevation() {
            return (Vec::new(), f64::from(length));
        }
        let interval = midgard::elevation_encoding::sampling_interval(f64::from(length));
        let n = (midgard::elevation_encoding::encoded_elevation_count(length) as usize)
            .min(self.encoded_elevation.len());
        (
            self.encoded_elevation[..n]
                .iter()
                .map(|&b| b as i8)
                .collect(),
            interval,
        )
    }

    pub fn conditional_speed_limits(&self) -> Result<Vec<ConditionalSpeedLimit>> {
        Ok(self
            .get_tags()?
            .into_iter()
            .filter(|(t, _)| *t == TaggedValue::ConditionalSpeedLimits)
            .map(|(_, v)| {
                let mut b = [0u8; 8];
                let n = v.len().min(8);
                b[..n].copy_from_slice(&v[..n]);
                bytemuck::pod_read_unaligned(&b)
            })
            .collect())
    }

    pub fn layer(&self) -> Result<i8> {
        let tags = self.get_tags()?;
        match tags.iter().find(|(t, _)| *t == TaggedValue::Layer) {
            None => Ok(0),
            Some((_, v)) if v.len() == 1 => Ok(v[0] as i8),
            Some(_) => Err(Error::runtime("layer must contain 1-byte value")),
        }
    }

    pub fn levels(&self) -> Result<(Vec<(f32, f32)>, u32)> {
        let tags = self.get_tags()?;
        Ok(tags
            .iter()
            .find(|(t, _)| *t == TaggedValue::Levels)
            .map_or_else(Default::default, |(_, v)| decode_levels(v)))
    }

    pub fn includes_level(&self, lvl: f32) -> Result<bool> {
        let tags = self.get_tags()?;
        let Some((_, v)) = tags.iter().find(|(t, _)| *t == TaggedValue::Levels) else {
            return Ok(false);
        };
        let decoded = decode_levels(v).0;
        let idx = decoded.partition_point(|r| r.1 < lvl);
        Ok(decoded.get(idx).is_some_and(|r| r.0 <= lvl && lvl <= r.1))
    }

    pub fn level_ref(&self) -> Result<Vec<String>> {
        Ok(self
            .get_tags()?
            .into_iter()
            .filter(|(t, _)| *t == TaggedValue::LevelRef)
            .map(|(_, v)| String::from_utf8_lossy(&v).into_owned())
            .collect())
    }

    pub fn osm_node_ids(&self) -> Result<Vec<u64>> {
        let tags = self.get_tags()?;
        let Some((_, v)) = tags.iter().find(|(t, _)| *t == TaggedValue::OSMNodeIds) else {
            return Ok(Vec::new());
        };
        let mut p: &[u8] = v;
        parse_varint(&mut p);
        midgard::encoded::decode7int::<u64>(p)
            .map_err(|_| Error::runtime("failed to decode osm node ids"))
    }
}

impl EdgeInfo<'_> {
    /// `EdgeInfo::json`: the members of an already open object.
    ///
    /// # Errors
    /// The names, shape or tagged values do not decode.
    #[allow(clippy::float_cmp)]
    pub fn json(&self, writer: &mut json::WriterWrapper) -> Result<()> {
        use crate::graphconstants::{
            K_LCN, K_MCN, K_NCN, K_NO_ELEVATION_DATA, K_RCN, K_UNLIMITED_SPEED_LIMIT,
        };
        use crate::time_domain::TimeDomain;

        writer.kv("way_id", &self.wayid());

        let mask = self.bike_network();
        let has = |m: u8| mask & u32::from(m) != 0;
        writer.start_object_named("bike_network");
        writer.kv("national", &has(K_NCN));
        writer.kv("regional", &has(K_RCN));
        writer.kv("local", &has(K_LCN));
        writer.kv("mountain", &has(K_MCN));
        writer.end_object();

        writer.start_array_named("names");
        for name in self.get_names()? {
            writer.value(&name);
        }
        writer.end_array();

        let shape = self.shape().map_err(|e| Error::Runtime(e.to_string()))?;
        writer.kv("shape", &midgard::encoded::encode_default(&shape));

        let elev = self.mean_elevation();
        if elev == K_NO_ELEVATION_DATA {
            writer.kv("mean_elevation", &());
        } else {
            writer.kv("mean_elevation", &(elev as i64));
        }

        if self.speed_limit() == u32::from(K_UNLIMITED_SPEED_LIMIT) {
            writer.kv("speed_limit", "unlimited");
        } else {
            writer.kv("speed_limit", &u64::from(self.speed_limit()));
        }

        let mut conditional_speed_limits: Vec<(String, u64)> = Vec::new();
        for (tag, value) in self.get_tags()? {
            match tag {
                TaggedValue::Levels => {
                    writer.start_array_named("levels");
                    let (decoded, precision) = decode_levels(&value);
                    if precision != 0 {
                        writer.set_precision(precision as i32);
                    }
                    for (first, second) in decoded {
                        if first == second {
                            writer.value(&first);
                        } else {
                            writer.start_array();
                            writer.value(&first);
                            writer.value(&second);
                            writer.end_array();
                        }
                    }
                    writer.end_array();
                }
                TaggedValue::OSMNodeIds => {
                    let mut ptr: &[u8] = &value;
                    let size = usize::try_from(parse_varint(&mut ptr)).unwrap_or(0);
                    let ids = midgard::encoded::decode7int::<u64>(&ptr[..size.min(ptr.len())])
                        .map_err(|_| Error::Runtime("failed to decode osm node ids".into()))?;
                    writer.start_array_named("osm_node_ids");
                    for id in ids {
                        writer.value(&id);
                    }
                    writer.end_array();
                }
                TaggedValue::ConditionalSpeedLimits => {
                    let mut bytes = [0u8; 8];
                    let n = value.len().min(8);
                    bytes[..n].copy_from_slice(&value[..n]);
                    let limit: ConditionalSpeedLimit = bytemuck::pod_read_unaligned(&bytes);
                    conditional_speed_limits.push((
                        TimeDomain::from_value(limit.time_domain_value()).to_string(),
                        u64::from(limit.speed()),
                    ));
                }
                _ => {}
            }
        }

        if !conditional_speed_limits.is_empty() {
            writer.start_object_named("conditional_speed_limits");
            for (condition, speed) in &conditional_speed_limits {
                writer.kv(condition, speed);
            }
            writer.end_object();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_zigzag() {
        let enc = midgard::encoded::encode7int(&[5i32]);
        assert_eq!(parse_varint(&mut enc.as_slice()), 5);
        let enc = midgard::encoded::encode7int(&[-300i32]);
        assert_eq!(parse_varint(&mut enc.as_slice()), -300);
    }

    #[test]
    fn levels_precision_quirk() {
        let body: Vec<u8> = [
            midgard::encoded::encode7int(&[2i32]),
            midgard::encoded::encode7int(&[15i32]),
            midgard::encoded::encode7int(&[1_048_575i32]),
            midgard::encoded::encode7int(&[30i32]),
        ]
        .concat();
        let mut enc = midgard::encoded::encode7int(&[body.len() as i32]);
        enc.extend(body);
        let (levels, precision) = decode_levels(&enc);
        assert_eq!(precision, 10);
        assert_eq!(levels, vec![(1.5, 1.5), (3.0, 3.0)]);
    }
}
