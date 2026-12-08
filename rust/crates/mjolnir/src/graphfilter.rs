//! Port of `src/mjolnir/graphfilter.cc`: optionally drops edges by access mode, then aggregates
//! the edges left at nodes that only joined two parts of one way, and finally rebuilds end nodes,
//! opposing indexes and edge transitions.
//!
//! The C++ runs every pass on a thread pool over a shuffled tile queue; each tile is only
//! written by the worker that owns it, so the output does not depend on scheduling. Here the
//! passes run on a rayon pool of `mjolnir.concurrency` threads and per-tile results are merged
//! by tile id.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use baldr::graphconstants::{
    IntersectionType, K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_NUMBER_OF_EDGE_TRANSITIONS,
    K_PEDESTRIAN_ACCESS, K_VEHICULAR_ACCESS, K_WHEELCHAIR_ACCESS, NodeType, RoadClass,
    Traversability, get_offset_for_heading,
};
use baldr::node_info::K_MAX_LOCAL_EDGE_INDEX;
use baldr::{AccessRestriction, DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy};
use midgard::PointLL;
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, read_tile, tile_path};
use crate::tileutil::{
    admininfo, concurrency_from_config, edge_info_names, get_name_bytes, get_signs, list_tiles,
    shape_way_key, tile_dir_from_config,
};
use crate::util::{
    EnhancerStats, compute_curvature, get_opposing_edge_index, process_edge_transitions,
};

const K_REMOVED_EDGE: u8 = 255;

/// New id of an old node (invalid if removed) and the new local indexes of its first 8 edges.
#[derive(Debug, Clone, Copy)]
struct NewNode {
    id: GraphId,
    local_indexes: [u8; 8],
}

impl Default for NewNode {
    fn default() -> Self {
        Self {
            id: GraphId::default(),
            local_indexes: [0, 1, 2, 3, 4, 5, 6, 7],
        }
    }
}

/// New nodes of every tile, indexed by the old node id.
type OldToNew = HashMap<u32, Vec<NewNode>>;

#[derive(Debug, Clone, Copy, Default)]
struct FilterStats {
    original_edges: u32,
    original_nodes: u32,
    filtered_edges: u32,
    filtered_nodes: u32,
    can_aggregate: u32,
    aggregated: u32,
}

impl std::ops::AddAssign for FilterStats {
    fn add_assign(&mut self, o: Self) {
        self.original_edges += o.original_edges;
        self.original_nodes += o.original_nodes;
        self.filtered_edges += o.filtered_edges;
        self.filtered_nodes += o.filtered_nodes;
        self.can_aggregate += o.can_aggregate;
        self.aggregated += o.aggregated;
    }
}

const K_ALL_PEDESTRIAN_ACCESS: u32 = (K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS) as u32;

fn get_new_mask(old_mask: u8, new_local_indexes: [u8; 8]) -> u8 {
    let mut new_mask = 0u8;
    for (i, &index) in new_local_indexes.iter().enumerate() {
        if (old_mask & (1 << i)) != 0 && index != K_REMOVED_EDGE {
            new_mask |= 1u8.wrapping_shl(u32::from(index));
        }
    }
    new_mask
}

fn find_new_node(old_to_new: &OldToNew, node: GraphId, wayid: u64) -> Option<NewNode> {
    let found = old_to_new
        .get(&node.tileid())
        .and_then(|v| v.get(node.id() as usize))
        .filter(|n| n.id.is_valid());
    if found.is_none() {
        tracing::error!("GraphFilter - failed to find associated node");
        println!("{} {wayid}", node.value);
    }
    found.copied()
}

fn get_new_node(old_to_new: &OldToNew, node: GraphId, wayid: u64) -> GraphId {
    find_new_node(old_to_new, node, wayid).map_or_else(GraphId::default, |n| n.id)
}

fn can_aggregate(de: &DirectedEdge) -> bool {
    !(de.start_restriction() != 0
        || de.part_of_complex_restriction()
        || de.end_restriction() != 0
        || de.restrictions() != 0
        || de.traffic_signal()
        || de.access_restriction() != 0)
}

