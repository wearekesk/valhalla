//! Port of `valhalla/mjolnir/graphtilebuilder.h` / `src/mjolnir/graphtilebuilder.cc`.
//!
//! The builder holds an owned, mutable copy of the existing tile (the C++ class derives from
//! `GraphTile` and mutates its memory through `node()`, `directededge()`, ...), the per-section
//! builder vectors, and serializes every section in C++ order with C++ padding. The tile data
//! after the header is hashed with MD5 and folded into the header checksum exactly as
//! `tile_ostream::finalize` does.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use baldr::bounding_circle::{DiscretizedBoundingCircle, K_MAX_CIRCLE_BBOX};
use baldr::edge_info::{EdgeInfo, K_MAX_NAMES_PER_EDGE, NameInfo, tagged_value_size};
use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::{K_BIN_COUNT, K_BINS_DIM};
use baldr::graphconstants::{K_TILE_HASH_BITS, TaggedValue, Use};
use baldr::predicted_speeds::K_COEFFICIENT_COUNT;
use baldr::sign::SignType;
use baldr::{
    AccessRestriction, Admin, DirectedEdge, DirectedEdgeExt, GraphId, GraphTile, GraphTileHeader,
    Landmark, LaneConnectivity, NodeInfo, NodeTransition, Sign, SignInfo, TileHierarchy,
    TransitDeparture, TransitRoute, TransitSchedule, TransitStop, TurnLanes,
};
use bytes::Bytes;
use md5::{Digest, Md5};
use midgard::{DistanceApproximator, PointLL};

use crate::complexrestrictionbuilder::ComplexRestrictionBuilder;
use crate::edgeinfobuilder::EdgeInfoBuilder;
use crate::error::{MjolnirError, Result};
use crate::util::{BuildStats, Counter};

/// `edge_tuple`: (edge index, lower node, higher node).
pub type EdgeTuple = (u32, GraphId, GraphId);
/// `bins_t`: per-bin edge ids with optional bounding circles.
pub type Bins = [Vec<(GraphId, DiscretizedBoundingCircle)>; K_BIN_COUNT];
/// `tweeners_t`: bins destined for other (highest level) tiles.
pub type Tweeners = HashMap<GraphId, Bins>;

const HEADER_SIZE: usize = std::mem::size_of::<GraphTileHeader>();

/// An empty set of bins.
pub fn empty_bins() -> Bins {
    std::array::from_fn(|_| Vec::new())
}

