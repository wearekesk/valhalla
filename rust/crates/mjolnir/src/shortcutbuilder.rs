//! Port of `src/mjolnir/shortcutbuilder.cc`: shortcut edges on the highway and arterial levels
//! through nodes that only join two compatible edges. Shortcuts are inserted before the regular
//! edges of a node and supersede the base edges they replace.
//!
//! The tiles of a level read their neighbors while the level is rewritten. Rewritten tiles are
//! staged until the whole level is done, so every read sees the tile as it was before the stage
//! (what the sequential C++ gets while its cache keeps every tile it read).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use rayon::prelude::*;

use baldr::graphconstants::{
    AccessType, K_INVALID_SECONDS_OF_WEEK, K_MAX_ASSUMED_TRUCK_SPEED, K_MAX_SHORTCUTS_FROM_NODE,
    K_NO_ELEVATION_DATA, K_NO_FLOW_MASK, K_VEHICULAR_ACCESS, Traversability, Use,
};
use baldr::{AccessRestriction, DirectedEdge, GraphId, GraphTile, TileHierarchy, TileLevel};
use midgard::PointLL;
use midgard::constants::{K_KPH_TO_METERS_PER_SEC, K_METERS_PER_SEC_TO_KPH};
use midgard::util::get_turn_degree;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;
use crate::tileutil::{
    LocalTiles, TileCache, admininfo, cache_budget, commit_staged, concurrency_from_config,
    edge_info_names, get_name_bytes, get_signs, list_tiles, stage_path, tile_dir_from_config,
};
use crate::util::{BuildStats, Counter, compute_curvature};

/// `ShortcutAccessRestriction`: the most restrictive access restrictions along a shortcut.
struct ShortcutAccessRestriction {
    /// keyed by access type; the C++ `unordered_map` order does not reach the tile because the
    /// restrictions are sorted (by edge, modes, type, value) when the tile is stored
    all_restrictions: BTreeMap<u8, AccessRestriction>,
    modes: u64,
}

impl ShortcutAccessRestriction {
    fn new(restrictions: &[AccessRestriction]) -> Self {
        let mut s = Self {
            all_restrictions: BTreeMap::new(),
            modes: 0,
        };
        for res in restrictions {
            s.modes |= u64::from(res.modes());
            s.all_restrictions
                .entry(res.access_type().0)
                .or_insert(*res);
        }
        s
    }

    fn update_nonconditional(&mut self, other: &[AccessRestriction]) {
        for new_ar in other {
            let t = new_ar.access_type();
            if t == AccessType::TimedAllowed
                || t == AccessType::TimedDenied
                || t == AccessType::DestinationAllowed
            {
                continue;
            }
            self.modes |= u64::from(new_ar.modes());
            match self.all_restrictions.get_mut(&t.0) {
                None => {
                    self.all_restrictions.insert(t.0, *new_ar);
                }
                Some(existing) => {
                    if new_ar.value() < existing.value() {
                        *existing = *new_ar;
                    }
                }
            }
        }
    }
}

/// The 2 pairs of (incoming, outgoing) edges at a contractible node.
#[derive(Debug, Clone, Copy, Default)]
struct EdgePairs {
    edge1: (GraphId, GraphId),
    edge2: (GraphId, GraphId),
}

fn get_tile(reader: &mut LocalTiles<'_>, id: GraphId) -> Result<GraphTile> {
    reader
        .get(id)?
        .ok_or_else(|| MjolnirError::Runtime(format!("ShortcutBuilder: missing tile for {id}")))
}

