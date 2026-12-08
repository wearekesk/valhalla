//! Port of `valhalla/mjolnir/graphenhancer.h` / `src/mjolnir/graphenhancer.cc`: enhances the
//! local level with headings, driveability, opposing indexes, density, country access, speeds,
//! name consistency, edge transitions, internal intersections, stop/yield signs, turn lanes,
//! not-thru edges and access restriction units.
//!
//! Determinism: the C++ rewrites tiles in place while other threads (and later tiles of the same
//! thread, after a cache miss) read neighbor tiles, so cross-tile reads may see enhanced or
//! original data depending on a random tile order. Here every enhanced tile is staged next to
//! its input and only renamed into place once all tiles are done: every read sees the input
//! tiles, which makes the output independent of thread count and tile order.

// branch structure follows graphenhancer.cc
#![allow(
    clippy::explicit_counter_loop,
    clippy::manual_range_contains,
    clippy::unnecessary_unwrap,
    clippy::collapsible_if
)]

mod util_helpers;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use baldr::graphconstants::{
    AccessType, IntersectionType, K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS,
    K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_MAX_DENSITY, K_MAX_INTERNAL_LENGTH, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_NUMBER_OF_EDGE_TRANSITIONS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS,
    K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS, NodeType, RoadClass, Traversability, Use,
    get_offset_for_heading,
};
use baldr::node_info::K_MAX_LOCAL_EDGE_INDEX;
use baldr::street_name::StreetNamesFactory;
use baldr::turn_lanes::{
    K_TURN_LANE_EMPTY, K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_RIGHT,
    K_TURN_LANE_SHARP_LEFT, K_TURN_LANE_SHARP_RIGHT, K_TURN_LANE_SLIGHT_LEFT,
    K_TURN_LANE_SLIGHT_RIGHT, K_TURN_LANE_THROUGH,
};
use baldr::{
    AccessRestriction, DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy, TileLevel,
    TurnLanes, TurnType,
};
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::constants::{
    K_METERS_PER_DEGREE_LAT, K_METERS_PER_KM, K_RAD_PER_DEG, K_TONS_SHORT_TO_METRIC,
};
use midgard::fast_hash::{FastBuildHasher, FastHashMap, FastHashSet};
use midgard::util::get_turn_degree;
use midgard::{AABB2, PointLL};
use rayon::prelude::*;

use crate::countryaccess::{get_access, set_country_access};
use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, tile_path};
use crate::osmaccess::OSMAccess;
use crate::osmdata::OSMData;
use crate::seq::Sequence;
use crate::speed_assigner::SpeedAssigner;
use crate::util::{BuildStats, Counter, K_MINOR, K_STOP_SIGN, K_YIELD_SIGN};

pub use util_helpers::{get_opposing_edge_index, process_edge_transitions, shapes_match};

/// Number of tries when determining not thru edges.
pub const K_MAX_NO_THRU_TRIES: u32 = 256;
/// Radius (km) used for density.
pub const K_DENSITY_RADIUS: f32 = 2.0;
// float(kDensityRadius * kMetersPerKm / double kMetersPerDegreeLat)
const K_DENSITY_LAT_DEG: f32 =
    ((K_DENSITY_RADIUS * K_METERS_PER_KM) as f64 / K_METERS_PER_DEGREE_LAT) as f32;

const AUTO: u32 = K_AUTO_ACCESS as u32;

/// `enhancer_stats`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnhancerStats {
    pub max_density: f32,
    pub not_thru: u32,
    pub no_country_found: u32,
    pub internalcount: u32,
    pub turnchannelcount: u32,
    pub rampcount: u32,
    pub pencilucount: u32,
    pub density_counts: [u32; 16],
}

impl Default for EnhancerStats {
    fn default() -> Self {
        Self {
            max_density: f32::MIN_POSITIVE,
            not_thru: 0,
            no_country_found: 0,
            internalcount: 0,
            turnchannelcount: 0,
            rampcount: 0,
            pencilucount: 0,
            density_counts: [0; 16],
        }
    }
}

impl EnhancerStats {
    /// `operator()`: merge another thread's statistics (order independent).
    pub fn merge(&mut self, other: &EnhancerStats) {
        if self.max_density < other.max_density {
            self.max_density = other.max_density;
        }
        self.not_thru += other.not_thru;
        self.no_country_found += other.no_country_found;
        self.internalcount += other.internalcount;
        self.turnchannelcount += other.turnchannelcount;
        self.rampcount += other.rampcount;
        self.pencilucount += other.pencilucount;
        for i in 0..16 {
            self.density_counts[i] += other.density_counts[i];
        }
    }
}

/// `DensityCellId`: a grid cell of 2^14 1e-7 degree units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DensityCellId(pub u32);

impl DensityCellId {
    pub const GRID_LEVEL: u32 = 14;
    /// `kSizeDeg`: `static_cast<float>(1 << 14) / 1e7` stored as float.
    pub const SIZE_DEG: f32 = ((1u32 << Self::GRID_LEVEL) as f32 as f64 / 1e7) as f32;
    const COMPONENT_BITS: u32 = 16;
    const COMPONENT_MASK: u32 = (1 << Self::COMPONENT_BITS) - 1;

    pub fn from_ll(ll: PointLL) -> Self {
        let x = ((ll.lng() + 180.0) * 1e7) as u32 >> Self::GRID_LEVEL;
        let y = ((ll.lat() + 90.0) * 1e7) as u32 >> Self::GRID_LEVEL;
        Self((x & Self::COMPONENT_MASK) | ((y & Self::COMPONENT_MASK) << Self::COMPONENT_BITS))
    }

    /// Neighboring cell ids within the radius (degrees), in C++ order.
    pub fn neighbors(self, radius_lng_deg: f32, radius_lat_deg: f32) -> Vec<DensityCellId> {
        Self::neighbor_offsets(radius_lng_deg, radius_lat_deg)
            .into_iter()
            .map(|(nx, ny)| self.offset(nx, ny))
            .collect()
    }

