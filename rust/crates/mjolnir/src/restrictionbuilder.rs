//! Port of `src/mjolnir/restrictionbuilder.cc`: turns the OSM complex restrictions (way id
//! sequences) into tile `ComplexRestriction`s with directed edge ids.
//!
//! Determinism: C++ shuffles each level's tiles with `std::random_device` and appends the
//! cross-tile restrictions of `HandleOnlyRestrictionProperties` in per-thread result order, so
//! the order of those appended restrictions is not reproducible upstream (even with one
//! thread). Here tiles are processed in `GetTileSet` order (level, tile) and the per-tile
//! results are merged in that order, which is the output C++ gives for one thread whose shuffle
//! happens to leave the tiles sorted. Everything else in a tile only depends on that tile.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use baldr::graphconstants::{RestrictionType, Use};
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy, TimeDomain};
use graph_reader::{GraphReader, GraphTilePtr};
use rayon::prelude::*;

use crate::complexrestrictionbuilder::ComplexRestrictionBuilder;
use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;
use crate::osmrestriction::OSMRestriction;
use crate::seq::Sequence;
use crate::util::{BuildStats, Counter};

const K_MAX_VIAS_PER_RESTRICTION: usize = baldr::complex_restriction::K_MAX_VIAS_PER_RESTRICTION;

#[derive(Clone, Copy)]
struct EdgeId {
    way_id: u64,
    graph_id: GraphId,
}

fn reader_err(e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(e.to_string())
}

fn get_tile(reader: &GraphReader, id: GraphId) -> Result<GraphTilePtr> {
    reader
        .get_graph_tile(id)
        .ok_or_else(|| MjolnirError::Runtime(format!("Failed to get tile {}", id.tile_base())))
}

/// Re-uses `tile` when `id` is in it, otherwise loads its tile.
fn tile_for(reader: &GraphReader, tile: &GraphTilePtr, id: GraphId) -> Result<GraphTilePtr> {
    if tile.id() == id.tile_base() {
        Ok(tile.clone())
    } else {
        get_tile(reader, id)
    }
}

fn node_of(tile: &GraphTile, id: GraphId) -> Result<NodeInfo> {
    Ok(*tile.node(id.id() as usize)?)
}

fn edge_of(tile: &GraphTile, id: GraphId) -> Result<DirectedEdge> {
    Ok(*tile.directededge(id.id() as usize)?)
}

fn is_connection(u: Use) -> bool {
    u == Use::TransitConnection || u == Use::EgressConnection || u == Use::PlatformConnection
}

fn get_opposing_edge(
    reader: &GraphReader,
    tile: &GraphTilePtr,
    node: GraphId,
    edge: &DirectedEdge,
) -> Result<GraphId> {
    let end_node = edge.endnode();
    let end_tile = tile_for(reader, tile, end_node)?;
    let nodeinfo = node_of(&end_tile, end_node)?;
    let way_id = tile.edgeinfo(edge)?.wayid();
    let mut opp_id = GraphId::new(end_node.tileid(), end_node.level(), nodeinfo.edge_index());
    for i in 0..nodeinfo.edge_count() {
        let opp = end_tile.directededge((nodeinfo.edge_index() + i) as usize)?;
        if !is_connection(opp.use_type())
            && opp.endnode() == node
            && opp.classification() == edge.classification()
            && opp.length() == edge.length()
            && ((opp.link() && edge.link()) || opp.use_type() == edge.use_type())
            && way_id == end_tile.edgeinfo(opp)?.wayid()
        {
            return Ok(opp_id);
        }
        opp_id.increment();
    }
    let ll = nodeinfo.latlng(end_tile.header().base_ll());
    tracing::error!(
        "Opposing directed edge not found at LL= {:.6},{:.6}",
        ll.lat(),
        ll.lng()
    );
    Ok(GraphId::default())
}

fn is_edge_allowed(de: &DirectedEdge, access: u32, forward: bool) -> bool {
    let a = if forward {
        de.forwardaccess()
    } else {
        de.reverseaccess()
    };
    (a & access) != 0 && !(de.is_transit_line() || de.is_shortcut() || is_connection(de.use_type()))
}