fn get_hierarchy_rc(de: &DirectedEdge) -> RoadClass {
    if de.is_shortcut() {
        RoadClass(de.shortcut() as u8)
    } else {
        de.classification()
    }
}

/// Shared state of an aggregation walk (`ExpandFromNode` / `ExpandFromNodeInner`).
struct Walk<'a> {
    tile: &'a GraphTile,
    marked: &'a [bool],
    shape: &'a mut Vec<PointLL>,
    en: &'a mut GraphId,
    from_node: GraphId,
    isos: &'a mut HashSet<String>,
    forward: bool,
    visited_nodes: HashSet<GraphId>,
    way_id: &'a mut u64,
    rc: RoadClass,
    validate: bool,
    aggregated: &'a mut u32,
}

impl Walk<'_> {
    fn expand_from_node(&mut self, prev_node: GraphId, current_node: GraphId) -> Result<bool> {
        let node_info = *self.tile.node(current_node.id() as usize)?;
        self.expand_from_node_inner(prev_node, current_node, &node_info)
    }

    fn expand_from_node_inner(
        &mut self,
        prev_node: GraphId,
        current_node: GraphId,
        node_info: &NodeInfo,
    ) -> Result<bool> {
        let tile = self.tile;
        let node_marked = self.marked[current_node.id() as usize];
        for j in 0..node_info.edge_count() {
            let de = tile.directededge((node_info.edge_index() + j) as usize)?;
            let edge_info = tile.edgeinfo(de)?;
            let en_marked = de.endnode().tile_base() == tile.id()
                && self
                    .marked
                    .get(de.endnode().id() as usize)
                    .copied()
                    .unwrap_or(false);
            // C++: en_marked || (node_marked && !en_marked)
            if de.endnode() != prev_node
                && de.forward() == self.forward
                && de.endnode() != self.from_node
                && edge_info.wayid() == *self.way_id
                && (en_marked || node_marked)
            {
                {
                    if !can_aggregate(de) || get_hierarchy_rc(de) != self.rc {
                        *self.way_id = 0;
                        return Ok(false);
                    }
                    if self.validate {
                        if !self.isos.is_empty() {
                            let en_info = tile.node(de.endnode().id() as usize)?;
                            let admin = tile.admin(en_info.admin_index() as usize)?;
                            self.isos.insert(admin.country_iso());
                        }
                    } else {
                        let mut edgeshape = edge_info.shape()?;
                        if !de.forward() {
                            edgeshape.reverse();
                        }
                        self.shape.extend(edgeshape.into_iter().skip(1));
                    }
                    if node_marked && !en_marked {
                        *self.en = de.endnode();
                        *self.aggregated += 1;
                        return Ok(true);
                    }
                    *self.aggregated += 1;
                    if !self.visited_nodes.contains(&de.endnode()) {
                        self.visited_nodes.insert(de.endnode());
                        if self.expand_from_node(current_node, de.endnode())? {
                            return Ok(true);
                        }
                        self.visited_nodes.remove(&de.endnode());
                    }
                }
            }
        }
        Ok(false)
    }
}

#[allow(clippy::too_many_arguments)]
fn aggregate(
    start_node: GraphId,
    tile: &GraphTile,
    marked: &[bool],
    shape: &mut Vec<PointLL>,
    en: &mut GraphId,
    from_node: GraphId,
    way_id: &mut u64,
    isos: &mut HashSet<String>,
    rc: RoadClass,
    forward: bool,
    validate: bool,
    aggregated: &mut u32,
) -> Result<bool> {
    let mut walk = Walk {
        tile,
        marked,
        shape,
        en,
        from_node,
        isos,
        forward,
        visited_nodes: HashSet::from([start_node]),
        way_id,
        rc,
        validate,
        aggregated,
    };
    walk.expand_from_node(GraphId::default(), start_node)
}

