//! Zero-copy view of a graph tile, following `GraphTile::Initialize` in `src/baldr/graphtile.cc`.

use std::collections::HashMap;
use std::io::Read;
use std::ops::Range;
use std::sync::OnceLock;

use bytes::Bytes;
use midgard::PointLL;

use crate::access_restriction::AccessRestriction;
use crate::admin::Admin;
use crate::bounding_circle::DiscretizedBoundingCircle;
use crate::complex_restriction::ComplexRestrictionView;
use crate::directed_edge::{DirectedEdge, DirectedEdgeExt};
use crate::edge_info::EdgeInfo;
use crate::error::{Error, Result};
use crate::graph_id::{GraphId, suffix_digit_groups};
use crate::graph_tile_header::{GraphTileHeader, K_BIN_COUNT, K_BINS_DIM, VALHALLA_VERSION_MAJOR};
use crate::graphconstants::{
    K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK,
    K_NO_FLOW_MASK, K_PREDICTED_FLOW_MASK, valid_speed,
};
use crate::lane_connectivity::LaneConnectivity;
use crate::node_info::NodeInfo;
use crate::node_transition::NodeTransition;
use crate::predicted_speeds::K_COEFFICIENT_COUNT;
use crate::predicted_speeds::PredictedSpeeds;
use crate::sign::Sign;
use crate::tile_hierarchy::{TileHierarchy, TileLevel};
use crate::traffic_tile::{INVALID_SPEED, TrafficSpeed, TrafficTile, UNKNOWN_TRAFFIC_SPEED_RAW};
use crate::transit::{
    TransitDeparture, TransitRoute, TransitSchedule, TransitStop, TransitTransfer,
};
use crate::turn_lanes::TurnLanes;

pub const SUFFIX_NON_COMPRESSED: &str = ".gph";
pub const SUFFIX_COMPRESSED: &str = ".gph.gz";
/// Placeholder in `tile_url` replaced by the tile's file suffix.
pub const K_TILE_PATH_PATTERN: &str = "{tilePath}";

/// An 8-byte aligned copy of tile bytes, used when the input buffer is misaligned.
struct AlignedBuf {
    words: Vec<u64>,
    len: usize,
}

impl AsRef<[u8]> for AlignedBuf {
    fn as_ref(&self) -> &[u8] {
        &bytemuck::cast_slice::<u64, u8>(&self.words)[..self.len]
    }
}

/// Returns `bytes` itself if it is 8-byte aligned, otherwise an aligned copy.
#[must_use]
pub fn align_bytes(bytes: Bytes) -> Bytes {
    if (bytes.as_ptr() as usize).is_multiple_of(8) {
        return bytes;
    }
    aligned_copy(&bytes)
}

/// Copies `data` into a new 8-byte aligned buffer.
#[must_use]
pub fn aligned_copy(data: &[u8]) -> Bytes {
    let mut words = vec![0u64; data.len().div_ceil(8)];
    bytemuck::cast_slice_mut::<u64, u8>(&mut words)[..data.len()].copy_from_slice(data);
    Bytes::from_owner(AlignedBuf {
        words,
        len: data.len(),
    })
}

/// Gunzips a compressed tile (`.gph.gz`).
pub fn decompress(compressed: &[u8]) -> Result<Vec<u8>> {
    // the C++ assumes 3.5x expansion for its first allocation
    let mut out = Vec::with_capacity(compressed.len() * 7 / 2);
    flate2::read::GzDecoder::new(compressed)
        .read_to_end(&mut out)
        .map_err(|e| Error::runtime(format!("Failed to gunzip tile: {e}")))?;
    Ok(out)
}

#[derive(Debug, Clone, Default)]
struct Sections {
    nodes: Range<usize>,
    transitions: Range<usize>,
    edges: Range<usize>,
    ext_edges: Range<usize>,
    access_restrictions: Range<usize>,
    departures: Range<usize>,
    stops: Range<usize>,
    routes: Range<usize>,
    schedules: Range<usize>,
    transfers: Range<usize>,
    signs: Range<usize>,
    turnlanes: Range<usize>,
    admins: Range<usize>,
    edge_bins: Range<usize>,
    bounding_circles: Range<usize>,
    complex_forward: Range<usize>,
    complex_reverse: Range<usize>,
    edgeinfo: Range<usize>,
    textlist: Range<usize>,
    lane_connectivity: Range<usize>,
    predicted_offsets: Range<usize>,
    predicted_profiles: Range<usize>,
}

/// A graph tile backed by shared bytes (a file read, a decompressed buffer, an mmap'd tar entry
/// or an HTTP range body). Construction validates the layout once; accessors are then
/// bounds-safe slices into the buffer.
#[derive(Clone)]
pub struct GraphTile {
    id: GraphId,
    memory: Bytes,
    sections: Sections,
    base_ll: PointLL,
    traffic: TrafficTile,
    /// Aligned copy of the lane connectivity when the section is not 8-byte aligned (bounding
    /// circles are 4 bytes each, so `AddBins` can leave it at a 4-byte offset; C++ reads it
    /// unaligned).
    lane_connectivity_copy: Option<std::sync::Arc<[LaneConnectivity]>>,
    one_stops: OnceLock<OneStops>,
}

/// The onestop id lookups of a transit tile (`AssociateOneStopIds`): stop onestop id to stop id,
/// route and operator onestop ids to the `(tile, line)` ids of their departures.
#[derive(Debug, Clone, Default)]
pub struct OneStops {
    pub stops: HashMap<String, GraphId>,
    pub routes: HashMap<String, Vec<GraphId>>,
    pub operators: HashMap<String, Vec<GraphId>>,
}

impl std::fmt::Debug for GraphTile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphTile")
            .field("id", &self.id)
            .field("size", &self.memory.len())
            .field("header", self.header())
            .finish_non_exhaustive()
    }
}