    /// The (x, y) cell offsets of [`Self::neighbors`], in the same order.
    fn neighbor_offsets(radius_lng_deg: f32, radius_lat_deg: f32) -> Vec<(i32, i32)> {
        let xn = (radius_lng_deg / Self::SIZE_DEG).ceil() as i32;
        let yn = (radius_lat_deg / Self::SIZE_DEG).ceil() as i32;
        let mut out = Vec::with_capacity((4 * xn * yn).max(0) as usize);
        for nx in -xn..=xn {
            for ny in -yn..=yn {
                if nx * nx + ny * ny <= xn * yn {
                    out.push((nx, ny));
                }
            }
        }
        out
    }

    fn x(self) -> u32 {
        self.0 & Self::COMPONENT_MASK
    }

    fn y(self) -> u32 {
        (self.0 >> Self::COMPONENT_BITS) & Self::COMPONENT_MASK
    }

    fn offset(self, nx: i32, ny: i32) -> Self {
        let x = self.x() as i32;
        let y = self.y() as i32;
        Self(
            ((x + nx) as u32 & Self::COMPONENT_MASK)
                | (((y + ny) as u32 & Self::COMPONENT_MASK) << Self::COMPONENT_BITS),
        )
    }
}

/// Road lengths of the density cells around one tile in a dense grid of masked cell
/// coordinates starting at `x0`, `y0` (wrapping like the cell ids do).
struct DenseCells {
    x0: u32,
    y0: u32,
    width: u32,
    height: u32,
    values: Vec<f32>,
}

impl DenseCells {
    fn new(min: DensityCellId, max: DensityCellId) -> Self {
        let mask = DensityCellId::COMPONENT_MASK;
        let width = (max.x().wrapping_sub(min.x()) & mask) + 1;
        let height = (max.y().wrapping_sub(min.y()) & mask) + 1;
        Self {
            x0: min.x(),
            y0: min.y(),
            width,
            height,
            values: vec![0.0; width as usize * height as usize],
        }
    }

    fn index(&self, cell: DensityCellId) -> Option<usize> {
        let mask = DensityCellId::COMPONENT_MASK;
        let dx = cell.x().wrapping_sub(self.x0) & mask;
        let dy = cell.y().wrapping_sub(self.y0) & mask;
        (dx < self.width && dy < self.height)
            .then(|| dy as usize * self.width as usize + dx as usize)
    }
}

/// Set of turn types (bit per `Turn::Type`).
#[derive(Debug, Clone, Copy, Default)]
struct TurnSet(u8);

impl TurnSet {
    fn insert(&mut self, t: TurnType) {
        self.0 |= 1 << t.0;
    }
    fn has(self, t: TurnType) -> bool {
        self.0 & (1 << t.0) != 0
    }
    fn is_empty(self) -> bool {
        self.0 == 0
    }
}

fn edge_shape(tile: &GraphTile, edge: &DirectedEdge) -> Result<Vec<PointLL>> {
    let ei = tile.edgeinfo(edge)?;
    ei.shape()
        .map_err(|e| MjolnirError::Runtime(e.message().to_string()))
}

/// Heading at the start of the edge in its direction of travel, rounded like `std::round`.
fn edge_heading(tile: &GraphTile, edge: &DirectedEdge, reverse_if_forward: bool) -> Result<u32> {
    let mut shape = edge_shape(tile, edge)?;
    if edge.forward() == reverse_if_forward {
        shape.reverse();
    }
    let offset = get_offset_for_heading(edge.classification(), edge.use_type());
    Ok(PointLL::heading_along_polyline(&shape, f64::from(offset)).round() as u32)
}

/// Tiles needed while enhancing one tile: the tile itself and the reader for its neighbors.
struct Tiles<'a> {
    tile: &'a GraphTilePtr,
    reader: &'a GraphReader,
}

impl Tiles<'_> {
    fn get(&self, id: GraphId) -> Result<GraphTilePtr> {
        if self.tile.id() == id.tile_base() {
            return Ok(self.tile.clone());
        }
        self.reader
            .get_graph_tile(id)
            .ok_or_else(|| MjolnirError::Runtime(format!("Failed to get tile {}", id.tile_base())))
    }
}

/// `GetTurnTypes`: turn types from the edge onto the drivable outbound edges at its end node.
fn get_turn_types(de: &DirectedEdge, tiles: &Tiles<'_>) -> Result<TurnSet> {
    let heading = (edge_heading(tiles.tile, de, true)? + 180) % 360;
    let tile = tiles.get(de.endnode())?;
    let node = *tile.node(de.endnode().id() as usize)?;
    let mut out = TurnSet::default();
    for i in 0..node.edge_count() {
        let d = tile.directededge((node.edge_index() + i) as usize)?;
        if i == de.opp_local_idx()
            || d.forwardaccess() & AUTO == 0
            || (de.restrictions() & (1 << d.localedgeidx())) != 0
        {
            continue;
        }
        let to_heading = edge_heading(&tile, d, false)?;
        out.insert(TurnType::from_degree(get_turn_degree(heading, to_heading)));
    }
    Ok(out)
}

fn enhance_right_lane(de: &DirectedEdge, tiles: &Tiles<'_>, tls: &mut [u16]) -> Result<()> {
    let t = get_turn_types(de, tiles)?;
    let index = tls.len() - 1;
    let mut tl = tls[index];
    if t.has(TurnType::SlightRight) && tl == K_TURN_LANE_THROUGH && t.has(TurnType::Straight) {
        tl |= K_TURN_LANE_SLIGHT_RIGHT;
    }
    if t.has(TurnType::Right) {
        tl |= K_TURN_LANE_RIGHT;
    }
    if t.has(TurnType::SharpRight) {
        tl |= K_TURN_LANE_SHARP_RIGHT;
    }
    tls[index] = tl;
    Ok(())
}