fn edges_match(
    tile: &GraphTile,
    idx1: u32,
    edge1: &DirectedEdge,
    idx2: u32,
    edge2: &DirectedEdge,
) -> bool {
    if edge1.endnode() == edge2.endnode() {
        return false;
    }
    if edge1.forwardaccess() != edge2.reverseaccess()
        || edge1.reverseaccess() != edge2.forwardaccess()
    {
        return false;
    }
    if edge1.sign() || edge2.sign() || edge1.roundabout() || edge2.roundabout() {
        return false;
    }
    if edge1.start_restriction() != 0
        || edge1.end_restriction() != 0
        || edge2.start_restriction() != 0
        || edge2.end_restriction() != 0
    {
        return false;
    }
    if edge1.classification() != edge2.classification()
        || edge1.link() != edge2.link()
        || edge1.use_type() != edge2.use_type()
        || edge1.toll() != edge2.toll()
        || edge1.destonly() != edge2.destonly()
        || edge1.destonly_hgv() != edge2.destonly_hgv()
        || edge1.unpaved() != edge2.unpaved()
        || edge1.surface() != edge2.surface()
        || edge1.roundabout() != edge2.roundabout()
    {
        return false;
    }
    if edge1.access_restriction() != 0 || edge2.access_restriction() != 0 {
        let conditional = |r: &&AccessRestriction| {
            let t = r.access_type();
            t == AccessType::DestinationAllowed
                || t == AccessType::TimedAllowed
                || t == AccessType::TimedDenied
        };
        let vehicular = u32::from(K_VEHICULAR_ACCESS);
        let res1: Vec<&AccessRestriction> = tile
            .get_access_restrictions(idx1, vehicular)
            .filter(conditional)
            .collect();
        let res2: Vec<&AccessRestriction> = tile
            .get_access_restrictions(idx2, vehicular)
            .filter(conditional)
            .collect();
        let same = res1.len() == res2.len()
            && res1.iter().zip(res2.iter()).all(|(a, b)| {
                a.access_type() == b.access_type()
                    && a.modes() == b.modes()
                    && a.value() == b.value()
            });
        if !same {
            return false;
        }
    }
    true
}

fn get_opposing_edge(
    reader: &mut LocalTiles<'_>,
    node: GraphId,
    edge: &DirectedEdge,
    wayid: u64,
) -> Result<GraphId> {
    let tile = get_tile(reader, edge.endnode())?;
    let nodeinfo = *tile.node(edge.endnode().id() as usize)?;
    for i in 0..nodeinfo.edge_count() {
        let idx = nodeinfo.edge_index() + i;
        let de = tile.directededge(idx as usize)?;
        let u = de.use_type();
        if u == Use::TransitConnection
            || u == Use::EgressConnection
            || u == Use::PlatformConnection
            || u == Use::Construction
        {
            continue;
        }
        if de.endnode() == node
            && de.classification() == edge.classification()
            && de.length() == edge.length()
            && ((de.link() && edge.link()) || de.use_type() == edge.use_type())
            && wayid == tile.edgeinfo(de)?.wayid()
        {
            return Ok(GraphId::new(
                edge.endnode().tileid(),
                edge.endnode().level(),
                idx,
            ));
        }
    }
    let ll = nodeinfo.latlng(tile.header().base_ll());
    tracing::error!(
        "Opposing directed edge not found at LL= {:.6},{:.6}",
        ll.lat(),
        ll.lng()
    );
    Ok(GraphId::new(0, 0, 0))
}

fn end_node_iso(edge: &DirectedEdge, reader: &mut LocalTiles<'_>) -> Result<String> {
    let tile = get_tile(reader, edge.endnode())?;
    let nodeinfo = tile.node(edge.endnode().id() as usize)?;
    Ok(admininfo(&tile, nodeinfo.admin_index() as usize)?
        .country_iso()
        .to_string())
}