fn section(
    start: usize,
    count: usize,
    size: usize,
    len: usize,
    name: &str,
) -> Result<Range<usize>> {
    let end = count
        .checked_mul(size)
        .and_then(|b| start.checked_add(b))
        .filter(|&e| e <= len)
        .ok_or_else(|| Error::runtime(format!("Tile section {name} exceeds the tile size")))?;
    Ok(start..end)
}

fn offset_range(start: u32, end: u32, len: usize, name: &str) -> Result<Range<usize>> {
    let (s, e) = (start as usize, end as usize);
    if s > e || e > len {
        return Err(Error::runtime(format!(
            "Tile section {name} exceeds the tile size"
        )));
    }
    Ok(s..e)
}

impl GraphTile {
    /// `GraphTile::Create(graphid, memory)` without traffic.
    pub fn new(graphid: GraphId, memory: Bytes) -> Result<Self> {
        Self::with_traffic(graphid, memory, TrafficTile::empty())
    }

    /// Builds the view over `memory` (copied to an aligned buffer if needed) and attaches the
    /// traffic tile.
    #[allow(clippy::too_many_lines)]
    pub fn with_traffic(graphid: GraphId, memory: Bytes, traffic: TrafficTile) -> Result<Self> {
        let memory = align_bytes(memory);
        let len = memory.len();
        if len < std::mem::size_of::<GraphTileHeader>() {
            return Err(Error::runtime(format!(
                "Invalid tile data size = {len}. Tile file might me corrupted"
            )));
        }
        let header: &GraphTileHeader = bytemuck::from_bytes(&memory[..272]);
        if header.end_offset() as usize != len {
            return Err(Error::runtime(format!(
                "Mismatch in end offset = {} vs raw tile data size = {len}. Tile file might me corrupted",
                header.end_offset()
            )));
        }
        let current_version = header.version_bytes()[0].wrapping_sub(b'0');
        if u32::from(current_version) != VALHALLA_VERSION_MAJOR {
            tracing::warn!(
                "Tiles were built with version {}, current process runs version {VALHALLA_VERSION_MAJOR}",
                i32::from(header.version_bytes()[0] as i8) - i32::from(b'0')
            );
        }

        let h = header;
        let mut s = Sections::default();
        let mut ptr = 272usize;
        macro_rules! next {
            ($field:ident, $count:expr, $ty:ty) => {{
                s.$field = section(
                    ptr,
                    $count as usize,
                    std::mem::size_of::<$ty>(),
                    len,
                    stringify!($field),
                )?;
                ptr = s.$field.end;
            }};
        }
        next!(nodes, h.nodecount(), NodeInfo);
        next!(transitions, h.transitioncount(), NodeTransition);
        next!(edges, h.directededgecount(), DirectedEdge);
        if h.has_ext_directededge() {
            next!(ext_edges, h.directededgecount(), DirectedEdgeExt);
        } else {
            s.ext_edges = ptr..ptr;
        }
        next!(
            access_restrictions,
            h.access_restriction_count(),
            AccessRestriction
        );
        next!(departures, h.departurecount(), TransitDeparture);
        next!(stops, h.stopcount(), TransitStop);
        next!(routes, h.routecount(), TransitRoute);
        next!(schedules, h.schedulecount(), TransitSchedule);
        next!(transfers, h.transfercount(), TransitTransfer);
        next!(signs, h.signcount(), Sign);
        next!(turnlanes, h.turnlane_count(), TurnLanes);
        next!(admins, h.admincount(), Admin);
        let bin_entries = h.edge_bin_offsets()[K_BIN_COUNT - 1] as usize;
        next!(edge_bins, bin_entries, GraphId);
        debug_assert!(ptr <= len);

        let bc = h.bounding_circle_offset() as usize;
        s.bounding_circles = if h.has_bounding_circles() {
            section(bc, bin_entries, 4, len, "bounding_circles")?
        } else {
            bc..bc
        };
        s.complex_forward = offset_range(
            h.complex_restriction_forward_offset(),
            h.complex_restriction_reverse_offset(),
            len,
            "complex_restriction_forward",
        )?;
        s.complex_reverse = offset_range(
            h.complex_restriction_reverse_offset(),
            h.edgeinfo_offset(),
            len,
            "complex_restriction_reverse",
        )?;
        s.edgeinfo = offset_range(h.edgeinfo_offset(), h.textlist_offset(), len, "edgeinfo")?;
        s.textlist = offset_range(
            h.textlist_offset(),
            h.lane_connectivity_offset(),
            len,
            "textlist",
        )?;
        if h.predictedspeeds_count() > 0 {
            s.lane_connectivity = offset_range(
                h.lane_connectivity_offset(),
                h.predictedspeeds_offset(),
                len,
                "lane_connectivity",
            )?;
            let p = h.predictedspeeds_offset() as usize;
            s.predicted_offsets = section(
                p,
                h.directededgecount() as usize,
                4,
                len,
                "predicted_offsets",
            )?;
            s.predicted_profiles = section(
                s.predicted_offsets.end,
                h.predictedspeeds_count() as usize * K_COEFFICIENT_COUNT as usize,
                2,
                len,
                "predicted_profiles",
            )?;
        } else {
            s.lane_connectivity = offset_range(
                h.lane_connectivity_offset(),
                h.end_offset(),
                len,
                "lane_connectivity",
            )?;
            let e = s.lane_connectivity.end;
            s.predicted_offsets = e..e;
            s.predicted_profiles = e..e;
        }
        let base_ll = h.base_ll();

        let lane_connectivity_copy = if s.lane_connectivity.start.is_multiple_of(8) {
            None
        } else {
            let r = &s.lane_connectivity;
            Some(
                memory[r.clone()]
                    .as_chunks::<{ std::mem::size_of::<LaneConnectivity>() }>()
                    .0
                    .iter()
                    .map(|c| bytemuck::pod_read_unaligned::<LaneConnectivity>(c))
                    .collect(),
            )
        };
        let tile = Self {
            id: graphid,
            memory,
            sections: s,
            base_ll,
            traffic,
            lane_connectivity_copy,
            one_stops: OnceLock::new(),
        };
        tile.check_alignment()?;
        Ok(tile)
    }