/// Copies the signs, turn lanes, access restrictions and lane connectivity of `edge_idx` in
/// `tile` onto the next directed edge of `tb`.
fn copy_edge_attributes(
    tb: &mut GraphTileBuilder,
    tile: &GraphTile,
    edge_idx: u32,
    de: &DirectedEdge,
) -> Result<()> {
    let next = tb.directededges_ref().len() as u32;
    if de.sign() {
        let signs = get_signs(tile, edge_idx, false)?;
        if signs.is_empty() {
            tracing::error!("Base edge should have signs, but none found");
        }
        tb.add_signs_raw(next, &signs);
    }
    if de.turnlanes() {
        let offset = tile.turnlanes_offset(edge_idx);
        let text = String::from_utf8_lossy(&get_name_bytes(tile, offset)?).into_owned();
        tb.add_turn_lanes(next, &text);
    }
    if de.access_restriction() != 0 {
        for res in tile.get_access_restrictions_all(edge_idx).0 {
            tb.add_access_restriction(AccessRestriction::new(
                next,
                res.access_type(),
                res.modes(),
                res.value(),
                res.except_destination(),
            ));
        }
    }
    if de.laneconnectivity() {
        tb.copy_lane_connectivity_from_tile(tile, edge_idx);
    }
    Ok(())
}

/// Adds the admin of `node` in `tile` to `tb`, returning its new index.
fn add_node_admin(tb: &mut GraphTileBuilder, tile: &GraphTile, node: &NodeInfo) -> Result<u16> {
    let admin = admininfo(tile, node.admin_index() as usize)?;
    Ok(tb.add_admin(
        admin.country_text(),
        admin.state_text(),
        admin.country_iso(),
        admin.state_iso(),
    ) as u16)
}

/// Copies the named intersection signs of base node `node_idx` onto new node `new_idx`.
fn copy_node_signs(
    tb: &mut GraphTileBuilder,
    tile: &GraphTile,
    node_idx: u32,
    new_idx: u32,
) -> Result<()> {
    let signs = get_signs(tile, node_idx, true)?;
    if signs.is_empty() {
        tracing::error!("Base node should have signs, but none found");
    }
    tb.add_signs_raw(new_idx, &signs);
    Ok(())
}

fn remove_tile(tile_dir: &Path, tile_id: GraphId) -> Result<()> {
    let p = tile_path(tile_dir, tile_id)?;
    // ::remove ignores a missing file
    let _ = std::fs::remove_file(&p);
    tracing::info!("Remove file: {} all edges were filtered", p.display());
    Ok(())
}

