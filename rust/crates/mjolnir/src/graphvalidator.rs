//! Port of `src/mjolnir/graphvalidator.cc`: sets opposing edge indexes, leaves-tile / dead end /
//! internal / country crossing flags, validates complex restriction modes, sets the tile road
//! density and writes the spatial bins (including bins of edges passing through other tiles).
//!
//! Determinism: tiles are validated in parallel; every value written to a tile depends only on
//! that tile and the attributes of other tiles that validation does not change (or changes
//! symmetrically, like `internal`). Each bin is sorted by `(level desc, tile, id)` before it is
//! appended, as in C++, and the edge ids within a bin are unique, so the bin contents do not
//! depend on the per-thread merge order of the tweeners (C++ is deterministic here as well).
//! The dataset id of empty tweener tiles comes from the first tile of the sorted tile set (C++
//! takes the first tile of an `mt19937(3)` shuffle; every tile of a build has the same id).

pub use crate::util::shapes_match;
use std::collections::{BTreeMap, BTreeSet};

use baldr::graphconstants::{IntersectionType, K_ALL_ACCESS, Use};
use baldr::node_info::K_MAX_EDGES_PER_NODE;
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy};
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::constants::{K_KM_PER_METER, K_METERS_PER_DEGREE_LAT};
use midgard::{DistanceApproximator, PointLL};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{
    Bins, GraphTileBuilder, Tweeners, empty_bins, get_lane_connectivity, read_tile,
};
use crate::util::{BuildStats, Counter};

fn err(e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(e.to_string())
}

/// `graphid_less`: level descending, then tile id, then id.
fn graphid_cmp(a: GraphId, b: GraphId) -> std::cmp::Ordering {
    b.level()
        .cmp(&a.level())
        .then(a.tileid().cmp(&b.tileid()))
        .then(a.id().cmp(&b.id()))
}

struct OppResult {
    index: u32,
    end_iso: String,
}

