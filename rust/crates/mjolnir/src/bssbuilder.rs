//! Port of `src/mjolnir/bssbuilder.cc`: bike share stations become nodes connected to the
//! nearest pedestrian and bicycle edges.
//!
//! Determinism: C++ appends each worker's connections to one vector in thread completion order
//! and then `std::sort`s it by way node. Here tiles are processed in `GraphId` order, their
//! connections concatenated in that order and sorted with the libstdc++ `std::sort` port, which
//! matches C++ exactly when C++ runs single-threaded over a single tile and is deterministic
//! otherwise.

#![allow(clippy::explicit_counter_loop, clippy::single_match_else)]

use std::collections::BTreeMap;
use std::path::Path;

use baldr::graphconstants::{
    CycleLane, K_BICYCLE_ACCESS, K_NO_ELEVATION_DATA, K_PEDESTRIAN_ACCESS, NodeType, RoadClass,
    Surface, TaggedValue, Use,
};
use baldr::{DirectedEdge, EdgeInfo, GraphId, GraphTile, NodeInfo, TileHierarchy};
use midgard::PointLL;
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, read_tile};
use crate::osmdata::{OSMBSSNode, OSMData};
use crate::osmnode::OSMNode;

#[derive(Clone, Default)]
struct BestProjection {
    directededge: Option<DirectedEdge>,
    startnode: u32,
    shape: Vec<PointLL>,
    closest: (PointLL, f64, i32),
}

#[derive(Clone)]
struct BSSConnection {
    #[allow(dead_code)]
    osm_node: OSMNode,
    bss_ll: PointLL,
    bss_node_id: GraphId,
    way_node_id: GraphId,
    wayid: u64,
    names: Vec<Vec<u8>>,
    tagged_values: Vec<Vec<u8>>,
    linguistics: Vec<Vec<u8>>,
    shape: Vec<PointLL>,
    is_forward_from_waynode: bool,
    speed: u32,
    surface: Surface,
    cyclelane: CycleLane,
    roadclass: RoadClass,
    use_: Use,
    forwardaccess: u32,
    reverseaccess: u32,
    bss_info_index: u32,
}

impl BSSConnection {
    fn new(
        osm_node: OSMNode,
        bss_info_index: u32,
        bss_ll: PointLL,
        way_node_id: GraphId,
        edgeinfo: &EdgeInfo<'_>,
        is_forward: bool,
        best: &BestProjection,
    ) -> Result<Self> {
        let de = best.directededge.expect("projection found an edge");
        Ok(Self {
            osm_node,
            bss_ll,
            bss_node_id: GraphId::default(),
            way_node_id,
            wayid: edgeinfo.wayid(),
            names: edgeinfo
                .get_names()?
                .into_iter()
                .map(String::into_bytes)
                .collect(),
            tagged_values: edgeinfo.get_tagged_values()?,
            linguistics: edgeinfo.get_linguistic_tagged_values()?,
            shape: Vec::new(),
            is_forward_from_waynode: is_forward,
            speed: de.speed(),
            surface: de.surface(),
            cyclelane: de.cyclelane(),
            roadclass: de.classification(),
            use_: de.use_type(),
            forwardaccess: de.forwardaccess(),
            reverseaccess: de.reverseaccess(),
            bss_info_index,
        })
    }

    fn lt(&self, other: &Self) -> bool {
        if self.way_node_id.tileid() != other.way_node_id.tileid() {
            return self.way_node_id.tileid() < other.way_node_id.tileid();
        }
        self.way_node_id.id() < other.way_node_id.id()
    }
}

fn make_directed_edge(
    endnode: GraphId,
    shape: &[PointLL],
    conn: &BSSConnection,
    is_forward: bool,
    localedgeidx: u32,
) -> Result<DirectedEdge> {
    let mut de = DirectedEdge::default();
    de.set_endnode(endnode);
    de.set_length(midgard::util::length(shape))?;
    de.set_use(conn.use_);
    de.set_speed(conn.speed);
    de.set_surface(conn.surface);
    de.set_cyclelane(conn.cyclelane);
    de.set_classification(conn.roadclass);
    de.set_localedgeidx(localedgeidx);
    let accesses = [conn.forwardaccess, conn.reverseaccess];
    de.set_forwardaccess(accesses[usize::from(!is_forward)]);
    de.set_reverseaccess(accesses[usize::from(is_forward)]);
    de.set_named(!conn.names.is_empty() || !conn.tagged_values.is_empty());
    de.set_forward(is_forward);
    de.set_bss_connection(true);
    Ok(de)
}