fn enhance_left_lane(de: &DirectedEdge, tiles: &Tiles<'_>, tls: &mut [u16]) -> Result<()> {
    let t = get_turn_types(de, tiles)?;
    let mut tl = tls[0];
    if t.has(TurnType::SlightLeft) && tl == K_TURN_LANE_THROUGH && t.has(TurnType::Straight) {
        tl |= K_TURN_LANE_SLIGHT_LEFT;
    }
    if t.has(TurnType::Left) {
        tl |= K_TURN_LANE_LEFT;
    }
    if t.has(TurnType::SharpLeft) {
        tl |= K_TURN_LANE_SHARP_LEFT;
    }
    tls[0] = tl;
    Ok(())
}

const LEFTISH: u16 = K_TURN_LANE_LEFT | K_TURN_LANE_SHARP_LEFT | K_TURN_LANE_SLIGHT_LEFT;
const RIGHTISH: u16 = K_TURN_LANE_RIGHT | K_TURN_LANE_SHARP_RIGHT | K_TURN_LANE_SLIGHT_RIGHT;

fn is_none(v: u16) -> bool {
    v == K_TURN_LANE_EMPTY || v == K_TURN_LANE_NONE
}

/// `ProcessLanes`: fills unspecified lanes with through lanes.
pub fn process_lanes(is_left: bool, end_on_turn: bool, tls: &mut [u16]) -> bool {
    let mut updated = false;
    let mut previous = 0u16;
    if is_left {
        for v in tls.iter_mut() {
            if (*v & (LEFTISH | K_TURN_LANE_THROUGH)) != 0
                && (previous == 0 || previous & (LEFTISH | K_TURN_LANE_THROUGH) != 0)
            {
                previous = *v;
            } else if previous != 0 && is_none(*v) {
                *v = K_TURN_LANE_THROUGH;
                if !end_on_turn {
                    updated = true;
                }
            } else if previous != 0 && *v & RIGHTISH != 0 {
                updated = end_on_turn;
                break;
            } else {
                updated = false;
                break;
            }
        }
    } else {
        for v in tls.iter_mut().rev() {
            if (*v & (RIGHTISH | K_TURN_LANE_THROUGH)) != 0
                && (previous == 0 || previous & (RIGHTISH | K_TURN_LANE_THROUGH) != 0)
            {
                previous = *v;
            } else if previous != 0 && is_none(*v) {
                *v = K_TURN_LANE_THROUGH;
                updated = true;
            } else {
                updated = false;
                break;
            }
        }
    }
    updated
}

fn lanemasks(s: &str) -> Vec<u16> {
    TurnLanes::lanemasks(s).unwrap_or_default()
}

/// `UpdateTurnLanes`: enhances the turn lanes of an edge and adds them to the tile.
fn update_turn_lanes(
    osmdata: &OSMData,
    idx: u32,
    de: &mut DirectedEdge,
    tilebuilder: &mut GraphTileBuilder,
    tiles: &Tiles<'_>,
    turn_lanes: &mut Vec<TurnLanes>,
) -> Result<()> {
    let has_turn_right = |t: TurnSet| {
        t.has(TurnType::SlightRight) || t.has(TurnType::Right) || t.has(TurnType::SharpRight)
    };
    let has_turn_left = |t: TurnSet| {
        t.has(TurnType::SlightLeft) || t.has(TurnType::Left) || t.has(TurnType::SharpLeft)
    };
    if !de.turnlanes() {
        return Ok(());
    }
    let index = tiles.tile.turnlanes_offset(idx);
    let tags = osmdata.name_offset_map.name(index);
    let mut s = TurnLanes::get_turn_lane_string(&tags);
    let mut tls = lanemasks(&s);
    if tls.is_empty() {
        // nothing to enhance (C++ would index an empty vector)
        let offset = tilebuilder.add_name(s.as_bytes());
        turn_lanes.push(TurnLanes::new(idx, offset));
        return Ok(());
    }

    let mut updated = process_lanes(true, true, &mut tls);

    if !updated {
        tls = lanemasks(&s);
        let t = get_turn_types(de, tiles)?;
        if t.is_empty() {
            de.set_turnlanes(false);
            return Ok(());
        }
        updated = process_lanes(true, false, &mut tls);
        if updated && has_turn_left(t) && de.start_restriction() == 0 {
            enhance_right_lane(de, tiles, &mut tls)?;
        }
    }

    if !updated {
        tls = lanemasks(&s);
        let back = tls[tls.len() - 1];
        if back & RIGHTISH != 0 && is_none(tls[0]) {
            let t = get_turn_types(de, tiles)?;
            if t.is_empty() {
                de.set_turnlanes(false);
                return Ok(());
            }
            updated = process_lanes(false, false, &mut tls);
            if updated && has_turn_right(t) && de.start_restriction() == 0 {
                enhance_left_lane(de, tiles, &mut tls)?;
            }
        }
    }

    if !updated {
        tls = lanemasks(&s);
        let back = tls[tls.len() - 1];
        if tls[0] & K_TURN_LANE_THROUGH != 0 && is_none(back) {
            let mut previous = 0u16;
            for v in &mut tls {
                if *v & K_TURN_LANE_THROUGH != 0
                    && (previous == 0 || previous & K_TURN_LANE_THROUGH != 0)
                {
                    previous = *v;
                } else if previous != 0 && is_none(*v) {
                    *v = K_TURN_LANE_THROUGH;
                    updated = true;
                } else {
                    updated = false;
                    break;
                }
            }
            if updated && de.start_restriction() == 0 {
                enhance_right_lane(de, tiles, &mut tls)?;
                enhance_left_lane(de, tiles, &mut tls)?;
            }
        }
    }

    if !updated {
        tls = lanemasks(&s);
        let back = tls[tls.len() - 1];
        let mut previous = 0u16;
        if back & K_TURN_LANE_THROUGH != 0 && is_none(tls[0]) {
            // the C++ tests the (fixed) back lane here, not the current one
            for k in (0..tls.len()).rev() {
                if back & K_TURN_LANE_THROUGH != 0
                    && (previous == 0 || previous & K_TURN_LANE_THROUGH != 0)
                {
                    previous = tls[k];
                } else if previous != 0 && is_none(tls[k]) {
                    tls[k] = K_TURN_LANE_THROUGH;
                    updated = true;
                } else {
                    updated = false;
                    break;
                }
            }
            if updated && de.start_restriction() == 0 {
                enhance_right_lane(de, tiles, &mut tls)?;
                enhance_left_lane(de, tiles, &mut tls)?;
            }
        }
    }

    if updated {
        s = TurnLanes::get_turn_lane_string(&TurnLanes::turnlane_string(&tls));
    }
    let offset = tilebuilder.add_name(s.as_bytes());
    turn_lanes.push(TurnLanes::new(idx, offset));
    Ok(())
}