fn filter_tile(
    tile_dir: &Path,
    tile_id: GraphId,
    include_driving: bool,
    include_bicycle: bool,
    include_pedestrian: bool,
) -> Result<(Vec<NewNode>, FilterStats)> {
    let include_edge = |e: &DirectedEdge| {
        let any = |m: u32| (e.forwardaccess() & m) != 0 || (e.reverseaccess() & m) != 0;
        (any(u32::from(K_VEHICULAR_ACCESS)) && include_driving)
            || (any(u32::from(K_BICYCLE_ACCESS)) && include_bicycle)
            || (any(K_ALL_PEDESTRIAN_ACCESS) && include_pedestrian)
    };
    let mut stats = FilterStats::default();
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
    let tile = tb
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("GraphFilter: missing tile {tile_id}")))?;
    stats.original_nodes += tile.header().nodecount();
    stats.original_edges += tile.header().directededgecount();
    let mut new_nodes = vec![NewNode::default(); tile.header().nodecount() as usize];

    for i in 0..tile.header().nodecount() {
        let nodeid = GraphId::new(tile_id.tileid(), tile_id.level(), i);
        let mut diff_names = false;
        let mut diff_tile = false;
        let mut edge_filtered = false;
        let mut edge_count = 0u32;
        let edge_index = tb.directededges_ref().len() as u32;
        let mut new_edge_count = 0u8;
        let nodeinfo = *tile.node(i as usize)?;
        let mut wayid = Vec::new();
        let mut classification = Vec::new();
        let mut endnode = Vec::new();
        let mut headings: Vec<u32> = Vec::new();
        let mut traversabilities: Vec<Traversability> = Vec::new();
        for j in 0..nodeinfo.edge_count() {
            let edge_idx = nodeinfo.edge_index() + j;
            let de = *tile.directededge(edge_idx as usize)?;
            if !include_edge(&de) {
                stats.filtered_edges += 1;
                edge_filtered = true;
                if (j as usize) < 8 {
                    new_nodes[i as usize].local_indexes[j as usize] = K_REMOVED_EDGE;
                }
                continue;
            }
            if (j as usize) < 8 {
                new_nodes[i as usize].local_indexes[j as usize] = new_edge_count;
            }
            new_edge_count = new_edge_count.wrapping_add(1);

            let mut newedge = de;
            newedge.set_opp_index(0);
            newedge.set_localedgeidx(j);

            if j <= K_MAX_LOCAL_EDGE_INDEX {
                headings.push(nodeinfo.heading(j));
                traversabilities.push(nodeinfo.local_driveability(j));
            } else if headings.len() <= K_MAX_LOCAL_EDGE_INDEX as usize {
                let mut shape = tile.edgeinfo(&de)?.shape()?;
                if !de.forward() {
                    shape.reverse();
                }
                let dist = f64::from(get_offset_for_heading(get_hierarchy_rc(&de), de.use_type()));
                let heading = PointLL::heading_along_polyline(&shape, dist).round();
                headings.push(heading as u32);
                let auto = u32::from(K_AUTO_ACCESS);
                let t = if de.forwardaccess() & auto != 0 {
                    if de.reverseaccess() & auto != 0 {
                        Traversability::Both
                    } else {
                        Traversability::Forward
                    }
                } else if de.reverseaccess() & auto != 0 {
                    Traversability::Backward
                } else {
                    Traversability::None
                };
                traversabilities.push(t);
            }

            copy_edge_attributes(&mut tb, &tile, edge_idx, &de)?;
            diff_names = GraphTileBuilder::opposing_edge_info_differs(&tile, &de);

            let ei = tile.edgeinfo(&de)?;
            let names = edge_info_names(&tile, &de)?;
            let w = shape_way_key(ei.encoded_shape(), ei.wayid());
            let (offset, _added) = tb.add_edge_info_encoded(
                w,
                nodeid,
                de.endnode(),
                ei.wayid(),
                ei.mean_elevation(),
                ei.bike_network(),
                ei.speed_limit(),
                ei.encoded_shape(),
                &names.names,
                &names.tagged_values,
                &names.linguistics,
                names.types,
                diff_names,
            );
            newedge.set_edgeinfo_offset(offset)?;
            wayid.push(ei.wayid());
            classification.push(get_hierarchy_rc(&de));
            endnode.push(de.endnode());
            if de.endnode().tile_value() != tile.header().graphid().tile_value() {
                diff_tile = true;
            }
            tb.directededges().push(newedge);
            edge_count += 1;
        }

        if edge_count > 0 {
            let new_node =
                GraphId::new(nodeid.tileid(), nodeid.level(), tb.nodes_ref().len() as u32);
            let admin_index = add_node_admin(&mut tb, &tile, &nodeinfo)?;
            let mut node = nodeinfo;
            node.set_edge_count(edge_count);
            node.set_local_edge_count(edge_count);
            node.set_edge_index(edge_index)?;
            node.set_admin_index(admin_index);
            if headings.len() != traversabilities.len() {
                tracing::error!("Headings and traversabilities should be the same size");
            }
            for (k, h) in headings.iter().enumerate() {
                node.set_heading(k as u32, *h);
                if let Some(t) = traversabilities.get(k) {
                    node.set_local_driveability(k as u32, *t);
                }
            }
            tb.nodes().push(node);
            if nodeinfo.named_intersection() {
                let idx = tb.nodes_ref().len() as u32 - 1;
                tb.nodes()
                    .last_mut()
                    .expect("node")
                    .set_named_intersection(true);
                copy_node_signs(&mut tb, &tile, nodeid.id(), idx)?;
            }
            new_nodes[i as usize].id = new_node;

            if edge_filtered
                && edge_count == 2
                && wayid[0] == wayid[1]
                && classification[0] == classification[1]
                && endnode[0] != endnode[1]
                && !nodeinfo.traffic_signal()
                && !nodeinfo.named_intersection()
                && !diff_names
                && !diff_tile
            {
                let t = nodeinfo.node_type();
                let aggregate = nodeinfo.intersection() != IntersectionType::Fork
                    && t != NodeType::Gate
                    && t != NodeType::TollBooth
                    && t != NodeType::TollGantry
                    && t != NodeType::Bollard
                    && t != NodeType::SumpBuster
                    && t != NodeType::BorderControl;
                if aggregate {
                    tb.nodes().last_mut().expect("node").set_mode_change(true);
                    stats.can_aggregate += 1;
                }
            }
        } else {
            stats.filtered_nodes += 1;
        }
    }

    if tb.nodes_ref().is_empty() {
        remove_tile(tile_dir, tile_id)?;
    } else {
        tb.store_tile_data()?;
    }
    Ok((new_nodes, stats))
}