fn compute_and_fill_shape(
    best: &BestProjection,
    bss_ll: PointLL,
    start: &mut BSSConnection,
    end: &mut BSSConnection,
) {
    let (closest_point, _, closest_index) = best.closest;
    let ci = closest_index as usize;
    start.shape.extend_from_slice(&best.shape[..=ci]);
    start.shape.push(closest_point);
    start.shape.push(bss_ll);
    end.shape.push(bss_ll);
    end.shape.push(closest_point);
    end.shape.extend_from_slice(&best.shape[ci + 1..]);
}

fn valid_edge_use(u: Use) -> bool {
    matches!(
        u,
        Use::Road
            | Use::LivingStreet
            | Use::Cycleway
            | Use::Sidewalk
            | Use::Footway
            | Use::Path
            | Use::Pedestrian
            | Use::Alley
            | Use::ServiceRoad
    )
}

fn project(local_tile: &GraphTile, osm_bss: &[OSMBSSNode]) -> Result<Vec<BSSConnection>> {
    let mut res = Vec::new();
    let local_level = u32::from(TileHierarchy::levels().last().expect("levels").level);
    let ped = u32::from(K_PEDESTRIAN_ACCESS);
    let bike = u32::from(K_BICYCLE_ACCESS);
    for bss in osm_bss {
        let bss_ll = bss.node.latlng();
        let mut mindist_ped = f32::MAX;
        let mut mindist_bicycle = f32::MAX;
        let mut best_ped = BestProjection {
            startnode: u32::MAX,
            ..Default::default()
        };
        let mut best_bicycle = BestProjection {
            startnode: u32::MAX,
            ..Default::default()
        };
        let eps = 0.000_001f64;
        for (i, node) in local_tile.nodes().iter().enumerate() {
            for j in 0..node.edge_count() {
                let de = local_tile.directededge((node.edge_index() + j) as usize)?;
                let edgeinfo = local_tile.edgeinfo(de)?;
                if !valid_edge_use(de.use_type()) {
                    continue;
                }
                if (de.forwardaccess() & bike == 0 && de.forwardaccess() & ped == 0)
                    || de.is_shortcut()
                {
                    continue;
                }
                let mut shape = edgeinfo.shape()?;
                if !de.forward() {
                    shape.reverse();
                }
                let closest = bss_ll.project_polyline(&shape);
                if de.forwardaccess() & ped != 0 && closest.1 < f64::from(mindist_ped) - eps {
                    mindist_ped = closest.1 as f32;
                    best_ped = BestProjection {
                        directededge: Some(*de),
                        startnode: i as u32,
                        shape: shape.clone(),
                        closest,
                    };
                }
                if de.forwardaccess() & bike != 0 && closest.1 < f64::from(mindist_bicycle) - eps {
                    mindist_bicycle = closest.1 as f32;
                    best_bicycle = BestProjection {
                        directededge: Some(*de),
                        startnode: i as u32,
                        shape,
                        closest,
                    };
                }
            }
        }
        if best_ped.startnode == u32::MAX || best_bicycle.startnode == u32::MAX {
            tracing::error!(
                "Cannot find any edge to project the BSS: {}",
                bss.node.osmid_
            );
            continue;
        }
        let tile_id = local_tile.id().tileid();
        let ped_de = best_ped.directededge.expect("found");
        let ei_ped = local_tile.edgeinfo(&ped_de)?;
        let mut start_ped = BSSConnection::new(
            bss.node,
            bss.bss_info_index,
            bss_ll,
            GraphId::new(tile_id, local_level, best_ped.startnode),
            &ei_ped,
            true,
            &best_ped,
        )?;
        let mut end_ped = BSSConnection::new(
            bss.node,
            bss.bss_info_index,
            bss_ll,
            ped_de.endnode(),
            &ei_ped,
            false,
            &best_ped,
        )?;
        let bike_de = best_bicycle.directededge.expect("found");
        let ei_bike = local_tile.edgeinfo(&bike_de)?;
        let mut start_bike = BSSConnection::new(
            bss.node,
            bss.bss_info_index,
            bss_ll,
            GraphId::new(tile_id, local_level, best_bicycle.startnode),
            &ei_bike,
            true,
            &best_bicycle,
        )?;
        let mut end_bike = BSSConnection::new(
            bss.node,
            bss.bss_info_index,
            bss_ll,
            bike_de.endnode(),
            &ei_bike,
            false,
            &best_bicycle,
        )?;
        compute_and_fill_shape(&best_ped, bss_ll, &mut start_ped, &mut end_ped);
        compute_and_fill_shape(&best_bicycle, bss_ll, &mut start_bike, &mut end_bike);
        res.extend([start_ped, end_ped, start_bike, end_bike]);
    }
    Ok(res)
}