const ABSURD: u32 = 777_777;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn get_opposing_edge_index(
    startnode: GraphId,
    edge: &mut DirectedEdge,
    wayid: u64,
    tile: &GraphTile,
    end_tile: Option<&GraphTile>,
    problem_ways: &mut BTreeSet<u64>,
    dupcount: &mut u32,
    transit_level: u32,
) -> Result<OppResult> {
    let mut out = OppResult {
        index: K_MAX_EDGES_PER_NODE,
        end_iso: String::new(),
    };
    let Some(end_tile) = end_tile else {
        tracing::warn!("End tile invalid.");
        return Ok(out);
    };
    let endnode = edge.endnode();
    let nodeinfo = *end_tile.node(endnode.id() as usize)?;
    let sametile = startnode.tileid() == endnode.tileid();
    if nodeinfo.edge_count() == 0 {
        return Ok(out);
    }
    out.end_iso = end_tile
        .admin(nodeinfo.admin_index() as usize)?
        .country_iso();
    edge.set_deadend(nodeinfo.intersection() == IntersectionType::DeadEnd);

    let mut opp_index = ABSURD;
    let shape_of =
        |t: &GraphTile, e: &DirectedEdge| -> Result<Vec<PointLL>> { Ok(t.edgeinfo(e)?.shape()?) };
    for i in 0..nodeinfo.edge_count() {
        let de = end_tile.directededge((nodeinfo.edge_index() + i) as usize)?;
        if de.endnode() != startnode
            || edge.forwardaccess() != de.reverseaccess()
            || edge.reverseaccess() != de.forwardaccess()
        {
            continue;
        }
        let (eu, du) = (edge.use_type(), de.use_type());
        if eu == Use::TransitConnection
            && du == Use::TransitConnection
            && wayid == end_tile.edgeinfo(de)?.wayid()
        {
            opp_index = i;
            continue;
        }
        if eu == Use::TransitConnection || du == Use::TransitConnection {
            continue;
        }
        if ((eu == Use::PlatformConnection && du == Use::PlatformConnection)
            || (eu == Use::EgressConnection && du == Use::EgressConnection))
            && shapes_match(&shape_of(tile, edge)?, &shape_of(end_tile, de)?)
        {
            opp_index = i;
            continue;
        }
        if startnode.level() == transit_level {
            if edge.is_transit_line() && de.is_transit_line() && edge.lineid() == de.lineid() {
                if opp_index != ABSURD {
                    tracing::error!(
                        "Multiple transit edges have the same line Id = {}",
                        edge.lineid()
                    );
                    *dupcount += 1;
                }
                opp_index = i;
            }
        } else {
            if edge.length() != de.length() || edge.is_shortcut() != de.is_shortcut() {
                continue;
            }
            let mut matched = false;
            let mut wayid2 = 0u64;
            if edge.is_shortcut() {
                if ((de.link() && edge.link()) || du == eu)
                    && shapes_match(&shape_of(tile, edge)?, &shape_of(end_tile, de)?)
                {
                    matched = true;
                }
            } else {
                wayid2 = end_tile.edgeinfo(de)?.wayid();
                if wayid == wayid2
                    && ((sametile && edge.edgeinfo_offset() == de.edgeinfo_offset())
                        || shapes_match(&shape_of(tile, edge)?, &shape_of(end_tile, de)?))
                {
                    matched = true;
                }
            }
            if matched {
                if opp_index != ABSURD {
                    if !edge.is_shortcut() {
                        problem_ways.insert(wayid);
                        problem_ways.insert(wayid2);
                    }
                    *dupcount += 1;
                }
                if de.internal() {
                    edge.set_internal(true);
                }
                opp_index = i;
            }
        }
    }

    if opp_index == ABSURD {
        let eu = edge.use_type();
        if eu == Use::TransitConnection
            || eu == Use::EgressConnection
            || eu == Use::PlatformConnection
        {
            tracing::error!(
                "No opposing transit/egress/platform connection edge: endstop = {} has {}",
                nodeinfo.stop_index(),
                nodeinfo.edge_count()
            );
        } else if edge.is_transit_line() {
        } else if startnode.level() != transit_level {
            let ll = end_tile.node_ll(endnode)?;
            if edge.is_shortcut() {
                tracing::error!(
                    "No opposing shortcut edge at LL={},{} Length = {} Startnode {} EndNode {}",
                    ll.lat(),
                    ll.lng(),
                    edge.length(),
                    startnode,
                    edge.endnode()
                );
            } else {
                tracing::error!(
                    "No opposing edge at LL={},{} Length = {} Startnode {} EndNode {} WayID {} EdgeInfoOffset {}",
                    ll.lat(),
                    ll.lng(),
                    edge.length(),
                    startnode,
                    edge.endnode(),
                    wayid,
                    edge.edgeinfo_offset()
                );
            }
        } else {
            tracing::error!("No match found - unhandled case");
        }
        return Ok(out);
    }
    out.index = opp_index;
    Ok(out)
}

struct ValidateResult {
    level: usize,
    dupcount: u32,
    density: f32,
    tweeners: Tweeners,
}

fn get_tile(reader: &GraphReader, id: GraphId) -> Result<GraphTilePtr> {
    reader
        .get_graph_tile(id)
        .ok_or_else(|| MjolnirError::Runtime(format!("Failed to get tile {}", id.tile_base())))
}

fn sort_bins(bins: &mut Bins) {
    // the ids in a bin are unique, so this equals the C++ std::sort result
    for bin in bins.iter_mut() {
        bin.sort_by(|a, b| graphid_cmp(a.0, b.0));
    }
}

