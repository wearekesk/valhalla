//! Port of `valhalla/mjolnir/transitbuilder.h` / `src/mjolnir/transitbuilder.cc`
//! (`BuildStage::Transit`): copies the transit level tiles into the tile set and connects their
//! in/egresses to the closest pedestrian edges of the local level.
//!
//! Every (local, transit) tile pair is rewritten independently, so pairs are processed in
//! parallel; the output does not depend on the thread count.

use std::path::{Path, PathBuf};

use baldr::graphconstants::{
    K_BICYCLE_ACCESS, K_NO_ELEVATION_DATA, K_PEDESTRIAN_ACCESS, K_WHEELCHAIR_ACCESS, NodeType,
    RoadClass, Traversability, Use,
};
use baldr::node_info::K_MAX_EDGES_PER_NODE;
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy};
use config::Config;
use midgard::PointLL;
use rayon::prelude::*;

use crate::convert_transit::walk_files;
use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, read_tile, tile_path};

const SNAP_DISTANCE_CUTOFF: f64 = 500.0;

const VALID_EDGE_USES: [Use; 9] = [
    Use::Road,
    Use::LivingStreet,
    Use::Cycleway,
    Use::Sidewalk,
    Use::Footway,
    Use::Path,
    Use::Pedestrian,
    Use::Alley,
    Use::ServiceRoad,
];

/// `OSMConnectionEdge`
#[derive(Debug, Clone)]
struct OSMConnectionEdge {
    osm_node: GraphId,
    stop_node: GraphId,
    length: f64,
    wayid: u64,
    names: Vec<Vec<u8>>,
    shape: Vec<PointLL>,
}

fn transit_stop_traversability(tile: &GraphTile, stop_index: u32) -> Result<Traversability> {
    tile.transit_stops()
        .get(stop_index as usize)
        .map(baldr::TransitStop::traversability)
        .ok_or_else(|| MjolnirError::Runtime("GraphTile Transit Stop index out of bounds".into()))
}

