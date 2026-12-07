//! Port of `valhalla/mjolnir/osmdata.h` and `src/mjolnir/osmdata.cc`: the OSM data gathered by
//! the PBF parser plus its temp-file serialization (`osmdata_*.bin`, interchangeable with C++).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::MAIN_SEPARATOR;

use baldr::ConditionalSpeedLimit;
use bytemuck::{Pod, Zeroable};

use crate::error::{MjolnirError, Result};
use crate::osmaccessrestriction::OSMAccessRestriction;
use crate::osmlinguistic::OSMLinguistic;
use crate::osmnode::OSMNode;
use crate::osmrestriction::OSMRestriction;
use crate::uniquenames::UniqueNames;

/// `OSMType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum OSMType {
    Node,
    Way,
    Relation,
}

/// A node of a way, as stored in `way_nodes.bin` (40 bytes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMWayNode {
    pub node: OSMNode,
    pub way_index: u32,
    pub way_shape_node_index: u32,
}

const _: () = assert!(std::mem::size_of::<OSMWayNode>() == 40);

/// A way node's coordinates at 1e-7 precision (8 bytes); `u32::MAX` means unset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMWayNodeShape {
    pub lng7: u32,
    pub lat7: u32,
}

const _: () = assert!(std::mem::size_of::<OSMWayNodeShape>() == 8);

impl Default for OSMWayNodeShape {
    fn default() -> Self {
        Self {
            lng7: u32::MAX,
            lat7: u32::MAX,
        }
    }
}

impl OSMWayNodeShape {
    pub fn latlng(&self) -> midgard::PointLL {
        if self.lng7 == u32::MAX || self.lat7 == u32::MAX {
            return midgard::PointLL::default();
        }
        midgard::PointLL::new(
            f64::from(self.lng7) * 1e-7 - 180.0,
            f64::from(self.lat7) * 1e-7 - 90.0,
        )
    }
}

/// A bike share station node, as stored in `bss_nodes.bin` (40 bytes incl. padding).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMBSSNode {
    pub node: OSMNode,
    pub bss_info_index: u32,
    _pad: u32,
}

const _: () = assert!(std::mem::size_of::<OSMBSSNode>() == 40);

impl OSMBSSNode {
    pub fn new(node: OSMNode, bss_info_index: u32) -> Self {
        Self {
            node,
            bss_info_index,
            _pad: 0,
        }
    }
}

/// A bicycle route relation membership (12 bytes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMBike {
    pub bike_network: u8,
    _pad: [u8; 3],
    pub name_index: u32,
    pub ref_index: u32,
}

const _: () = assert!(std::mem::size_of::<OSMBike>() == 12);

impl OSMBike {
    pub fn new(bike_network: u8, name_index: u32, ref_index: u32) -> Self {
        Self {
            bike_network,
            _pad: [0; 3],
            name_index,
            ref_index,
        }
    }
}

/// A member way of an area (multipolygon) relation (16 bytes). `is_outer` is a C++ `bool`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMAreaMember {
    pub way_id: u64,
    pub is_outer: u8,
    _pad: [u8; 7],
}

const _: () = assert!(std::mem::size_of::<OSMAreaMember>() == 16);

impl OSMAreaMember {
    pub fn new(way_id: u64, is_outer: bool) -> Self {
        Self {
            way_id,
            is_outer: u8::from(is_outer),
            _pad: [0; 7],
        }
    }

    pub fn outer(&self) -> bool {
        self.is_outer != 0
    }
}

/// Lane connectivity from a relation (16 bytes). Way ids are `uint32_t` in C++ too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OSMLaneConnectivity {
    pub to_way_id: u32,
    pub from_way_id: u32,
    /// Index of the string in `UniqueNames`.
    pub to_lanes_index: u32,
    /// Index of the string in `UniqueNames`.
    pub from_lanes_index: u32,
}

const _: () = assert!(std::mem::size_of::<OSMLaneConnectivity>() == 16);

/// Replacement for `std::unordered_multimap<uint64_t, T>`.
///
/// `equal_range` yields the values of a key in insertion order. The C++ order within an equal
/// range is implementation defined: libc++ keeps insertion order, libstdc++ yields the most
/// recently inserted value first. Whole-map iteration ([`MultiMap::iter`]) is by ascending key.
#[derive(Debug, Clone)]
pub struct MultiMap<T> {
    map: HashMap<u64, Vec<T>>,
    len: usize,
}