/// `CanContract`: whether the node can be contracted, with its in/out edge pairs.
fn can_contract(
    reader: &mut LocalTiles<'_>,
    tile: &GraphTile,
    node: GraphId,
) -> Result<Option<EdgePairs>> {
    let nodeinfo = *tile.node(node.id() as usize)?;
    if !nodeinfo.can_contract() {
        return Ok(None);
    }
    if nodeinfo.transition_count() > 0
        && tile
            .node_transitions(&nodeinfo)?
            .iter()
            .any(baldr::NodeTransition::up)
    {
        return Ok(None);
    }
    let mut edges: Vec<GraphId> = Vec::new();
    for i in 0..nodeinfo.edge_count() {
        let idx = nodeinfo.edge_index() + i;
        if tile.directededge(idx as usize)?.can_form_shortcut() {
            edges.push(GraphId::new(node.tileid(), node.level(), idx));
        }
    }
    if edges.len() != 2 {
        return Ok(None);
    }
    let edge1 = *tile.directededge(edges[0].id() as usize)?;
    let edge2 = *tile.directededge(edges[1].id() as usize)?;
    if !edges_match(tile, edges[0].id(), &edge1, edges[1].id(), &edge2) {
        return Ok(None);
    }

    let wayid1 = tile.edgeinfo(&edge1)?.wayid();
    let wayid2 = tile.edgeinfo(&edge2)?.wayid();
    let oppedge1 = get_opposing_edge(reader, node, &edge1, wayid1)?;
    let oppedge2 = get_opposing_edge(reader, node, &edge2, wayid2)?;
    let oppdiredge1 = *get_tile(reader, oppedge1)?.directededge(oppedge1.id() as usize)?;
    let oppdiredge2 = *get_tile(reader, oppedge2)?.directededge(oppedge2.id() as usize)?;

    if oppdiredge1.sign() || oppdiredge2.sign() {
        return Ok(None);
    }
    if edge1.link() && edge2.link() && (nodeinfo.traffic_signal() || nodeinfo.edge_count() > 3) {
        return Ok(None);
    }
    if (oppdiredge1.restrictions() & (1 << edge2.localedgeidx())) != 0
        || (oppdiredge2.restrictions() & (1 << edge1.localedgeidx())) != 0
    {
        return Ok(None);
    }
    let iso = admininfo(tile, nodeinfo.admin_index() as usize)?
        .country_iso()
        .to_string();
    let e1_iso = end_node_iso(&edge1, reader)?;
    let e2_iso = end_node_iso(&edge2, reader)?;
    if e1_iso != iso || e2_iso != iso {
        return Ok(None);
    }
    if nodeinfo.local_edge_count() > 2 {
        let drivable = (0..nodeinfo.local_edge_count())
            .filter(|&i| nodeinfo.local_driveability(i) != Traversability::None)
            .count();
        if drivable > 2 {
            let heading1 = (nodeinfo.heading(edge1.localedgeidx()) + 180) % 360;
            let turn_degree = get_turn_degree(heading1, nodeinfo.heading(edge2.localedgeidx()));
            if turn_degree > 60 && turn_degree < 300 {
                return Ok(None);
            }
        }
    }
    Ok(Some(EdgePairs {
        edge1: (oppedge1, edges[1]),
        edge2: (oppedge2, edges[0]),
    }))
}

/// Running state of a shortcut being formed (the out-params of `ConnectEdges`).
struct Chain {
    shape: Vec<PointLL>,
    endnode: GraphId,
    opp_local_idx: u32,
    restrictions: u32,
    average_density: f32,
    total_duration: f32,
    total_truck_duration: f32,
    access_restrictions: ShortcutAccessRestriction,
    has_bridge: bool,
    has_tunnel: bool,
}