fn add_bss_nodes_and_edges(
    tb: &mut GraphTileBuilder,
    tile: &GraphTile,
    osm_data: &OSMData,
    new_connections: &mut [BSSConnection],
) -> Result<()> {
    let local_level = u32::from(TileHierarchy::levels().last().expect("levels").level);
    for chunk in new_connections.chunks_mut(4) {
        let edge_index = tb.directededges().len();
        let mut node = NodeInfo::new(
            tile.header().base_ll(),
            chunk[0].bss_ll,
            u32::from(K_PEDESTRIAN_ACCESS | K_BICYCLE_ACCESS),
            NodeType::BikeShare,
            false,
            true,
            false,
            false,
        );
        node.set_mode_change(true);
        node.set_edge_index(edge_index as u32)?;
        node.set_edge_count(4);
        let node_id = GraphId::new(
            tile.header().graphid().tileid(),
            local_level,
            tb.nodes().len() as u32,
        );
        tb.nodes().push(node);
        let mut bss_info = vec![TaggedValue::BssInfo.0];
        bss_info.extend_from_slice(osm_data.node_names.name(chunk[0].bss_info_index).as_bytes());
        for conn in chunk.iter_mut() {
            conn.bss_node_id = node_id;
            conn.tagged_values.push(bss_info.clone());
            let mut de = make_directed_edge(
                conn.way_node_id,
                &conn.shape,
                conn,
                !conn.is_forward_from_waynode,
                0,
            )?;
            let idx = tb.directededges().len() as u32;
            let (offset, _) = tb.add_edge_info(
                idx,
                node_id,
                conn.way_node_id,
                conn.wayid,
                K_NO_ELEVATION_DATA,
                0,
                0,
                &conn.shape,
                &conn.names,
                &conn.tagged_values,
                &conn.linguistics,
                0,
                false,
            );
            de.set_edgeinfo_offset(offset)?;
            tb.directededges().push(de);
        }
    }
    tb.store_tile_data()
}

fn create_edges(tb: &mut GraphTileBuilder, bss_connections: &[BSSConnection]) -> Result<()> {
    let currentnodes = std::mem::take(tb.nodes());
    let currentedges = std::mem::take(tb.directededges());
    let header = *tb
        .header()
        .ok_or_else(|| MjolnirError::Runtime("no tile".into()))?;
    let signcount = header.signcount();
    let rescount = header.access_restriction_count();
    let mut signidx = 0u32;
    let mut nextsignidx = if signcount > 0 {
        tb.sign(0)?.index()
    } else {
        currentedges.len() as u32 + 1
    };
    let mut residx = 0u32;
    let mut nextresidx = if rescount > 0 {
        tb.accessrestriction(0)?.edgeindex()
    } else {
        currentedges.len() as u32 + 1
    };
    let mut added_edges = 0u32;

    for mut nb in currentnodes {
        let nodeid = tb.nodes().len() as u32;
        let edge_index = tb.directededges().len();
        let mut idx = nb.edge_index();
        for _ in 0..nb.edge_count() {
            tb.directededges().push(currentedges[idx as usize]);
            while idx == nextsignidx && signidx < signcount {
                if !currentedges[idx as usize].sign() {
                    tracing::error!("Signs for this index but directededge says no sign");
                }
                tb.sign_builder(signidx as usize)?
                    .set_index(idx + added_edges);
                signidx += 1;
                nextsignidx = if signidx >= signcount {
                    0
                } else {
                    tb.sign(signidx as usize)?.index()
                };
            }
            while idx == nextresidx && residx < rescount {
                if currentedges[idx as usize].access_restriction() == 0 {
                    tracing::error!(
                        "Access restrictions for this index but directededge says none"
                    );
                }
                tb.accessrestriction_builder(residx as usize)?
                    .set_edgeindex(idx + added_edges);
                residx += 1;
                nextresidx = if residx >= rescount {
                    0
                } else {
                    tb.accessrestriction(residx as usize)?.edgeindex()
                };
            }
            idx += 1;
        }
        let lower = bss_connections.partition_point(|c| c.way_node_id.id() < nodeid);
        let upper = bss_connections.partition_point(|c| c.way_node_id.id() <= nodeid);
        for c in &bss_connections[lower..upper] {
            let local_idx = (tb.directededges().len() - edge_index) as u32;
            let mut de = make_directed_edge(
                c.bss_node_id,
                &c.shape,
                c,
                c.is_forward_from_waynode,
                local_idx,
            )?;
            let n = tb.directededges().len() as u32;
            let (offset, _) = tb.add_edge_info(
                n,
                c.way_node_id,
                c.bss_node_id,
                c.wayid,
                K_NO_ELEVATION_DATA,
                0,
                0,
                &c.shape,
                &c.names,
                &c.tagged_values,
                &c.linguistics,
                0,
                false,
            );
            de.set_edgeinfo_offset(offset)?;
            tb.directededges().push(de);
            added_edges += 1;
        }
        nb.set_edge_index(edge_index as u32)?;
        nb.set_edge_count((tb.directededges().len() - edge_index) as u32);
        tb.nodes().push(nb);
    }
    tracing::info!("Added: {added_edges} edges");
    tb.store_tile_data()
}