impl<T> Default for MultiMap<T> {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            len: 0,
        }
    }
}

impl<T> MultiMap<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: u64, value: T) {
        self.map.entry(key).or_default().push(value);
        self.len += 1;
    }

    /// All values for `key` (empty when absent).
    pub fn equal_range(&self, key: u64) -> &[T] {
        self.map.get(&key).map_or(&[], Vec::as_slice)
    }

    pub fn equal_range_mut(&mut self, key: u64) -> &mut [T] {
        self.map.get_mut(&key).map_or(&mut [], Vec::as_mut_slice)
    }

    pub fn contains_key(&self, key: u64) -> bool {
        self.map.contains_key(&key)
    }

    pub fn count(&self, key: u64) -> usize {
        self.map.get(&key).map_or(0, Vec::len)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.len = 0;
    }

    /// Distinct keys in ascending order.
    pub fn keys_sorted(&self) -> Vec<u64> {
        let mut keys: Vec<u64> = self.map.keys().copied().collect();
        keys.sort_unstable();
        keys
    }

    /// Every `(key, value)` pair, by ascending key then insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (u64, &T)> {
        self.keys_sorted()
            .into_iter()
            .flat_map(move |k| self.map[&k].iter().map(move |v| (k, v)))
    }
}

pub type RestrictionsMultiMap = MultiMap<OSMRestriction>;
pub type ViaSet = HashSet<u64>;
pub type AccessRestrictionsMultiMap = MultiMap<OSMAccessRestriction>;
pub type BikeMultiMap = MultiMap<OSMBike>;
pub type AreaMultiMap = MultiMap<OSMAreaMember>;
pub type OSMLaneConnectivityMultiMap = MultiMap<OSMLaneConnectivity>;
pub type LinguisticMultiMap = MultiMap<OSMLinguistic>;
pub type ConditionalSpeedLimitsMultiMap = MultiMap<ConditionalSpeedLimit>;
pub type OSMStringMap = HashMap<u64, u32>;

// Temporary files used during tile building
const COUNT_FILE: &str = "osmdata_counts.bin";
const RESTRICTIONS_FILE: &str = "osmdata_restrictions.bin";
const VIASET_FILE: &str = "osmdata_viaset.bin";
const ACCESS_RESTRICTIONS_FILE: &str = "osmdata_access_restrictions.bin";
const BIKE_RELATIONS_FILE: &str = "osmdata_bike_relations.bin";
const AREA_RELATIONS_FILE: &str = "osmdata_area_relations.bin";
const WAY_REF_FILE: &str = "osmdata_way_refs.bin";
const WAY_REF_REV_FILE: &str = "osmdata_way_refs_rev.bin";
const NODE_NAMES_FILE: &str = "osmdata_node_names.bin";
const UNIQUE_NAMES_FILE: &str = "osmdata_unique_strings.bin";
const LANE_CONNECTIVITY_FILE: &str = "osmdata_lane_connectivity.bin";
const PRONUNCIATION_FILE: &str = "osmdata_pronunciation_file.bin";
const LANGUAGE_FILE: &str = "osmdata_language_file.bin";
const CONDITIONAL_SPEED_LIMIT_FILE: &str = "osmdata_conditional_speed_limit_file.bin";

/// Bytes of one `{uint64_t key; T value;}` record as the C++ temp structs (`TempRestriction`,
/// `BikeRelation`, ...) lay it out: `PAD` is the C++ trailing padding (written as zeros).
const fn keyed_size<T>(pad: usize) -> usize {
    8 + std::mem::size_of::<T>() + pad
}

const _: () = assert!(keyed_size::<OSMRestriction>(0) == 296); // TempRestriction
const _: () = assert!(keyed_size::<u32>(4) == 16); // TempWayRef
const _: () = assert!(keyed_size::<OSMBike>(4) == 24); // BikeRelation
const _: () = assert!(keyed_size::<OSMAreaMember>(0) == 24); // AreaRelation
const _: () = assert!(keyed_size::<OSMAccessRestriction>(0) == 24); // TempAccessRestriction
const _: () = assert!(keyed_size::<OSMLaneConnectivity>(0) == 24); // TempLaneConnectivity
const _: () = assert!(keyed_size::<OSMLinguistic>(0) == 16); // TempLinguistic
const _: () = assert!(keyed_size::<ConditionalSpeedLimit>(0) == 16); // std::pair

