//! `shortcut_recovery_t` (`src/baldr/shortcut_recovery.h`): recovers the base edges of a shortcut
//! by walking the graph, optionally precomputed for every shortcut (`mjolnir.shortcut_caching`).
//! C++ keeps the cache in a process-wide static; here it belongs to the reader that built it.

use std::collections::HashMap;

use baldr::{GraphId, TileHierarchy, Use};
use tracing::{info, trace};

use crate::reader::GraphReader;

/// Precomputed shortcut → superseded edges.
#[derive(Debug, Default)]
pub struct ShortcutRecovery {
    shortcuts: HashMap<GraphId, Vec<GraphId>>,
    unrecovered: usize,
    superseded: usize,
}

impl ShortcutRecovery {
    /// Recovers every shortcut of the reader's tileset (levels 0 and 1) and the opposing ones,
    /// caching failures too. Without a reader nothing is cached and recovery happens on the fly.
    #[must_use]
    pub fn new(reader: Option<&GraphReader>) -> Self {
        let mut me = Self::default();
        let Some(reader) = reader else {
            info!("Shortcut recovery cache disabled");
            return me;
        };
        info!("Shortcut recovery cache enabled");
        for level in TileHierarchy::levels() {
            // no shortcuts on level 2 and up
            if level.level > 1 {
                continue;
            }
            for tile_id in reader.get_tile_set_level(level.level) {
                if reader.over_committed() {
                    reader.trim();
                }
                let Some(tile) = reader.get_graph_tile(tile_id) else {
                    continue;
                };
                for (idx, edge) in tile.directed_edges().iter().enumerate() {
                    if edge.shortcut() == 0 {
                        continue;
                    }
                    let mut shortcut_id = tile.header().graphid();
                    shortcut_id.set_id(idx as u32);
                    if me.shortcuts.contains_key(&shortcut_id) {
                        continue;
                    }
                    let recovered = recover_shortcut(reader, shortcut_id);
                    let mut opp_recovered: Vec<GraphId> = recovered.iter().rev().copied().collect();
                    let failed = recovered.first() == Some(&shortcut_id);
                    me.record(failed, recovered.len());
                    me.shortcuts.entry(shortcut_id).or_insert(recovered);

                    // the opposing edges are cheaper to get than crawling the graph again
                    let mut opp_tile = Some(tile.clone());
                    let opp_id = reader.get_opposing_edge_id(shortcut_id, &mut opp_tile);
                    if !opp_id.is_valid() {
                        continue;
                    }
                    for id in &mut opp_recovered {
                        *id = reader.get_opposing_edge_id(*id, &mut opp_tile);
                        if !id.is_valid() {
                            opp_recovered = vec![opp_id];
                            break;
                        }
                    }
                    let failed = opp_recovered.first() == Some(&opp_id);
                    me.record(failed, opp_recovered.len());
                    me.shortcuts.entry(opp_id).or_insert(opp_recovered);
                }
            }
        }
        info!(
            "{} shortcuts recovered as {} superseded edges. {} shortcuts could not be recovered.",
            me.shortcuts.len(),
            me.superseded,
            me.unrecovered
        );
        me
    }

    fn record(&mut self, failed: bool, len: usize) {
        self.unrecovered += usize::from(failed);
        if !failed {
            self.superseded += len;
        }
    }

    /// The superseded edges of `shortcut_id`, recovered on the fly when not cached.
    #[must_use]
    pub fn get(&self, shortcut_id: GraphId, reader: &GraphReader) -> Vec<GraphId> {
        match self.shortcuts.get(&shortcut_id) {
            Some(v) => v.clone(),
            None => recover_shortcut(reader, shortcut_id),
        }
    }

    /// Number of cached shortcuts (both directions).
    #[must_use]
    pub fn len(&self) -> usize {
        self.shortcuts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.shortcuts.is_empty()
    }

    /// Shortcuts whose recovery failed while filling the cache.
    #[must_use]
    pub fn unrecovered(&self) -> usize {
        self.unrecovered
    }
}