/// `ConnectEdges`: appends the next edge of the chain.
fn connect_edges(
    reader: &mut LocalTiles<'_>,
    startnode: GraphId,
    edgeid: GraphId,
    c: &mut Chain,
) -> Result<()> {
    let tile = get_tile(reader, startnode)?;
    let de = tile.directededge(edgeid.id() as usize)?;
    let nodeinfo = tile.node(startnode.id() as usize)?;
    let turn_duration =
        sif::osrm_car_duration::osrm_car_turn_duration(de, nodeinfo, c.opp_local_idx);
    c.total_duration += turn_duration;
    let speed = tile.get_speed(
        de,
        K_NO_FLOW_MASK,
        K_INVALID_SECONDS_OF_WEEK,
        false,
        None,
        0,
    );
    let edge_duration = f64::from(de.length()) / (f64::from(speed) * K_KPH_TO_METERS_PER_SEC);
    c.total_duration = (f64::from(c.total_duration) + edge_duration) as f32;

    c.total_truck_duration += turn_duration;
    let truck_speed = tile.get_speed(de, K_NO_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK, true, None, 0);
    let edge_duration_truck =
        f64::from(de.length()) / (f64::from(truck_speed) * K_KPH_TO_METERS_PER_SEC);
    c.total_truck_duration = (f64::from(c.total_truck_duration) + edge_duration_truck) as f32;

    c.opp_local_idx = de.opp_local_idx();
    c.restrictions = de.restrictions();

    let mut edgeshape = tile.edgeinfo(de)?.shape()?;
    if !de.forward() {
        edgeshape.reverse();
    }
    c.shape.extend(edgeshape.into_iter().skip(1));
    c.average_density += (de.length().wrapping_mul(de.density())) as f32;
    c.access_restrictions
        .update_nonconditional(tile.get_access_restrictions_all(edgeid.id()).0);
    c.endnode = de.endnode();
    c.has_bridge |= de.bridge();
    c.has_tunnel |= de.tunnel();
    Ok(())
}

fn is_entering_edge_of_contracted_node(
    reader: &mut LocalTiles<'_>,
    nodeid: GraphId,
    edge: GraphId,
) -> Result<bool> {
    let tile = get_tile(reader, nodeid)?;
    Ok(
        can_contract(reader, &tile, nodeid)?
            .is_some_and(|p| p.edge1.0 == edge || p.edge2.0 == edge),
    )
}