fn encode_keyed<T: Pod>(out: &mut Vec<u8>, key: u64, value: &T, pad: usize) {
    out.extend_from_slice(&key.to_le_bytes());
    out.extend_from_slice(bytemuck::bytes_of(value));
    out.extend(std::iter::repeat_n(0u8, pad));
}

fn read_keyed<T: Pod>(
    file: &mut impl Read,
    count: usize,
    pad: usize,
    filename: &str,
) -> Result<Vec<(u64, T)>> {
    let rec = keyed_size::<T>(pad);
    let mut buf = vec![0u8; count * rec];
    file.read_exact(&mut buf)
        .map_err(|e| MjolnirError::io(filename, e))?;
    Ok(buf
        .chunks_exact(rec)
        .map(|c| {
            let mut k = [0u8; 8];
            k.copy_from_slice(&c[..8]);
            let v: T = bytemuck::pod_read_unaligned(&c[8..8 + std::mem::size_of::<T>()]);
            (u64::from_le_bytes(k), v)
        })
        .collect())
}

fn create(filename: &str) -> Result<BufWriter<File>> {
    File::create(filename).map(BufWriter::new).map_err(|e| {
        tracing::error!("failed to open output file: {filename}");
        MjolnirError::io(filename, e)
    })
}

fn open(filename: &str) -> Result<BufReader<File>> {
    File::open(filename).map(BufReader::new).map_err(|e| {
        tracing::error!("failed to open input file: {filename}");
        MjolnirError::io(filename, e)
    })
}

fn write_all(file: &mut impl Write, bytes: &[u8], filename: &str) -> Result<()> {
    file.write_all(bytes)
        .map_err(|e| MjolnirError::io(filename, e))
}

fn read_u32(file: &mut impl Read, filename: &str) -> Result<u32> {
    let mut b = [0u8; 4];
    file.read_exact(&mut b)
        .map_err(|e| MjolnirError::io(filename, e))?;
    Ok(u32::from_le_bytes(b))
}

fn read_records<T: Pod>(file: &mut impl Read, count: usize, filename: &str) -> Result<Vec<T>> {
    let mut v = vec![T::zeroed(); count];
    file.read_exact(bytemuck::cast_slice_mut(&mut v))
        .map_err(|e| MjolnirError::io(filename, e))?;
    Ok(v)
}

/// Count followed by the keyed records.
fn write_multimap<T: Pod>(filename: &str, map: &MultiMap<T>, pad: usize) -> Result<()> {
    let mut file = create(filename)?;
    let mut buf = Vec::with_capacity(4 + map.len() * keyed_size::<T>(pad));
    buf.extend_from_slice(&(map.len() as u32).to_le_bytes());
    for (key, value) in map.iter() {
        encode_keyed(&mut buf, key, value, pad);
    }
    write_all(&mut file, &buf, filename)?;
    file.flush().map_err(|e| MjolnirError::io(filename, e))
}

fn read_multimap<T: Pod>(filename: &str, map: &mut MultiMap<T>, pad: usize) -> Result<()> {
    let mut file = open(filename)?;
    let count = read_u32(&mut file, filename)? as usize;
    for (key, value) in read_keyed::<T>(&mut file, count, pad, filename)? {
        map.insert(key, value);
    }
    Ok(())
}

/// Like C++, the via ids are stored as `uint32_t` (truncated).
fn write_viaset(filename: &str, via_set: &ViaSet) -> Result<()> {
    let mut file = create(filename)?;
    let mut vias: Vec<u64> = via_set.iter().copied().collect();
    vias.sort_unstable();
    let via_vector: Vec<u32> = vias.into_iter().map(|v| v as u32).collect();
    write_all(
        &mut file,
        &(via_vector.len() as u32).to_le_bytes(),
        filename,
    )?;
    write_all(&mut file, bytemuck::cast_slice(&via_vector), filename)?;
    file.flush().map_err(|e| MjolnirError::io(filename, e))
}

