//! Port of `src/sif/recost.cc` / `valhalla/sif/recost.h`: re-derive the labels (and so the
//! costs) of a known path under some costing.

use baldr::{
    GraphId, GraphTilePtr, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL, K_INVALID_RESTRICTION,
    LimitedGraphReader, TimeInfo,
};

use crate::cost_constants::{Cost, InternalTurn};
use crate::dynamic_cost::{DynamicCost, K_DISALLOW_NONE};
use crate::edge_label::PathEdgeLabel;
use crate::error::{Error, Result};

/// `TimeInfo::forward(seconds_offset, next_tz_index)` as recosting needs it.
pub type TimeForward<'a> = &'a dyn Fn(&TimeInfo, f32, i32) -> TimeInfo;

const K_SECONDS_PER_WEEK: i32 = 604_800;

/// `TimeInfo::forward` when the timezone does not change (no timezone database needed).
/// Returns `None` when the next timezone differs from the current one on a valid time, since
/// the timezone offset then needs the tz database.
// port: baldr::TimeInfo::forward
#[must_use]
pub fn time_info_forward_same_tz(
    ti: &TimeInfo,
    seconds_offset: f32,
    next_tz_index: i32,
) -> Option<TimeInfo> {
    if !ti.valid {
        return Some(*ti);
    }
    if next_tz_index as u32 != ti.timezone_index {
        return None;
    }
    let lt = ti.unix_time.wrapping_add(seconds_offset as u64);
    let mut sw = (ti.second_of_week as f32 + seconds_offset) as i32;
    if sw < 0 {
        sw += K_SECONDS_PER_WEEK;
    } else if sw > K_SECONDS_PER_WEEK {
        sw -= K_SECONDS_PER_WEEK;
    }
    let sign = i64::from(ti.negative_seconds_from_now) * -2 + 1;
    let sfn = (ti.seconds_from_now as i64)
        .wrapping_mul(sign)
        .wrapping_add(seconds_offset as i64);
    Some(TimeInfo {
        valid: ti.valid,
        timezone_index: next_tz_index as u32,
        unix_time: lt,
        second_of_week: sw as u32,
        seconds_from_now: sfn.unsigned_abs(),
        negative_seconds_from_now: sfn < 0,
    })
}

/// `GraphReader::directededge(edgeid, tile)`: the tile and the index of the edge in it.
fn directededge(reader: &dyn LimitedGraphReader, edge_id: GraphId) -> Result<Option<GraphTilePtr>> {
    let Some(tile) = reader.get_graph_tile(edge_id) else {
        return Ok(None);
    };
    tile.directededge(edge_id.id() as usize)?;
    Ok(Some(tile))
}