/// `IsNotThruEdge`: the edge enters a region whose only exit is the edge itself.
fn is_not_thru_edge(
    reader: &GraphReader,
    tiles: &Tiles<'_>,
    startnode: GraphId,
    de: &DirectedEdge,
) -> Result<bool> {
    thread_local! {
        static SCRATCH: std::cell::RefCell<(FastHashSet<GraphId>, Vec<GraphId>)> =
            std::cell::RefCell::new((
                FastHashSet::with_capacity_and_hasher(256, FastBuildHasher::default()),
                Vec::with_capacity(256 * 10),
            ));
    }
    SCRATCH.with_borrow_mut(|(visited, expandset)| {
        visited.clear();
        expandset.clear();
        not_thru_search(reader, tiles, startnode, de, visited, expandset)
    })
}

fn not_thru_search(
    reader: &GraphReader,
    tiles: &Tiles<'_>,
    startnode: GraphId,
    de: &DirectedEdge,
    visited: &mut FastHashSet<GraphId>,
    expandset: &mut Vec<GraphId>,
) -> Result<bool> {
    let mut pos = 0usize;
    expandset.push(de.endnode());
    let mut tile: Option<GraphTilePtr> = None;
    for n in 0..K_MAX_NO_THRU_TRIES {
        if pos == expandset.len() {
            return Ok(true);
        }
        let expandnode = expandset[pos];
        pos += 1;
        visited.insert(expandnode);
        if tile
            .as_ref()
            .is_none_or(|t| t.id() != expandnode.tile_base())
        {
            tile = Some(if tiles.tile.id() == expandnode.tile_base() {
                tiles.tile.clone()
            } else {
                reader.get_graph_tile(expandnode).ok_or_else(|| {
                    MjolnirError::Runtime(format!("Failed to get tile {}", expandnode.tile_base()))
                })?
            });
        }
        let t = tile.as_ref().expect("tile set above");
        let node = *t.node(expandnode.id() as usize)?;
        for i in 0..node.edge_count() {
            let d = t.directededge((node.edge_index() + i) as usize)?;
            if n == 0
                && d.endnode() == startnode
                && d.forwardaccess() == de.reverseaccess()
                && d.reverseaccess() == de.forwardaccess()
                && d.length() == de.length()
                && startnode.tileid() == expandnode.tileid()
                && d.edgeinfo_offset() == de.edgeinfo_offset()
            {
                continue;
            }
            if d.classification() < RoadClass::Tertiary || d.endnode() == startnode {
                return Ok(false);
            }
            if !visited.contains(&d.endnode()) {
                expandset.push(d.endnode());
            }
        }
    }
    Ok(false)
}

/// `SetStopYieldSignInfo`.
fn set_stop_yield_sign_info(
    tiles: &Tiles<'_>,
    startnodeinfo: &NodeInfo,
    de: &mut DirectedEdge,
) -> Result<()> {
    let start_tile = tiles.tile;
    if de.stop_sign() || de.yield_sign() {
        for k in 0..startnodeinfo.local_edge_count() {
            let from = start_tile.directededge((startnodeinfo.edge_index() + k) as usize)?;
            if de.deadend()
                && (from.classification() > de.classification()
                    || (from.classification() == de.classification()
                        && (from.use_type() == Use::Ramp || from.use_type() == Use::TurnChannel)))
            {
                de.set_stop_sign(false);
                de.set_yield_sign(false);
                de.set_deadend(false);
                return Ok(());
            }
        }
        if de.forwardaccess() & AUTO == 0 {
            de.set_stop_sign(false);
            de.set_yield_sign(false);
            de.set_deadend(false);
            return Ok(());
        }
    }

    let tile = tiles.get(de.endnode())?;
    let node = *tile.node(de.endnode().id() as usize)?;
    let ti = node.transition_index();
    if ti != 0 {
        let minor = ti & u32::from(K_MINOR) != 0;
        let stop = ti & u32::from(K_STOP_SIGN) != 0;
        let yield_ = ti & u32::from(K_YIELD_SIGN) != 0;
        let mut rc = de.classification();
        if stop || yield_ {
            for i in 0..node.edge_count() {
                let d = tile.directededge((node.edge_index() + i) as usize)?;
                if !d.is_road() || d.reverseaccess() & AUTO == 0 {
                    continue;
                }
                if minor && rc > d.classification() {
                    rc = d.classification();
                }
            }
            if minor {
                if de.forwardaccess() & AUTO != 0
                    && (de.classification() > rc
                        || (de.classification() == rc
                            && (de.use_type() == Use::Ramp || de.use_type() == Use::TurnChannel)))
                {
                    de.set_stop_sign(stop);
                    de.set_yield_sign(yield_);
                }
            } else if de.forwardaccess() & AUTO != 0 {
                de.set_stop_sign(stop);
                de.set_yield_sign(yield_);
            }
        }
    }
    de.set_deadend(false);
    Ok(())
}