fn read_viaset(filename: &str, via_set: &mut ViaSet) -> Result<()> {
    let mut file = open(filename)?;
    let count = read_u32(&mut file, filename)? as usize;
    via_set.extend(
        read_records::<u32>(&mut file, count, filename)?
            .into_iter()
            .map(u64::from),
    );
    Ok(())
}

fn write_way_refs(filename: &str, way_refs: &OSMStringMap) -> Result<()> {
    let mut file = create(filename)?;
    let mut refs: Vec<(u64, u32)> = way_refs.iter().map(|(&k, &v)| (k, v)).collect();
    refs.sort_unstable();
    let mut buf = Vec::with_capacity(4 + refs.len() * 16);
    buf.extend_from_slice(&(refs.len() as u32).to_le_bytes());
    for (key, value) in &refs {
        encode_keyed(&mut buf, *key, value, 4);
    }
    write_all(&mut file, &buf, filename)?;
    file.flush().map_err(|e| MjolnirError::io(filename, e))
}

fn read_way_refs(filename: &str, way_refs: &mut OSMStringMap) -> Result<()> {
    let mut file = open(filename)?;
    let count = read_u32(&mut file, filename)? as usize;
    for (key, value) in read_keyed::<u32>(&mut file, count, 4, filename)? {
        way_refs.insert(key, value);
    }
    Ok(())
}

/// `write_node_names` / `write_unique_names`: the count, the lengths (with the terminator),
/// the buffer size and the NUL-terminated strings, skipping the empty name at index 0.
fn write_names(filename: &str, names: &UniqueNames) -> Result<()> {
    let mut file = create(filename)?;
    let name_count = names.size() as u32;
    let mut lengths: Vec<u32> = Vec::with_capacity(name_count as usize);
    let mut namebuf: Vec<u8> = Vec::new();
    for n in 0..name_count {
        let s = names.name_bytes(n + 1);
        lengths.push(s.len() as u32 + 1);
        namebuf.extend_from_slice(s);
        namebuf.push(0);
    }
    write_all(&mut file, &name_count.to_le_bytes(), filename)?;
    write_all(&mut file, bytemuck::cast_slice(&lengths), filename)?;
    write_all(&mut file, &(namebuf.len() as u32).to_le_bytes(), filename)?;
    write_all(&mut file, &namebuf, filename)?;
    file.flush().map_err(|e| MjolnirError::io(filename, e))
}

fn read_names(filename: &str, names: &mut UniqueNames) -> Result<()> {
    let mut file = open(filename)?;
    let count = read_u32(&mut file, filename)? as usize;
    let lengths = read_records::<u32>(&mut file, count, filename)?;
    let bufsize = read_u32(&mut file, filename)? as usize;
    let namebuf = read_records::<u8>(&mut file, bufsize, filename)?;
    let mut offset = 0usize;
    for &len in &lengths {
        let rest = namebuf.get(offset..).unwrap_or(&[]);
        let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
        let name = &rest[..end];
        names.index_bytes(name);
        offset += len as usize;
        if name.len() + 1 != len as usize {
            tracing::error!(
                "name {} length should be {len}",
                String::from_utf8_lossy(name)
            );
        }
    }
    Ok(())
}

/// The OSM data gathered while parsing, shared by the later build stages.
#[derive(Debug, Default)]
pub struct OSMData {
    /// The largest/newest changeset id encountered when parsing OSM data.
    pub max_changeset_id_: u64,
    /// Highest way id seen while parsing. Synthetic ids are assigned above it.
    pub max_way_id: u64,
    /// Highest node id seen. Synthetic ids are assigned above it.
    pub max_node_id: u64,
    pub osm_node_count: u64,
    pub osm_way_count: u64,
    pub osm_way_node_count: u64,
    pub node_count: u64,
    pub edge_count: u64,
    pub node_ref_count: u64,
    pub node_name_count: u64,
    pub node_exit_to_count: u64,
    pub node_linguistic_count: u64,