struct Search<'a> {
    reader: &'a GraphReader,
    access: u32,
    forward: bool,
    last_node: GraphId,
    visited: HashSet<GraphId>,
    edge_ids: Vec<EdgeId>,
    way_ids: &'a [u64],
}

impl Search<'_> {
    fn expand_inner(
        &mut self,
        idx: usize,
        tile: &GraphTilePtr,
        prev_node: GraphId,
        current_node: GraphId,
        node_info: &NodeInfo,
    ) -> Result<bool> {
        let way_id = self.way_ids[idx];
        for j in 0..node_info.edge_count() {
            let edge_id = GraphId::new(
                tile.id().tileid(),
                tile.id().level(),
                node_info.edge_index() + j,
            );
            let de = edge_of(tile, edge_id)?;
            if de.endnode() != prev_node
                && is_edge_allowed(&de, self.access, self.forward)
                && tile.edgeinfo(&de)?.wayid() == way_id
            {
                {
                    self.edge_ids.push(EdgeId {
                        way_id,
                        graph_id: edge_id,
                    });
                    if self.expand(idx + 1, tile, current_node, de.endnode())? {
                        return Ok(true);
                    }
                    if self.visited.insert(de.endnode()) {
                        if self.expand(idx, tile, current_node, de.endnode())? {
                            return Ok(true);
                        }
                        self.visited.remove(&de.endnode());
                    }
                    self.edge_ids.pop();
                }
            }
        }
        Ok(false)
    }

    fn expand(
        &mut self,
        idx: usize,
        prev_tile: &GraphTilePtr,
        prev_node: GraphId,
        current_node: GraphId,
    ) -> Result<bool> {
        if idx == self.way_ids.len() {
            self.last_node = current_node;
            return Ok(true);
        }
        let tile = tile_for(self.reader, prev_tile, current_node)?;
        let node_info = node_of(&tile, current_node)?;
        if self.expand_inner(idx, &tile, prev_node, current_node, &node_info)? {
            return Ok(true);
        }
        let transitions = tile.node_transitions(&node_info)?.to_vec();
        for trans in transitions {
            let trans_tile = tile_for(self.reader, &tile, trans.endnode())?;
            let ni = node_of(&trans_tile, trans.endnode())?;
            if self.expand_inner(idx, &trans_tile, prev_node, trans.endnode(), &ni)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// `GetGraphIds`: depth first search turning way ids into edge ids. Updates `start_node` to
/// the last node reached.
fn get_graph_ids(
    start_node: &mut GraphId,
    reader: &GraphReader,
    way_ids: &[u64],
    access: u32,
    forward: bool,
) -> Result<Vec<GraphId>> {
    let tile = get_tile(reader, *start_node)?;
    let mut s = Search {
        reader,
        access,
        forward,
        last_node: *start_node,
        visited: HashSet::from([*start_node]),
        edge_ids: Vec::new(),
        way_ids,
    };
    let start = *start_node;
    s.expand(0, &tile, GraphId::default(), start)?;
    *start_node = s.last_node;
    if s.edge_ids.is_empty() {
        return Ok(Vec::new());
    }
    let front = s.edge_ids[0].way_id;
    let mut it = s.edge_ids[1..]
        .iter()
        .position(|e| e.way_id != front)
        .map_or(s.edge_ids.len(), |p| p + 1);
    it -= 1;
    Ok(s.edge_ids[it..].iter().map(|e| e.graph_id).collect())
}

fn create_complex_restriction(
    restriction: &OSMRestriction,
    from: GraphId,
    to: GraphId,
    vias: Vec<GraphId>,
) -> ComplexRestrictionBuilder {
    let mut cr = ComplexRestrictionBuilder::new();
    cr.set_from_id(from);
    cr.set_via_list(vias);
    cr.set_to_id(to);
    cr.set_type(restriction.type_());
    cr.set_modes(restriction.modes() as u16);
    cr.set_probability(restriction.probability());
    let td = TimeDomain::from_value(restriction.time_domain());
    if td.td_value() != 0 {
        cr.set_begin_day_dow(td.begin_day_dow());
        cr.set_begin_hrs(td.begin_hrs());
        cr.set_begin_mins(td.begin_mins());
        cr.set_begin_month(td.begin_month());
        cr.set_begin_week(td.begin_week());
        cr.set_dow(td.dow());
        cr.set_dt(true);
        cr.set_dt_type(td.type_() != 0);
        cr.set_end_day_dow(td.end_day_dow());
        cr.set_end_hrs(td.end_hrs());
        cr.set_end_mins(td.end_mins());
        cr.set_end_month(td.end_month());
        cr.set_end_week(td.end_week());
    }
    cr
}

fn is_only(t: RestrictionType) -> bool {
    (t >= RestrictionType::OnlyRightTurn && t <= RestrictionType::OnlyStraightOn)
        || t == RestrictionType::OnlyProbable
}

#[derive(Default)]
struct TileResult {
    forward_restrictions_count: u32,
    reverse_restrictions_count: u32,
    restrictions: Vec<ComplexRestrictionBuilder>,
    part_of_restriction: Vec<GraphId>,
}

/// The restrictions of `seq` whose `from()` is `way_id`, in file order.
fn restrictions_from(
    seq: &mut Sequence<OSMRestriction>,
    way_id: u64,
) -> Result<Vec<OSMRestriction>> {
    let mut target = OSMRestriction::new();
    target.set_from(way_id);
    let mut it = seq.find(&target, |a, b| a.from() < b.from())?;
    let mut out = Vec::new();
    while it.position() < seq.size() {
        let r = seq.get_at(it);
        if r.from() != way_id {
            break;
        }
        out.push(r);
        it.inc();
    }
    Ok(out)
}

fn add_unique(
    map: &mut HashMap<GraphId, Vec<ComplexRestrictionBuilder>>,
    key: GraphId,
    cr: &ComplexRestrictionBuilder,
) -> bool {
    let list = map.entry(key).or_default();
    if list.iter().any(|r| r == cr) {
        return false;
    }
    list.push(cr.clone());
    true
}

#[allow(clippy::too_many_lines)]
fn build_tile(
    reader: &GraphReader,
    tile_dir: &str,
    from_file: &Path,
    to_file: &Path,
    tile_id: GraphId,
) -> Result<Option<TileResult>> {
    let Some(tile) = reader.get_graph_tile(tile_id) else {
        return Ok(None);
    };
    let mut from_seq: Sequence<OSMRestriction> =
        Sequence::open(&from_file.to_string_lossy(), false)?;
    let mut to_seq: Sequence<OSMRestriction> = Sequence::open(&to_file.to_string_lossy(), false)?;
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, true, true)?;
    let mut stats = TileResult::default();
    let mut part_of: HashSet<GraphId> = HashSet::new();
    let mut forward_tmp: HashMap<GraphId, Vec<ComplexRestrictionBuilder>> = HashMap::new();
    let mut reverse_tmp: HashMap<GraphId, Vec<ComplexRestrictionBuilder>> = HashMap::new();

    let nodecount = tile.header().nodecount() as usize;
    for i in 0..nodecount {
        let nodeinfo = *tb.node_builder(i)?;
        for j in 0..nodeinfo.edge_count() {
            let edge_idx = (nodeinfo.edge_index() + j) as usize;
            let de = *tb.directededge_builder(edge_idx)?;
            if de.is_transit_line() || de.is_shortcut() || is_connection(de.use_type()) {
                continue;
            }
            let way_id = tile.edgeinfo(&de)?.wayid();

            if de.start_restriction() != 0 {
                for restriction in restrictions_from(&mut from_seq, way_id)? {
                    let mut current_node = de.endnode();
                    let mut res_way_ids = vec![restriction.from()];
                    let vias = restriction.vias();
                    res_way_ids.extend_from_slice(&vias);
                    if (vias.len() == 1 && vias[0] != restriction.to()) || vias.len() > 1 {
                        res_way_ids.push(restriction.to());
                    }
                    let tmp = get_graph_ids(
                        &mut current_node,
                        reader,
                        &res_way_ids,
                        restriction.modes(),
                        true,
                    )?;
                    if tmp.is_empty() {
                        continue;
                    }
                    res_way_ids.reverse();
                    let mut tmp_ids = get_graph_ids(
                        &mut current_node,
                        reader,
                        &res_way_ids,
                        restriction.modes(),
                        false,
                    )?;

                    let mut add_reverse = |ids: &[GraphId],
                                           tb: &mut GraphTileBuilder,
                                           stats: &mut TileResult,
                                           part_of: &mut HashSet<GraphId>|
                     -> Result<()> {
                        let mut vias: Vec<GraphId> = ids[1..ids.len() - 1].to_vec();
                        if vias.len() > K_MAX_VIAS_PER_RESTRICTION {
                            BuildStats::get().increment(Counter::ExceededMaxVias);
                            return Ok(());
                        }
                        vias.reverse();
                        let from = ids[ids.len() - 1];
                        let to = ids[0];
                        if is_only(restriction.type_()) {
                            if to.tile_base() == tile_id {
                                tb.directededge_builder(to.id() as usize)?
                                    .set_complex_restriction(true);
                            } else {
                                part_of.insert(to);
                            }
                        }
                        let cr = create_complex_restriction(&restriction, from, to, vias);
                        if add_unique(&mut reverse_tmp, to, &cr) {
                            tb.add_reverse_complex_restriction(cr);
                            stats.reverse_restrictions_count += 1;
                        }
                        Ok(())
                    };

                    if tmp_ids.len() > 1 && tmp_ids[tmp_ids.len() - 1].tile_base() == tile_id {
                        if is_only(restriction.type_()) {
                            while tmp_ids.len() > 1 {
                                let last_edge_id = tmp_ids[0];
                                let last_tile = tile_for(reader, &tile, last_edge_id)?;
                                let last_de = edge_of(&last_tile, last_edge_id)?;
                                let end_node = last_de.endnode();
                                let end_tile = tile_for(reader, &last_tile, end_node)?;
                                let end_info = node_of(&end_tile, end_node)?;
                                for k in 0..end_info.edge_count() {
                                    let next_id = GraphId::new(
                                        end_tile.id().tileid(),
                                        end_tile.id().level(),
                                        end_info.edge_index() + k,
                                    );
                                    let d = edge_of(&end_tile, next_id)?;
                                    let opp_id =
                                        get_opposing_edge(reader, &end_tile, end_node, &d)?;
                                    if opp_id != last_edge_id
                                        && is_edge_allowed(&d, restriction.modes(), true)
                                    {
                                        tmp_ids[0] = opp_id;
                                        add_reverse(&tmp_ids, &mut tb, &mut stats, &mut part_of)?;
                                    }
                                }
                                let transitions = end_tile.node_transitions(&end_info)?.to_vec();
                                for trans in transitions {
                                    let to_node = trans.endnode();
                                    let to_tile = get_tile(reader, to_node)?;
                                    let to_info = node_of(&to_tile, to_node)?;
                                    let mut next_id = GraphId::new(
                                        to_tile.id().tileid(),
                                        to_tile.id().level(),
                                        to_info.edge_index(),
                                    );
                                    for _ in 0..to_info.edge_count() {
                                        let d = edge_of(&to_tile, next_id)?;
                                        let opp_id =
                                            get_opposing_edge(reader, &to_tile, to_node, &d)?;
                                        if opp_id != last_edge_id
                                            && is_edge_allowed(&d, restriction.modes(), true)
                                        {
                                            tmp_ids[0] = opp_id;
                                            add_reverse(
                                                &tmp_ids,
                                                &mut tb,
                                                &mut stats,
                                                &mut part_of,
                                            )?;
                                        }
                                        next_id.increment();
                                    }
                                }
                                tmp_ids.remove(0);
                            }
                        } else {
                            add_reverse(&tmp_ids, &mut tb, &mut stats, &mut part_of)?;
                        }
                    }
                }
            }

            if de.end_restriction() != 0 {
                for restriction_to in restrictions_from(&mut to_seq, way_id)? {
                    for restriction in restrictions_from(&mut from_seq, restriction_to.to())? {
                        let mut current_node = de.endnode();
                        let mut res_way_ids = vec![restriction.to()];
                        let vias = restriction.vias();
                        if vias.len() > 1 || (vias.len() == 1 && vias[0] != restriction.to()) {
                            res_way_ids.extend(vias.iter().rev());
                        }
                        res_way_ids.push(restriction.from());
                        let tmp = get_graph_ids(
                            &mut current_node,
                            reader,
                            &res_way_ids,
                            restriction.modes(),
                            false,
                        )?;
                        if tmp.is_empty() {
                            continue;
                        }
                        res_way_ids.reverse();
                        let mut tmp_ids = get_graph_ids(
                            &mut current_node,
                            reader,
                            &res_way_ids,
                            restriction.modes(),
                            true,
                        )?;
                        if !(tmp_ids.len() > 1 && tmp_ids[tmp_ids.len() - 1].tile_base() == tile_id)
                        {
                            continue;
                        }
                        let mut add_forward = |ids: &[GraphId],
                                               tb: &mut GraphTileBuilder,
                                               stats: &mut TileResult|
                         -> Result<()> {
                            let mut vias: Vec<GraphId> = ids[1..ids.len() - 1].to_vec();
                            if vias.len() > K_MAX_VIAS_PER_RESTRICTION {
                                BuildStats::get().increment(Counter::ExceededMaxVias);
                                return Ok(());
                            }
                            vias.reverse();
                            let from = ids[0];
                            let to = ids[ids.len() - 1];
                            let cr = create_complex_restriction(&restriction, from, to, vias);
                            if add_unique(&mut forward_tmp, from, &cr) {
                                if cr.to_graphid().tile_base() == tile_id {
                                    let e = tb.directededge_builder(to.id() as usize)?;
                                    e.set_end_restriction(
                                        e.end_restriction() | restriction.modes(),
                                    );
                                    tb.add_forward_complex_restriction(cr);
                                    stats.forward_restrictions_count += 1;
                                } else {
                                    stats.restrictions.push(cr);
                                }
                            }
                            Ok(())
                        };
                        if is_only(restriction.type_()) {
                            while tmp_ids.len() > 1 {
                                let last_edge_id = tmp_ids[tmp_ids.len() - 1];
                                let pre_last_id = tmp_ids[tmp_ids.len() - 2];
                                let pre_tile = tile_for(reader, &tile, pre_last_id)?;
                                let pre_edge = edge_of(&pre_tile, pre_last_id)?;
                                let end_node = pre_edge.endnode();
                                let next_tile = tile_for(reader, &pre_tile, end_node)?;
                                let ni = node_of(&next_tile, end_node)?;
                                let mut edge_id = GraphId::new(
                                    next_tile.id().tileid(),
                                    next_tile.id().level(),
                                    ni.edge_index(),
                                );
                                for _ in 0..ni.edge_count() {
                                    let d = edge_of(&next_tile, edge_id)?;
                                    if edge_id != last_edge_id
                                        && is_edge_allowed(&d, restriction.modes(), true)
                                    {
                                        let n = tmp_ids.len();
                                        tmp_ids[n - 1] = edge_id;
                                        add_forward(&tmp_ids, &mut tb, &mut stats)?;
                                    }
                                    edge_id.increment();
                                }
                                let transitions = next_tile.node_transitions(&ni)?.to_vec();
                                for trans in transitions {
                                    let to_node = trans.endnode();
                                    let to_tile = get_tile(reader, to_node)?;
                                    let to_info = node_of(&to_tile, to_node)?;
                                    let mut edge_id = GraphId::new(
                                        to_tile.id().tileid(),
                                        to_tile.id().level(),
                                        to_info.edge_index(),
                                    );
                                    for _ in 0..to_info.edge_count() {
                                        let d = edge_of(&to_tile, edge_id)?;
                                        if edge_id != last_edge_id
                                            && is_edge_allowed(&d, restriction.modes(), true)
                                        {
                                            let n = tmp_ids.len();
                                            tmp_ids[n - 1] = edge_id;
                                            add_forward(&tmp_ids, &mut tb, &mut stats)?;
                                        }
                                        edge_id.increment();
                                    }
                                }
                                tmp_ids.pop();
                            }
                        } else {
                            add_forward(&tmp_ids, &mut tb, &mut stats)?;
                        }
                    }
                }
            }
        }
    }
    tb.store_tile_data()?;
    if reader.over_committed() {
        reader.trim();
    }
    stats.part_of_restriction = part_of.into_iter().collect();
    stats.part_of_restriction.sort();
    Ok(Some(stats))
}

/// `HandleOnlyRestrictionProperties`: adds restrictions whose `to` edge is in another tile and
/// flags edges of other tiles that are part of an only-restriction.
fn handle_only_restriction_properties(results: &[TileResult], reader: &GraphReader) -> Result<()> {
    let mut restrictions: std::collections::BTreeMap<GraphId, Vec<&ComplexRestrictionBuilder>> =
        std::collections::BTreeMap::default();
    let mut part_of: std::collections::BTreeMap<GraphId, Vec<GraphId>> =
        std::collections::BTreeMap::default();
    for res in results {
        for r in &res.restrictions {
            restrictions
                .entry(r.to_graphid().tile_base())
                .or_default()
                .push(r);
        }
        for e in &res.part_of_restriction {
            part_of.entry(e.tile_base()).or_default().push(*e);
        }
    }
    let tile_dir = reader.tile_dir().to_string();
    // each pass rewrites every tile at most once and only reads that tile
    let restrictions: Vec<_> = restrictions.into_iter().collect();
    restrictions
        .par_iter()
        .try_for_each(|(tile_id, list)| -> Result<()> {
            if reader.get_graph_tile(*tile_id).is_none() {
                return Ok(());
            }
            let mut tb = GraphTileBuilder::new(&tile_dir, *tile_id, true, true)?;
            for r in list {
                tb.add_forward_complex_restriction((*r).clone());
                let e = tb.directededge_builder(r.to_graphid().id() as usize)?;
                e.set_end_restriction(e.end_restriction() | u32::from(r.modes()));
            }
            tb.store_tile_data()?;
            if reader.over_committed() {
                reader.trim();
            }
            Ok(())
        })?;
    let part_of: Vec<_> = part_of.into_iter().collect();
    part_of
        .par_iter()
        .try_for_each(|(tile_id, list)| -> Result<()> {
            if reader.get_graph_tile(*tile_id).is_none() {
                return Ok(());
            }
            let mut tb = GraphTileBuilder::new(&tile_dir, *tile_id, true, true)?;
            for e in list {
                tb.directededge_builder(e.id() as usize)?
                    .set_complex_restriction(true);
            }
            tb.store_tile_data()?;
            if reader.over_committed() {
                reader.trim();
            }
            Ok(())
        })
}

/// `RestrictionBuilder::Build`.
pub fn build(config: &config::Config, cr_from_file: &Path, cr_to_file: &Path) -> Result<()> {
    let mjolnir = config.get_child("mjolnir")?;
    let concurrency = crate::util::concurrency(config);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(concurrency)
        .build()
        .map_err(reader_err)?;
    for level in TileHierarchy::levels().iter().rev() {
        let reader = GraphReader::new(&mjolnir).map_err(reader_err)?;
        let tile_dir = reader.tile_dir().to_string();
        let tiles = reader.get_tile_set_level(level.level);
        tracing::info!("Adding complex turn restrictions at level {}", level.level);
        let results: Vec<Result<Option<TileResult>>> = pool.install(|| {
            tiles
                .par_iter()
                .map(|&id| build_tile(&reader, &tile_dir, cr_from_file, cr_to_file, id))
                .collect()
        });
        let mut ok = Vec::with_capacity(results.len());
        for r in results {
            if let Some(r) = r? {
                ok.push(r);
            }
        }
        // a fresh reader: tiles were rewritten
        drop(reader);
        let reader = GraphReader::new(&mjolnir).map_err(reader_err)?;
        pool.install(|| handle_only_restriction_properties(&ok, &reader))?;
        let mut fwd = 0u32;
        let mut rev = 0u32;
        for s in &ok {
            fwd += s.forward_restrictions_count + s.restrictions.len() as u32;
            rev += s.reverse_restrictions_count;
        }
        tracing::info!("--Forward restrictions added: {fwd}");
        tracing::info!("--Reverse restrictions added: {rev}");
        BuildStats::get().increment_by(Counter::CountComplexTurnRestrictions, fwd + rev);
    }
    tracing::info!("Finished");
    Ok(())
}