/// `AddShortcutEdges`: returns (shortcut count, superseded edge count).
fn add_shortcut_edges(
    reader: &mut LocalTiles<'_>,
    tile: &GraphTile,
    tb: &mut GraphTileBuilder,
    start_node: GraphId,
    edge_index: u32,
    edge_count: u32,
    shortcuts: &mut HashMap<u32, u32>,
) -> Result<(u32, u32)> {
    if can_contract(reader, tile, start_node)?.is_some() {
        return Ok((0, 0));
    }
    let mut shortcut = 0u32;
    let mut shortcut_count = 0u32;
    let mut total_edge_count = 0u32;
    for i in 0..edge_count {
        let edge_id = GraphId::new(start_node.tileid(), start_node.level(), edge_index + i);
        let directededge = tile.directededge(edge_id.id() as usize)?;
        if !directededge.can_form_shortcut() {
            continue;
        }
        let end_node = directededge.endnode();
        if !is_entering_edge_of_contracted_node(reader, end_node, edge_id)? {
            continue;
        }
        total_edge_count += 1;
        let mut newedge = *directededge;

        let edge_length = newedge.length();
        let average_density = edge_length.wrapping_mul(newedge.density()) as f32;
        let speed = tile.get_speed(
            directededge,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            false,
            None,
            0,
        );
        let total_duration =
            (f64::from(edge_length) / (f64::from(speed) * K_KPH_TO_METERS_PER_SEC)) as f32;
        let truck_cap = if directededge.truck_speed() != 0 {
            directededge.truck_speed()
        } else {
            K_MAX_ASSUMED_TRUCK_SPEED
        };
        let truck_speed = tile
            .get_speed(
                directededge,
                K_NO_FLOW_MASK,
                K_INVALID_SECONDS_OF_WEEK,
                true,
                None,
                0,
            )
            .min(truck_cap);
        let total_truck_duration =
            (f64::from(edge_length) / (f64::from(truck_speed) * K_KPH_TO_METERS_PER_SEC)) as f32;

        let edgeinfo = tile.edgeinfo(directededge)?;
        let mut shape = edgeinfo.shape()?;
        if !directededge.forward() {
            shape.reverse();
        }
        let mut chain = Chain {
            shape,
            endnode: end_node,
            opp_local_idx: directededge.opp_local_idx(),
            restrictions: 0,
            average_density,
            total_duration,
            total_truck_duration,
            access_restrictions: ShortcutAccessRestriction::new(
                tile.get_access_restrictions_all(edge_id.id()).0,
            ),
            has_bridge: directededge.bridge(),
            has_tunnel: directededge.tunnel(),
        };
        let mut next_edge_id = edge_id;
        let first_contracted = end_node;
        let mut last_contracted = end_node;
        loop {
            let end_tile = get_tile(reader, chain.endnode)?;
            let Some(edgepairs) = can_contract(reader, &end_tile, chain.endnode)? else {
                break;
            };
            last_contracted = chain.endnode;
            if edgepairs.edge1.0 == next_edge_id {
                next_edge_id = edgepairs.edge1.1;
            } else if edgepairs.edge2.0 == next_edge_id {
                next_edge_id = edgepairs.edge2.1;
            } else {
                let de = end_tile.directededge(next_edge_id.id() as usize)?;
                tracing::error!(
                    "Edge not found in edge pairs. WayID = {}",
                    end_tile.edgeinfo(de)?.wayid()
                );
                break;
            }
            let from = chain.endnode;
            connect_edges(reader, from, next_edge_id, &mut chain)?;
            total_edge_count += 1;
        }

        if start_node == chain.endnode {
            continue;
        }

        let chain_id = first_contracted.min(last_contracted).value;
        let idx = (chain_id ^ (chain_id >> 32)) as u32;
        let (edge_info_offset, forward) = tb.add_edge_info(
            idx,
            start_node,
            chain.endnode,
            0,
            K_NO_ELEVATION_DATA,
            edgeinfo.bike_network(),
            edgeinfo.speed_limit(),
            &chain.shape,
            &[],
            &[],
            &[],
            0,
            false,
        );
        newedge.set_edgeinfo_offset(edge_info_offset)?;
        newedge.set_forward(forward);
        newedge.set_opp_local_idx(chain.opp_local_idx);
        newedge.set_restrictions(chain.restrictions);

        if !chain.access_restrictions.all_restrictions.is_empty() {
            newedge.set_access_restriction(chain.access_restrictions.modes as u32);
            let next = tb.directededges_ref().len() as u32;
            for res in chain.access_restrictions.all_restrictions.values() {
                tb.add_access_restriction(AccessRestriction::new(
                    next,
                    res.access_type(),
                    res.modes(),
                    res.value(),
                    res.except_destination(),
                ));
            }
        }

        let length = midgard::util::length(&chain.shape);
        newedge.set_length(length)?;
        newedge.set_curvature(compute_curvature(&chain.shape));
        newedge.set_endnode(chain.endnode);
        newedge.set_weighted_grade(6);
        if newedge.sign() {
            tracing::error!("Shortcut edge with exit signs");
        }

        let first_end_tile = get_tile(reader, directededge.endnode())?;
        if directededge.turnlanes()
            && can_contract(reader, &first_end_tile, directededge.endnode())?.is_none()
        {
            let offset = tile.turnlanes_offset(edge_id.id());
            let text = String::from_utf8_lossy(&get_name_bytes(tile, offset)?).into_owned();
            let next = tb.directededges_ref().len() as u32;
            tb.add_turn_lanes(next, &text);
            newedge.set_turnlanes(true);
        } else {
            newedge.set_turnlanes(false);
        }
        if newedge.laneconnectivity() {
            newedge.set_laneconnectivity(false);
        }

        newedge.set_density((chain.average_density / (length as f32)) as u32);
        let new_speed =
            (length / f64::from(chain.total_duration) * K_METERS_PER_SEC_TO_KPH).round() as u32;
        newedge.set_speed(new_speed);
        let new_truck_speed = (length / f64::from(chain.total_truck_duration)
            * K_METERS_PER_SEC_TO_KPH)
            .round() as u32;
        newedge.set_truck_speed(new_truck_speed);

        shortcuts.insert(i, shortcut + 1);
        newedge.set_shortcut(shortcut + 1);
        newedge.set_superseded(0);
        newedge.set_internal(false);
        newedge.set_bridge(chain.has_bridge);
        newedge.set_tunnel(chain.has_tunnel);
        tb.directededges().push(newedge);
        shortcut_count += 1;
        shortcut += 1;
    }
    if shortcut_count > K_MAX_SHORTCUTS_FROM_NODE {
        tracing::debug!("Exceeding max shortcut edges from a node");
    }
    Ok((shortcut_count, total_edge_count))
}