fn update_end_nodes_tile(tile_dir: &Path, tile_id: GraphId, old_to_new: &OldToNew) -> Result<()> {
    let Some(tile) = read_tile(tile_dir, tile_id)? else {
        return Ok(());
    };
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
    let nodes = tile.nodes().to_vec();
    let mut directededges = Vec::with_capacity(tile.directed_edges().len());
    for edge in tile.directed_edges() {
        let mut end_node = GraphId::default();
        let mut new_restrictions = edge.restrictions() as u8;
        let mut new_name_consistency = edge.name_consistency();
        if let Some(nn) = find_new_node(old_to_new, edge.endnode(), tile.edgeinfo(edge)?.wayid()) {
            end_node = nn.id;
            if new_restrictions != 0 {
                new_restrictions = get_new_mask(new_restrictions, nn.local_indexes);
            }
            if new_name_consistency != 0 {
                new_name_consistency = get_new_mask(new_name_consistency, nn.local_indexes);
            }
        }
        let mut e = *edge;
        e.set_endnode(end_node);
        e.set_restrictions(u32::from(new_restrictions));
        e.set_name_consistency(new_name_consistency);
        directededges.push(e);
    }
    tb.update(&nodes, &directededges)
}

/// `GetAggregatedData`.
fn get_aggregated_data(
    marked: &[bool],
    shape: &mut Vec<PointLL>,
    en: &mut GraphId,
    from_node: GraphId,
    tile: &GraphTile,
    de: &DirectedEdge,
    aggregated: &mut u32,
) -> Result<()> {
    let mut isos = HashSet::new();
    let is_forward = de.forward();
    if !is_forward {
        shape.reverse();
    }
    let mut wayid = tile.edgeinfo(de)?.wayid();
    if aggregate(
        de.endnode(),
        tile,
        marked,
        shape,
        en,
        from_node,
        &mut wayid,
        &mut isos,
        get_hierarchy_rc(de),
        is_forward,
        false,
        aggregated,
    )? {
        *aggregated += 1;
        if !is_forward {
            shape.reverse();
        }
    }
    Ok(())
}

/// `ValidateData`.
#[allow(clippy::too_many_arguments)]
fn validate_data(
    marked: &[bool],
    shape: &mut Vec<PointLL>,
    en: &mut GraphId,
    processed_nodes: &mut HashSet<GraphId>,
    no_agg_ways: &mut HashSet<u64>,
    from_node: GraphId,
    tile: &GraphTile,
    de: &DirectedEdge,
    aggregated: &mut u32,
) -> Result<()> {
    if de.endnode().tile_value() != tile.header().graphid().tile_value() {
        return Ok(());
    }
    let edgeinfo = tile.edgeinfo(de)?;
    let en_info = tile.node(de.endnode().id() as usize)?;
    let sn_info = tile.node(from_node.id() as usize)?;
    if !marked[de.endnode().id() as usize] {
        return Ok(());
    }
    if !can_aggregate(de) {
        processed_nodes.insert(de.endnode());
        no_agg_ways.insert(edgeinfo.wayid());
        return Ok(());
    }
    let mut isos = HashSet::new();
    isos.insert(tile.admin(sn_info.admin_index() as usize)?.country_iso());
    isos.insert(tile.admin(en_info.admin_index() as usize)?.country_iso());
    if isos.len() > 1 {
        processed_nodes.insert(de.endnode());
        return Ok(());
    }
    let mut wayid = edgeinfo.wayid();
    if !aggregate(
        de.endnode(),
        tile,
        marked,
        shape,
        en,
        from_node,
        &mut wayid,
        &mut isos,
        get_hierarchy_rc(de),
        de.forward(),
        true,
        aggregated,
    )? {
        if wayid == 0 {
            no_agg_ways.insert(edgeinfo.wayid());
        }
        processed_nodes.insert(de.endnode());
    } else if isos.len() > 1 {
        processed_nodes.insert(de.endnode());
    }
    Ok(())
}