/// `shortcut_recovery_t::recover_shortcut`: walks from the shortcut's begin node along edges with
/// the shortcut's attributes until its end node. Returns `[shortcut_id]` on failure.
#[must_use]
pub fn recover_shortcut(reader: &GraphReader, shortcut_id: GraphId) -> Vec<GraphId> {
    let fail = || vec![shortcut_id];
    let Some(mut tile) = reader.get_graph_tile(shortcut_id) else {
        return fail();
    };
    let Ok(shortcut) = tile.directededge(shortcut_id.id() as usize).copied() else {
        return fail();
    };
    if !shortcut.is_shortcut() {
        return fail();
    }

    let mut begin_node = reader.edge_startnode(shortcut_id, &mut None);
    if !begin_node.is_valid() {
        return fail();
    }

    // the superseded edge leaving the begin node
    let mut edges = Vec::new();
    if let Ok(node) = tile.node(begin_node.id() as usize) {
        for idx in node.edge_index()..node.edge_index() + node.edge_count() {
            let Ok(de) = tile.directededge(idx as usize) else {
                break;
            };
            if shortcut.shortcut() & de.superseded() != 0 {
                let mut id = tile.header().graphid();
                id.set_id(idx);
                edges.push(id);
                break;
            }
        }
    }
    let Some(&first) = edges.last() else {
        trace!(
            "Unable to recover shortcut for edgeid {} | no superseded edge",
            shortcut_id.value
        );
        return fail();
    };

    let Ok(mut current_edge) = tile.directededge(first.id() as usize).copied() else {
        return fail();
    };
    let mut accumulated_length: u32 = current_edge.length();

    // the sum of the edge lengths may differ from the shortcut length by rounding, by up to
    // half a meter per edge
    let mut edge_count: u32 = 1;
    let mut roundoff_error: u32 = 1;
    while current_edge.endnode() != shortcut.endnode() {
        let mut end_tile = Some(tile.clone());
        let Some(node) = reader.get_end_node(&current_edge, &mut end_tile) else {
            return fail();
        };
        let Some(t) = end_tile else { return fail() };
        tile = t;
        let node_index = current_edge.endnode().id();

        // the edge leaving this node that is part of the shortcut. Speed is not compared since
        // the graph enhancer changes edge speeds.
        let mut next = None;
        for idx in node.edge_index()..node.edge_index() + node.edge_count() {
            let Ok(edge) = tile.directededge(idx as usize) else {
                break;
            };
            if begin_node != edge.endnode()
                && !edge.is_shortcut()
                && edge.forwardaccess() == shortcut.forwardaccess()
                && edge.reverseaccess() == shortcut.reverseaccess()
                && edge.sign() == shortcut.sign()
                && edge.use_type() == shortcut.use_type()
                && edge.classification() == shortcut.classification()
                && edge.roundabout() == shortcut.roundabout()
                && edge.link() == shortcut.link()
                && edge.toll() == shortcut.toll()
                && edge.destonly() == shortcut.destonly()
                && edge.destonly_hgv() == shortcut.destonly_hgv()
                && edge.unpaved() == shortcut.unpaved()
                && edge.surface() == shortcut.surface()
                && edge.use_type() != Use::Construction
            {
                let mut id = tile.header().graphid();
                id.set_id(idx);
                edges.push(id);
                next = Some(*edge);
                begin_node = tile.header().graphid();
                begin_node.set_id(node_index);
                accumulated_length += edge.length();
                break;
            }
        }

        edge_count += 1;
        roundoff_error = (f64::from(edge_count) * 0.5).round() as u32 + 1;
        match next {
            Some(e) if accumulated_length <= shortcut.length() + roundoff_error => current_edge = e,
            _ => {
                trace!(
                    "Unable to recover shortcut for edgeid {} | accumulated_length: {accumulated_length} | shortcut_length: {}",
                    shortcut_id.value,
                    shortcut.length()
                );
                return fail();
            }
        }
    }

    // reached the end via a shorter path
    if accumulated_length < shortcut.length().wrapping_sub(roundoff_error) {
        trace!(
            "Unable to recover shortcut for edgeid (accumulated_length < shortcut->length()) {} | accumulated_length: {accumulated_length} | shortcut_length: {}",
            shortcut_id.value,
            shortcut.length()
        );
        return fail();
    }
    edges
}