    /// Typed sections must start at offsets aligned for their element type. Tiles written by
    /// Valhalla satisfy this (it never writes transit transfers, the only 12-byte records ahead
    /// of the 8-byte ones).
    fn check_alignment(&self) -> Result<()> {
        let s = &self.sections;
        let checks: [(&Range<usize>, usize, &str); 16] = [
            (&s.nodes, 8, "nodes"),
            (&s.transitions, 8, "transitions"),
            (&s.edges, 8, "directededges"),
            (&s.ext_edges, 8, "ext_directededges"),
            (&s.access_restrictions, 8, "access_restrictions"),
            (&s.departures, 8, "departures"),
            (&s.stops, 8, "stops"),
            (&s.routes, 8, "routes"),
            (&s.schedules, 8, "schedules"),
            (&s.transfers, 4, "transfers"),
            (&s.signs, 4, "signs"),
            (&s.turnlanes, 4, "turnlanes"),
            (&s.admins, 4, "admins"),
            (&s.edge_bins, 8, "edge_bins"),
            (&s.bounding_circles, 4, "bounding_circles"),
            (&s.predicted_offsets, 4, "predicted_offsets"),
        ];
        for (r, align, name) in checks {
            if !r.start.is_multiple_of(align) && !r.is_empty() {
                return Err(Error::runtime(format!("Tile section {name} is misaligned")));
            }
        }
        if !s.predicted_profiles.start.is_multiple_of(2) && !s.predicted_profiles.is_empty() {
            return Err(Error::runtime(
                "Tile section predicted_profiles is misaligned",
            ));
        }
        Ok(())
    }

    /// Gunzips a compressed tile and builds the view (`DecompressTile`).
    pub fn from_compressed(graphid: GraphId, compressed: &[u8]) -> Result<Self> {
        Self::new(graphid, Bytes::from(decompress(compressed)?))
    }

    /// `GraphTile::FileSuffix`: e.g. `2/000/756/425.gph`. The tile id is zero padded to a multiple
    /// of 3 digits and split into directories of 1000. `tiles` overrides the level description.
    pub fn file_suffix(
        graphid: GraphId,
        suffix: &str,
        tiles: Option<&TileLevel>,
    ) -> Result<String> {
        let level = match tiles {
            Some(t) if u32::from(t.level) == graphid.level() => Some(&t.tiles),
            Some(_) => None,
            None => u8::try_from(graphid.level())
                .ok()
                .and_then(|l| TileHierarchy::get_tiling(l).ok()),
        };
        let Some(level) = level else {
            return Err(Error::runtime(format!(
                "Could not compute FileSuffix for GraphId with invalid level: {graphid}"
            )));
        };
        let max_id = midgard::Tiles::max_tile_id(&level.tile_bounds(), level.tile_size());
        if graphid.tileid() > max_id {
            return Err(Error::runtime(format!(
                "Could not compute FileSuffix for GraphId with invalid tile id:{graphid}"
            )));
        }
        let groups = suffix_digit_groups(max_id);
        let digits = format!("{:0width$}", graphid.tileid(), width = groups * 3);
        let mut out = graphid.level().to_string();
        for g in 0..groups {
            out.push('/');
            out.push_str(&digits[g * 3..g * 3 + 3]);
        }
        out.push_str(suffix);
        Ok(out)
    }

    #[must_use]
    #[inline]
    pub fn id(&self) -> GraphId {
        self.id
    }

    #[must_use]
    #[inline]
    pub fn header(&self) -> &GraphTileHeader {
        bytemuck::from_bytes(&self.memory[..272])
    }

    /// The whole tile buffer.
    #[must_use]
    pub fn bytes(&self) -> &Bytes {
        &self.memory
    }

    /// South-west corner of the tile (cached from the header).
    #[must_use]
    #[inline]
    pub fn base_ll(&self) -> PointLL {
        self.base_ll
    }

    #[must_use]
    #[inline]
    pub fn traffic(&self) -> &TrafficTile {
        &self.traffic
    }

    #[inline]
    fn slice<T: bytemuck::Pod>(&self, r: &Range<usize>) -> &[T] {
        bytemuck::cast_slice(&self.memory[r.clone()])
    }

    #[must_use]
    #[inline]
    pub fn nodes(&self) -> &[NodeInfo] {
        self.slice(&self.sections.nodes)
    }

    #[must_use]
    #[inline]
    pub fn transitions(&self) -> &[NodeTransition] {
        self.slice(&self.sections.transitions)
    }

    #[must_use]
    #[inline]
    pub fn directed_edges(&self) -> &[DirectedEdge] {
        self.slice(&self.sections.edges)
    }

    /// Empty when the tile has no extended edge attributes.
    #[must_use]
    #[inline]
    pub fn ext_directed_edges(&self) -> &[DirectedEdgeExt] {
        self.slice(&self.sections.ext_edges)
    }

    #[must_use]
    #[inline]
    pub fn access_restrictions(&self) -> &[AccessRestriction] {
        self.slice(&self.sections.access_restrictions)
    }

    #[must_use]
    pub fn transit_departures(&self) -> &[TransitDeparture] {
        self.slice(&self.sections.departures)
    }

    #[must_use]
    pub fn transit_stops(&self) -> &[TransitStop] {
        self.slice(&self.sections.stops)
    }

    #[must_use]
    pub fn transit_routes(&self) -> &[TransitRoute] {
        self.slice(&self.sections.routes)
    }