/// `recost_forward`: walks the edges `edge_cb` yields (until an invalid id) and hands the label
/// of each to `label_cb`. `source_pct`/`target_pct` trim the first and last edge; `time_forward`
/// is `TimeInfo::forward` (see [`time_info_forward_same_tz`]). With `invariant` the time does
/// not advance along the path; with `ignore_access` access restrictions do not fail the path.
#[allow(clippy::too_many_arguments, clippy::too_many_lines, clippy::float_cmp)]
pub fn recost_forward(
    reader: &dyn LimitedGraphReader,
    costing: &dyn DynamicCost,
    edge_cb: &mut dyn FnMut() -> GraphId,
    label_cb: &mut dyn FnMut(&PathEdgeLabel),
    mut source_pct: f32,
    target_pct: f32,
    time_info: &TimeInfo,
    time_forward: TimeForward<'_>,
    invariant: bool,
    ignore_access: bool,
) -> Result<()> {
    // out of bounds edge scaling
    if !(0.0..=1.0).contains(&source_pct) || !(0.0..=1.0).contains(&target_pct) {
        return Err(Error::logic(
            "Source and target percentages must be between 0 and 1 inclusive",
        ));
    }

    // grab the first path edge
    let mut edge_id = edge_cb();
    if !edge_id.is_valid() {
        return Ok(());
    }

    // first edge is bogus
    let Some(tile) = directededge(reader, edge_id)? else {
        return Err(Error::runtime("Edge cannot be found"));
    };
    let edge = tile.directededge(edge_id.id() as usize)?;

    // fail if the first edge is filtered
    if !ignore_access && !costing.allowed_edge(edge, &tile, edge_id, K_DISALLOW_NONE) {
        return Err(Error::runtime(
            "This path requires different edge access than this costing allows",
        ));
    }

    // the previous edge: its tile and id
    let mut prev: Option<(GraphTilePtr, GraphId)> = None;
    let mut label = PathEdgeLabel::default();
    let mut predecessor = K_INVALID_LABEL;
    let mut cost = Cost::default();
    let mut length: f64 = 0.0;

    while edge_id.is_valid() {
        // get the previous edges node
        let node_tile = match &prev {
            Some((ptile, pid)) => {
                let pedge = ptile.directededge(pid.id() as usize)?;
                let endnode = pedge.endnode();
                let ntile = reader
                    .get_graph_tile(endnode)
                    .ok_or_else(|| Error::runtime("Node cannot be found"))?;
                ntile
                    .node_by_id(endnode)
                    .map_err(|_| Error::runtime("Node cannot be found"))?;
                Some((ntile, endnode))
            }
            None => None,
        };
        let node = match &node_tile {
            Some((ntile, endnode)) => Some(*ntile.node_by_id(*endnode)?),
            None => None,
        };

        // grab the edge
        let Some(tile) = directededge(reader, edge_id)? else {
            return Err(Error::runtime("Edge cannot be found"));
        };
        let edge = tile.directededge(edge_id.id() as usize)?;

        // re-derive uturns, would have been nice to return this but we dont know the next edge yet
        label
            .base
            .set_deadend(label.base.opp_local_idx() == edge.localedgeidx());

        // this node is not allowed, unless we made a uturn at it
        if let Some(n) = &node
            && !ignore_access
            && !label.base.deadend()
            && !costing.allowed_node(n)
        {
            return Err(Error::runtime(
                "This path requires different node access than this costing allows",
            ));
        }

        // Update the time information even if time is invariant to account for timezones
        let seconds_offset = if invariant { 0.0 } else { cost.secs };
        let offset_time = match &node {
            Some(n) => time_forward(time_info, seconds_offset, n.timezone() as i32),
            None => *time_info,
        };

        let mut time_restrictions_todo = K_INVALID_RESTRICTION;
        let mut destonly_restriction_mask = 0u8;
        let mut edge_destonly = false;
        // if its not time dependent set to 0 for Allowed method below
        let current_unix_time = if offset_time.valid {
            offset_time.unix_time
        } else {
            0
        };
        // Allowed is evaluated even with ignore_access to evaluate time restrictions
        let next_id = edge_cb();
        if predecessor != K_INVALID_LABEL
            && (!costing.allowed(
                edge,
                &label.base,
                &tile,
                edge_id,
                current_unix_time,
                offset_time.timezone_index,
                &mut time_restrictions_todo,
                &mut destonly_restriction_mask,
                Some(&mut edge_destonly),
            ) && !ignore_access)
        {
            return Err(Error::runtime(
                "This path requires different edge access than this costing allows",
            ));
        }

        // how much of the edge will we use, trim if its the first or last edge
        let mut edge_pct = 1.0f32;
        let mut start = 0.0f32;
        let mut end = 1.0f32;
        if source_pct != -1.0 {
            edge_pct -= source_pct;
            start = source_pct;
            source_pct = -1.0;
        }
        if !next_id.is_valid() {
            edge_pct -= 1.0 - target_pct;
            // just to keep compatibility with the logic that handled trivial path in bidiastar
            edge_pct = edge_pct.max(0.0);
            end = target_pct;
        }

        // the cost for traversing this intersection
        let transition_cost = match &node {
            Some(n) => costing.transition_cost(edge, n, &label.base, &tile, reader, edge_destonly),
            None => Cost::default(),
        };
        // update the cost to the end of this edge
        let mut flow_sources = 0u8;
        cost += transition_cost
            + costing.partial_edge_cost_at(
                edge,
                GraphId::INVALID,
                &tile,
                &offset_time,
                &mut flow_sources,
                start,
                end,
            );
        // update the length to the end of this edge
        length += f64::from(edge.length() as f32 * edge_pct);

        let turn = match &node {
            Some(n) => costing
                .base()
                .turn_type(label.base.opp_local_idx(), n, edge, None),
            None => InternalTurn::NoTurn,
        };
        label = PathEdgeLabel::new(
            predecessor,
            edge_id,
            edge,
            cost,
            cost.cost,
            costing.base().travel_mode(),
            length.round() as u32,
            transition_cost,
            time_restrictions_todo,
            !ignore_access,
            (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
            turn,
            0,
            edge_destonly,
            false,
        );
        predecessor = predecessor.wrapping_add(1);
        // hand back the label
        label_cb(&label);
        // next edge
        prev = Some((tile, edge_id));
        edge_id = next_id;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_same_tz() {
        let ti = TimeInfo {
            valid: true,
            timezone_index: 7,
            unix_time: 1000,
            second_of_week: 604_790,
            seconds_from_now: 5,
            negative_seconds_from_now: true,
        };
        let f = time_info_forward_same_tz(&ti, 20.5, 7).unwrap();
        assert_eq!(f.unix_time, 1020);
        assert_eq!(f.second_of_week, 10);
        assert_eq!(f.seconds_from_now, 15);
        assert!(!f.negative_seconds_from_now);
        assert!(time_info_forward_same_tz(&ti, 1.0, 8).is_none());
        let inv = TimeInfo::invalid();
        assert_eq!(time_info_forward_same_tz(&inv, 5.0, 3), Some(inv));
    }
}