/// `ConnectToGraph`: adds the connection edges to both tiles, returns how many were added.
fn connect_to_graph(
    local: &mut GraphTileBuilder,
    transit: &mut GraphTileBuilder,
    local_tile: &GraphTile,
    transit_tile: &GraphTile,
    tile_dir: &Path,
    connection_edges: &[OSMConnectionEdge],
) -> Result<u32> {
    let currentnodes: Vec<NodeInfo> = std::mem::take(local.nodes());
    let currentedges: Vec<DirectedEdge> = std::mem::take(local.directededges());

    let base_signs = local_tile.signs();
    let base_res = local_tile.access_restrictions();
    let signcount = base_signs.len() as u32;
    let rescount = base_res.len() as u32;
    let mut signidx = 0u32;
    let mut nextsignidx = if signcount > 0 {
        base_signs[0].index()
    } else {
        currentedges.len() as u32 + 1
    };
    let mut residx = 0u32;
    let mut nextresidx = if rescount > 0 {
        base_res[0].edgeindex()
    } else {
        currentedges.len() as u32 + 1
    };

    let mut added_edges = 0usize;
    let mut end_tile: Option<GraphTile> = None;
    for (nodeid, mut nb) in (0u32..).zip(currentnodes) {
        let edge_index = local.directededges().len();
        for idx in nb.edge_index()..nb.edge_index() + nb.edge_count() {
            local.directededges().push(currentedges[idx as usize]);
            while idx == nextsignidx && signidx < signcount {
                if !currentedges[idx as usize].sign() {
                    tracing::error!("Signs for this index but directededge says no sign");
                }
                local
                    .sign_builder(signidx as usize)?
                    .set_index(idx + added_edges as u32);
                signidx += 1;
                nextsignidx = if signidx >= signcount {
                    0
                } else {
                    base_signs[signidx as usize].index()
                };
            }
            while idx == nextresidx && residx < rescount {
                if currentedges[idx as usize].access_restriction() == 0 {
                    tracing::error!(
                        "Access restrictions for this index but directededge says none"
                    );
                }
                local
                    .accessrestriction_builder(residx as usize)?
                    .set_edgeindex(idx + added_edges as u32);
                residx += 1;
                nextresidx = if residx >= rescount {
                    0
                } else {
                    base_res[residx as usize].edgeindex()
                };
            }
        }

        while added_edges < connection_edges.len()
            && connection_edges[added_edges].osm_node.id() == nodeid
        {
            let conn = &connection_edges[added_edges];
            let endnode = conn.stop_node;
            if end_tile
                .as_ref()
                .is_none_or(|t| t.id().tile_base() != endnode.tile_base())
            {
                end_tile = if endnode.tile_base() == transit_tile.id().tile_base() {
                    Some(transit_tile.clone())
                } else {
                    read_tile(tile_dir, endnode)?
                };
            }
            let et = end_tile.as_ref().ok_or_else(|| {
                MjolnirError::Runtime(format!("Missing transit tile for {endnode}"))
            })?;
            let tc_access = u32::from(et.node(endnode.id() as usize)?.access());

            let mut de = DirectedEdge::default();
            de.set_endnode(endnode);
            de.set_length(conn.length)?;
            de.set_use(Use::TransitConnection);
            de.set_speed(5);
            de.set_classification(RoadClass::ServiceOther);
            de.set_localedgeidx((local.directededges().len() - edge_index) as u32);
            let stop = transit.nodes()[conn.stop_node.id() as usize];
            let trav = transit_stop_traversability(transit_tile, stop.stop_index())?;
            if trav == Traversability::Both {
                de.set_forwardaccess(tc_access);
                de.set_reverseaccess(tc_access);
            } else if trav == Traversability::Forward {
                de.set_forwardaccess(tc_access);
            } else if trav == Traversability::Backward {
                de.set_reverseaccess(tc_access);
            }
            de.set_named(!conn.names.is_empty());
            let (offset, _) = local.add_edge_info(
                0,
                conn.osm_node,
                endnode,
                conn.wayid,
                K_NO_ELEVATION_DATA,
                0,
                0,
                &conn.shape,
                &conn.names,
                &[],
                &[],
                0,
                false,
            );
            de.set_edgeinfo_offset(offset)?;
            de.set_forward(true);
            local.directededges().push(de);
            added_edges += 1;
        }

        nb.set_edge_index(edge_index as u32)?;
        nb.set_edge_count((local.directededges().len() - edge_index) as u32);
        local.nodes().push(nb);
    }
    if added_edges != connection_edges.len() {
        tracing::error!(
            "Added {added_edges} from local to transit but there are {} connections",
            connection_edges.len()
        );
    }

    // connect back from the transit nodes to the local graph
    let mut currentnodes: Vec<NodeInfo> = std::mem::take(transit.nodes());
    let currentedges: Vec<DirectedEdge> = std::mem::take(transit.directededges());
    added_edges = 0;
    let mut connedges = 0u32;
    for n in 0..currentnodes.len() {
        let mut nb = currentnodes[n];
        let edge_index = transit.directededges().len();
        for idx in nb.edge_index()..nb.edge_index() + nb.edge_count() {
            transit.directededges().push(currentedges[idx as usize]);
        }
        let mut admin_set = false;
        for conn in connection_edges {
            if conn.stop_node.id() != nb.stop_index() {
                continue;
            }
            let tc_access = u32::from(nb.access());
            let mut de = DirectedEdge::default();
            de.set_endnode(conn.osm_node);
            de.set_length(conn.length)?;
            de.set_use(Use::TransitConnection);
            de.set_speed(5);
            de.set_classification(RoadClass::ServiceOther);
            de.set_localedgeidx((transit.directededges().len() - edge_index) as u32);
            let stop = currentnodes[conn.stop_node.id() as usize];
            let trav = transit_stop_traversability(transit_tile, stop.stop_index())?;
            if trav == Traversability::Both {
                de.set_forwardaccess(tc_access);
                de.set_reverseaccess(tc_access);
            } else if trav == Traversability::Backward {
                de.set_forwardaccess(tc_access);
            } else if trav == Traversability::Forward {
                de.set_reverseaccess(tc_access);
            }
            de.set_named(!conn.names.is_empty());
            let mut r_shape = conn.shape.clone();
            r_shape.reverse();
            let (offset, _) = transit.add_edge_info(
                0,
                conn.stop_node,
                conn.osm_node,
                conn.wayid,
                K_NO_ELEVATION_DATA,
                0,
                0,
                &r_shape,
                &conn.names,
                &[],
                &[],
                0,
                false,
            );
            de.set_edgeinfo_offset(offset)?;
            de.set_forward(true);

            if !admin_set {
                let node = local_tile.node(conn.osm_node.id() as usize)?;
                let admin = local_tile.admin(node.admin_index() as usize)?;
                let country = local_tile.get_name(admin.country_offset())?;
                let state = local_tile.get_name(admin.state_offset())?;
                let ai =
                    transit.add_admin(&country, &state, &admin.country_iso(), &admin.state_iso());
                nb.set_admin_index(ai as u16);
                admin_set = true;
            }

            let count = (transit.directededges().len() - edge_index) as u32;
            if count < K_MAX_EDGES_PER_NODE {
                transit.directededges().push(de);
            } else {
                tracing::error!("Could not add transit connection edge!");
            }
            connedges += 1;
            added_edges += 1;
        }
        nb.set_edge_index(edge_index as u32)?;
        nb.set_access((K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS).into());
        nb.set_edge_count((transit.directededges().len() - edge_index) as u32);
        currentnodes[n] = nb;
        transit.nodes().push(nb);
    }
    if added_edges != connection_edges.len() {
        tracing::error!(
            "Added {added_edges} from transit to local but there are {} connections",
            connection_edges.len()
        );
    }
    Ok(connedges)
}