    /// Simple restrictions keyed by from-way id.
    pub restrictions: RestrictionsMultiMap,
    /// Via node ids of restrictions.
    pub via_set: ViaSet,
    /// Access restrictions keyed by way id.
    pub access_restrictions: AccessRestrictionsMultiMap,
    /// Bike route relations keyed by way id.
    pub bike_relations: BikeMultiMap,
    /// Area relation members keyed by relation id.
    pub area_relations: AreaMultiMap,
    /// Way id → route relation refs with direction (forward).
    pub way_ref: OSMStringMap,
    /// Way id → route relation refs with direction (reverse).
    pub way_ref_rev: OSMStringMap,
    /// Names of nodes (exit_to, ref, name).
    pub node_names: UniqueNames,
    /// Names, refs and every other way string.
    pub name_offset_map: UniqueNames,
    /// Lane connectivity keyed by to-way id.
    pub lane_connectivity_map: OSMLaneConnectivityMultiMap,
    pub pronunciations: LinguisticMultiMap,
    pub langs: LinguisticMultiMap,
    pub conditional_speeds: ConditionalSpeedLimitsMultiMap,

    pub initialized: bool,
}

impl OSMData {
    pub fn new() -> Self {
        Self::default()
    }

    fn counts(&mut self) -> [&mut u64; 12] {
        [
            &mut self.max_changeset_id_,
            &mut self.osm_node_count,
            &mut self.osm_way_count,
            &mut self.osm_way_node_count,
            &mut self.node_count,
            &mut self.edge_count,
            &mut self.node_ref_count,
            &mut self.node_name_count,
            &mut self.node_exit_to_count,
            &mut self.node_linguistic_count,
            &mut self.max_way_id,
            &mut self.max_node_id,
        ]
    }

    /// `write_to_temp_files`. Like C++, `tile_dir` is prefixed verbatim, so it should end with
    /// a separator.
    pub fn write_to_temp_files(&mut self, tile_dir: &str) -> Result<()> {
        tracing::info!("Write OSMData to temp files");
        let countfile = format!("{tile_dir}{COUNT_FILE}");
        let mut file = create(&countfile)?;
        let mut counts = Vec::with_capacity(96);
        for c in self.counts() {
            counts.extend_from_slice(&c.to_le_bytes());
        }
        write_all(&mut file, &counts, &countfile)?;
        file.flush().map_err(|e| MjolnirError::io(&countfile, e))?;
        drop(file);

        let p = |f: &str| format!("{tile_dir}{f}");
        write_multimap(&p(RESTRICTIONS_FILE), &self.restrictions, 0)?;
        write_viaset(&p(VIASET_FILE), &self.via_set)?;
        write_multimap(&p(ACCESS_RESTRICTIONS_FILE), &self.access_restrictions, 0)?;
        write_multimap(&p(BIKE_RELATIONS_FILE), &self.bike_relations, 4)?;
        write_multimap(&p(AREA_RELATIONS_FILE), &self.area_relations, 0)?;
        write_way_refs(&p(WAY_REF_FILE), &self.way_ref)?;
        write_way_refs(&p(WAY_REF_REV_FILE), &self.way_ref_rev)?;
        write_names(&p(NODE_NAMES_FILE), &self.node_names)?;
        write_names(&p(UNIQUE_NAMES_FILE), &self.name_offset_map)?;
        write_multimap(&p(LANE_CONNECTIVITY_FILE), &self.lane_connectivity_map, 0)?;
        write_multimap(&p(PRONUNCIATION_FILE), &self.pronunciations, 0)?;
        write_multimap(&p(LANGUAGE_FILE), &self.langs, 0)?;
        write_multimap(
            &p(CONDITIONAL_SPEED_LIMIT_FILE),
            &self.conditional_speeds,
            0,
        )?;
        tracing::info!("Done");
        Ok(())
    }