/// `IsIntersectionInternal`.
fn is_intersection_internal(
    tiles: &Tiles<'_>,
    startnodeinfo: &NodeInfo,
    de: &DirectedEdge,
    idx: u32,
) -> Result<bool> {
    if de.length() as f32 > K_MAX_INTERNAL_LENGTH
        || de.roundabout()
        || de.use_type() > Use::Cycleway
    {
        return Ok(false);
    }
    let has_turn_right = |t: TurnSet| t.has(TurnType::Right) || t.has(TurnType::SharpRight);
    let has_turn_left = |t: TurnSet| t.has(TurnType::Left) || t.has(TurnType::SharpLeft);
    let start_tile = tiles.tile;

    if startnodeinfo.edge_count() == 2 {
        for i in 0..2 {
            let d = start_tile.directededge((startnodeinfo.edge_index() + i) as usize)?;
            if i != idx && d.endnode() == de.endnode() {
                return Ok(false);
            }
        }
    }

    let mut oneway_inbound = false;
    let mut heading = startnodeinfo.heading(idx);
    let mut incoming = TurnSet::default();
    for i in 0..startnodeinfo.edge_count() {
        let d = start_tile.directededge((startnodeinfo.edge_index() + i) as usize)?;
        if i == idx || !d.is_road() || d.reverseaccess() & AUTO == 0 {
            continue;
        }
        if d.roundabout() {
            return Ok(false);
        }
        let from_heading = (startnodeinfo.heading(i) + 180) % 360;
        let turndegree = get_turn_degree(from_heading, heading);
        incoming.insert(TurnType::from_degree(turndegree));
        if d.forwardaccess() & AUTO == 0 && !d.link() && !(turndegree < 30 || turndegree > 330) {
            oneway_inbound = true;
        }
    }
    if !oneway_inbound {
        return Ok(false);
    }

    let tile = tiles.get(de.endnode())?;
    let node = *tile.node(de.endnode().id() as usize)?;
    for i in 0..node.edge_count() {
        if i == de.opp_local_idx() {
            let d = tile.directededge((node.edge_index() + i) as usize)?;
            let hdg = edge_heading(&tile, d, false)?;
            heading = (hdg + 180) % 360;
            break;
        }
    }

    let mut oneway_outbound = false;
    let mut outgoing = TurnSet::default();
    for i in 0..node.edge_count() {
        let d = tile.directededge((node.edge_index() + i) as usize)?;
        if i == de.opp_local_idx() || !d.is_road() || d.forwardaccess() & AUTO == 0 {
            continue;
        }
        if d.roundabout() {
            return Ok(false);
        }
        let to_heading = edge_heading(&tile, d, false)?;
        let turndegree = get_turn_degree(heading, to_heading);
        outgoing.insert(TurnType::from_degree(turndegree));
        if d.reverseaccess() & AUTO == 0 && !d.link() && !(turndegree < 30 || turndegree > 330) {
            oneway_outbound = true;
        }
    }
    if !oneway_outbound {
        return Ok(false);
    }
    if (has_turn_left(incoming) && has_turn_right(outgoing))
        || (has_turn_right(incoming) && has_turn_left(outgoing))
        || (has_turn_left(outgoing) && has_turn_right(outgoing))
    {
        return Ok(false);
    }
    Ok(true)
}

fn node_roadlengths(tile: &GraphTile, node: &NodeInfo) -> Result<f32> {
    let mut roadlengths = 0.0f32;
    for i in 0..node.edge_count() {
        let d = tile.directededge((node.edge_index() + i) as usize)?;
        let u = d.use_type();
        if d.is_road()
            || u == Use::Ramp
            || u == Use::TurnChannel
            || u == Use::Alley
            || u == Use::EmergencyAccess
        {
            roadlengths += d.length() as f32;
        }
    }
    Ok(roadlengths)
}

/// `BuildDensityIndex`: relative density (0-15) per grid cell of the tile.
fn build_density_index(
    reader: &GraphReader,
    tile: &GraphTile,
    tile_level: &TileLevel,
    stats: &mut EnhancerStats,
) -> Result<FastHashMap<DensityCellId, u32>> {
    let size = DensityCellId::SIZE_DEG;
    let tile_bbox = tile_level.tiles.tile_bounds_id(tile.id().tileid() as i32);
    let lat_cos = (f64::from(K_RAD_PER_DEG) * tile_bbox.center().lat()) as f32;
    let lat_cos = lat_cos.cos();
    let density_lng_deg = K_DENSITY_LAT_DEG / lat_cos;
    let bbox = AABB2::<PointLL>::new(
        tile_bbox.minpt().lng() - f64::from(density_lng_deg + size),
        tile_bbox.minpt().lat() - f64::from(K_DENSITY_LAT_DEG + size),
        tile_bbox.maxpt().lng() + f64::from(density_lng_deg + size),
        tile_bbox.maxpt().lat() + f64::from(K_DENSITY_LAT_DEG + size),
    );

    let mut grid: FastHashMap<DensityCellId, f32> = FastHashMap::default();
    let base_ll = tile.header().base_ll();
    for node in tile.nodes() {
        *grid
            .entry(DensityCellId::from_ll(node.latlng(base_ll)))
            .or_insert(0.0) += node_roadlengths(tile, node)?;
    }
    for t in tile_level.tiles.tile_list(&bbox) {
        let tile_id = GraphId::new(t as u32, u32::from(tile_level.level), 0);
        if tile_id == tile.id() {
            continue;
        }
        let Some(newtile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        if newtile.header().nodecount() == 0 {
            continue;
        }
        let base_ll = newtile.header().base_ll();
        for node in newtile.nodes() {
            let ll = node.latlng(base_ll);
            if bbox.contains(&ll) {
                *grid.entry(DensityCellId::from_ll(ll)).or_insert(0.0) +=
                    node_roadlengths(&newtile, node)?;
            }
        }
    }

    let cell_size_km =
        (f64::from(size) * K_METERS_PER_DEGREE_LAT / f64::from(K_METERS_PER_KM)) as f32;
    let cell_area = cell_size_km * cell_size_km * lat_cos;
    let offsets = DensityCellId::neighbor_offsets(density_lng_deg, K_DENSITY_LAT_DEG);
    // every cell lies in the bbox, so the neighbor sums read a dense grid; a cell absent from
    // the map adds +0.0 to a non-negative sum, which leaves it unchanged
    let mut dense = DenseCells::new(
        DensityCellId::from_ll(bbox.minpt()),
        DensityCellId::from_ll(bbox.maxpt()),
    );
    let mut all_inside = true;
    for (&cell, &v) in &grid {
        match dense.index(cell) {
            Some(i) => dense.values[i] = v,
            None => all_inside = false,
        }
    }
    let mut index = FastHashMap::with_capacity_and_hasher(grid.len(), FastBuildHasher::default());
    for &cell in grid.keys() {
        let mut roadlengths = 0.0f32;
        if all_inside {
            for &(nx, ny) in &offsets {
                if let Some(i) = dense.index(cell.offset(nx, ny)) {
                    roadlengths += dense.values[i];
                }
            }
        } else {
            for &(nx, ny) in &offsets {
                if let Some(v) = grid.get(&cell.offset(nx, ny)) {
                    roadlengths += *v;
                }
            }
        }
        let density = (roadlengths * 0.0005) / (cell_area * offsets.len() as f32);
        if density > stats.max_density {
            stats.max_density = density;
        }
        let relative = (density * 0.7).round() as u32;
        index.insert(cell, relative.min(15));
    }
    Ok(index)
}

/// `ConsistentNames`: both edges unnamed or they share a base name.
pub fn consistent_names(
    country_code: &str,
    names1: &[(String, bool)],
    names2: &[(String, bool)],
) -> bool {
    let s1 = StreetNamesFactory::create(country_code, names1.iter().cloned());
    let s2 = StreetNamesFactory::create(country_code, names2.iter().cloned());
    if s1.is_empty() && s2.is_empty() {
        return true;
    }
    !s1.find_common_base_names(&s2).is_empty()
}

struct Context<'a> {
    tile_dir: PathBuf,
    osmdata: &'a OSMData,
    reader: &'a GraphReader,
    country_access: HashMap<String, Vec<i32>>,
    speed_assigner: SpeedAssigner,
    infer_internal_intersections: bool,
    infer_turn_channels: bool,
    apply_country_overrides: bool,
    use_urban_tag: bool,
}

