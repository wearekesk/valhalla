//! Port of `src/mjolnir/hierarchybuilder.cc`: promotes nodes and edges of the local level to
//! the arterial and highway levels and adds the node transitions between levels.
//!
//! The sequences are sorted with total orders, so the node numbering does not depend on the
//! sort's thread count. The new tiles are built in parallel, each from its own sorted range of
//! nodes, and staged until all are done, so every one reads the unmodified base tiles.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use baldr::graphconstants::{RoadClass, Use};
use baldr::{AccessRestriction, DirectedEdge, GraphId, GraphTile, NodeTransition, TileHierarchy};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, read_tile, tile_path};
use crate::seq::Sequence;
use crate::tileutil::{
    TileCache, admininfo, cache_budget, commit_staged, concurrency_from_config, edge_info_names,
    get_name_bytes, get_signs, list_tiles, shape_way_key, stage_path, tile_dir_from_config,
};

/// `OldToNewNodes`: a base node and its nodes on each level (invalid if absent).
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct OldToNewNodes {
    pub node_id: GraphId,
    pub highway_node: GraphId,
    pub arterial_node: GraphId,
    pub local_node: GraphId,
    pub density: u32,
    _pad: u32,
}

impl OldToNewNodes {
    pub fn new(
        node: GraphId,
        highway: GraphId,
        arterial: GraphId,
        local: GraphId,
        density: u32,
    ) -> Self {
        Self {
            node_id: node,
            highway_node: highway,
            arterial_node: arterial,
            local_node: local,
            density,
            _pad: 0,
        }
    }
}

/// `NewToOldNode`: a node on a new level and the base node it was promoted from.
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct NewToOldNode {
    pub new_node: GraphId,
    pub base_node: GraphId,
    pub sort_key: u32,
    _pad: u32,
}

impl NewToOldNode {
    pub fn new(new_node: GraphId, base_node: GraphId, sort_key: u32) -> Self {
        Self {
            new_node,
            base_node,
            sort_key,
            _pad: 0,
        }
    }
}

fn get_hierarchy_level(de: &DirectedEdge) -> u8 {
    if de.is_shortcut() {
        TileHierarchy::get_level(RoadClass(de.shortcut() as u8))
    } else {
        TileHierarchy::get_level(de.classification())
    }
}

fn is_transit_connection(de: &DirectedEdge) -> bool {
    let u = de.use_type();
    u == Use::TransitConnection || u == Use::EgressConnection || u == Use::PlatformConnection
}

fn path_str(p: &Path) -> Result<&str> {
    p.to_str()
        .ok_or_else(|| MjolnirError::Runtime(format!("non UTF-8 path {}", p.display())))
}

fn sort_sequences(
    new_to_old_file: &Path,
    old_to_new_file: &Path,
    concurrency: usize,
) -> Result<()> {
    let mut new_to_old: Sequence<NewToOldNode> = Sequence::open(path_str(new_to_old_file)?, false)?;
    let buf = Sequence::<NewToOldNode>::default_sort_buffer_size();
    new_to_old.sort(
        |a: &NewToOldNode, b: &NewToOldNode| {
            if a.new_node.level() != b.new_node.level() {
                return a.new_node.level() < b.new_node.level();
            }
            if a.new_node.tileid() != b.new_node.tileid() {
                return a.new_node.tileid() < b.new_node.tileid();
            }
            if a.sort_key != b.sort_key {
                return a.sort_key < b.sort_key;
            }
            a.base_node < b.base_node
        },
        concurrency,
        buf,
    )?;

    let mut current_tile = GraphId::default();
    let mut index = 0u32;
    new_to_old.transform(|e| {
        if e.new_node != current_tile {
            current_tile = e.new_node;
            index = 0;
        }
        e.new_node.set_id(index);
        index += 1;
    })?;

    let mut old_to_new: Sequence<OldToNewNodes> =
        Sequence::open(path_str(old_to_new_file)?, false)?;
    old_to_new.sort(
        |a: &OldToNewNodes, b: &OldToNewNodes| a.node_id < b.node_id,
        concurrency,
        Sequence::<OldToNewNodes>::default_sort_buffer_size(),
    )?;

    new_to_old.sort(
        |a: &NewToOldNode, b: &NewToOldNode| {
            if a.base_node == b.base_node {
                a.new_node.level() < b.new_node.level()
            } else {
                a.base_node < b.base_node
            }
        },
        concurrency,
        buf,
    )?;

    let mut assoc = 0usize;
    let total = old_to_new.size();
    let mut associated = 0u32;
    for i in 0..new_to_old.size() {
        let element = new_to_old.get(i);
        while assoc != total && old_to_new.get(assoc).node_id < element.base_node {
            assoc += 1;
        }
        if assoc == total || old_to_new.get(assoc).node_id != element.base_node {
            return Err(MjolnirError::Runtime(
                "Promoted node has no base node association!".into(),
            ));
        }
        let mut nodes = old_to_new.get(assoc);
        match element.new_node.level() {
            0 => nodes.highway_node = element.new_node,
            1 => nodes.arterial_node = element.new_node,
            _ => nodes.local_node = element.new_node,
        }
        old_to_new.set(assoc, nodes);
        associated += 1;
    }
    tracing::info!("Associated {associated} new nodes to base nodes");

    new_to_old.sort(
        |a: &NewToOldNode, b: &NewToOldNode| {
            if a.new_node.level() != b.new_node.level() {
                return a.new_node.level() < b.new_node.level();
            }
            if a.new_node.tileid() != b.new_node.tileid() {
                return a.new_node.tileid() < b.new_node.tileid();
            }
            a.new_node.id() < b.new_node.id()
        },
        concurrency,
        buf,
    )?;
    new_to_old.flush()?;
    old_to_new.flush()?;
    Ok(())
}