fn validate_aggregation_tile(
    tile_dir: &Path,
    tile_id: GraphId,
) -> Result<(Vec<NewNode>, FilterStats)> {
    let mut stats = FilterStats::default();
    let tile = read_tile(tile_dir, tile_id)?
        .ok_or_else(|| MjolnirError::Runtime(format!("GraphFilter: missing tile {tile_id}")))?;
    let n = tile.header().nodecount();
    let marked: Vec<bool> = tile.nodes().iter().map(NodeInfo::mode_change).collect();
    let mut processed_nodes: HashSet<GraphId> = HashSet::new();
    let mut no_agg_ways: HashSet<u64> = HashSet::new();
    for i in 0..n {
        let nodeid = GraphId::new(tile_id.tileid(), tile_id.level(), i);
        let nodeinfo = *tile.node(i as usize)?;
        for j in 0..nodeinfo.edge_count() {
            let de = tile.directededge((nodeinfo.edge_index() + j) as usize)?;
            if !processed_nodes.contains(&nodeid) {
                let mut en = de.endnode();
                let mut shape = Vec::new();
                validate_data(
                    &marked,
                    &mut shape,
                    &mut en,
                    &mut processed_nodes,
                    &mut no_agg_ways,
                    nodeid,
                    &tile,
                    de,
                    &mut stats.aggregated,
                )?;
            }
        }
    }
    for i in 0..n {
        let nodeinfo = *tile.node(i as usize)?;
        for j in 0..nodeinfo.edge_count() {
            let de = tile.directededge((nodeinfo.edge_index() + j) as usize)?;
            if no_agg_ways.contains(&tile.edgeinfo(de)?.wayid()) {
                processed_nodes.insert(de.endnode());
            }
        }
    }
    let mut new_nodes = vec![NewNode::default(); n as usize];
    let mut new_count = 0u32;
    for i in 0..n {
        let nodeid = GraphId::new(tile_id.tileid(), tile_id.level(), i);
        if !marked[i as usize] || processed_nodes.contains(&nodeid) {
            new_nodes[i as usize].id = GraphId::new(tile_id.tileid(), tile_id.level(), new_count);
            new_count += 1;
        }
    }
    Ok((new_nodes, stats))
}