fn motorroad_access(de: &mut DirectedEdge, access: &OSMAccess) {
    let forward = de.forwardaccess();
    let reverse = de.reverseaccess();
    let vehicle = [
        K_AUTO_ACCESS,
        K_TRUCK_ACCESS,
        K_EMERGENCY_ACCESS,
        K_TAXI_ACCESS,
        K_HOV_ACCESS,
        K_MOPED_ACCESS,
        K_MOTORCYCLE_ACCESS,
        K_BUS_ACCESS,
    ];
    let has = |m: u32, b: u16| m & u32::from(b) != 0;
    let f_oneway_vehicle = vehicle.iter().any(|&b| has(forward, b) && !has(reverse, b));
    let r_oneway_vehicle = vehicle.iter().any(|&b| !has(forward, b) && has(reverse, b));
    let f_oneway_bicycle = has(forward, K_BICYCLE_ACCESS) && !has(reverse, K_BICYCLE_ACCESS);
    let r_oneway_bicycle = !has(forward, K_BICYCLE_ACCESS) && has(reverse, K_BICYCLE_ACCESS);
    let f_oneway_pedestrian =
        has(forward, K_PEDESTRIAN_ACCESS) && !has(reverse, K_PEDESTRIAN_ACCESS);
    let r_oneway_pedestrian =
        !has(forward, K_PEDESTRIAN_ACCESS) && has(reverse, K_PEDESTRIAN_ACCESS);
    let strip =
        !u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_MOPED_ACCESS | K_BICYCLE_ACCESS);
    let nf = get_access(
        forward,
        forward & strip,
        r_oneway_vehicle,
        r_oneway_bicycle,
        r_oneway_pedestrian,
        access,
    );
    let nr = get_access(
        reverse,
        reverse & strip,
        f_oneway_vehicle,
        f_oneway_bicycle,
        f_oneway_pedestrian,
        access,
    );
    de.set_forwardaccess(nf);
    de.set_reverseaccess(nr);
}

fn find_access(access_tags: &mut Sequence<OSMAccess>, way_id: u64) -> Result<Option<OSMAccess>> {
    let target = OSMAccess::new(way_id);
    let it = access_tags.find(&target, |a, b| a.way_id() < b.way_id())?;
    if it == access_tags.end() {
        return Ok(None);
    }
    Ok(Some(access_tags.get_at(it)))
}