    /// `GetStopOneStops` / `GetRouteOneStops` / `GetOperatorOneStops`: built on first use and
    /// only for transit level tiles, like `Initialize` does. Names that cannot be read are
    /// skipped (C++ throws while loading the tile).
    pub fn one_stops(&self) -> &OneStops {
        self.one_stops.get_or_init(|| {
            let mut s = OneStops::default();
            let graphid = self.id;
            if graphid.level() != u32::from(TileHierarchy::get_transit_level().level) {
                return s;
            }
            for (i, stop) in self.transit_stops().iter().enumerate() {
                if let Ok(name) = self.get_name(stop.one_stop_offset()) {
                    s.stops.insert(
                        name,
                        GraphId::new(graphid.tileid(), graphid.level(), i as u32),
                    );
                }
            }
            let routes = self.transit_routes();
            for dep in self.transit_departures() {
                let Some(t) = routes.get(dep.routeindex() as usize) else {
                    continue;
                };
                let line = GraphId::new(graphid.tileid(), graphid.level(), dep.lineid());
                if let Ok(route_one_stop) = self.get_name(t.one_stop_offset()) {
                    s.routes.entry(route_one_stop).or_default().push(line);
                }
                // operators contain all of their route's tile_line pairs
                if let Ok(op_one_stop) = self.get_name(t.op_by_onestop_id_offset()) {
                    s.operators.entry(op_one_stop).or_default().push(line);
                }
            }
            s
        })
    }

    #[must_use]
    pub fn transit_schedules(&self) -> &[TransitSchedule] {
        self.slice(&self.sections.schedules)
    }

    #[must_use]
    pub fn transit_transfers(&self) -> &[TransitTransfer] {
        self.slice(&self.sections.transfers)
    }

    #[must_use]
    pub fn signs(&self) -> &[Sign] {
        self.slice(&self.sections.signs)
    }

    #[must_use]
    pub fn turnlanes(&self) -> &[TurnLanes] {
        self.slice(&self.sections.turnlanes)
    }

    #[must_use]
    pub fn admins(&self) -> &[Admin] {
        self.slice(&self.sections.admins)
    }

    /// All edge bin entries; `get_bin` selects one bin.
    #[must_use]
    pub fn edge_bins(&self) -> &[GraphId] {
        self.slice(&self.sections.edge_bins)
    }

    /// All bounding circles (parallel to `edge_bins`), empty when the tile has none.
    #[must_use]
    pub fn bounding_circles(&self) -> &[DiscretizedBoundingCircle] {
        self.slice(&self.sections.bounding_circles)
    }

    #[must_use]
    pub fn lane_connectivity(&self) -> &[LaneConnectivity] {
        if let Some(copy) = &self.lane_connectivity_copy {
            return copy;
        }
        let r = &self.sections.lane_connectivity;
        let n = r.len() / std::mem::size_of::<LaneConnectivity>();
        self.slice(&(r.start..r.start + n * std::mem::size_of::<LaneConnectivity>()))
    }

    /// The edge info section.
    #[must_use]
    #[inline]
    pub fn edgeinfo_bytes(&self) -> &[u8] {
        &self.memory[self.sections.edgeinfo.clone()]
    }

    /// The text list (NUL-terminated strings and tagged values).
    #[must_use]
    #[inline]
    pub fn textlist(&self) -> &[u8] {
        &self.memory[self.sections.textlist.clone()]
    }

    /// Raw complex restriction section, forward or reverse.
    #[must_use]
    pub fn complex_restriction_bytes(&self, forward: bool) -> &[u8] {
        let r = if forward {
            &self.sections.complex_forward
        } else {
            &self.sections.complex_reverse
        };
        &self.memory[r.clone()]
    }

    /// Per-edge offsets into the predicted speed profiles (empty without predicted speeds).
    #[must_use]
    pub fn predicted_speed_offsets(&self) -> &[u32] {
        self.slice(&self.sections.predicted_offsets)
    }

    /// The compressed predicted speed profiles, `K_COEFFICIENT_COUNT` values each.
    #[must_use]
    pub fn predicted_speed_profiles(&self) -> &[i16] {
        self.slice(&self.sections.predicted_profiles)
    }

    #[inline]
    pub fn node(&self, idx: usize) -> Result<&NodeInfo> {
        self.nodes()
            .get(idx)
            .ok_or_else(|| self.node_out_of_bounds(idx))
    }

    #[inline]
    pub fn node_by_id(&self, node: GraphId) -> Result<&NodeInfo> {
        self.node(node.id() as usize)
    }

    /// `get_node_ll`.
    #[inline]
    pub fn node_ll(&self, node: GraphId) -> Result<PointLL> {
        Ok(self.node_by_id(node)?.latlng(self.base_ll))
    }

    #[inline]
    pub fn directededge(&self, idx: usize) -> Result<&DirectedEdge> {
        self.directed_edges()
            .get(idx)
            .ok_or_else(|| self.edge_out_of_bounds(idx))
    }

    #[inline]
    pub fn directededge_by_id(&self, edge: GraphId) -> Result<&DirectedEdge> {
        self.directededge(edge.id() as usize)
    }

    pub fn ext_directededge(&self, idx: usize) -> Result<&DirectedEdgeExt> {
        self.ext_directed_edges().get(idx).ok_or_else(|| {
            Error::runtime(format!(
                "GraphTile DirectedEdgeExt index out of bounds: {},{idx}",
                self.id
            ))
        })
    }

    /// Outbound edges of the node at `idx` (`GetDirectedEdges(idx)`).
    #[inline]
    pub fn node_edges(&self, idx: usize) -> Result<&[DirectedEdge]> {
        let n = self.node(idx)?;
        let start = n.edge_index() as usize;
        self.directed_edges()
            .get(start..start + n.edge_count() as usize)
            .ok_or_else(|| self.edge_range_out_of_bounds(idx))
    }

    #[cold]
    #[inline(never)]
    fn node_out_of_bounds(&self, idx: usize) -> Error {
        Error::logic(format!(
            "GraphTile NodeInfo index out of bounds: {},{idx}",
            self.id
        ))
    }

    #[cold]
    #[inline(never)]
    fn edge_out_of_bounds(&self, idx: usize) -> Error {
        Error::logic(format!(
            "GraphTile DirectedEdge index out of bounds: {},{idx}",
            self.id
        ))
    }

    #[cold]
    #[inline(never)]
    fn edge_range_out_of_bounds(&self, idx: usize) -> Error {
        Error::logic(format!(
            "GraphTile edge range out of bounds: {},{idx}",
            self.id
        ))
    }