/// `fold_md5`: folds the 128-bit MD5 digest into 64 bits (`std::hash<uint64_t>` is the identity).
pub fn fold_md5(digest: &[u8; 16]) -> u64 {
    let mut lo = 0u64;
    let mut hi = 0u64;
    for i in 0..8 {
        lo = (lo << 8) | u64::from(digest[i]);
        hi = (hi << 8) | u64::from(digest[8 + i]);
    }
    lo ^ hi
        .wrapping_add(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(lo << 12)
        .wrapping_add(lo >> 4)
}

/// The 48-bit data hash of a tile body (everything after the header).
pub fn tile_data_hash(body: &[u8]) -> u64 {
    let digest: [u8; 16] = Md5::digest(body).into();
    fold_md5(&digest) & ((1u64 << K_TILE_HASH_BITS) - 1)
}

/// `tile_ostream`: stamps the body hash into the header (keeping its build id) and writes the
/// tile through a temp file renamed into place.
pub fn write_tile_file(path: &Path, header: &mut GraphTileHeader, body: &[u8]) -> Result<()> {
    let tile_hash = tile_data_hash(body);
    header.set_raw_checksum((u64::from(header.build_id()) << K_TILE_HASH_BITS) | tile_hash);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| MjolnirError::io(parent.display().to_string(), e))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(
        format!(
            "_{}_{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        )
        .replace(['(', ')'], ""),
    );
    let tmp = PathBuf::from(tmp);
    let mut data = Vec::with_capacity(HEADER_SIZE + body.len());
    data.extend_from_slice(bytemuck::bytes_of(header));
    data.extend_from_slice(body);
    std::fs::write(&tmp, &data).map_err(|e| MjolnirError::io(tmp.display().to_string(), e))?;
    std::fs::rename(&tmp, path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
    Ok(())
}

/// Path of a tile within `tile_dir` (`GraphTile::FileSuffix`).
pub fn tile_path(tile_dir: &Path, graphid: GraphId) -> Result<PathBuf> {
    Ok(tile_dir.join(GraphTile::file_suffix(
        graphid.tile_base(),
        SUFFIX_NON_COMPRESSED,
        None,
    )?))
}

/// Reads a tile from `tile_dir` (`.gph`, then `.gph.gz`), `None` if neither exists.
pub fn read_tile(tile_dir: &Path, graphid: GraphId) -> Result<Option<GraphTile>> {
    // GraphTile::Create logs and gives no tile for an invalid id or level
    if !graphid.is_valid() || graphid.level() > u32::from(TileHierarchy::get_max_level()) {
        tracing::error!(
            "Failed to build GraphTile. Error: GraphId is invalid or its level exceeds the max level"
        );
        return Ok(None);
    }
    let path = tile_path(tile_dir, graphid)?;
    match std::fs::read(&path) {
        Ok(data) => Ok(Some(GraphTile::new(
            graphid.tile_base(),
            Bytes::from(data),
        )?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut gz = path.into_os_string();
            gz.push(".gz");
            match std::fs::read(&gz) {
                Ok(data) => Ok(Some(GraphTile::from_compressed(
                    graphid.tile_base(),
                    &data,
                )?)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(MjolnirError::io(PathBuf::from(gz).display().to_string(), e)),
            }
        }
        Err(e) => Err(MjolnirError::io(path.display().to_string(), e)),
    }
}

/// Byte offsets of the sections the C++ builder can mutate in place.
#[derive(Debug, Clone, Copy, Default)]
struct BaseLayout {
    nodes: usize,
    transitions: usize,
    edges: usize,
    ext_edges: usize,
    access: usize,
    signs: usize,
    turnlanes: usize,
}

/// Owned, 8-byte aligned copy of the existing tile memory.
#[derive(Debug, Clone, Default)]
struct BaseMemory {
    words: Vec<u64>,
    len: usize,
}

impl BaseMemory {
    fn new(data: &[u8]) -> Self {
        let mut words = vec![0u64; data.len().div_ceil(8)];
        bytemuck::cast_slice_mut::<u64, u8>(&mut words)[..data.len()].copy_from_slice(data);
        Self {
            words,
            len: data.len(),
        }
    }
    fn bytes(&self) -> &[u8] {
        &bytemuck::cast_slice::<u64, u8>(&self.words)[..self.len]
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        let len = self.len;
        &mut bytemuck::cast_slice_mut::<u64, u8>(&mut self.words)[..len]
    }
}

/// Builds or rewrites a graph tile.
#[derive(Debug)]
pub struct GraphTileBuilder {
    tile_dir: PathBuf,
    tile: Option<GraphTile>,
    base: BaseMemory,
    layout: BaseLayout,

    header_builder: GraphTileHeader,
    nodes_builder: Vec<NodeInfo>,
    directededges_builder: Vec<DirectedEdge>,
    directededges_ext_builder: Vec<DirectedEdgeExt>,
    transitions_builder: Vec<NodeTransition>,
    departure_builder: Vec<TransitDeparture>,
    stop_builder: Vec<TransitStop>,
    route_builder: Vec<TransitRoute>,
    schedule_builder: Vec<TransitSchedule>,
    access_restriction_builder: Vec<AccessRestriction>,
    signs_builder: Vec<Sign>,
    admins_builder: Vec<Admin>,
    admin_info_offset_map: HashMap<String, usize>,
    complex_restriction_forward_builder: Vec<ComplexRestrictionBuilder>,
    complex_restriction_reverse_builder: Vec<ComplexRestrictionBuilder>,

    edge_info_offset: usize,
    edge_offset_map: HashMap<EdgeTuple, usize>,
    /// edge info offset → index into `edgeinfo_list`
    edgeinfo_offset_map: HashMap<u32, usize>,
    edgeinfo_list: Vec<EdgeInfoBuilder>,

    text_list_offset: u32,
    text_offset_map: HashMap<Vec<u8>, u32>,
    textlistbuilder: Vec<Vec<u8>>,

    lane_connectivity_builder: Vec<LaneConnectivity>,
    turnlanes_builder: Vec<TurnLanes>,
    speed_profile_offset_builder: Vec<u32>,
    speed_profile_builder: Vec<i16>,
    speed_profile_index: HashMap<[i16; K_COEFFICIENT_COUNT as usize], u32>,
    lane_connectivity_offset: u32,
}

fn edge_tuple(edgeindex: u32, nodea: GraphId, nodeb: GraphId) -> EdgeTuple {
    if nodea < nodeb {
        (edgeindex, nodea, nodeb)
    } else {
        (edgeindex, nodeb, nodea)
    }
}

fn deserialize_restrictions(bytes: &[u8]) -> Vec<ComplexRestrictionBuilder> {
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let Some(r) = baldr::ComplexRestrictionRef::parse(&bytes[offset..]) else {
            break;
        };
        out.push(ComplexRestrictionBuilder::from_ref(&r));
        offset += r.size_of();
    }
    out
}

fn out_of_bounds(what: &str) -> MjolnirError {
    MjolnirError::Runtime(what.to_string())
}

impl GraphTileBuilder {
    /// `GraphTileBuilder(tile_dir, graphid, deserialize, serialize_turn_lanes)`.
    pub fn new(
        tile_dir: impl AsRef<Path>,
        graphid: GraphId,
        deserialize: bool,
        serialize_turn_lanes: bool,
    ) -> Result<Self> {
        let tile_dir = tile_dir.as_ref().to_path_buf();
        let tile = read_tile(&tile_dir, graphid)?;
        let mut b = Self {
            tile_dir,
            tile: None,
            base: BaseMemory::default(),
            layout: BaseLayout::default(),
            header_builder: GraphTileHeader::default(),
            nodes_builder: Vec::new(),
            directededges_builder: Vec::new(),
            directededges_ext_builder: Vec::new(),
            transitions_builder: Vec::new(),
            departure_builder: Vec::new(),
            stop_builder: Vec::new(),
            route_builder: Vec::new(),
            schedule_builder: Vec::new(),
            access_restriction_builder: Vec::new(),
            signs_builder: Vec::new(),
            admins_builder: Vec::new(),
            admin_info_offset_map: HashMap::new(),
            complex_restriction_forward_builder: Vec::new(),
            complex_restriction_reverse_builder: Vec::new(),
            edge_info_offset: 0,
            edge_offset_map: HashMap::new(),
            edgeinfo_offset_map: HashMap::new(),
            edgeinfo_list: Vec::new(),
            text_list_offset: 0,
            text_offset_map: HashMap::new(),
            textlistbuilder: Vec::new(),
            lane_connectivity_builder: Vec::new(),
            turnlanes_builder: Vec::new(),
            speed_profile_offset_builder: Vec::new(),
            speed_profile_builder: Vec::new(),
            speed_profile_index: HashMap::new(),
            lane_connectivity_offset: 0,
        };
        if let Some(t) = &tile {
            b.header_builder = *t.header();
            b.base = BaseMemory::new(t.bytes());
            let start = t.bytes().as_ptr() as usize;
            let off = |p: *const u8| p as usize - start;
            b.layout = BaseLayout {
                nodes: off(t.nodes().as_ptr().cast()),
                transitions: off(t.transitions().as_ptr().cast()),
                edges: off(t.directed_edges().as_ptr().cast()),
                ext_edges: off(t.ext_directed_edges().as_ptr().cast()),
                access: off(t.access_restrictions().as_ptr().cast()),
                signs: off(t.signs().as_ptr().cast()),
                turnlanes: off(t.turnlanes().as_ptr().cast()),
            };
        }
        b.tile = tile;
        b.header_builder.set_graphid(graphid);

        if !deserialize {
            b.textlistbuilder.push(Vec::new());
            b.text_offset_map.insert(Vec::new(), 0);
            b.text_list_offset = 1;
            b.add_admin("None", "None", "", "");
            return Ok(b);
        }
        let Some(t) = b.tile.clone() else {
            return Err(MjolnirError::Runtime(format!(
                "GraphTileBuilder: no tile {graphid} to deserialize"
            )));
        };
        b.deserialize(&t, serialize_turn_lanes)?;
        Ok(b)
    }

    fn deserialize(&mut self, t: &GraphTile, serialize_turn_lanes: bool) -> Result<()> {
        // offset -> name info, first insert wins (std::set semantics)
        let mut name_info: BTreeMap<u32, NameInfo> = BTreeMap::new();
        let insert = |ni: NameInfo, m: &mut BTreeMap<u32, NameInfo>| {
            m.entry(ni.name_offset()).or_insert(ni);
        };
        insert(NameInfo::new(0, 0, false, false), &mut name_info);
        let off = |o: u32| NameInfo::new(o, 0, false, false);

        self.nodes_builder = t.nodes().to_vec();
        self.transitions_builder = t.transitions().to_vec();
        self.directededges_builder = t.directed_edges().to_vec();
        if t.header().has_ext_directededge() {
            self.directededges_ext_builder = t.ext_directed_edges().to_vec();
        }
        self.access_restriction_builder = t.access_restrictions().to_vec();
        for d in t.transit_departures() {
            self.departure_builder.push(*d);
            insert(off(d.headsign_offset()), &mut name_info);
        }
        for s in t.transit_stops() {
            self.stop_builder.push(*s);
            insert(off(s.one_stop_offset()), &mut name_info);
            insert(off(s.name_offset()), &mut name_info);
        }
        for r in t.transit_routes() {
            self.route_builder.push(*r);
            for o in [
                r.one_stop_offset(),
                r.op_by_onestop_id_offset(),
                r.op_by_name_offset(),
                r.op_by_website_offset(),
                r.short_name_offset(),
                r.long_name_offset(),
                r.desc_offset(),
            ] {
                insert(off(o), &mut name_info);
            }
        }
        self.schedule_builder = t.transit_schedules().to_vec();
        for s in t.signs() {
            insert(off(s.text_offset()), &mut name_info);
            self.signs_builder.push(Sign::new(
                s.index(),
                s.sign_type(),
                s.is_route_num_type(),
                s.tagged(),
                s.text_offset(),
            ));
        }
        for tl in t.turnlanes() {
            if serialize_turn_lanes {
                insert(off(tl.text_offset()), &mut name_info);
            }
            self.turnlanes_builder
                .push(TurnLanes::new(tl.edgeindex(), tl.text_offset()));
        }
        for a in t.admins() {
            self.admins_builder.push(*a);
            insert(off(a.country_offset()), &mut name_info);
            insert(off(a.state_offset()), &mut name_info);
        }

        let mut edge_info_offsets: BTreeMap<u32, u32> = BTreeMap::new();
        for e in &self.directededges_builder {
            edge_info_offsets.insert(e.edgeinfo_offset() as u32, e.length());
        }
        self.edge_info_offset = 0;
        self.edgeinfo_offset_map.clear();
        for (&offset, &length) in &edge_info_offsets {
            if offset as usize != self.edge_info_offset {
                tracing::error!(
                    "GraphTileBuilder TileID: {} offset stored in directed edge: = {offset} current ei offset= {}",
                    t.header().graphid().tileid(),
                    self.edge_info_offset
                );
                return Err(MjolnirError::Runtime(
                    "EdgeInfo offsets incorrect when reading GraphTile".into(),
                ));
            }
            let record = t
                .edgeinfo_bytes()
                .get(offset as usize..)
                .ok_or_else(|| out_of_bounds("edgeinfo offset out of bounds"))?;
            let ei = EdgeInfo::new(record, t.textlist())?;
            let mut eib = EdgeInfoBuilder::new();
            eib.set_wayid(ei.wayid());
            eib.set_mean_elevation(ei.mean_elevation());
            eib.set_bike_network(ei.bike_network());
            eib.set_speed_limit(ei.speed_limit());
            for nm in 0..ei.name_count() {
                let info = ei.get_name_info(nm as u8)?;
                insert(info, &mut name_info);
                eib.add_name_info(info);
            }
            eib.set_encoded_shape(ei.encoded_shape());
            if ei.has_elevation() {
                eib.set_encoded_elevation(ei.encoded_elevation(length).0);
            }
            self.edge_info_offset += eib.size_of();
            self.edgeinfo_list.push(eib);
            self.edgeinfo_offset_map
                .insert(offset, self.edgeinfo_list.len() - 1);
        }

        let textlist = t.textlist();
        let entries: Vec<NameInfo> = name_info.into_values().collect();
        for (i, ni) in entries.iter().enumerate() {
            let start = ni.name_offset() as usize;
            let width = if let Some(next) = entries.get(i + 1) {
                next.name_offset() as usize - start
            } else if ni.tagged() {
                tagged_value_size(textlist.get(start..).unwrap_or(&[]))?
            } else {
                textlist.len() - start
            };
            let text = textlist
                .get(start..start + width.saturating_sub(1))
                .ok_or_else(|| out_of_bounds("text list entry out of bounds"))?
                .to_vec();
            self.text_list_offset += text.len() as u32 + 1;
            self.text_offset_map
                .entry(text.clone())
                .or_insert(ni.name_offset());
            self.textlistbuilder.push(text);
        }

        self.lane_connectivity_builder = t.lane_connectivity().to_vec();
        self.lane_connectivity_offset =
            (self.lane_connectivity_builder.len() * std::mem::size_of::<LaneConnectivity>()) as u32;
        self.complex_restriction_forward_builder =
            deserialize_restrictions(t.complex_restriction_bytes(true));
        self.complex_restriction_reverse_builder =
            deserialize_restrictions(t.complex_restriction_bytes(false));
        Ok(())
    }

    /// The tile this builder was created from (as read from disk), if any.
    pub fn tile(&self) -> Option<&GraphTile> {
        self.tile.as_ref()
    }

    /// The header of the existing tile (`header_` in C++).
    pub fn header(&self) -> Option<&GraphTileHeader> {
        self.tile.as_ref().map(GraphTile::header)
    }

    fn base_nodecount(&self) -> usize {
        self.header().map_or(0, |h| h.nodecount() as usize)
    }
    fn base_edgecount(&self) -> usize {
        self.header().map_or(0, |h| h.directededgecount() as usize)
    }

    pub fn tile_dir(&self) -> &Path {
        &self.tile_dir
    }

    /// `StoreTileData`: serializes all builders and writes the tile.
    pub fn store_tile_data(&mut self) -> Result<()> {
        let path = tile_path(&self.tile_dir, self.header_builder.graphid())?;
        self.store_tile_data_to(&path)
    }

    /// `StoreTileData` writing to `path` instead of the tile's own location (used to stage
    /// rewritten tiles until a whole stage is done, so readers only ever see the input tiles).
    pub fn store_tile_data_to(&mut self, path: &Path) -> Result<()> {
        let path = path.to_path_buf();
        let mut out: Vec<u8> = Vec::new();
        let h = &mut self.header_builder;

        h.set_nodecount(self.nodes_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.nodes_builder));
        h.set_transitioncount(self.transitions_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.transitions_builder));
        h.set_directededgecount(self.directededges_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.directededges_builder));
        if !self.directededges_ext_builder.is_empty() {
            if self.directededges_ext_builder.len() == self.directededges_builder.len() {
                h.set_has_ext_directededge(true);
                out.extend_from_slice(bytemuck::cast_slice(&self.directededges_ext_builder));
            } else {
                tracing::error!("DirectedEdge extended attributes not same size as directed edges");
            }
        }

        h.set_access_restriction_count(self.access_restriction_builder.len() as u32);
        crate::cxx::sort_by(
            &mut self.access_restriction_builder,
            AccessRestriction::cpp_cmp,
        );
        out.extend_from_slice(bytemuck::cast_slice(&self.access_restriction_builder));

        h.set_departurecount(self.departure_builder.len() as u32)?;
        // TransitDeparture::operator<: line id, type, departure time, trip id
        crate::cxx::sort_by_less(&mut self.departure_builder, |a, b| {
            (
                a.lineid(),
                a.departure_type(),
                a.departure_time(),
                a.tripid(),
            ) < (
                b.lineid(),
                b.departure_type(),
                b.departure_time(),
                b.tripid(),
            )
        });
        out.extend_from_slice(bytemuck::cast_slice(&self.departure_builder));
        h.set_stopcount(self.stop_builder.len() as u32)?;
        out.extend_from_slice(bytemuck::cast_slice(&self.stop_builder));
        h.set_routecount(self.route_builder.len() as u32)?;
        out.extend_from_slice(bytemuck::cast_slice(&self.route_builder));
        h.set_schedulecount(self.schedule_builder.len() as u32)?;
        out.extend_from_slice(bytemuck::cast_slice(&self.schedule_builder));
        h.set_transfercount(0)?;

        self.signs_builder.sort_by(Sign::cpp_cmp);
        h.set_signcount(self.signs_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.signs_builder));

        h.set_turnlane_count(self.turnlanes_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.turnlanes_builder));

        h.set_admincount(self.admins_builder.len() as u32);
        out.extend_from_slice(bytemuck::cast_slice(&self.admins_builder));

        h.set_complex_restriction_forward_offset((HEADER_SIZE + out.len()) as u32);
        let mut forward_size = 0u32;
        for cr in &self.complex_restriction_forward_builder {
            cr.write_to(&mut out);
            forward_size += cr.size_of() as u32;
        }
        h.set_complex_restriction_reverse_offset(
            h.complex_restriction_forward_offset() + forward_size,
        );
        let mut reverse_size = 0u32;
        for cr in &self.complex_restriction_reverse_builder {
            cr.write_to(&mut out);
            reverse_size += cr.size_of() as u32;
        }

        let current = out.len();
        h.set_edgeinfo_offset(h.complex_restriction_reverse_offset() + reverse_size);
        for ei in &self.edgeinfo_list {
            ei.write_to(&mut out);
        }
        let edge_info_size = (out.len() - current) as u32;

        h.set_textlist_offset(h.edgeinfo_offset() + edge_info_size);
        for text in &self.textlistbuilder {
            out.extend_from_slice(text);
            out.push(0);
        }
        let padding = (8 - out.len() % 8) % 8;
        out.extend(std::iter::repeat_n(0u8, padding));

        h.set_lane_connectivity_offset(
            h.textlist_offset() + self.text_list_offset + padding as u32,
        );
        crate::cxx::sort_by_less(&mut self.lane_connectivity_builder, |a, b| a.to() < b.to());
        out.extend_from_slice(bytemuck::cast_slice(&self.lane_connectivity_builder));
        h.set_end_offset(
            h.lane_connectivity_offset()
                + (self.lane_connectivity_builder.len() * std::mem::size_of::<LaneConnectivity>())
                    as u32,
        );
        let curr = (out.len() + HEADER_SIZE) as u32;
        if h.end_offset() != curr {
            tracing::error!(
                "Mismatch in end offset {} vs in_mem stream {curr} padding = {padding}",
                h.end_offset()
            );
        }
        write_tile_file(&path, &mut self.header_builder, &out)
    }

    /// The base bytes with the C++-mutable sections as currently edited.
    fn base_bytes(&self) -> &[u8] {
        self.base.bytes()
    }

    /// `Update(nodes, directededges)`: rewrites nodes and edges, keeping the rest of the tile.
    pub fn update(&mut self, nodes: &[NodeInfo], directededges: &[DirectedEdge]) -> Result<()> {
        let header = *self
            .header()
            .ok_or_else(|| out_of_bounds("GraphTileBuilder::Update - no tile"))?;
        let path = tile_path(&self.tile_dir, header.graphid())?;
        if nodes.len() != header.nodecount() as usize {
            return Err(MjolnirError::Runtime(
                "GraphTileBuilder::Update - node count has changed".into(),
            ));
        }
        if directededges.len() != header.directededgecount() as usize {
            return Err(MjolnirError::Runtime(
                "GraphTileBuilder::Update - directed edge count has changed".into(),
            ));
        }
        let base = self.base_bytes();
        let mut out = Vec::with_capacity(base.len());
        out.extend_from_slice(bytemuck::cast_slice(nodes));
        out.extend_from_slice(&base[self.layout.transitions..self.layout.edges]);
        out.extend_from_slice(bytemuck::cast_slice(directededges));
        out.extend_from_slice(&base[self.layout.access..header.end_offset() as usize]);
        write_tile_file(&path, &mut self.header_builder, &out)
    }

    pub fn header_builder(&self) -> &GraphTileHeader {
        &self.header_builder
    }
    pub fn header_builder_mut(&mut self) -> &mut GraphTileHeader {
        &mut self.header_builder
    }

    /// `nodes()`: the node builders.
    pub fn nodes(&mut self) -> &mut Vec<NodeInfo> {
        &mut self.nodes_builder
    }
    /// `directededges()`: the directed edge builders.
    pub fn directededges(&mut self) -> &mut Vec<DirectedEdge> {
        &mut self.directededges_builder
    }
    pub fn directededges_ext(&mut self) -> &mut Vec<DirectedEdgeExt> {
        &mut self.directededges_ext_builder
    }
    pub fn transitions(&mut self) -> &mut Vec<NodeTransition> {
        &mut self.transitions_builder
    }
    pub fn nodes_ref(&self) -> &[NodeInfo] {
        &self.nodes_builder
    }
    pub fn directededges_ref(&self) -> &[DirectedEdge] {
        &self.directededges_builder
    }

    pub fn add_transit_departure(&mut self, d: TransitDeparture) {
        self.departure_builder.push(d);
    }
    pub fn add_transit_stop(&mut self, s: TransitStop) {
        self.stop_builder.push(s);
    }
    pub fn add_transit_route(&mut self, r: TransitRoute) {
        self.route_builder.push(r);
    }
    pub fn add_transit_schedule(&mut self, s: TransitSchedule) {
        self.schedule_builder.push(s);
    }
    pub fn add_access_restriction(&mut self, r: AccessRestriction) {
        self.access_restriction_builder.push(r);
    }
    /// Replaces the access restriction list.
    pub fn add_access_restrictions(&mut self, restrictions: Vec<AccessRestriction>) {
        self.access_restriction_builder = restrictions;
    }

    /// `AddSigns(idx, signs, linguistics)`.
    pub fn add_signs_with_linguistics(
        &mut self,
        idx: u32,
        signs: &[SignInfo],
        linguistics: &[Vec<u8>],
    ) {
        let process_linguistic_header = |start: u32, count: u32, index: usize| -> Vec<u8> {
            let mut updated = Vec::new();
            let mut x = start;
            while x <= count {
                let l = &linguistics[x as usize];
                let mut p = 0usize;
                // C++ walks the c_str until the first NUL
                let end = l.iter().position(|&c| c == 0).unwrap_or(l.len());
                while p < end {
                    let header = baldr::edge_info::LinguisticTextHeader::read(&l[p..]);
                    let hlen = baldr::edge_info::K_LINGUISTIC_HEADER_SIZE;
                    if usize::from(header.name_index()) == index {
                        updated.extend_from_slice(&header.stored_bytes());
                        let text_start = (p + hlen).min(l.len());
                        let text_end = l[text_start..]
                            .iter()
                            .position(|&c| c == 0)
                            .map_or(l.len(), |e| text_start + e);
                        updated.extend_from_slice(&l[text_start..text_end]);
                    }
                    p += usize::from(header.length()) + hlen;
                }
                x += 1;
            }
            updated
        };
        for (i, sign) in signs.iter().enumerate() {
            if sign.text().is_empty() {
                continue;
            }
            let offset = self.add_name(sign.text().as_bytes());
            self.signs_builder.push(Sign::new(
                idx,
                sign.type_(),
                sign.is_route_num(),
                sign.is_tagged(),
                offset,
            ));
            if sign.has_linguistic() {
                let on_node =
                    sign.type_() == SignType::JunctionName || sign.type_() == SignType::TollName;
                let count =
                    (sign.linguistic_start_index() + sign.linguistic_count()).wrapping_sub(1);
                let text = process_linguistic_header(sign.linguistic_start_index(), count, i);
                let sign_offset = self.add_name(&text);
                self.signs_builder.push(Sign::new(
                    idx,
                    SignType::Linguistic,
                    on_node,
                    true,
                    sign_offset,
                ));
            }
        }
    }

    /// `AddSigns(idx, signs)`.
    pub fn add_signs(&mut self, idx: u32, signs: &[SignInfo]) {
        for sign in signs {
            if !sign.text().is_empty() {
                let offset = self.add_name(sign.text().as_bytes());
                self.signs_builder.push(Sign::new(
                    idx,
                    sign.type_(),
                    sign.is_route_num(),
                    sign.is_tagged(),
                    offset,
                ));
            }
        }
    }

    /// `AddSigns(idx, signs)` for signs whose text is raw bytes (linguistic signs carry binary
    /// headers that a `SignInfo` string cannot hold).
    pub fn add_signs_raw(&mut self, idx: u32, signs: &[crate::tileutil::RawSign]) {
        for sign in signs {
            if !sign.text.is_empty() {
                let offset = self.add_name(&sign.text);
                self.signs_builder.push(Sign::new(
                    idx,
                    sign.sign_type,
                    sign.is_route_num,
                    sign.tagged,
                    offset,
                ));
            }
        }
    }

    pub fn add_lane_connectivity(&mut self, lc: Vec<LaneConnectivity>) {
        self.lane_connectivity_offset +=
            (std::mem::size_of::<LaneConnectivity>() * lc.len()) as u32;
        self.lane_connectivity_builder.extend(lc);
    }

    /// `CopyLaneConnectivityFromTile`: copies the lane connectivity of `edge_id` in `tile`,
    /// retargeted to the next directed edge of this builder.
    pub fn copy_lane_connectivity_from_tile(&mut self, tile: &GraphTile, edge_id: u32) {
        let mut lcs: Vec<LaneConnectivity> = get_lane_connectivity(tile, edge_id).to_vec();
        if lcs.is_empty() {
            tracing::error!("Base edge should have lane connectivity, but none found");
        }
        let to = self.directededges_builder.len() as u32;
        for lc in &mut lcs {
            lc.set_to(to);
        }
        self.add_lane_connectivity(lcs);
    }

    pub fn add_forward_complex_restriction(&mut self, res: ComplexRestrictionBuilder) {
        self.complex_restriction_forward_builder.push(res);
    }
    pub fn add_reverse_complex_restriction(&mut self, res: ComplexRestrictionBuilder) {
        self.complex_restriction_reverse_builder.push(res);
    }

    /// `HasEdgeInfo`: the offset of an already added edge info for this edge tuple.
    pub fn has_edge_info(&self, edgeindex: u32, nodea: GraphId, nodeb: GraphId) -> Option<u32> {
        self.edge_offset_map
            .get(&edge_tuple(edgeindex, nodea, nodeb))
            .map(|&o| o as u32)
    }

    /// `ProcessTaggedValues`: adds the linguistic tagged value of the edge names.
    pub fn process_tagged_values(
        &mut self,
        _edgeindex: u32,
        names: &[Vec<u8>],
        name_count: &mut usize,
        name_info_list: &mut Vec<NameInfo>,
    ) {
        if names.is_empty() {
            return;
        }
        if *name_count == K_MAX_NAMES_PER_EDGE {
            BuildStats::get().increment(Counter::ExceededMaxNames);
            return;
        }
        let mut s = vec![TaggedValue::Linguistic.0];
        for n in names {
            s.extend_from_slice(n);
        }
        let ni = NameInfo::new(self.add_name(&s), 0, false, true);
        name_info_list.push(ni);
        *name_count += 1;
    }

    fn add_names_to_list(
        &mut self,
        edgeindex: u32,
        names: &[Vec<u8>],
        tagged_values: &[Vec<u8>],
        linguistics: &[Vec<u8>],
        types: u16,
    ) -> Vec<NameInfo> {
        let mut list = Vec::with_capacity(names.len().min(K_MAX_NAMES_PER_EDGE));
        let mut name_count = 0usize;
        for (location, name) in names.iter().enumerate() {
            if name_count == K_MAX_NAMES_PER_EDGE {
                BuildStats::get().increment(Counter::ExceededMaxNames);
                break;
            }
            if !name.is_empty() {
                let rn = location < 64 && (u64::from(types) & (1u64 << location)) != 0;
                list.push(NameInfo::new(self.add_name(name), 0, rn, false));
                name_count += 1;
            }
        }
        for name in tagged_values {
            if name_count == K_MAX_NAMES_PER_EDGE {
                BuildStats::get().increment(Counter::ExceededMaxNames);
                break;
            }
            if !name.is_empty() {
                list.push(NameInfo::new(self.add_name(name), 0, false, true));
                name_count += 1;
            }
        }
        self.process_tagged_values(edgeindex, linguistics, &mut name_count, &mut list);
        list
    }

    /// `AddEdgeInfo` with a shape: returns `(offset, added)`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_edge_info(
        &mut self,
        edgeindex: u32,
        nodea: GraphId,
        nodeb: GraphId,
        wayid: u64,
        elev: f32,
        bn: u32,
        spd: u32,
        lls: &[PointLL],
        names: &[Vec<u8>],
        tagged_values: &[Vec<u8>],
        linguistics: &[Vec<u8>],
        types: u16,
        diff_names: bool,
    ) -> (u32, bool) {
        self.add_edge_info_impl(
            edgeindex,
            nodea,
            nodeb,
            wayid,
            elev,
            bn,
            spd,
            ShapeArg::Points(lls),
            names,
            tagged_values,
            linguistics,
            types,
            diff_names,
        )
    }

    /// `AddEdgeInfo` with an already encoded shape: returns `(offset, added)`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_edge_info_encoded(
        &mut self,
        edgeindex: u32,
        nodea: GraphId,
        nodeb: GraphId,
        wayid: u64,
        elev: f32,
        bn: u32,
        spd: u32,
        llstr: &[u8],
        names: &[Vec<u8>],
        tagged_values: &[Vec<u8>],
        linguistics: &[Vec<u8>],
        types: u16,
        diff_names: bool,
    ) -> (u32, bool) {
        self.add_edge_info_impl(
            edgeindex,
            nodea,
            nodeb,
            wayid,
            elev,
            bn,
            spd,
            ShapeArg::Encoded(llstr),
            names,
            tagged_values,
            linguistics,
            types,
            diff_names,
        )
    }

    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    fn add_edge_info_impl(
        &mut self,
        edgeindex: u32,
        nodea: GraphId,
        nodeb: GraphId,
        wayid: u64,
        elev: f32,
        bn: u32,
        spd: u32,
        shape: ShapeArg<'_>,
        names: &[Vec<u8>],
        tagged_values: &[Vec<u8>],
        linguistics: &[Vec<u8>],
        types: u16,
        diff_names: bool,
    ) -> (u32, bool) {
        let key = edge_tuple(edgeindex, nodea, nodeb);
        let existing = self.edge_offset_map.get(&key).copied();
        if !diff_names && let Some(o) = existing {
            return (o as u32, false);
        }
        let mut ei = EdgeInfoBuilder::new();
        ei.set_wayid(wayid);
        ei.set_mean_elevation(elev);
        ei.set_bike_network(bn);
        ei.set_speed_limit(spd);
        match shape {
            ShapeArg::Points(p) => ei.set_shape(p),
            ShapeArg::Encoded(e) => ei.set_encoded_shape(e),
        }
        let list = self.add_names_to_list(edgeindex, names, tagged_values, linguistics, types);
        ei.set_name_info_list(list);
        // std::unordered_map::emplace does not overwrite
        self.edge_offset_map
            .entry(key)
            .or_insert(self.edge_info_offset);
        let current = self.edge_info_offset as u32;
        self.edge_info_offset += ei.size_of();
        self.edgeinfo_list.push(ei);
        (current, true)
    }

    /// Sets the mean elevation of the most recently added edge info.
    pub fn set_mean_elevation(&mut self, elev: f32) {
        if let Some(e) = self.edgeinfo_list.last_mut() {
            e.set_mean_elevation(elev);
        }
    }

    /// `set_elevation(offset, mean, encoded)`: returns the new size of the edge info (0 if unknown).
    pub fn set_elevation(
        &mut self,
        offset: u32,
        mean_elevation: f32,
        encoded_elevation: Vec<i8>,
    ) -> u32 {
        let Some(&idx) = self.edgeinfo_offset_map.get(&offset) else {
            tracing::error!("set_elevation - could not find the EdgeInfo index given the offset");
            return 0;
        };
        let e = &mut self.edgeinfo_list[idx];
        e.set_mean_elevation(mean_elevation);
        if !encoded_elevation.is_empty() {
            e.set_encoded_elevation(encoded_elevation);
            e.set_has_elevation(true);
        }
        e.size_of() as u32
    }

    /// Number of distinct edge tuples with edge info (`edge_offset_map_.size()`).
    pub fn edge_offset_map_len(&self) -> usize {
        self.edge_offset_map.len()
    }

    /// Number of distinct predicted speed profiles (`speed_profile_index_.size()`).
    pub fn speed_profile_count(&self) -> usize {
        self.speed_profile_index.len()
    }

    /// The edge info builders in serialization order.
    pub fn edgeinfo_builders(&self) -> &[EdgeInfoBuilder] {
        &self.edgeinfo_list
    }

    /// `AddName`: offset of `name` in the text list (added if new). Empty names are offset 0.
    pub fn add_name(&mut self, name: &[u8]) -> u32 {
        if name.is_empty() {
            return 0;
        }
        if let Some(&o) = self.text_offset_map.get(name) {
            return o;
        }
        let offset = self.text_list_offset;
        self.textlistbuilder.push(name.to_vec());
        self.text_offset_map.insert(name.to_vec(), offset);
        self.text_list_offset += name.len() as u32 + 1;
        offset
    }

    /// `AddAdmin`: index of the admin record (added if new).
    pub fn add_admin(
        &mut self,
        country_name: &str,
        state_name: &str,
        country_iso: &str,
        state_iso: &str,
    ) -> u32 {
        let key = format!("{country_iso}{state_iso}{state_name}");
        if let Some(&i) = self.admin_info_offset_map.get(&key) {
            return i as u32;
        }
        let country_offset = self.add_name(country_name.as_bytes());
        let state_offset = self.add_name(state_name.as_bytes());
        self.admins_builder.push(Admin::new(
            country_offset,
            state_offset,
            country_iso,
            state_iso,
        ));
        self.admin_info_offset_map
            .insert(key, self.admins_builder.len() - 1);
        (self.admins_builder.len() - 1) as u32
    }

    fn base_pod_mut<T: bytemuck::Pod>(&mut self, start: usize, idx: usize) -> &mut T {
        let size = std::mem::size_of::<T>();
        let pos = start + idx * size;
        bytemuck::from_bytes_mut(&mut self.base.bytes_mut()[pos..pos + size])
    }
    fn base_pod<T: bytemuck::Pod>(&self, start: usize, idx: usize) -> &T {
        let size = std::mem::size_of::<T>();
        let pos = start + idx * size;
        bytemuck::from_bytes(&self.base.bytes()[pos..pos + size])
    }

    /// `node(idx)`: mutable node of the existing tile data.
    pub fn node(&mut self, idx: usize) -> Result<&mut NodeInfo> {
        if idx < self.base_nodecount() {
            let s = self.layout.nodes;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds(
            "GraphTileBuilder NodeInfo index out of bounds",
        ))
    }
    /// Read-only view of `node(idx)` including in-place edits.
    pub fn base_node(&self, idx: usize) -> Result<&NodeInfo> {
        if idx < self.base_nodecount() {
            return Ok(self.base_pod(self.layout.nodes, idx));
        }
        Err(out_of_bounds(
            "GraphTileBuilder NodeInfo index out of bounds",
        ))
    }
    pub fn node_builder(&mut self, idx: usize) -> Result<&mut NodeInfo> {
        if idx < self.base_nodecount() {
            return Ok(&mut self.nodes_builder[idx]);
        }
        Err(out_of_bounds(
            "GraphTileBuilder NodeInfo index out of bounds",
        ))
    }
    /// `directededge(idx)`: mutable directed edge of the existing tile data.
    pub fn directededge(&mut self, idx: usize) -> Result<&mut DirectedEdge> {
        if idx < self.base_edgecount() {
            let s = self.layout.edges;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds("GraphTile DirectedEdge id out of bounds"))
    }
    pub fn base_directededge(&self, idx: usize) -> Result<&DirectedEdge> {
        if idx < self.base_edgecount() {
            return Ok(self.base_pod(self.layout.edges, idx));
        }
        Err(out_of_bounds("GraphTile DirectedEdge id out of bounds"))
    }
    pub fn directededge_ext(&mut self, idx: usize) -> Result<&mut DirectedEdgeExt> {
        if idx < self.base_edgecount()
            && self
                .header()
                .is_some_and(GraphTileHeader::has_ext_directededge)
        {
            let s = self.layout.ext_edges;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds("GraphTile DirectedEdgeExt id out of bounds"))
    }
    /// `directededges(idx)` (const pointer into the builder list).
    pub fn directededge_at(&self, idx: usize) -> Result<&DirectedEdge> {
        if idx < self.base_edgecount() {
            return Ok(&self.directededges_builder[idx]);
        }
        Err(out_of_bounds("GraphTile DirectedEdge id out of bounds"))
    }
    pub fn directededge_builder(&mut self, idx: usize) -> Result<&mut DirectedEdge> {
        if idx < self.base_edgecount() {
            return Ok(&mut self.directededges_builder[idx]);
        }
        Err(out_of_bounds("GraphTile DirectedEdge id out of bounds"))
    }
    pub fn directededge_ext_builder(&mut self, idx: usize) -> Result<&mut DirectedEdgeExt> {
        if idx < self.base_edgecount() {
            return Ok(&mut self.directededges_ext_builder[idx]);
        }
        Err(out_of_bounds("GraphTile DirectedEdgeExt id out of bounds"))
    }
    pub fn accessrestriction(&mut self, idx: usize) -> Result<&mut AccessRestriction> {
        if idx
            < self
                .header()
                .map_or(0, |h| h.access_restriction_count() as usize)
        {
            let s = self.layout.access;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds(
            "GraphTileBuilder access restriction index is out of bounds",
        ))
    }
    pub fn accessrestriction_builder(&mut self, idx: usize) -> Result<&mut AccessRestriction> {
        if idx
            < self
                .header()
                .map_or(0, |h| h.access_restriction_count() as usize)
        {
            return Ok(&mut self.access_restriction_builder[idx]);
        }
        Err(out_of_bounds(
            "GraphTileBuilder access restriction index is out of bounds",
        ))
    }
    pub fn sign(&mut self, idx: usize) -> Result<&mut Sign> {
        if idx < self.header().map_or(0, |h| h.signcount() as usize) {
            let s = self.layout.signs;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds(
            "GraphTileBuilder sign index is out of bounds",
        ))
    }
    pub fn sign_builder(&mut self, idx: usize) -> Result<&mut Sign> {
        if idx < self.header().map_or(0, |h| h.signcount() as usize) {
            return Ok(&mut self.signs_builder[idx]);
        }
        Err(out_of_bounds(
            "GraphTileBuilder sign index is out of bounds",
        ))
    }
    /// `turnlane_builder(idx)`: like C++, this is the turn lane of the existing tile data.
    pub fn turnlane_builder(&mut self, idx: usize) -> Result<&mut TurnLanes> {
        if idx < self.header().map_or(0, |h| h.turnlane_count() as usize) {
            let s = self.layout.turnlanes;
            return Ok(self.base_pod_mut(s, idx));
        }
        Err(out_of_bounds(
            "GraphTileBuilder turn lane index is out of bounds",
        ))
    }
    pub fn admins_builder(&self, idx: usize) -> Result<&Admin> {
        self.admins_builder
            .get(idx)
            .ok_or_else(|| out_of_bounds("GraphTileBuilder admin index is out of bounds"))
    }
    pub fn add_tile_creation_date(&mut self, date: u32) {
        self.header_builder.set_date_created(date);
    }

    pub fn add_turn_lanes(&mut self, idx: u32, s: &str) {
        if !s.is_empty() {
            let offset = self.add_name(s.as_bytes());
            self.turnlanes_builder.push(TurnLanes::new(idx, offset));
        }
    }
    pub fn add_turn_lanes_idx(&mut self, idx: u32, tl_idx: u32) {
        self.turnlanes_builder.push(TurnLanes::new(idx, tl_idx));
    }
    /// Replaces the turn lane list.
    pub fn add_turn_lanes_list(&mut self, turn_lanes: Vec<TurnLanes>) {
        self.turnlanes_builder = turn_lanes;
    }

    /// `AddPredictedSpeed`: deduplicates identical profiles.
    pub fn add_predicted_speed(
        &mut self,
        idx: u32,
        coefficients: &[i16; K_COEFFICIENT_COUNT as usize],
        predicted_count_hint: usize,
    ) -> Result<()> {
        if idx as usize >= self.base_edgecount() {
            return Err(out_of_bounds(
                "GraphTileBuilder AddPredictedSpeed index is out of bounds",
            ));
        }
        if self.speed_profile_offset_builder.is_empty() {
            self.speed_profile_offset_builder
                .resize(self.base_edgecount(), 0);
            self.speed_profile_builder
                .reserve(predicted_count_hint * K_COEFFICIENT_COUNT as usize);
        }
        if let Some(&o) = self.speed_profile_index.get(coefficients) {
            self.speed_profile_offset_builder[idx as usize] = o;
            return Ok(());
        }
        let offset = self.speed_profile_builder.len() as u32;
        self.speed_profile_offset_builder[idx as usize] = offset;
        self.speed_profile_builder.extend_from_slice(coefficients);
        self.speed_profile_index.insert(*coefficients, offset);
        Ok(())
    }

    /// `UpdatePredictedSpeeds`: rewrites the edges and appends the speed profiles.
    pub fn update_predicted_speeds(&mut self, directededges: &[DirectedEdge]) -> Result<()> {
        let header = *self
            .header()
            .ok_or_else(|| out_of_bounds("UpdatePredictedSpeeds - no tile"))?;
        let path = tile_path(&self.tile_dir, self.header_builder.graphid())?;
        let offset = header.end_offset();
        self.header_builder.set_end_offset(
            offset
                + (self.speed_profile_offset_builder.len() * 4) as u32
                + (self.speed_profile_builder.len() * 2) as u32,
        );
        self.header_builder.set_predictedspeeds_offset(offset);
        self.header_builder.set_predictedspeeds_count(
            (self.speed_profile_builder.len() / K_COEFFICIENT_COUNT as usize) as u32,
        );
        if directededges.len() != header.directededgecount() as usize {
            return Err(MjolnirError::Runtime(
                "GraphTileBuilder::Update - directed edge count has changed".into(),
            ));
        }
        let base = self.base.bytes();
        let mut out = Vec::with_capacity(base.len());
        out.extend_from_slice(&base[self.layout.nodes..self.layout.edges]);
        out.extend_from_slice(bytemuck::cast_slice(directededges));
        out.extend_from_slice(&base[self.layout.access..offset as usize]);
        out.extend_from_slice(bytemuck::cast_slice(&self.speed_profile_offset_builder));
        out.extend_from_slice(bytemuck::cast_slice(&self.speed_profile_builder));
        write_tile_file(&path, &mut self.header_builder, &out)
    }

    /// `AddLandmark`: appends a landmark tagged value to the edge's edge info.
    pub fn add_landmark(&mut self, edge_id: GraphId, landmark: &Landmark) -> Result<()> {
        if self.header_builder.graphid().tile_base() != edge_id.tile_base() {
            return Err(MjolnirError::Runtime(
                "Can't add landmark: tile id or hierarchy level doesn't match with the current builder".into(),
            ));
        }
        if self.header_builder.directededgecount() <= edge_id.id() {
            return Err(MjolnirError::Runtime(
                "Given edge doesn't exist: edge id is larger than total edge size in this tile"
                    .into(),
            ));
        }
        let original_offset =
            self.directededges_builder[edge_id.id() as usize].edgeinfo_offset() as u32;
        let Some(&eib) = self.edgeinfo_offset_map.get(&original_offset) else {
            return Err(MjolnirError::Runtime(format!(
                "Couldn't find edge info for the given edge: {edge_id}"
            )));
        };
        let mut tagged = vec![TaggedValue::Landmark.0];
        tagged.extend_from_slice(&landmark.to_bytes());
        let name_offset = self.add_name(&tagged);
        if self.edgeinfo_list[eib].has_name_info(name_offset) {
            return Ok(());
        }
        self.edgeinfo_list[eib].add_name_info(NameInfo::new(name_offset, 0, false, true));
        let shift = std::mem::size_of::<NameInfo>() as u32;
        self.edge_info_offset += shift as usize;
        for e in &mut self.directededges_builder {
            let o = e.edgeinfo_offset() as u32;
            if o > original_offset {
                e.set_edgeinfo_offset(o + shift)?;
            }
        }
        self.edgeinfo_offset_map = self
            .edgeinfo_offset_map
            .iter()
            .map(|(&k, &v)| {
                if k > original_offset {
                    (k + shift, v)
                } else {
                    (k, v)
                }
            })
            .collect();
        Ok(())
    }

    /// `BinEdges`: this tile's bins and the bins of its edges in other tiles (tweeners).
    pub fn bin_edges(
        tile: &GraphTile,
        tweeners: &mut Tweeners,
        build_bounding_circles: bool,
    ) -> Result<Bins> {
        let mut bins = empty_bins();
        let levels = TileHierarchy::levels();
        let max_level = u32::from(levels.last().map_or(2, |l| l.level));
        let hdr = tile.header();
        if hdr.graphid().level() > max_level || hdr.directededgecount() == 0 {
            return Ok(bins);
        }
        let max = hdr.graphid().level() == max_level;
        let tiles = &levels.last().expect("tile levels").tiles;
        let mut ids: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let tile_id = hdr.graphid();
        for (i, edge) in tile.directed_edges().iter().enumerate() {
            let edge_id = GraphId::new(tile_id.tileid(), tile_id.level(), i as u32);
            let u = edge.use_type();
            if u == Use::TransitConnection
                || u == Use::PlatformConnection
                || u == Use::EgressConnection
            {
                continue;
            }
            let info = tile.edgeinfo(edge)?;
            let shape = info.shape()?;
            if shape.is_empty() {
                continue;
            }
            let (first, last) = (shape[0], shape[shape.len() - 1]);
            let start_id = tiles.tile_id(if edge.forward() { &first } else { &last });
            let end_id = tiles.tile_id(if edge.forward() { &last } else { &first });
            let intermediate = start_id < end_id;
            if start_id == end_id && !ids.insert(edge.edgeinfo_offset()) {
                continue;
            }
            let bounding_circle = if build_bounding_circles {
                midgard::util::minimum_bounding_circle(&shape, K_MAX_CIRCLE_BBOX)
            } else {
                None
            };
            for (tid, bin_set) in tiles.intersect(&shape) {
                let originating = tid == start_id;
                let terminating = tid == end_id;
                let loop_back = tid != start_id && tid != end_id && start_id == end_id;
                if !(originating || (intermediate && !terminating) || loop_back) {
                    continue;
                }
                let out_bins = if originating && max {
                    &mut bins
                } else {
                    tweeners
                        .entry(GraphId::new(tid as u32, max_level, 0))
                        .or_insert_with(empty_bins)
                };
                for bin in bin_set {
                    let mut circle = DiscretizedBoundingCircle::default();
                    if build_bounding_circles {
                        let bounds = tiles.tile_bounds_id(tid);
                        let (minx, miny) = (bounds.minx(), bounds.miny());
                        let sub = tiles.subdivision_size();
                        let lat_offset = f32::from(bin / K_BINS_DIM as u16) * sub + sub / 2.0;
                        let lng_offset = f32::from(bin % K_BINS_DIM as u16) * sub + sub / 2.0;
                        let center = PointLL::new(
                            minx + f64::from(lng_offset),
                            miny + f64::from(lat_offset),
                        );
                        let approx = DistanceApproximator::<f64>::new(&center);
                        if let Some((c, r)) = bounding_circle {
                            circle = DiscretizedBoundingCircle::new(&approx, center, c, r);
                        }
                    }
                    out_bins[bin as usize].push((edge_id, circle));
                }
            }
        }
        Ok(bins)
    }

    /// `AddBins`: appends `more_bins` to the tile's bins and rewrites it.
    pub fn add_bins(
        tile_dir: &Path,
        tile: &GraphTile,
        more_bins: &Bins,
        build_bounding_circles: bool,
    ) -> Result<()> {
        let mut bins: Vec<Vec<GraphId>> = Vec::with_capacity(K_BIN_COUNT);
        let mut circles: Vec<Vec<DiscretizedBoundingCircle>> = Vec::with_capacity(K_BIN_COUNT);
        let mut shift = 0u32;
        let mut added_bounding_circles = false;
        for (i, more) in more_bins.iter().enumerate() {
            let mut b = tile.get_bin(i)?.to_vec();
            let mut c = if build_bounding_circles {
                tile.get_bounding_circles(i)?.to_vec()
            } else {
                Vec::new()
            };
            for (id, circle) in more {
                b.push(*id);
                if build_bounding_circles {
                    added_bounding_circles = true;
                    c.push(*circle);
                }
            }
            shift += more.len() as u32;
            bins.push(b);
            circles.push(c);
        }
        shift *= 8 + if build_bounding_circles { 4 } else { 0 };
        let mut offsets = [0u32; K_BIN_COUNT];
        offsets[0] = bins[0].len() as u32;
        for i in 1..K_BIN_COUNT {
            offsets[i] = bins[i].len() as u32 + offsets[i - 1];
        }
        let old = *tile.header();
        let mut header = old;
        header.set_edge_bin_offsets(&offsets);
        header.set_complex_restriction_forward_offset(
            header.complex_restriction_forward_offset() + shift,
        );
        header.set_complex_restriction_reverse_offset(
            header.complex_restriction_reverse_offset() + shift,
        );
        header.set_edgeinfo_offset(header.edgeinfo_offset() + shift);
        header.set_textlist_offset(header.textlist_offset() + shift);
        header.set_lane_connectivity_offset(header.lane_connectivity_offset() + shift);
        header.set_end_offset(header.end_offset() + shift);

        let mem = tile.bytes();
        let start = mem.as_ptr() as usize;
        let bins_start = tile.edge_bins().as_ptr() as usize - start;
        let mut out = Vec::with_capacity(mem.len() + shift as usize + 8);
        out.extend_from_slice(&mem[HEADER_SIZE..bins_start]);
        for b in &bins {
            out.extend_from_slice(bytemuck::cast_slice(b));
        }
        header.set_bounding_circle_offset(if added_bounding_circles {
            (HEADER_SIZE + out.len()) as u32
        } else {
            0
        });
        for c in &circles {
            out.extend_from_slice(bytemuck::cast_slice(c));
        }
        let rest = if old.has_bounding_circles() {
            let bc = tile.bounding_circles();
            bc.as_ptr() as usize - start + std::mem::size_of_val(bc)
        } else {
            let eb = tile.edge_bins();
            eb.as_ptr() as usize - start + std::mem::size_of_val(eb)
        };
        out.extend_from_slice(&mem[rest..old.end_offset() as usize]);
        let padding = (8 - out.len() % 8) % 8;
        out.extend(std::iter::repeat_n(0u8, padding));
        header.set_end_offset(header.end_offset() + padding as u32);
        let curr = (out.len() + HEADER_SIZE) as u32;
        if header.end_offset() != curr {
            tracing::error!(
                "Mismatch in end offset {} vs in_mem stream {curr}",
                header.end_offset()
            );
        }
        write_tile_file(&tile_path(tile_dir, header.graphid())?, &mut header, &out)
    }

    /// `OpposingEdgeInfoDiffers`.
    pub fn opposing_edge_info_differs(tile: &GraphTile, edge: &DirectedEdge) -> bool {
        if edge.endnode().tile_value() == tile.header().graphid().tile_value()
            && let Ok(node) = tile.node(edge.endnode().id() as usize)
        {
            let start = node.edge_index() as usize;
            for i in 0..node.edge_count() as usize {
                if let Ok(de) = tile.directededge(start + i)
                    && de.edgeinfo_offset() == edge.edgeinfo_offset()
                {
                    return false;
                }
            }
        }
        true
    }
}

enum ShapeArg<'a> {
    Points(&'a [PointLL]),
    Encoded(&'a [u8]),
}

/// `GraphTile::GetLaneConnectivity(idx)`: the (sorted by `to`) lane connections into an edge.
pub fn get_lane_connectivity(tile: &GraphTile, idx: u32) -> &[LaneConnectivity] {
    let lcs = tile.lane_connectivity();
    let lo = lcs.partition_point(|l| l.to() < idx);
    let hi = lcs.partition_point(|l| l.to() <= idx);
    &lcs[lo..hi]
}