/// `MakeConnections`: for each in/egress the snap to the closest pedestrian edge, as one or two
/// connections (from the edge's begin and, if in this tile, end node).
fn make_connections(
    local_tile: &GraphTile,
    transit_tile: &GraphTile,
) -> Result<Vec<OSMConnectionEdge>> {
    let mut connections = Vec::new();
    let th = transit_tile.header();
    let lh = local_tile.header();
    let local_id = local_tile.id();
    let mut egress_id = th.graphid();
    while egress_id.id() < th.nodecount() {
        let egress = transit_tile.node(egress_id.id() as usize)?;
        if egress.node_type() != NodeType::TransitEgress {
            egress_id.increment();
            continue;
        }
        let mut egress_ll = egress.latlng(th.base_ll());
        let way_id = egress.connecting_wayid();
        let connecting_ll = egress.connecting_point();
        if connecting_ll.is_valid() {
            egress_ll = connecting_ll;
        }

        let mut should_match_way_id = false;
        let mut closest_start_node = GraphId::default();
        let mut closest_edge: Option<&DirectedEdge> = None;
        let mut closest_edgeinfo: Option<baldr::EdgeInfo<'_>> = None;
        let mut closest_point: (PointLL, f64, i32) = (PointLL::default(), SNAP_DISTANCE_CUTOFF, 0);

        let nodes = local_tile.nodes();
        let mut startnode_idx = 0usize;
        let mut startnode_id = lh.graphid();
        for (i, de) in local_tile.directed_edges().iter().enumerate() {
            let startnode = &nodes[startnode_idx.min(nodes.len().saturating_sub(1))];
            if (startnode.edge_index() + startnode.edge_count()) as usize == i {
                startnode_id.increment();
                startnode_idx += 1;
            }
            if !de.forward()
                && de.endnode().tile_base() == local_id
                && (de.reverseaccess() & u32::from(K_PEDESTRIAN_ACCESS)) != 0
            {
                continue;
            }
            if !VALID_EDGE_USES.contains(&de.use_type()) {
                continue;
            }
            if (de.forwardaccess() & u32::from(K_PEDESTRIAN_ACCESS)) == 0 || de.is_shortcut() {
                continue;
            }
            let ei = local_tile.edgeinfo(de)?;
            let point = egress_ll.project_polyline(&ei.shape()?);
            let does_match_way_id = way_id == ei.wayid();
            if point.1 < closest_point.1 && should_match_way_id == does_match_way_id {
                closest_start_node = startnode_id;
                closest_edge = Some(de);
                closest_point = point;
                closest_edgeinfo = Some(ei);
                should_match_way_id = does_match_way_id;
            }
        }

        let (Some(closest_edge), Some(ei)) = (closest_edge, closest_edgeinfo) else {
            tracing::warn!(
                "Could not find connection point for in/egress near: {:.6},{:.6}",
                egress_ll.lat(),
                egress_ll.lng()
            );
            egress_id.increment();
            continue;
        };

        let mut edge_shape = ei.shape()?;
        if !closest_edge.forward() {
            edge_shape.reverse();
            closest_point.2 = (edge_shape.len() as i32 - 2) - closest_point.2;
        }
        let mut shape: Vec<PointLL> = edge_shape[..=closest_point.2 as usize].to_vec();
        shape.push(closest_point.0);
        shape.push(egress_ll);
        let length = midgard::util::length(&shape).max(1.0);
        let names: Vec<Vec<u8>> = ei
            .get_names()?
            .into_iter()
            .map(String::into_bytes)
            .collect();
        connections.push(OSMConnectionEdge {
            osm_node: closest_start_node,
            stop_node: egress_id,
            length,
            wayid: ei.wayid(),
            names: names.clone(),
            shape,
        });

        if closest_edge.endnode().tile_base() != local_id {
            tracing::warn!(
                "Could not create transit connect edge from end node because its in another tile"
            );
            egress_id.increment();
            continue;
        }
        closest_point.2 = (edge_shape.len() as i32 - 2) - closest_point.2;
        let mut opp_shape: Vec<PointLL> = edge_shape
            .iter()
            .rev()
            .take(closest_point.2 as usize + 1)
            .copied()
            .collect();
        opp_shape.push(closest_point.0);
        opp_shape.push(egress_ll);
        let length = midgard::util::length(&opp_shape).max(1.0);
        connections.push(OSMConnectionEdge {
            osm_node: closest_edge.endnode(),
            stop_node: egress_id,
            length,
            wayid: ei.wayid(),
            names,
            shape: opp_shape,
        });
        egress_id.increment();
    }
    Ok(connections)
}