    /// `GetNodeTransitions`.
    #[inline]
    pub fn node_transitions(&self, node: &NodeInfo) -> Result<&[NodeTransition]> {
        let start = node.transition_index() as usize;
        self.transitions()
            .get(start..start + node.transition_count() as usize)
            .ok_or_else(|| Error::logic("GraphTile NodeTransition range out of bounds"))
    }

    /// `GetOpposingEdgeId`; only meaningful when the edge ends in this tile.
    #[inline]
    pub fn opposing_edge_id(&self, edge: &DirectedEdge) -> Result<GraphId> {
        let endnode = edge.endnode();
        let n = self.node(endnode.id() as usize)?;
        GraphId::try_new(
            endnode.tileid(),
            endnode.level(),
            n.edge_index() + edge.opp_index(),
        )
        .map_err(Error::logic)
    }

    /// The edge info record of a directed edge.
    pub fn edgeinfo(&self, edge: &DirectedEdge) -> Result<EdgeInfo<'_>> {
        let off = usize::try_from(edge.edgeinfo_offset()).unwrap_or(usize::MAX);
        let record = self
            .edgeinfo_bytes()
            .get(off..)
            .ok_or_else(|| Error::runtime("edgeinfo offset exceeds the edge info section"))?;
        EdgeInfo::new(record, self.textlist())
    }

    /// `GetName`: the NUL-terminated string at `offset` in the text list.
    pub fn get_name(&self, offset: u32) -> Result<String> {
        let t = self.textlist();
        let off = offset as usize;
        if off >= t.len() {
            return Err(Error::runtime("GetName: offset exceeds size of text list"));
        }
        let end = t[off..]
            .iter()
            .position(|&b| b == 0)
            .map_or(t.len(), |p| off + p);
        Ok(String::from_utf8_lossy(&t[off..end]).into_owned())
    }

    /// `GetNames(edge)`.
    pub fn get_names(&self, edge: &DirectedEdge) -> Result<Vec<String>> {
        self.edgeinfo(edge)?.get_names()
    }

    /// `GetTypes(edge)`.
    pub fn get_types(&self, edge: &DirectedEdge) -> Result<u16> {
        Ok(self.edgeinfo(edge)?.get_types())
    }

    pub fn admin(&self, idx: usize) -> Result<&Admin> {
        self.admins().get(idx).ok_or_else(|| {
            Error::runtime(format!(
                "GraphTile Admin index out of bounds: {},{idx}",
                self.id
            ))
        })
    }

    /// `GetBin(index)`.
    pub fn get_bin(&self, index: usize) -> Result<&[GraphId]> {
        let (b, e) = self.header().bin_offset(index)?;
        self.edge_bins()
            .get(b as usize..e as usize)
            .ok_or_else(|| Error::runtime("Bin out of bounds"))
    }

    /// `GetBin(column, row)`.
    pub fn get_bin_at(&self, column: usize, row: usize) -> Result<&[GraphId]> {
        self.get_bin(row * K_BINS_DIM + column)
    }

    /// `GetBoundingCircles(index)`: empty when the tile has none.
    pub fn get_bounding_circles(&self, index: usize) -> Result<&[DiscretizedBoundingCircle]> {
        if !self.header().has_bounding_circles() {
            return Ok(&[]);
        }
        let (b, e) = self.header().bin_offset(index)?;
        self.bounding_circles()
            .get(b as usize..e as usize)
            .ok_or_else(|| Error::runtime("Bin out of bounds"))
    }

    /// `GetComplexRestrictions`.
    #[must_use]
    pub fn get_complex_restrictions(
        &self,
        forward: bool,
        id: GraphId,
        modes: u64,
    ) -> ComplexRestrictionView<'_> {
        ComplexRestrictionView::new(self.complex_restriction_bytes(forward), id, modes, forward)
    }

    /// Index of `edge` within this tile's directed edges, found by address like the C++ pointer
    /// arithmetic. `edge` must be a reference into this tile, never a copy: debug builds panic
    /// otherwise, release builds return `None`.
    #[must_use]
    pub fn edge_index_of(&self, edge: &DirectedEdge) -> Option<u32> {
        let edges = self.directed_edges();
        let base = edges.as_ptr() as usize;
        let p = std::ptr::from_ref(edge) as usize;
        let size = std::mem::size_of::<DirectedEdge>();
        let inside = p >= base && p < base + std::mem::size_of_val(edges);
        debug_assert!(
            inside,
            "DirectedEdge passed to tile {} is not tile-resident (a copy, or an edge of another tile); \
             pass the reference from GraphTile::directededge",
            self.id
        );
        if !inside {
            return None;
        }
        u32::try_from((p - base) / size).ok()
    }

    /// `IsClosed`: the live traffic speed marks the edge closed. `edge` must belong to this
    /// tile.
    pub fn is_closed(&self, edge: &DirectedEdge) -> Result<bool> {
        let idx = self
            .edge_index_of(edge)
            .ok_or_else(|| Error::logic("IsClosed called with an edge of another tile"))?;
        self.is_closed_at(idx)
    }

    /// `IsClosed` of the edge at `idx` in this tile, for callers holding a copy of the edge.
    pub fn is_closed_at(&self, idx: u32) -> Result<bool> {
        Ok(self.traffic.trafficspeed(idx)?.closed())
    }

    /// `GetAccessRestrictions(edgeid)`: the restrictions of one edge (they are sorted by edge
    /// index) and the index of the first one.
    #[must_use]
    pub fn get_access_restrictions_all(&self, idx: u32) -> (&[AccessRestriction], usize) {
        let all = self.access_restrictions();
        let start = all.partition_point(|r| r.edgeindex() < idx);
        let end = start
            + all[start..]
                .iter()
                .take_while(|r| r.edgeindex() == idx)
                .count();
        (&all[start..end], start)
    }

    /// `GetAccessRestrictions(edgeid, access)`: restrictions of the edge applying to `access`.
    pub fn get_access_restrictions(
        &self,
        idx: u32,
        access: u32,
    ) -> impl Iterator<Item = &AccessRestriction> {
        self.get_access_restrictions_all(idx)
            .0
            .iter()
            .filter(move |r| r.modes() & access != 0)
    }

    /// `GetAccessRestrictionAtIndex`.
    #[must_use]
    pub fn get_access_restriction_at_index(
        &self,
        idx: u32,
        access: u32,
        index: usize,
    ) -> Option<&AccessRestriction> {
        self.get_access_restrictions(idx, access).nth(index)
    }

    /// `turnlanes_offset`: text offset of the turn lanes for edge `idx`, 0 if none.
    #[must_use]
    pub fn turnlanes_offset(&self, idx: u32) -> u32 {
        let tl = self.turnlanes();
        if tl.is_empty() {
            tracing::error!("No turn lanes found for idx = {idx}");
            return 0;
        }
        let pos = tl.partition_point(|t| t.edgeindex() < idx);
        tl.get(pos).map_or(0, TurnLanes::text_offset)
    }

    /// `trafficspeed(de)`: the live speed record of an edge of this tile, `INVALID_SPEED` when
    /// the tile has no usable traffic or `edge` belongs to another tile.
    #[must_use]
    pub fn trafficspeed(&self, edge: &DirectedEdge) -> TrafficSpeed {
        self.edge_index_of(edge)
            .and_then(|i| self.traffic.trafficspeed(i).ok())
            .unwrap_or(INVALID_SPEED)
    }

    /// `GetSpeed` with its C++ defaults: constrained flow only, no time.
    #[must_use]
    pub fn get_speed_default(&self, de: &DirectedEdge) -> u32 {
        self.get_speed(
            de,
            K_CONSTRAINED_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0,
        )
    }

    /// `GetSpeed`: live, then predicted, then constrained (7:00-19:00) or free flow (otherwise),
    /// then the edge speed, each source only if `flow_mask` allows it. A live speed covering
    /// part of the edge is blended with the next source. `seconds` is the second of the week
    /// (`K_INVALID_SECONDS_OF_WEEK` for no time); `seconds_from_now` fades live speeds out over
    /// an hour. `flow_sources` receives the mask of the sources used.
    #[must_use]
    pub fn get_speed(
        &self,
        de: &DirectedEdge,
        flow_mask: u8,
        seconds: u64,
        is_truck: bool,
        flow_sources: Option<&mut u8>,
        seconds_from_now: u64,
    ) -> u32 {
        const LIVE_SPEED_FADE: f64 = 1. / 3600.;
        let mut temp_sources = K_NO_FLOW_MASK;
        let flow_sources = flow_sources.unwrap_or(&mut temp_sources);
        *flow_sources = K_NO_FLOW_MASK;

        let live_traffic_multiplier =
            (1. - (seconds_from_now as f64 * LIVE_SPEED_FADE).min(1.)) as f32;
        let mut partial_live_speed: u32 = 0;
        let mut partial_live_pct: f32 = 0.;
        let invalid_time = seconds == K_INVALID_SECONDS_OF_WEEK;
        if !invalid_time
            && (flow_mask & K_CURRENT_FLOW_MASK) != 0
            && self.traffic.is_present()
            && live_traffic_multiplier != 0.
            && let Some(live_speed) = self
                .edge_index_of(de)
                .and_then(|i| self.traffic.trafficspeed(i).ok())
            && live_speed.speed_valid()
        {
            partial_live_speed = u32::from(live_speed.get_overall_speed());
            if partial_live_speed > 0 {
                *flow_sources |= K_CURRENT_FLOW_MASK;
                if live_speed.breakpoint1() == 255 {
                    partial_live_pct = 1.;
                } else {
                    let b1 = live_speed.breakpoint1() as i32;
                    let b2 = live_speed.breakpoint2() as i32;
                    let known = |s: u32| s != UNKNOWN_TRAFFIC_SPEED_RAW;
                    let covered = if known(live_speed.encoded_speed1()) {
                        b1
                    } else {
                        0
                    } + if known(live_speed.encoded_speed2()) {
                        b2 - b1
                    } else {
                        0
                    } + if known(live_speed.encoded_speed3()) {
                        255 - b2
                    } else {
                        0
                    };
                    partial_live_pct = (f64::from(covered) / 255.0) as f32;
                }
                partial_live_pct *= live_traffic_multiplier;
                if partial_live_pct == 1. {
                    return partial_live_speed;
                }
            }
        }
        let live_part = partial_live_speed as f32 * partial_live_pct;

        let mut seconds = seconds;
        if !invalid_time
            && (flow_mask & K_PREDICTED_FLOW_MASK) != 0
            && de.has_predicted_speed()
            && let Some(idx) = self.edge_index_of(de)
        {
            seconds %= u64::from(midgard::constants::K_SECONDS_PER_WEEK);
            let speed = PredictedSpeeds::new(
                self.predicted_speed_offsets(),
                self.predicted_speed_profiles(),
            )
            .speed(idx, seconds as u32);
            *flow_sources |= K_PREDICTED_FLOW_MASK;
            return (live_part + (1. - partial_live_pct) * (speed.max(0.5) + 0.5)) as u32;
        }

        seconds %= u64::from(midgard::constants::K_SECONDS_PER_DAY);
        let is_daytime = 25200 < seconds && seconds < 68400;
        if (invalid_time || is_daytime)
            && (flow_mask & K_CONSTRAINED_FLOW_MASK) != 0
            && valid_speed(de.constrained_flow_speed())
        {
            *flow_sources |= K_CONSTRAINED_FLOW_MASK;
            return (live_part + (1. - partial_live_pct) * de.constrained_flow_speed() as f32)
                as u32;
        }

        if (invalid_time || !is_daytime)
            && (flow_mask & K_FREE_FLOW_MASK) != 0
            && valid_speed(de.free_flow_speed())
        {
            *flow_sources |= K_FREE_FLOW_MASK;
            return (live_part + (1. - partial_live_pct) * de.free_flow_speed() as f32) as u32;
        }

        let speed = (live_part + (1. - partial_live_pct) * de.speed() as f32) as u32;
        if is_truck && de.truck_speed() > 0 {
            de.truck_speed().min(speed)
        } else {
            speed
        }
    }
}