/// Enhances one tile; returns the staged output path (or `None` for skipped tiles).
fn enhance_tile(
    ctx: &Context<'_>,
    access_tags: &mut Sequence<OSMAccess>,
    tile_id: GraphId,
    stats: &mut EnhancerStats,
) -> Result<Option<(PathBuf, PathBuf)>> {
    let reader = ctx.reader;
    let Some(tile) = reader.get_graph_tile(tile_id) else {
        return Ok(None);
    };
    if tile.header().nodecount() == 0 {
        return Ok(None);
    }
    let tiles = Tiles {
        tile: &tile,
        reader,
    };
    let tile_level = TileHierarchy::levels().last().expect("tile levels");
    let level = u32::from(tile_level.level);

    let mut tb = GraphTileBuilder::new(&ctx.tile_dir, tile_id, true, false)?;
    let ar_before = tile.header().access_restriction_count() as usize;
    let tl_before = tile.header().turnlane_count() as usize;
    let mut access_restrictions: Vec<AccessRestriction> = Vec::new();
    let mut turn_lanes: Vec<TurnLanes> = Vec::new();
    let id = tile_id.tileid();
    let nodecount = tile.header().nodecount() as usize;

    // First pass: headings, driveability, opposing local index
    for i in 0..nodecount {
        let startnode = GraphId::new(id, level, i as u32);
        let mut node = tb.nodes()[i];
        let count = node.edge_count();
        let ntrans = count.min(K_NUMBER_OF_EDGE_TRANSITIONS);
        if ntrans == 0 {
            return Err(MjolnirError::Runtime(
                "edge transitions set is empty".into(),
            ));
        }
        node.set_local_edge_count(ntrans);
        if ntrans > K_MAX_LOCAL_EDGE_INDEX + 1 {
            BuildStats::get().increment(Counter::ExceededMaxLocalEdgeCount);
        }
        let ei = node.edge_index() as usize;
        for j in 0..ntrans {
            let de = tb.directededges()[ei + j as usize];
            let heading = edge_heading(&tile, &de, false)?;
            node.set_heading(j, heading);
            let fwd = de.forwardaccess() & AUTO != 0;
            let rev = de.reverseaccess() & AUTO != 0;
            let t = match (fwd, rev) {
                (true, true) => Traversability::Both,
                (true, false) => Traversability::Forward,
                (false, true) => Traversability::Backward,
                (false, false) => Traversability::None,
            };
            node.set_local_driveability(j, t);
        }
        tb.nodes()[i] = node;
        for j in 0..count as usize {
            let mut de = tb.directededges()[ei + j];
            let endtile = tiles.get(de.endnode())?;
            if de.use_type() == Use::TurnChannel {
                stats.turnchannelcount += 1;
            } else if de.use_type() == Use::Ramp {
                stats.rampcount += 1;
            }
            de.set_opp_local_idx(get_opposing_edge_index(&endtile, startnode, &tile, &de));
            tb.directededges()[ei + j] = de;
        }
    }

    let density_index = if ctx.use_urban_tag {
        FastHashMap::default()
    } else {
        build_density_index(reader, &tile, tile_level, stats)?
    };

    // Second pass: density, admin, access, speeds, transitions, ...
    let base_ll = tile.header().base_ll();
    for i in 0..nodecount {
        let startnode = GraphId::new(id, level, i as u32);
        let mut node = tb.nodes()[i];

        let mut density = 0u32;
        if let Some(&d) = density_index.get(&DensityCellId::from_ll(node.latlng(base_ll))) {
            density = d;
            stats.density_counts[d as usize] += 1;
            node.set_density(d);
            if d > K_MAX_DENSITY {
                BuildStats::get().increment(Counter::ExceededMaxDensity);
            }
        }

        let admin_index = node.admin_index();
        let country_code = if admin_index != 0 {
            tb.admins_builder(admin_index as usize)?.country_iso()
        } else {
            stats.no_country_found += 1;
            String::new()
        };

        let mut drivable_count = 0u32;
        let ei = node.edge_index() as usize;
        let ntrans = node.local_edge_count();
        for j in 0..node.edge_count() {
            let idx = ei + j as usize;
            let mut de = tb.directededges()[idx];
            let e_offset = tile.edgeinfo(&de)?;

            let endtile = tiles.get(de.endnode())?;
            let end_admin_index = endtile.node(de.endnode().id() as usize)?.admin_index();
            let admin = *endtile.admin(end_admin_index as usize)?;
            let end_node_code = admin.country_iso();
            let end_node_state_code = admin.state_iso();

            if ctx.apply_country_overrides && country_code == end_node_code {
                let target = OSMAccess::new(e_offset.wayid());
                let country = ctx.country_access.get(&country_code);
                let u = de.use_type();
                if admin_index != 0
                    && country.is_some()
                    && u != Use::Ferry
                    && (de.classification() <= RoadClass::Primary
                        || matches!(
                            u,
                            Use::Bridleway
                                | Use::Cycleway
                                | Use::Footway
                                | Use::Path
                                | Use::Pedestrian
                                | Use::PedestrianCrossing
                                | Use::Sidewalk
                                | Use::Track
                        ))
                {
                    let access = country.expect("checked above");
                    if de.leaves_tile() {
                        if let Some(a) = find_access(access_tags, e_offset.wayid())? {
                            set_country_access(&mut de, access, &a);
                        } else {
                            BuildStats::get().increment(Counter::MissingAccessTags);
                        }
                    } else {
                        set_country_access(&mut de, access, &target);
                    }
                } else if country.is_none()
                    && de.classification() <= RoadClass::Primary
                    && de.leaves_tile()
                {
                    if let Some(a) = find_access(access_tags, e_offset.wayid())?
                        && a.motorroad_tag()
                    {
                        motorroad_access(&mut de, &a);
                    }
                }
            }

            if de.forwardaccess() & AUTO != 0 || de.reverseaccess() & AUTO != 0 {
                drivable_count += 1;
            }
            if de.use_type() == Use::Pedestrian {
                de.set_use(Use::Footway);
            }
            if de.traffic_signal() && de.forwardaccess() & AUTO == 0 {
                de.set_traffic_signal(false);
            }

            let names = e_offset.get_names_with_tagged(false)?;
            de.set_named(!names.is_empty());

            ctx.speed_assigner.update_speed(
                &mut de,
                density,
                ctx.infer_turn_channels,
                &end_node_code,
                &end_node_state_code,
            );

            for k in 0..ntrans {
                let from = tile.directededge(ei + k as usize)?;
                let from_names = tile.edgeinfo(from)?.get_names_with_tagged(false)?;
                if consistent_names(&country_code, &names, &from_names) {
                    de.set_name_consistency_at(k, true);
                }
            }

            if j < K_NUMBER_OF_EDGE_TRANSITIONS {
                // the C++ edge pointer aliases the builder list, so earlier edges are seen with
                // all their updates and this one with its updates so far
                tb.directededges()[idx] = de;
                let edges = &mut tb.directededges()[ei..ei + ntrans as usize];
                process_edge_transitions(j as usize, edges, ntrans as usize, &node, stats);
                de = tb.directededges()[idx];
            }

            if ctx.infer_internal_intersections && is_intersection_internal(&tiles, &node, &de, j)?
            {
                de.set_internal(true);
            }
            if de.internal() {
                stats.internalcount += 1;
            }

            set_stop_yield_sign_info(&tiles, &node, &mut de)?;

            if de.turnlanes() {
                update_turn_lanes(
                    ctx.osmdata,
                    idx as u32,
                    &mut de,
                    &mut tb,
                    &tiles,
                    &mut turn_lanes,
                )?;
            }

            if de.classification() > RoadClass::Tertiary
                && is_not_thru_edge(reader, &tiles, startnode, &de)?
            {
                de.set_not_thru(true);
                stats.not_thru += 1;
            }

            if de.access_restriction() != 0 {
                let mut restrictions = tile.get_access_restrictions_all(idx as u32).0.to_vec();
                if country_code == "US" || country_code == "MM" || country_code == "LR" {
                    for r in &mut restrictions {
                        if r.access_type() == AccessType::MaxWeight
                            || r.access_type() == AccessType::MaxAxleLoad
                        {
                            r.set_value(
                                ((r.value() as f32) * K_TONS_SHORT_TO_METRIC).round() as u64
                            );
                        }
                    }
                }
                access_restrictions.extend(restrictions);
            }
            tb.directededges()[idx] = de;
        }

        let t = node.node_type();
        if t != NodeType::Gate
            && t != NodeType::TollBooth
            && t != NodeType::TollGantry
            && t != NodeType::SumpBuster
        {
            if drivable_count == 1 {
                node.set_intersection(IntersectionType::DeadEnd);
            } else if node.edge_count() == 2 {
                node.set_intersection(IntersectionType::False);
            }
        }
        node.set_transition_index(0);
        tb.nodes()[i] = node;
    }

    if ar_before != access_restrictions.len() {
        tracing::error!(
            "Mismatch in access restriction count before {ar_before} and after {} tileid = {}",
            access_restrictions.len(),
            tile_id.tileid()
        );
    }
    tb.add_access_restrictions(access_restrictions);
    if tl_before != turn_lanes.len() {
        tracing::trace!(
            "Mismatch in turn lane count before {tl_before} and after {} tileid = {}",
            turn_lanes.len(),
            tile_id.tileid()
        );
    }
    tb.add_turn_lanes_list(turn_lanes);

    let final_path = tile_path(&ctx.tile_dir, tile_id)?;
    let mut staged = final_path.clone().into_os_string();
    staged.push(".enhanced");
    let staged = PathBuf::from(staged);
    tb.store_tile_data_to(&staged)?;
    if reader.over_committed() {
        reader.trim();
    }
    Ok(Some((staged, final_path)))
}