fn aggregate_tile(tile_dir: &Path, tile_id: GraphId, old_to_new: &OldToNew) -> Result<FilterStats> {
    let mut stats = FilterStats::default();
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
    let tile = tb
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("GraphFilter: missing tile {tile_id}")))?;
    let new_nodes = old_to_new
        .get(&tile_id.tileid())
        .ok_or_else(|| MjolnirError::Runtime("unordered_map::at".into()))?;
    let marked: Vec<bool> = new_nodes.iter().map(|n| !n.id.is_valid()).collect();

    for i in 0..tile.header().nodecount() {
        let nodeid = GraphId::new(tile_id.tileid(), tile_id.level(), i);
        let mut edge_count = 0u32;
        let edge_index = tb.directededges_ref().len() as u32;
        let nodeinfo = *tile.node(i as usize)?;
        if marked[i as usize] {
            continue;
        }
        for j in 0..nodeinfo.edge_count() {
            let edge_idx = nodeinfo.edge_index() + j;
            let de = *tile.directededge(edge_idx as usize)?;
            let mut newedge = de;
            newedge.set_opp_index(0);
            newedge.set_localedgeidx(j);
            copy_edge_attributes(&mut tb, &tile, edge_idx, &de)?;
            let diff_names = GraphTileBuilder::opposing_edge_info_differs(&tile, &de);

            let ei = tile.edgeinfo(&de)?;
            let mut shape = ei.shape()?;
            let mut aggregated = false;
            let mut en = de.endnode();
            if en.tile_value() == tile_id.value as u32
                && marked.get(en.id() as usize).copied().unwrap_or(false)
            {
                get_aggregated_data(
                    &marked,
                    &mut shape,
                    &mut en,
                    nodeid,
                    &tile,
                    &de,
                    &mut stats.aggregated,
                )?;
                aggregated = true;
            }
            newedge.set_endnode(get_new_node(old_to_new, en, ei.wayid()));

            let encoded_shape = midgard::encoded::encode7_default(&shape);
            let names = edge_info_names(&tile, &de)?;
            let w = shape_way_key(&encoded_shape, ei.wayid());
            let (offset, _added) = tb.add_edge_info_encoded(
                w,
                nodeid,
                en,
                ei.wayid(),
                ei.mean_elevation(),
                ei.bike_network(),
                ei.speed_limit(),
                &encoded_shape,
                &names.names,
                &names.tagged_values,
                &names.linguistics,
                names.types,
                diff_names,
            );
            newedge.set_edgeinfo_offset(offset)?;
            if aggregated {
                newedge.set_length(midgard::util::length(&shape))?;
                newedge.set_curvature(compute_curvature(&shape));
            }
            tb.directededges().push(newedge);
            edge_count += 1;
        }

        if edge_count > 0 {
            let new_node =
                GraphId::new(nodeid.tileid(), nodeid.level(), tb.nodes_ref().len() as u32);
            let admin_index = add_node_admin(&mut tb, &tile, &nodeinfo)?;
            let mut node = nodeinfo;
            node.set_mode_change(false);
            node.set_edge_count(edge_count);
            node.set_local_edge_count(edge_count);
            node.set_edge_index(edge_index)?;
            node.set_admin_index(admin_index);
            tb.nodes().push(node);
            if nodeinfo.named_intersection() {
                let idx = tb.nodes_ref().len() as u32 - 1;
                tb.nodes()
                    .last_mut()
                    .expect("node")
                    .set_named_intersection(true);
                copy_node_signs(&mut tb, &tile, nodeid.id(), idx)?;
            }
            if new_node != new_nodes[i as usize].id {
                tracing::error!(
                    "AggregateTiles - node Id does not match the one assigned in validation"
                );
            }
        }
    }

    if tb.nodes_ref().is_empty() {
        remove_tile(tile_dir, tile_id)?;
    } else {
        tb.store_tile_data()?;
    }
    Ok(stats)
}

fn update_opposing_tile(tile_dir: &Path, tile_id: GraphId) -> Result<()> {
    let mut stats = EnhancerStats {
        max_density: f32::MIN_POSITIVE,
        ..EnhancerStats::default()
    };
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, true, true)?;
    let tile = tb
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("GraphFilter: missing tile {tile_id}")))?;
    let builder_edges = tb.directededges_ref().to_vec();
    let nodes = tile.nodes().to_vec();
    let mut directededges = Vec::with_capacity(builder_edges.len());
    let mut neighbors: HashMap<GraphId, Option<GraphTile>> = HashMap::new();
    for i in 0..tile.header().nodecount() {
        let nodeid = GraphId::new(tile_id.tileid(), tile_id.level(), i);
        let nodeinfo = *tile.node(i as usize)?;
        let edges = &builder_edges[nodeinfo.edge_index() as usize..];
        for j in 0..nodeinfo.edge_count() {
            let edge = *tile.directededge((nodeinfo.edge_index() + j) as usize)?;
            let mut new_edge = edge;
            let end_base = edge.endnode().tile_base();
            let opp = if end_base == tile.id() {
                get_opposing_edge_index(&tile, nodeid, &tile, &edge)?
            } else {
                let t = if let Some(t) = neighbors.get(&end_base) {
                    t.clone()
                } else {
                    let t = read_tile(tile_dir, end_base)?;
                    neighbors.insert(end_base, t.clone());
                    t
                };
                let t = t.ok_or_else(|| {
                    MjolnirError::Runtime(format!("GraphFilter: missing tile {end_base}"))
                })?;
                get_opposing_edge_index(&t, nodeid, &tile, &edge)?
            };
            new_edge.set_opp_local_idx(opp);
            if j < K_NUMBER_OF_EDGE_TRANSITIONS {
                let ntrans = nodeinfo.local_edge_count();
                process_edge_transitions(j, &mut new_edge, edges, ntrans, &nodeinfo, &mut stats);
            }
            directededges.push(new_edge);
        }
    }
    tb.update(&nodes, &directededges)
}