#[allow(clippy::too_many_lines, clippy::explicit_counter_loop)]
fn validate_tile(
    reader: &GraphReader,
    tile_id: GraphId,
    build_bounding_circles: bool,
) -> Result<ValidateResult> {
    let transit_level = u32::from(TileHierarchy::get_transit_level().level);
    let levels = TileHierarchy::levels();
    let tiles = if tile_id.level() == transit_level {
        &levels.last().expect("levels").tiles
    } else {
        &levels[tile_id.level() as usize].tiles
    };
    let tile_dir = reader.tile_dir().to_string();
    let mut tb = GraphTileBuilder::new(&tile_dir, tile_id, false, true)?;
    let tile = get_tile(reader, tile_id)?;

    let mut nodes: Vec<NodeInfo> = Vec::new();
    let mut directededges: Vec<DirectedEdge> = Vec::new();
    let mut dupcount = 0u32;
    let mut roadlength = 0.0f32;
    let mut problem_ways = BTreeSet::new();
    let nodecount = tb.header().map_or(0, baldr::GraphTileHeader::nodecount);
    let mut node = tile_id;
    for i in 0..nodecount as usize {
        let nodeinfo = *tb.base_node(i)?;
        let ni = *tile.node(i)?;
        let begin_iso = tile.admin(nodeinfo.admin_index() as usize)?.country_iso();
        let mut idx = ni.edge_index();
        let mut edgeid = GraphId::new(node.tileid(), node.level(), idx);
        for j in 0..nodeinfo.edge_count() {
            let de = *tile.directededge(idx as usize)?;
            if de.laneconnectivity() && get_lane_connectivity(&tile, idx).is_empty() {
                tracing::error!(
                    "Directed edge marked as having lane connectivity but none found ; tile level = {}",
                    tile_id.level()
                );
            }
            if de.access_restriction() != 0 {
                let (res, _) = tile.get_access_restrictions_all(idx);
                if res.is_empty() {
                    tracing::error!(
                        "Directed edge marked as having access restriction but none found ; tile level = {}",
                        tile_id.level()
                    );
                } else if res.iter().any(|r| r.edgeindex() != idx) {
                    tracing::error!("Access restriction edge index does not match idx");
                }
            }

            let mut directededge = *tb.directededge((nodeinfo.edge_index() + j) as usize)?;
            if directededge.shortcut() == 0 {
                roadlength += directededge.length() as f32;
            }
            let endnode_tile: Option<GraphTilePtr> =
                if tile_id == directededge.endnode().tile_base() {
                    directededge.set_leaves_tile(false);
                    Some(tile.clone())
                } else {
                    directededge.set_leaves_tile(true);
                    reader.get_graph_tile(directededge.endnode())
                };
            let wayid = tile.edgeinfo(&directededge)?.wayid();
            let opp = get_opposing_edge_index(
                node,
                &mut directededge,
                wayid,
                &tile,
                endnode_tile.as_deref(),
                &mut problem_ways,
                &mut dupcount,
                transit_level,
            )?;
            directededge.set_opp_index(opp.index);
            let u = directededge.use_type();
            if u == Use::TransitConnection
                || u == Use::EgressConnection
                || u == Use::PlatformConnection
                || directededge.bss_connection()
            {
                directededge.set_opp_local_idx(opp.index);
            }
            if !begin_iso.is_empty() && !opp.end_iso.is_empty() && begin_iso != opp.end_iso {
                directededge.set_ctry_crossing(true);
            }
            let all = u32::from(K_ALL_ACCESS);
            if de.end_restriction() != 0 {
                let mut modes = 0u32;
                let mut mode = 1u32;
                while mode < all {
                    if de.end_restriction() & mode != 0
                        && !tile
                            .get_complex_restrictions(true, edgeid, u64::from(mode))
                            .is_empty()
                    {
                        modes |= mode;
                    }
                    mode *= 2;
                }
                directededge.set_end_restriction(modes);
            }
            if de.start_restriction() != 0 {
                let mut modes = 0u32;
                let mut mode = 1u32;
                while mode < all {
                    if de.start_restriction() & mode != 0
                        && !tile
                            .get_complex_restrictions(false, edgeid, u64::from(mode))
                            .is_empty()
                    {
                        modes |= mode;
                    }
                    mode *= 2;
                }
                directededge.set_start_restriction(modes);
            }
            *tb.directededge((nodeinfo.edge_index() + j) as usize)? = directededge;
            directededges.push(directededge);
            idx += 1;
            edgeid.increment();
        }
        nodes.push(nodeinfo);
        node.increment();
    }

    let bb = tiles.tile_bounds_id(tile_id.tileid() as i32);
    let km = f64::from(K_KM_PER_METER);
    let area = (((bb.maxy() - bb.miny()) * K_METERS_PER_DEGREE_LAT * km)
        * ((bb.maxx() - bb.minx())
            * DistanceApproximator::<f64>::meters_per_lng_degree(bb.center().y())
            * km)) as f32;
    let density = (roadlength * 0.0005f32) / area;
    let relative_density = match tile_id.level() {
        0 => (density * 100.0) as u32,
        1 => (density * 20.0) as u32,
        _ => (density * 2.0) as u32,
    };
    tb.header_builder_mut().set_density(relative_density);

    let mut tweeners = Tweeners::new();
    let mut bins = GraphTileBuilder::bin_edges(&tile, &mut tweeners, build_bounding_circles)?;
    tb.update(&nodes, &directededges)?;
    if tile.header().graphid().level() == u32::from(levels.last().expect("levels").level) {
        let reloaded = read_tile(std::path::Path::new(&tile_dir), tile_id)?
            .ok_or_else(|| MjolnirError::Runtime(format!("Failed to reload tile {tile_id}")))?;
        sort_bins(&mut bins);
        GraphTileBuilder::add_bins(
            std::path::Path::new(&tile_dir),
            &reloaded,
            &bins,
            build_bounding_circles,
        )?;
    }
    if reader.over_committed() {
        reader.trim();
    }
    BuildStats::get().increment_by(Counter::CountNodes, nodes.len() as u32);
    BuildStats::get().increment_by(Counter::CountEdges, directededges.len() as u32);
    Ok(ValidateResult {
        level: tile_id.level() as usize,
        dupcount,
        density,
        tweeners,
    })
}