fn thread_count(pt: &config::Config) -> usize {
    let hw = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    pt.get_optional::<u32>("mjolnir.concurrency")
        .map_or(hw, |c| c as usize)
        .max(1)
}

/// `GraphEnhancer::Enhance`: enhances every tile of the local level.
pub fn enhance(
    pt: &config::Config,
    osmdata: &OSMData,
    access_file: &Path,
) -> Result<EnhancerStats> {
    tracing::info!("Enhancing local graph...");
    let mjolnir = pt.get_child("mjolnir")?;
    let reader = GraphReader::new(&mjolnir).map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let local_level = TileHierarchy::levels().last().expect("tile levels").level;
    let mut tile_ids = reader.get_tile_set_level(local_level);
    tile_ids.sort();

    let database = mjolnir.get_optional::<String>("admin");
    let use_admin_db = mjolnir.get_or("data_processing.use_admin_db", true);
    let admin_db = if use_admin_db {
        database
            .as_deref()
            .and_then(|d| crate::admin::open_admin_source(Path::new(d)))
    } else {
        None
    };
    if database.is_none() && use_admin_db {
        tracing::warn!("Admin db not found. Not saving admin information.");
    } else if admin_db.is_none() && use_admin_db {
        tracing::warn!(
            "Admin db {} not found. Not saving admin information.",
            database.as_deref().unwrap_or_default()
        );
    }
    let country_access = match &admin_db {
        Some(db) => crate::admin::get_country_access(db.as_ref())?,
        None => HashMap::new(),
    };

    let speeds_config = mjolnir.get_optional::<String>("default_speeds_config");
    let ctx = Context {
        tile_dir: PathBuf::from(reader.tile_dir()),
        osmdata,
        reader: &reader,
        country_access,
        speed_assigner: SpeedAssigner::new(speeds_config.as_deref()),
        infer_internal_intersections: mjolnir
            .get_or("data_processing.infer_internal_intersections", true),
        infer_turn_channels: mjolnir.get_or("data_processing.infer_turn_channels", true),
        apply_country_overrides: mjolnir.get_or("data_processing.apply_country_overrides", true),
        use_urban_tag: mjolnir.get_or("data_processing.use_urban_tag", false),
    };

    let access_file = access_file.to_string_lossy().into_owned();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count(pt))
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let results: Vec<Result<(EnhancerStats, Option<(PathBuf, PathBuf)>)>> = pool.install(|| {
        tile_ids
            .par_iter()
            .map_init(
                || Sequence::<OSMAccess>::open(&access_file, false),
                |seq, &tile_id| {
                    let seq = seq
                        .as_mut()
                        .map_err(|e| MjolnirError::Runtime(e.message().to_string()))?;
                    let mut stats = EnhancerStats::default();
                    let out = enhance_tile(&ctx, seq, tile_id, &mut stats)?;
                    Ok((stats, out))
                },
            )
            .collect()
    });

    let mut stats = EnhancerStats::default();
    let mut staged = Vec::new();
    for r in results {
        let (s, out) = r?;
        stats.merge(&s);
        staged.extend(out);
    }
    for (from, to) in staged {
        std::fs::rename(&from, &to).map_err(|e| MjolnirError::io(to.display().to_string(), e))?;
    }

    tracing::info!("Finished with max_density {}", stats.max_density);
    tracing::debug!("not_thru = {}", stats.not_thru);
    tracing::debug!("no country found = {}", stats.no_country_found);
    tracing::info!("internal intersection = {}", stats.internalcount);
    tracing::debug!("Turn Channel Count = {}", stats.turnchannelcount);
    tracing::debug!("Ramp Count = {}", stats.rampcount);
    tracing::debug!("Pencil Point Uturn count = {}", stats.pencilucount);
    Ok(stats)
}