fn local_level() -> u8 {
    TileHierarchy::levels().last().map_or(2, |l| l.level)
}

/// Runs `f` over `tiles` on a pool of `concurrency` threads, results in tile order.
fn par_tiles<T: Send>(
    concurrency: usize,
    tiles: &[GraphId],
    f: impl Fn(GraphId) -> Result<T> + Sync + Send,
) -> Result<Vec<(GraphId, T)>> {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(concurrency)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    pool.install(|| tiles.par_iter().map(|&t| f(t).map(|r| (t, r))).collect())
}

/// `GraphFilter::Filter`: optionally filter edges and nodes based on access.
pub fn filter(pt: &config::Config) -> Result<()> {
    let include_driving = pt.get_or::<bool>("mjolnir.include_driving", true);
    if !include_driving {
        tracing::info!("GraphFilter: Filter driving edges");
    }
    let include_bicycle = pt.get_or::<bool>("mjolnir.include_bicycle", true);
    if !include_bicycle {
        tracing::info!("GraphFilter: Filter bicycle edges");
    }
    let include_pedestrian = pt.get_or::<bool>("mjolnir.include_pedestrian", true);
    if !include_pedestrian {
        tracing::info!("GraphFilter: Filter pedestrian edges");
    }
    if include_bicycle && include_driving && include_pedestrian {
        tracing::info!("GraphFilter - nothing to filter. Skipping...");
        return Ok(());
    }
    let concurrency = concurrency_from_config(pt);
    let tile_dir: PathBuf = tile_dir_from_config(pt)?;

    // FilterTiles
    let tiles = list_tiles(&tile_dir, local_level());
    let mut stats = FilterStats::default();
    let mut old_to_new: OldToNew = HashMap::new();
    for (id, (nodes, s)) in par_tiles(concurrency, &tiles, |t| {
        filter_tile(
            &tile_dir,
            t,
            include_driving,
            include_bicycle,
            include_pedestrian,
        )
    })? {
        old_to_new.insert(id.tileid(), nodes);
        stats += s;
    }
    tracing::info!(
        "Filtered {} nodes out of {}",
        stats.filtered_nodes,
        stats.original_nodes
    );
    tracing::info!(
        "Filtered {} directededges out of {}",
        stats.filtered_edges,
        stats.original_edges
    );
    tracing::info!("Nodes to aggregate: {}", stats.can_aggregate);

    // UpdateEndNodes
    tracing::info!("Update end nodes of directed edges");
    let tiles = list_tiles(&tile_dir, local_level());
    par_tiles(concurrency, &tiles, |t| {
        update_end_nodes_tile(&tile_dir, t, &old_to_new)
    })?;
    old_to_new.clear();

    // AggregateTiles
    tracing::info!("Validating edges for aggregation");
    for (id, (nodes, s)) in par_tiles(concurrency, &tiles, |t| {
        validate_aggregation_tile(&tile_dir, t)
    })? {
        old_to_new.insert(id.tileid(), nodes);
        stats += s;
    }
    tracing::info!("Aggregating edges");
    for (_, s) in par_tiles(concurrency, &tiles, |t| {
        aggregate_tile(&tile_dir, t, &old_to_new)
    })? {
        stats += s;
    }
    tracing::info!(
        "Aggregated {} directededges out of {}",
        stats.aggregated,
        stats.original_edges
    );

    // UpdateOpposingIndexAndTransitions
    tracing::info!("Update Opposing Edge Index of directed edges");
    let tiles = list_tiles(&tile_dir, local_level());
    par_tiles(concurrency, &tiles, |t| update_opposing_tile(&tile_dir, t))?;
    tracing::info!("Done GraphFilter");
    Ok(())
}