/// (shortcut count, superseded edge count, nodes over the max, (staged path, final path)).
type TileShortcuts = (u32, u32, u32, (PathBuf, PathBuf));

/// Shortcuts of one tile, staged.
fn shortcut_tile(
    shared: &TileCache,
    tile_id: GraphId,
    tile_level: u32,
) -> Result<Option<TileShortcuts>> {
    let mut shortcut_count = 0u32;
    let mut total_edge_count = 0u32;
    let mut exceeded_max_count = 0u32;
    let reader = &mut LocalTiles::new(shared);
    let tile_dir = shared.tile_dir();
    let tileid = tile_id.tileid();
    let Some(tile) = reader.get(tile_id)? else {
        return Ok(None);
    };
    let new_tile = GraphId::new(tileid, tile_level, 0);
    let mut tb = GraphTileBuilder::new(tile_dir, new_tile, false, true)?;
    for t in tile.transitions() {
        tb.transitions().push(*t);
    }
    for n in 0..tile.header().nodecount() {
        let node_id = GraphId::new(tileid, tile_level, n);
        let mut nodeinfo = *tile.node(n as usize)?;
        let old_edge_index = nodeinfo.edge_index();
        let old_edge_count = nodeinfo.edge_count();
        let admin = admininfo(&tile, nodeinfo.admin_index() as usize)?;
        nodeinfo.set_edge_index(tb.directededges_ref().len() as u32)?;
        let admin_index = tb.add_admin(
            admin.country_text(),
            admin.state_text(),
            admin.country_iso(),
            admin.state_iso(),
        );
        nodeinfo.set_admin_index(admin_index as u16);
        let edge_count = tb.directededges_ref().len();

        let mut shortcuts: HashMap<u32, u32> = HashMap::new();
        let (sc, ec) = add_shortcut_edges(
            reader,
            &tile,
            &mut tb,
            node_id,
            old_edge_index,
            old_edge_count,
            &mut shortcuts,
        )?;
        shortcut_count += sc;
        total_edge_count += ec;
        if sc > K_MAX_SHORTCUTS_FROM_NODE {
            exceeded_max_count += 1;
        }

        for i in 0..old_edge_count {
            let eidx = old_edge_index + i;
            let directededge = *tile.directededge(eidx as usize)?;
            let mut newedge = directededge;
            let next = tb.directededges_ref().len() as u32;
            if directededge.sign() {
                let signs = get_signs(&tile, eidx, false)?;
                if signs.is_empty() {
                    tracing::error!("Base edge should have signs, but none found");
                }
                tb.add_signs_raw(next, &signs);
            }
            if directededge.turnlanes() {
                let offset = tile.turnlanes_offset(eidx);
                let text = String::from_utf8_lossy(&get_name_bytes(&tile, offset)?).into_owned();
                tb.add_turn_lanes(next, &text);
            }
            if directededge.access_restriction() != 0 {
                for res in tile.get_access_restrictions_all(eidx).0 {
                    tb.add_access_restriction(AccessRestriction::new(
                        next,
                        res.access_type(),
                        res.modes(),
                        res.value(),
                        res.except_destination(),
                    ));
                }
            }
            if directededge.laneconnectivity() {
                tb.copy_lane_connectivity_from_tile(&tile, eidx);
            }
            let diff_names = GraphTileBuilder::opposing_edge_info_differs(&tile, &directededge);
            let ei = tile.edgeinfo(&directededge)?;
            let names = edge_info_names(&tile, &directededge)?;
            let (offset, _added) = tb.add_edge_info_encoded(
                directededge.edgeinfo_offset() as u32,
                node_id,
                directededge.endnode(),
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
            let superseded_idx = shortcuts.get(&i).copied().unwrap_or(0);
            if superseded_idx <= K_MAX_SHORTCUTS_FROM_NODE {
                newedge.set_superseded(superseded_idx);
            }
            tb.directededges().push(newedge);
        }
        nodeinfo.set_edge_count((tb.directededges_ref().len() - edge_count) as u32);
        if nodeinfo.named_intersection() {
            let signs = get_signs(&tile, n, true)?;
            if signs.is_empty() {
                tracing::error!("Base node should have signs, but none found");
            }
            let idx = tb.nodes_ref().len() as u32;
            tb.add_signs_raw(idx, &signs);
        }
        tb.nodes().push(nodeinfo);
    }
    let (staged, final_path) = stage_path(tile_dir, new_tile, ".shortcuts")?;
    tb.store_tile_data_to(&staged)?;
    tracing::debug!(
        "ShortcutBuilder created tile {new_tile}: {} bytes",
        tb.header_builder().end_offset()
    );
    Ok(Some((
        shortcut_count,
        total_edge_count,
        exceeded_max_count,
        (staged, final_path),
    )))
}

/// `FormShortcuts`: returns (shortcut count, superseded edge count, nodes over the max).
///
/// Tiles are built in parallel and staged until the whole level is done, so every tile reads
/// its neighbors as they were before the stage.
fn form_shortcuts(
    reader: &TileCache,
    level: &TileLevel,
    concurrency: usize,
) -> Result<(u32, u32, u32)> {
    reader.clear();
    let tile_level = u32::from(level.level);
    // the C++ probes every tile id of the level in order; only existing tiles do anything
    let tiles = list_tiles(reader.tile_dir(), level.level);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(concurrency)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let results: Vec<Result<Option<_>>> = pool.install(|| {
        tiles
            .par_iter()
            .with_max_len(1)
            .map(|&t| shortcut_tile(reader, t, tile_level))
            .collect()
    });
    let (mut shortcut_count, mut total_edge_count, mut exceeded_max_count) = (0u32, 0u32, 0u32);
    let mut staged = Vec::new();
    for r in results {
        if let Some((sc, ec, ex, st)) = r? {
            shortcut_count += sc;
            total_edge_count += ec;
            exceeded_max_count += ex;
            staged.push(st);
        }
    }
    commit_staged(staged)?;
    Ok((shortcut_count, total_edge_count, exceeded_max_count))
}

/// `ShortcutBuilder::Build`: shortcuts on every level above the local level.
pub fn build(pt: &config::Config) -> Result<()> {
    let tile_dir = tile_dir_from_config(pt)?;
    let reader = TileCache::with_budget(&tile_dir, cache_budget(pt));
    let concurrency = concurrency_from_config(pt);
    let mut total_exceeded_max = 0u32;
    let levels = TileHierarchy::levels();
    for level in levels.iter().rev().skip(1) {
        tracing::info!("Creating shortcuts on level {}", level.level);
        let (sc_count, edge_count, exceeded_max) = form_shortcuts(&reader, level, concurrency)?;
        let avg = edge_count.checked_div(sc_count).unwrap_or(0);
        tracing::info!(
            "Finished with {sc_count} shortcuts superseding {edge_count} edges, average ~{avg} edges per shortcut"
        );
        BuildStats::get().increment_shortcuts(level.level, sc_count, edge_count);
        total_exceeded_max += exceeded_max;
    }
    if total_exceeded_max > 0 {
        BuildStats::get().increment_by(Counter::ExceededMaxShortcutEdges, total_exceeded_max);
    }
    Ok(())
}