/// `name index -> (language, phonetic alphabet, pronunciation)`, the `index_linguistic_map` of
/// `GetSigns`.
pub type LinguisticMap = HashMap<u8, (u8, u8, Vec<u8>)>;

/// NUL terminated bytes of a text list starting at `offset` (a C string read).
fn c_str_at(textlist: &[u8], offset: usize) -> &[u8] {
    let rest = &textlist[offset.min(textlist.len())..];
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    &rest[..end]
}

/// The first index in a slice sorted by `key` whose key is `idx`, else the slice length: the
/// binary search of `GetSigns`/`GetLaneConnectivity`.
// the binary searches keep the C++ shape
#[allow(clippy::comparison_chain, clippy::manual_midpoint)]
fn lower_index<T>(items: &[T], idx: u32, key: impl Fn(&T) -> u32) -> usize {
    let count = items.len() as i32;
    let mut low = 0i32;
    let mut high = count - 1;
    let mut found = count;
    while low <= high {
        let mid = (low + high) / 2;
        let k = key(&items[mid as usize]);
        if idx == k {
            found = mid;
            high = mid - 1;
        } else if idx < k {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }
    found as usize
}

/// The first departure along `lineid` usable at `current_time`, else the departure count:
/// the binary search of `GetNextDeparture`/`GetTransitDeparture`.
#[allow(clippy::manual_midpoint)]
fn first_departure(departures: &[TransitDeparture], lineid: u32, current_time: u32) -> usize {
    use crate::transit::{K_FIXED_SCHEDULE, K_FREQUENCY_SCHEDULE};
    let count = departures.len() as i32;
    let mut low = 0i32;
    let mut high = count - 1;
    let mut found = count;
    while low <= high {
        let mid = (low + high) / 2;
        let dep = &departures[mid as usize];
        if lineid == dep.lineid()
            && ((current_time <= dep.departure_time() && dep.departure_type() == K_FIXED_SCHEDULE)
                || (current_time <= dep.end_time() && dep.departure_type() == K_FREQUENCY_SCHEDULE))
        {
            found = mid;
            high = mid - 1;
        } else if lineid < dep.lineid() {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }
    found as usize
}

/// A copy of a frequency based departure leaving at `departure_time`.
fn frequency_departure(d: &TransitDeparture, departure_time: u32) -> Result<TransitDeparture> {
    TransitDeparture::new_frequency(
        d.lineid(),
        d.tripid(),
        d.routeindex(),
        d.blockid(),
        d.headsign_offset(),
        departure_time,
        d.end_time(),
        d.frequency(),
        d.elapsed_time(),
        d.schedule_index(),
        d.wheelchair_accessible(),
        d.bicycle_accessible(),
    )
}

impl GraphTile {
    /// `admininfo(idx)`.
    pub fn admininfo(&self, idx: usize) -> Result<crate::AdminInfo> {
        if idx >= self.admins().len() {
            return Err(Error::runtime("GraphTile AdminInfo index out of bounds"));
        }
        let admin = &self.admins()[idx];
        let tl = self.textlist();
        let country = String::from_utf8_lossy(c_str_at(tl, admin.country_offset() as usize));
        let state = String::from_utf8_lossy(c_str_at(tl, admin.state_offset() as usize));
        Ok(crate::AdminInfo::new(
            &country,
            &state,
            &admin.country_iso(),
            &admin.state_iso(),
        ))
    }

    /// `GetSigns(idx, index_linguistic_map, signs_on_node)`: the signs of an edge (or of a node
    /// with `signs_on_node`); linguistic records go to `linguistics`, keeping the highest
    /// ranked phonetic alphabet per name index and language.
    pub fn get_signs(
        &self,
        idx: u32,
        linguistics: &mut LinguisticMap,
        signs_on_node: bool,
    ) -> Result<Vec<crate::SignInfo>> {
        use crate::edge_info::{K_LINGUISTIC_HEADER_SIZE, LinguisticTextHeader};
        use crate::sign::SignType;
        let all = self.signs();
        let mut signs = Vec::new();
        if all.is_empty() {
            return Ok(signs);
        }
        let textlist = self.textlist();
        let mut found = lower_index(all, idx, Sign::index);
        while found < all.len() && all[found].index() == idx {
            let s = &all[found];
            found += 1;
            if (s.text_offset() as usize) >= textlist.len() {
                return Err(Error::runtime("GetSigns: offset exceeds size of text list"));
            }
            let text = &textlist[s.text_offset() as usize..];
            if s.tagged() && s.sign_type() == SignType::Linguistic {
                // is_route_num_type marks a node phoneme
                if s.is_route_num_type() == signs_on_node {
                    let mut p = 0usize;
                    while p < text.len() && text[p] != 0 {
                        let header = LinguisticTextHeader::read(&text[p..]);
                        let start = p + K_LINGUISTIC_HEADER_SIZE;
                        let end = (start + usize::from(header.length())).min(text.len());
                        let attrs = (
                            header.language(),
                            header.phonetic_alphabet(),
                            text[start.min(text.len())..end].to_vec(),
                        );
                        p = start + usize::from(header.length());
                        match linguistics.get_mut(&header.name_index()) {
                            None => {
                                linguistics.insert(header.name_index(), attrs);
                            }
                            Some(existing) => {
                                if attrs.1 > existing.1
                                    && attrs.1 != crate::PronunciationAlphabet::None.0
                                    && attrs.0 == existing.0
                                {
                                    *existing = attrs;
                                }
                            }
                        }
                    }
                }
                continue;
            }
            let is_node_sign_type =
                s.sign_type() == SignType::JunctionName || s.sign_type() == SignType::TollName;
            if is_node_sign_type == signs_on_node {
                let t = String::from_utf8_lossy(c_str_at(text, 0)).into_owned();
                signs.push(crate::SignInfo::new(
                    s.sign_type(),
                    s.is_route_num_type(),
                    s.tagged(),
                    false,
                    0,
                    0,
                    t,
                ));
            }
        }
        if signs.is_empty() {
            tracing::error!("No signs found for idx = {idx}");
        }
        Ok(signs)
    }

    /// `GetLaneConnectivity(idx)`: the lane connections ending on edge `idx`.
    pub fn get_lane_connectivity(&self, idx: u32) -> &[LaneConnectivity] {
        let lc = self.lane_connectivity();
        if lc.is_empty() {
            tracing::error!("No lane connections found for idx = {idx}");
            return &[];
        }
        let start = lower_index(lc, idx, LaneConnectivity::to);
        let mut end = start;
        while end < lc.len() && lc[end].to() == idx {
            end += 1;
        }
        &lc[start..end]
    }

    /// `GetNextDeparture`: the next departure along `lineid` at or after `current_time`
    /// (seconds from midnight) valid on the day. A frequency based departure comes back with
    /// its departure time advanced to the first run at or after `current_time`.
    ///
    /// # Errors
    /// An out of range schedule index, or an invalid frequency departure.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    pub fn get_next_departure(
        &self,
        lineid: u32,
        current_time: u32,
        day: u32,
        dow: u32,
        date_before_tile: bool,
        wheelchair: bool,
        bicycle: bool,
    ) -> Result<Option<TransitDeparture>> {
        use crate::transit::K_FIXED_SCHEDULE;
        let departures = self.transit_departures();
        if departures.is_empty() {
            return Ok(None);
        }
        let mut found = first_departure(departures, lineid, current_time);
        while found < departures.len() && departures[found].lineid() == lineid {
            let d = &departures[found];
            found += 1;
            // C++ dereferences the null schedule of a tile without schedules
            let schedule_valid = self
                .get_transit_schedule(d.schedule_index())?
                .is_some_and(|s| s.is_valid(day, dow, date_before_tile));
            if (wheelchair && !d.wheelchair_accessible())
                || (bicycle && !d.bicycle_accessible())
                || !schedule_valid
            {
                continue;
            }
            if d.departure_type() == K_FIXED_SCHEDULE {
                return Ok(Some(*d));
            }
            // only frequencies.txt exact_times=true is respected
            let mut departure_time = d.departure_time();
            let end_time = d.end_time();
            let frequency = d.frequency();
            while departure_time < current_time && departure_time < end_time {
                departure_time += frequency;
            }
            if departure_time >= end_time {
                continue;
            }
            return frequency_departure(d, departure_time).map(Some);
        }
        tracing::debug!(
            "No more departures found for lineid = {lineid} current_time = {current_time}"
        );
        Ok(None)
    }

    /// `GetTransitDeparture(lineid, tripid, current_time)`.
    ///
    /// # Errors
    /// An invalid frequency departure.
    pub fn get_transit_departure(
        &self,
        lineid: u32,
        tripid: u32,
        current_time: u32,
    ) -> Result<Option<TransitDeparture>> {
        use crate::transit::K_FIXED_SCHEDULE;
        let departures = self.transit_departures();
        if departures.is_empty() {
            return Ok(None);
        }
        let mut found = first_departure(departures, lineid, current_time);
        while found < departures.len() && departures[found].lineid() == lineid {
            let d = &departures[found];
            found += 1;
            if d.tripid() != tripid {
                continue;
            }
            if d.departure_type() == K_FIXED_SCHEDULE {
                return Ok(Some(*d));
            }
            let mut departure_time = d.departure_time();
            let end_time = d.end_time();
            let frequency = d.frequency();
            while departure_time < current_time && departure_time < end_time {
                departure_time += frequency;
            }
            if departure_time >= current_time && departure_time < end_time {
                return frequency_departure(d, departure_time).map(Some);
            }
        }
        tracing::info!("No departures found for lineid = {lineid} and tripid = {tripid}");
        Ok(None)
    }

    /// `GetTransitStop(idx)`: `None` when the tile has no stops.
    pub fn get_transit_stop(&self, idx: u32) -> Result<Option<&TransitStop>> {
        let stops = self.transit_stops();
        if stops.is_empty() {
            return Ok(None);
        }
        stops
            .get(idx as usize)
            .map(Some)
            .ok_or_else(|| Error::runtime("GraphTile Transit Stop index out of bounds"))
    }

    /// `GetTransitRoute(idx)`: `None` when the tile has no routes.
    pub fn get_transit_route(&self, idx: u32) -> Result<Option<&TransitRoute>> {
        let routes = self.transit_routes();
        if routes.is_empty() {
            return Ok(None);
        }
        routes
            .get(idx as usize)
            .map(Some)
            .ok_or_else(|| Error::runtime("GraphTile GetTransitRoute index out of bounds"))
    }

    /// `GetTransitSchedule(idx)`: `None` when the tile has no schedules.
    pub fn get_transit_schedule(&self, idx: u32) -> Result<Option<&TransitSchedule>> {
        let schedules = self.transit_schedules();
        if schedules.is_empty() {
            return Ok(None);
        }
        schedules
            .get(idx as usize)
            .map(Some)
            .ok_or_else(|| Error::runtime("GraphTile GetTransitSchedule index out of bounds"))
    }

    /// `GetTransitOperatorId`: a request-local id per operator onestop id (1, 2, ... in order
    /// of first use), 0 when the route has none.
    pub fn get_transit_operator_id(
        &self,
        routeid: u32,
        operators: &mut HashMap<String, u32>,
    ) -> Result<u32> {
        let Some(route) = self.get_transit_route(routeid)? else {
            return Ok(0);
        };
        if route.op_by_onestop_id_offset() == 0 {
            return Ok(0);
        }
        let operator_name = self.get_name(route.op_by_onestop_id_offset())?;
        if let Some(&id) = operators.get(&operator_name) {
            return Ok(id);
        }
        let id = operators.len() as u32 + 1;
        operators.insert(operator_name, id);
        Ok(id)
    }
}