fn find_nodes(old_to_new: &Sequence<OldToNewNodes>, node: GraphId) -> Result<OldToNewNodes> {
    // binary search of the sorted sequence (`sequence::find` without its `&mut` flush)
    let (mut lo, mut hi) = (0usize, old_to_new.size());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if old_to_new.get(mid).node_id < node {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == old_to_new.size() || old_to_new.get(lo).node_id != node {
        return Err(MjolnirError::Runtime("Didn't find node!".into()));
    }
    Ok(old_to_new.get(lo))
}

fn add_downward_transition(node: GraphId, tb: &mut GraphTileBuilder) {
    if node.is_valid() {
        tb.transitions().push(NodeTransition::new(node, false));
    }
}

fn add_upward_transition(node: GraphId, tb: &mut GraphTileBuilder) {
    if node.is_valid() {
        tb.transitions().push(NodeTransition::new(node, true));
    }
}

/// Builds one tile of a new level from its `NewToOldNode` entries `range` and stages it.
fn form_tile(
    reader: &TileCache,
    cached: bool,
    new_to_old: &Sequence<NewToOldNode>,
    old_to_new: &Sequence<OldToNewNodes>,
    range: std::ops::Range<usize>,
) -> Result<(PathBuf, PathBuf)> {
    let tile_dir = reader.tile_dir();
    let tile_id = new_to_old.get(range.start).new_node.tile_base();
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
    let current_level = tile_id.level() as u8;
    let base_ll = TileHierarchy::get_tiling(current_level)
        .map_err(|_| MjolnirError::Runtime("invalid level".into()))?
        .base(tile_id.tileid() as i32);
    tb.header_builder_mut().set_base_ll(base_ll);
    let mut last_tile: Option<GraphTile> = None;

    for ni in range {
        let entry = new_to_old.get(ni);
        let nodea = entry.new_node;
        let tb = &mut tb;

        let base_node = entry.base_node;
        let tile = match &last_tile {
            Some(t) if t.id() == base_node.tile_base() => t.clone(),
            _ => {
                let t = if cached {
                    reader.get(base_node)?
                } else {
                    read_tile(tile_dir, base_node.tile_base())?
                };
                let Some(t) = t else {
                    tracing::error!("Base tile is null? ");
                    continue;
                };
                last_tile = Some(t.clone());
                t
            }
        };
        tb.header_builder_mut()
            .set_dataset_id(tile.header().dataset_id());
        tb.header_builder_mut()
            .set_raw_checksum(tile.header().tile_checksum());

        let baseni = *tile.node(base_node.id() as usize)?;
        let admin = admininfo(&tile, baseni.admin_index() as usize)?;
        let mut node = baseni;
        node.set_latlng(base_ll, baseni.latlng(tile.header().base_ll()));
        node.set_edge_index(tb.directededges_ref().len() as u32)?;
        node.set_timezone(baseni.timezone())?;
        tb.nodes().push(node);
        let node_idx = tb.nodes_ref().len() - 1;
        let admin_index = tb.add_admin(
            admin.country_text(),
            admin.state_text(),
            admin.country_iso(),
            admin.state_iso(),
        );
        tb.nodes()[node_idx].set_admin_index(admin_index as u16);

        let density1 = baseni.density();
        let edge_count = tb.directededges_ref().len();

        for i in 0..baseni.edge_count() {
            let base_edge_idx = baseni.edge_index() + i;
            let directededge = *tile.directededge(base_edge_idx as usize)?;
            let include = if is_transit_connection(&directededge) {
                let f = find_nodes(old_to_new, base_node)?;
                let lowest_level = if f.local_node.is_valid() {
                    2
                } else if f.arterial_node.is_valid() {
                    1
                } else if f.highway_node.is_valid() {
                    0
                } else {
                    return Err(MjolnirError::Runtime(
                        "Could not find valid node level".into(),
                    ));
                };
                lowest_level == current_level
            } else if directededge.bss_connection() {
                current_level == 2
            } else {
                get_hierarchy_level(&directededge) == current_level
            };
            if !include {
                continue;
            }

            let mut newedge = directededge;
            let mut density2 = 32u32;
            let nodeb = if is_transit_connection(&directededge) {
                directededge.endnode()
            } else {
                let nn = find_nodes(old_to_new, directededge.endnode())?;
                density2 = nn.density;
                match current_level {
                    0 => nn.highway_node,
                    1 => nn.arterial_node,
                    _ => nn.local_node,
                }
            };
            if !nodeb.is_valid() {
                tracing::error!("Invalid end node - not found in old_to_new map");
            }
            newedge.set_endnode(nodeb);
            let edge_density = if density2 == 32 {
                density1
            } else {
                (density1 + density2) / 2
            };
            newedge.set_density(edge_density);
            newedge.set_opp_index(0);

            let next = tb.directededges_ref().len() as u32;
            if directededge.sign() {
                let signs = get_signs(&tile, base_edge_idx, false)?;
                if signs.is_empty() {
                    tracing::error!("Base edge should have signs, but none found");
                }
                tb.add_signs_raw(next, &signs);
            }
            if directededge.turnlanes() {
                let offset = tile.turnlanes_offset(base_edge_idx);
                let text = String::from_utf8_lossy(&get_name_bytes(&tile, offset)?).into_owned();
                tb.add_turn_lanes(next, &text);
            }
            if directededge.access_restriction() != 0 {
                for res in tile.get_access_restrictions_all(base_edge_idx).0 {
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
                tb.copy_lane_connectivity_from_tile(&tile, base_edge_idx);
            }
            let diff_names = GraphTileBuilder::opposing_edge_info_differs(&tile, &directededge);
            let ei = tile.edgeinfo(&directededge)?;
            let names = edge_info_names(&tile, &directededge)?;
            let w = shape_way_key(ei.encoded_shape(), ei.wayid());
            let (offset, _added) = tb.add_edge_info_encoded(
                w,
                nodea,
                nodeb,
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
            newedge.set_hierarchy_roadclass(RoadClass::Motorway, true);
            tb.directededges().push(newedge);
        }

        let index = tb.transitions().len() as u32;
        let nn = find_nodes(old_to_new, base_node)?;
        match current_level {
            0 => {
                add_downward_transition(nn.arterial_node, tb);
                add_downward_transition(nn.local_node, tb);
            }
            1 => {
                add_upward_transition(nn.highway_node, tb);
                add_downward_transition(nn.local_node, tb);
            }
            2 => {
                add_upward_transition(nn.highway_node, tb);
                add_upward_transition(nn.arterial_node, tb);
            }
            _ => return Err(MjolnirError::Runtime("current_level was never set".into())),
        }
        let count = tb.transitions().len() as u32 - index;
        let new_edge_count = (tb.directededges_ref().len() - edge_count) as u32;
        let node = &mut tb.nodes()[node_idx];
        if count > 0 {
            node.set_transition_count(count);
            node.set_transition_index(index);
        }
        node.set_edge_count(new_edge_count);

        if baseni.named_intersection() {
            let signs = get_signs(&tile, base_node.id(), true)?;
            if signs.is_empty() {
                tracing::error!("Base node should have signs, but none found");
            }
            tb.nodes()[node_idx].set_named_intersection(true);
            tb.add_signs_raw(node_idx as u32, &signs);
        }
    }
    let (staged, final_path) = stage_path(tile_dir, tile_id, ".hierarchy")?;
    tb.store_tile_data_to(&staged)?;
    Ok((staged, final_path))
}

fn form_tiles_in_new_level(
    reader: &TileCache,
    new_to_old_file: &Path,
    old_to_new_file: &Path,
    concurrency: usize,
) -> Result<()> {
    let new_to_old: Sequence<NewToOldNode> = Sequence::open(path_str(new_to_old_file)?, false)?;
    let old_to_new: Sequence<OldToNewNodes> = Sequence::open(path_str(old_to_new_file)?, false)?;
    reader.clear();

    // the sequence is sorted by (level, tile, id): one contiguous range per new tile
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for ni in 1..=new_to_old.size() {
        if ni == new_to_old.size()
            || new_to_old.get(ni).new_node.tile_base() != new_to_old.get(start).new_node.tile_base()
        {
            ranges.push(start..ni);
            start = ni;
        }
    }

    // every tile is staged until all are built, so base tiles are only read as they were input
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(concurrency)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    // the upper levels read many base tiles through the cache; a local tile only reads its own
    // base tile, so the cache is dropped before them and they bypass it
    let local_level = u32::from(TileHierarchy::levels().last().expect("tile levels").level);
    let split = ranges.partition_point(|r| new_to_old.get(r.start).new_node.level() < local_level);
    let local = ranges.split_off(split);
    let mut staged = Vec::with_capacity(ranges.len() + local.len());
    for (phase, cached) in [(ranges, true), (local, false)] {
        let out: Vec<Result<(PathBuf, PathBuf)>> = pool.install(|| {
            phase
                .into_par_iter()
                .with_max_len(1)
                .map(|r| form_tile(reader, cached, &new_to_old, &old_to_new, r))
                .collect()
        });
        for r in out {
            staged.push(r?);
        }
        reader.clear();
    }
    commit_staged(staged)
}

fn create_node_associations(
    reader: &TileCache,
    new_to_old_file: &Path,
    old_to_new_file: &Path,
) -> Result<()> {
    let mut new_to_old: Sequence<NewToOldNode> = Sequence::open(path_str(new_to_old_file)?, true)?;
    let mut old_to_new: Sequence<OldToNewNodes> = Sequence::open(path_str(old_to_new_file)?, true)?;
    let levels = TileHierarchy::levels();
    let arterial_level = &levels[1];
    let al = u32::from(arterial_level.level);
    let highway_level = &levels[0];
    let hl = u32::from(highway_level.level);

    // the C++ walks GetTileSet() (every level) as a std::set; the transit level is skipped
    let transit_level = TileHierarchy::get_transit_level().level;
    let mut local_tiles: Vec<GraphId> = levels
        .iter()
        .flat_map(|l| list_tiles(reader.tile_dir(), l.level))
        .collect();
    local_tiles.sort();
    for base_tile_id in local_tiles {
        if base_tile_id.level() == u32::from(transit_level) {
            continue;
        }
        let Some(tile) = reader.get(base_tile_id)? else {
            continue;
        };
        let base_ll = tile.header().base_ll();
        let mut local_index = 0u32;
        let mut edgeid = 0usize;
        for (i, nodeinfo) in tile.nodes().iter().enumerate() {
            let basenode = GraphId::new(base_tile_id.tileid(), base_tile_id.level(), i as u32);
            let mut levels_present = [false; 3];
            for _ in 0..nodeinfo.edge_count() {
                let de = tile.directededge(edgeid)?;
                edgeid += 1;
                if de.bss_connection() {
                    levels_present[2] = true;
                } else if !is_transit_connection(de) {
                    levels_present[get_hierarchy_level(de) as usize] = true;
                }
            }
            let ll = nodeinfo.latlng(base_ll);
            if levels_present[0] {
                let tileid = highway_level.tiles.tile_id(&ll);
                new_to_old.push_back(NewToOldNode::new(
                    GraphId::new(tileid as u32, hl, 0),
                    basenode,
                    crate::hilbert::tile_hilbert_index(&ll, &highway_level.tiles, tileid),
                ))?;
            }
            if levels_present[1] {
                let tileid = arterial_level.tiles.tile_id(&ll);
                new_to_old.push_back(NewToOldNode::new(
                    GraphId::new(tileid as u32, al, 0),
                    basenode,
                    crate::hilbert::tile_hilbert_index(&ll, &arterial_level.tiles, tileid),
                ))?;
            }
            if levels_present[2] {
                new_to_old.push_back(NewToOldNode::new(base_tile_id, basenode, local_index))?;
                local_index += 1;
            }
            if !levels_present.iter().any(|&l| l) {
                tracing::error!("No valid level for this node!");
            }
            old_to_new.push_back(OldToNewNodes::new(
                basenode,
                GraphId::default(),
                GraphId::default(),
                GraphId::default(),
                nodeinfo.density(),
            ))?;
        }
    }
    new_to_old.flush()?;
    old_to_new.flush()?;
    Ok(())
}

fn update_transit_connections(tile_dir: &Path, old_to_new_file: &Path) -> Result<()> {
    let old_to_new: Sequence<OldToNewNodes> = Sequence::open(path_str(old_to_new_file)?, false)?;
    let transit_level = TileHierarchy::get_transit_level().level;
    for tile_id in list_tiles(tile_dir, transit_level) {
        let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
        let Some(header) = tb.header().copied() else {
            continue;
        };
        let mut nodes = Vec::with_capacity(header.nodecount() as usize);
        let mut directededges = Vec::new();
        for i in 0..header.nodecount() as usize {
            let nodeinfo = *tb.base_node(i)?;
            for k in 0..nodeinfo.edge_count() as usize {
                let mut de = *tb.base_directededge(nodeinfo.edge_index() as usize + k)?;
                if de.use_type() == Use::TransitConnection {
                    let f = find_nodes(&old_to_new, de.endnode())?;
                    let new_end_node = if f.local_node.is_valid() {
                        f.local_node
                    } else if f.arterial_node.is_valid() {
                        f.arterial_node
                    } else if f.highway_node.is_valid() {
                        f.highway_node
                    } else {
                        tracing::error!("Transit Connection does not connect to valid node");
                        GraphId::default()
                    };
                    de.set_endnode(new_end_node);
                }
                directededges.push(de);
            }
            nodes.push(nodeinfo);
        }
        tb.update(&nodes, &directededges)?;
    }
    Ok(())
}

fn remove_unused_local_tiles(tile_dir: &Path, old_to_new_file: &Path) -> Result<()> {
    let old_to_new: Sequence<OldToNewNodes> = Sequence::open(path_str(old_to_new_file)?, false)?;
    let mut tile_map: BTreeMap<GraphId, bool> = BTreeMap::new();
    for e in old_to_new.iter() {
        let v = tile_map.entry(e.node_id.tile_base()).or_insert(false);
        if e.local_node.is_valid() {
            *v = true;
        }
    }
    for (tile, used) in tile_map {
        if !used {
            let p = tile_path(tile_dir, tile)?;
            let _ = std::fs::remove_file(&p);
            tracing::debug!("Remove file: {}", p.display());
        }
    }
    Ok(())
}

/// `HierarchyBuilder::Build`: builds the arterial and highway levels from the local level.
pub fn build(pt: &config::Config, new_to_old_file: &Path, old_to_new_file: &Path) -> Result<()> {
    tracing::info!("HierarchyBuilder");
    let tile_dir = tile_dir_from_config(pt)?;
    let reader = TileCache::with_budget(&tile_dir, cache_budget(pt));
    create_node_associations(&reader, new_to_old_file, old_to_new_file)?;
    let concurrency = concurrency_from_config(pt);
    sort_sequences(new_to_old_file, old_to_new_file, concurrency)?;
    form_tiles_in_new_level(&reader, new_to_old_file, old_to_new_file, concurrency)?;
    remove_unused_local_tiles(&tile_dir, old_to_new_file)?;
    if let Some(transit_dir) = pt.get_optional::<String>("mjolnir.transit_dir")
        && Path::new(&transit_dir).is_dir()
    {
        update_transit_connections(&tile_dir, old_to_new_file)?;
    }
    tracing::info!("Done HierarchyBuilder");
    Ok(())
}