/// `GraphValidator::Validate`.
pub fn validate(config: &config::Config) -> Result<()> {
    tracing::info!("Validating, finishing and binning tiles...");
    let mjolnir = config.get_child("mjolnir")?;
    let tile_dir: String = mjolnir.get("tile_dir")?;
    let build_bounding_circles =
        config.get_or("mjolnir.data_processing.build_bounding_circles", true);
    let reader = GraphReader::new(&mjolnir).map_err(err)?;
    let tileset = reader.get_tile_set();
    BuildStats::get().increment_by(Counter::CountTiles, tileset.len() as u32);
    let Some(&first) = tileset.first() else {
        return Err(MjolnirError::Runtime(
            "GraphValidator: no tiles to validate".into(),
        ));
    };
    let dataset_id = get_tile(&reader, first)?.header().dataset_id();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(crate::util::concurrency(config))
        .build()
        .map_err(err)?;

    let results: Vec<Result<ValidateResult>> = pool.install(|| {
        tileset
            .par_iter()
            .map(|&id| validate_tile(&reader, id, build_bounding_circles))
            .collect()
    });
    let nlevels = TileHierarchy::levels().len();
    let mut duplicates = vec![0u32; nlevels + 1];
    let mut densities: Vec<Vec<f32>> = vec![Vec::new(); nlevels + 1];
    let mut tweeners: BTreeMap<GraphId, Bins> = BTreeMap::new();
    for r in results {
        let r = r?;
        duplicates[r.level] += r.dupcount;
        densities[r.level].push(r.density);
        for (id, bins) in r.tweeners {
            let out = tweeners.entry(id).or_insert_with(empty_bins);
            for (o, b) in out.iter_mut().zip(bins) {
                o.extend(b);
            }
        }
    }
    tracing::info!("Finished");

    tracing::info!("Binning inter-tile edges...");
    let dir = std::path::PathBuf::from(&tile_dir);
    let tweeners: Vec<(GraphId, Bins)> = tweeners.into_iter().collect();
    pool.install(|| {
        tweeners
            .into_par_iter()
            .try_for_each(|(id, mut bins)| -> Result<()> {
                let tile = if let Some(t) = read_tile(&dir, id)? {
                    t
                } else {
                    let mut empty = GraphTileBuilder::new(&dir, id, false, true)?;
                    empty.header_builder_mut().set_dataset_id(dataset_id);
                    empty.store_tile_data()?;
                    read_tile(&dir, id)?.ok_or_else(|| {
                        MjolnirError::Runtime(format!("Failed to create tile {id}"))
                    })?
                };
                sort_bins(&mut bins);
                GraphTileBuilder::add_bins(&dir, &tile, &bins, build_bounding_circles)
            })
    })?;
    tracing::info!("Finished");
    for (level, d) in duplicates.iter().enumerate().take(nlevels) {
        tracing::warn!("Possible duplicates at level: {level} = {d}");
    }
    Ok(())
}