    /// `read_from_temp_files`: appends a separator to `tile_dir` when missing. Sets
    /// `initialized` on success.
    pub fn read_from_temp_files(&mut self, tile_dir: &str) -> Result<()> {
        tracing::info!("Read OSMData from temp files");
        let mut dir = tile_dir.to_string();
        if !dir.ends_with(MAIN_SEPARATOR) {
            dir.push(MAIN_SEPARATOR);
        }
        let countfile = format!("{dir}{COUNT_FILE}");
        let mut file = open(&countfile)?;
        let mut buf = [0u8; 96];
        file.read_exact(&mut buf)
            .map_err(|e| MjolnirError::io(&countfile, e))?;
        for (i, c) in self.counts().into_iter().enumerate() {
            *c = u64::from_le_bytes(buf[i * 8..i * 8 + 8].try_into().unwrap_or_default());
        }

        let p = |f: &str| format!("{dir}{f}");
        let status = (|| -> Result<()> {
            read_multimap(&p(RESTRICTIONS_FILE), &mut self.restrictions, 0)?;
            read_viaset(&p(VIASET_FILE), &mut self.via_set)?;
            read_multimap(
                &p(ACCESS_RESTRICTIONS_FILE),
                &mut self.access_restrictions,
                0,
            )?;
            read_multimap(&p(BIKE_RELATIONS_FILE), &mut self.bike_relations, 4)?;
            read_multimap(&p(AREA_RELATIONS_FILE), &mut self.area_relations, 0)?;
            read_way_refs(&p(WAY_REF_FILE), &mut self.way_ref)?;
            read_way_refs(&p(WAY_REF_REV_FILE), &mut self.way_ref_rev)?;
            read_names(&p(NODE_NAMES_FILE), &mut self.node_names)?;
            read_names(&p(UNIQUE_NAMES_FILE), &mut self.name_offset_map)?;
            read_multimap(
                &p(LANE_CONNECTIVITY_FILE),
                &mut self.lane_connectivity_map,
                0,
            )?;
            read_multimap(&p(PRONUNCIATION_FILE), &mut self.pronunciations, 0)?;
            read_multimap(&p(LANGUAGE_FILE), &mut self.langs, 0)?;
            read_multimap(
                &p(CONDITIONAL_SPEED_LIMIT_FILE),
                &mut self.conditional_speeds,
                0,
            )
        })();
        tracing::info!("Done");
        self.initialized = status.is_ok();
        status
    }

    /// `read_from_unique_names_file`: only the unique names (`tile_dir` prefixed verbatim).
    pub fn read_from_unique_names_file(&mut self, tile_dir: &str) -> Result<()> {
        tracing::info!("Read OSMData unique_names from temp file");
        let status = read_names(
            &format!("{tile_dir}{UNIQUE_NAMES_FILE}"),
            &mut self.name_offset_map,
        );
        tracing::info!("Done");
        status
    }

    /// `add_to_name_map`: record a route relation's `reference|Direction` for a member way when
    /// the direction is a cardinal one.
    pub fn add_to_name_map(
        &mut self,
        member_id: u64,
        direction: &str,
        reference: &str,
        forward: bool,
    ) {
        let mut dir = direction.to_ascii_lowercase();
        if let Some(first) = dir.get(0..1) {
            let upper = first.to_ascii_uppercase();
            dir.replace_range(0..1, &upper);
        }

        let cardinal = ["North", "South", "East", "West"];
        if cardinal
            .iter()
            .any(|c| dir.starts_with(&format!("{c} (")) || dir == *c)
        {
            let map = if forward {
                &mut self.way_ref
            } else {
                &mut self.way_ref_rev
            };
            let value = match map.get(&member_id) {
                Some(&idx) => {
                    let r = self.name_offset_map.name(idx).to_string();
                    format!("{r};{reference}|{dir}")
                }
                None => format!("{reference}|{dir}"),
            };
            let idx = self.name_offset_map.index(&value);
            let map = if forward {
                &mut self.way_ref
            } else {
                &mut self.way_ref_rev
            };
            map.insert(member_id, idx);
        }
    }

    /// `cleanup_temp_files` (`tile_dir` prefixed verbatim).
    pub fn cleanup_temp_files(tile_dir: &str) {
        for f in [
            COUNT_FILE,
            RESTRICTIONS_FILE,
            VIASET_FILE,
            ACCESS_RESTRICTIONS_FILE,
            BIKE_RELATIONS_FILE,
            AREA_RELATIONS_FILE,
            WAY_REF_FILE,
            WAY_REF_REV_FILE,
            NODE_NAMES_FILE,
            UNIQUE_NAMES_FILE,
            LANE_CONNECTIVITY_FILE,
            PRONUNCIATION_FILE,
            LANGUAGE_FILE,
            CONDITIONAL_SPEED_LIMIT_FILE,
        ] {
            let path = format!("{tile_dir}{f}");
            if std::path::Path::new(&path).exists() {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}