/// `build` for one local tile: returns the number of connection edges added.
fn build_tile(tile_dir: &Path, tile_id: GraphId) -> Result<u32> {
    let tile_id = tile_id.tile_base();
    let mut local = GraphTileBuilder::new(tile_dir, tile_id, true, true)?;
    let transit_tile_id = GraphId::new(tile_id.tileid(), tile_id.level() + 1, tile_id.id());
    let mut transit = GraphTileBuilder::new(tile_dir, transit_tile_id, true, true)?;
    let local_tile = local
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("Missing tile {tile_id}")))?;
    let transit_tile = transit
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("Missing tile {transit_tile_id}")))?;

    let mut connection_edges = make_connections(&local_tile, &transit_tile)?;
    if connection_edges.is_empty() {
        return Ok(0);
    }
    crate::cxx::sort_by_less(&mut connection_edges, |a, b| {
        if a.osm_node.tileid() == b.osm_node.tileid() {
            a.osm_node.id() < b.osm_node.id()
        } else {
            a.osm_node.tileid() < b.osm_node.tileid()
        }
    });
    let conn = connect_to_graph(
        &mut local,
        &mut transit,
        &local_tile,
        &transit_tile,
        tile_dir,
        &connection_edges,
    )?;
    local.store_tile_data()?;
    transit.store_tile_data()?;
    Ok(conn)
}

/// `TransitBuilder::Build`: adds the transit tiles found in `mjolnir.transit_dir` to the graph.
pub fn build(pt: &Config) -> Result<()> {
    let transit_dir_s: String = pt.get_or("mjolnir.transit_dir", String::new());
    let mut transit_dir = PathBuf::from(&transit_dir_s);
    if transit_dir_s.is_empty() || !transit_dir.is_dir() {
        tracing::info!("Transit directory not found. Transit will not be added.");
        return Ok(());
    }
    let started = std::time::Instant::now();
    let tile_dir = PathBuf::from(pt.get::<String>("mjolnir.tile_dir")?);
    transit_dir.push(TileHierarchy::get_transit_level().level.to_string());

    let mut tiles: Vec<GraphId> = Vec::new();
    if transit_dir.is_dir() {
        let mut files = Vec::new();
        walk_files(&transit_dir, &mut files)?;
        files.sort();
        for p in files {
            let s = p.to_string_lossy().replace('\\', "/");
            if s.find(".gph") != Some(s.len().wrapping_sub(4)) {
                continue;
            }
            let graph_id = GraphId::from_tile_path(&s)?;
            let local_graph_id =
                GraphId::new(graph_id.tileid(), graph_id.level() - 1, graph_id.id());
            let local_path = tile_path(&tile_dir, local_graph_id)?;
            let mut gz = local_path.clone().into_os_string();
            gz.push(".gz");
            if local_path.exists() || PathBuf::from(gz).exists() {
                tiles.push(local_graph_id);
                let destination = tile_path(&tile_dir, graph_id)?;
                if let Some(parent) = destination.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| MjolnirError::io(parent.display().to_string(), e))?;
                }
                std::fs::copy(&p, &destination)
                    .map_err(|e| MjolnirError::io(destination.display().to_string(), e))?;
            }
        }
    }
    tiles.sort();
    tiles.dedup();
    if tiles.is_empty() {
        tracing::info!("No transit tiles found. Transit will not be added.");
        return Ok(());
    }
    tracing::info!("Adding {} transit tiles to the local graph...", tiles.len());
    let results: Vec<Result<u32>> = tiles
        .par_iter()
        .map(|&t| build_tile(&tile_dir, t))
        .collect();
    let mut total_conn_edges = 0u64;
    for r in results {
        total_conn_edges += u64::from(r?);
    }
    if total_conn_edges != 0 {
        tracing::info!("Found {total_conn_edges} connection edges");
    }
    tracing::info!(
        "[TIMING] src/mjolnir/transitbuilder.cc::Build took {}s",
        started.elapsed().as_secs()
    );
    Ok(())
}