/// `BssBuilder::Build`: adds the bike share stations of `bss_nodes_file` to the local tiles.
pub fn build(config: &config::Config, osmdata: &OSMData, bss_nodes_file: &Path) -> Result<()> {
    if !config.get_or::<bool>("mjolnir.import_bike_share_stations", false) {
        return Ok(());
    }
    tracing::info!("Importing Bike Share stations");
    let tile_dir = std::path::PathBuf::from(config.get::<String>("mjolnir.tile_dir")?);
    let bss_nodes: crate::seq::Sequence<OSMBSSNode> =
        crate::seq::Sequence::open(&bss_nodes_file.display().to_string(), false)?;
    let local_level = TileHierarchy::levels().last().expect("levels").level;

    let mut bss_by_tile: BTreeMap<GraphId, Vec<OSMBSSNode>> = BTreeMap::new();
    let mut exists: BTreeMap<GraphId, bool> = BTreeMap::new();
    for bss in bss_nodes.iter() {
        let tile_id = TileHierarchy::get_graph_id(&bss.node.latlng(), local_level);
        let present = match exists.get(&tile_id) {
            Some(&p) => p,
            None => {
                let p = tile_id.is_valid() && read_tile(&tile_dir, tile_id)?.is_some();
                exists.insert(tile_id, p);
                p
            }
        };
        if !present {
            tracing::info!("Cannot find node in tiles");
            continue;
        }
        bss_by_tile.entry(tile_id).or_default().push(bss);
    }
    let threads = config.get_or::<u32>("mjolnir.concurrency", 1).max(1) as usize;
    tracing::info!(
        "Adding {} bike share stations to {} local graphs with {threads} thread(s)",
        bss_nodes.size(),
        bss_by_tile.len()
    );
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;

    let tiles: Vec<(GraphId, Vec<OSMBSSNode>)> = bss_by_tile.into_iter().collect();
    let per_tile: Vec<Result<Vec<BSSConnection>>> = pool.install(|| {
        tiles
            .par_iter()
            .map(|(tile_id, nodes)| {
                let tile = read_tile(&tile_dir, *tile_id)?
                    .ok_or_else(|| MjolnirError::Runtime("tile vanished".into()))?;
                let mut tb = GraphTileBuilder::new(&tile_dir, *tile_id, true, true)?;
                let mut conns = project(&tile, nodes)?;
                tracing::info!(
                    "Storing local tile data with bss nodes, tile id: {}",
                    tile.id().tileid()
                );
                add_bss_nodes_and_edges(&mut tb, &tile, osmdata, &mut conns)?;
                Ok(conns)
            })
            .collect()
    });
    let mut all = Vec::new();
    for r in per_tile {
        all.extend(r?);
    }
    crate::cxx::sort_by_less(&mut all, BSSConnection::lt);

    // group by way node tile; already sorted by tile id so chunks are contiguous
    let mut map: BTreeMap<GraphId, Vec<BSSConnection>> = BTreeMap::new();
    for c in all {
        map.entry(GraphId::new(
            c.way_node_id.tileid(),
            u32::from(local_level),
            0,
        ))
        .or_default()
        .push(c);
    }
    let groups: Vec<(GraphId, Vec<BSSConnection>)> = map.into_iter().collect();
    let results: Vec<Result<()>> = pool.install(|| {
        groups
            .par_iter()
            .map(|(tile_id, conns)| {
                let mut tb = GraphTileBuilder::new(&tile_dir, *tile_id, true, true)?;
                create_edges(&mut tb, conns)
            })
            .collect()
    });
    for r in results {
        r?;
    }
    Ok(())
}
