//! Port of `src/thor/centroid.cc` / `valhalla/thor/centroid.h`: a multipath Dijkstra expansion
//! from every location that stops at the first edge all of them reach.
//!
//! The action (`thor_worker_t::centroid`) lives in `route_action.cc` with the trip leg builder.

use std::collections::HashMap;

use baldr::{GraphId, K_INVALID_LABEL, K_MAX_MULTI_PATH_ID};
use config::Config;
use graph_reader::GraphReader;
use loki::pbf::latlng;
use midgard::util::{length, resample_spherical_polyline};
use proto::{Api, Location, PathEdge};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS;
use sif::{EdgeLabel, ModeCosting, TravelMode};

use crate::dijkstras::{Dijkstras, DijkstrasHooks, ExpandingNodeCtx, ExpansionRecommendation};
use crate::edgestatus::EdgeSet;
use crate::pathalgorithm::{
    ExpansionCallback, ExpansionType, PathInfo, Result, std_error, std_exception,
};

/// `1 << path_id` with `1` an `int`, as the C++ computes it: the shift count is taken modulo 32
/// (x86 `shl` and arm64 `lsl` on a 32-bit register) and the result is sign extended to 64 bits.
#[inline]
fn int_bit(shift: u8) -> u64 {
    1i32.wrapping_shl(u32::from(shift)) as i64 as u64
}

/// `thor::PathIntersection`: which paths reached an edge pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathIntersection {
    pub edge_id: u64,
    lower_mask: u64,
    upper_mask: u64,
}

impl PathIntersection {
    #[must_use]
    pub fn new(edge_id: u64, opp_id: u64, location_count: u8) -> Self {
        let edge_id = if opp_id < edge_id { opp_id } else { edge_id };
        // the paths we do not track are pre-flipped as if they already arrived
        let (lower_mask, upper_mask) = if location_count < 64 {
            (!((1u64 << location_count) - 1), u64::MAX)
        } else {
            (0, !((1u64 << (location_count - 64)) - 1))
        };
        Self {
            edge_id,
            lower_mask,
            upper_mask,
        }
    }

    /// `AddPath`: true once every path arrived.
    pub fn add_path(&mut self, path_id: u8) -> bool {
        if path_id < 64 {
            self.lower_mask |= int_bit(path_id);
        } else {
            self.upper_mask |= int_bit(path_id - 64);
        }
        (self.lower_mask & self.upper_mask) == u64::MAX
    }

    /// `HasConverged`
    #[must_use]
    pub fn has_converged(&self, path_id: u8) -> bool {
        if path_id < 64 {
            self.lower_mask & int_bit(path_id) != 0
        } else {
            self.upper_mask & int_bit(path_id - 64) != 0
        }
    }
}

struct CentroidState {
    intersections: HashMap<u64, PathIntersection>,
    best_intersection: PathIntersection,
    location_count: u8,
}

impl DijkstrasHooks for CentroidState {
    fn expanding_node(&mut self, _ctx: &ExpandingNodeCtx<'_>) {}

    fn should_expand(
        &mut self,
        reader: &GraphReader,
        label: &EdgeLabel,
        _previous: Option<&EdgeLabel>,
        _route_type: ExpansionType,
        _expansion_callback: &mut Option<ExpansionCallback>,
    ) -> Result<ExpansionRecommendation> {
        let mut tile = None;
        let mut opp_id = GraphId::INVALID;
        if let Some(node) = reader.nodeinfo(label.endnode(), &mut tile)
            && let Some(t) = &tile
        {
            opp_id = t.header().graphid();
            opp_id.set_id(node.edge_index() + label.opp_index());
        }

        let intersection =
            PathIntersection::new(label.edgeid().value, opp_id.value, self.location_count);
        let found = self
            .intersections
            .entry(intersection.edge_id)
            .or_insert(intersection);

        let is_centroid = found.add_path(label.path_id());
        if is_centroid {
            self.best_intersection = *found;
            return Ok(ExpansionRecommendation::StopExpansion);
        }
        Ok(ExpansionRecommendation::ContinueExpansion)
    }

    fn expansion_hints(&self) -> (u32, u32) {
        (20000, K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS)
    }
}

/// `thor::Centroid`.
pub struct Centroid {
    pub dijkstras: Dijkstras,
    state: CentroidState,
}

impl std::fmt::Debug for Centroid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Centroid")
            .field("dijkstras", &self.dijkstras)
            .field("best_intersection", &self.state.best_intersection)
            .finish_non_exhaustive()
    }
}

impl Default for Centroid {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

/// `make_centroid`: a location at the middle of the edge.
fn make_centroid(edge_id: GraphId, reader: &GraphReader) -> Result<Location> {
    let mut tile = None;
    let edge = reader
        .directededge(edge_id, &mut tile)
        .ok_or_else(|| std_exception("Centroid edge not found"))?;
    let tile = tile.ok_or_else(|| std_exception("Centroid edge not found"))?;
    let info = tile.edgeinfo(&edge).map_err(std_error)?;
    let shape = info.shape().map_err(std_error)?;
    let len = length(&shape);
    let mid_point = resample_spherical_polyline(&shape, len / 2.0, false)
        .get(1)
        .copied()
        .ok_or_else(|| std_exception("Centroid edge has no shape"))?;
    let names = info.get_names().map_err(std_error)?;

    let ll = latlng(&mid_point);
    let path_edge = PathEdge {
        names,
        begin_node: false,
        end_node: false,
        distance: 0.0,
        percent_along: 0.5,
        inbound_reach: 0,
        outbound_reach: 0,
        side_of_street: proto::location::SideOfStreet::KNone as i32,
        ll: Some(ll),
        ..Default::default()
    };
    Ok(Location {
        ll: Some(ll),
        correlation: Some(proto::Correlation {
            edges: vec![path_edge],
            ..Default::default()
        }),
        ..Default::default()
    })
}

impl Centroid {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            dijkstras: Dijkstras::new(config),
            state: CentroidState {
                intersections: HashMap::new(),
                best_intersection: PathIntersection::new(
                    baldr::graph_id::K_INVALID_GRAPH_ID,
                    baldr::graph_id::K_INVALID_GRAPH_ID,
                    K_MAX_MULTI_PATH_ID,
                ),
                location_count: 0,
            },
        }
    }

    /// `Clear`
    pub fn clear(&mut self) {
        self.state.intersections.clear();
        self.dijkstras.clear();
    }

    /// `Expand`: one path per location to the centroid, which is written to `centroid`.
    pub fn expand(
        &mut self,
        expansion_type: ExpansionType,
        api: &mut Api,
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
        centroid: &mut Location,
    ) -> Result<Vec<Vec<PathInfo>>> {
        let location_count = api.options.as_ref().map_or(0, |o| o.locations.len());
        if location_count > usize::from(K_MAX_MULTI_PATH_ID) {
            return Err(std_exception("Max number of locations exceeded"));
        }

        self.state.location_count = location_count as u8;
        self.state.best_intersection = PathIntersection::new(
            baldr::graph_id::K_INVALID_GRAPH_ID,
            baldr::graph_id::K_INVALID_GRAPH_ID,
            self.state.location_count,
        );

        self.dijkstras.multipath = true;

        self.dijkstras.expand(
            expansion_type,
            api,
            reader,
            mode_costing,
            mode,
            &mut self.state,
        )?;

        self.form_paths(expansion_type, reader, centroid)
    }

    /// `FormPaths` over the bidirectional labels.
    fn form_paths(
        &self,
        expansion_type: ExpansionType,
        reader: &GraphReader,
        centroid: &mut Location,
    ) -> Result<Vec<Vec<PathInfo>>> {
        let labels = &self.dijkstras.bdedgelabels;
        let edge_id = GraphId::from_value(self.state.best_intersection.edge_id);
        *centroid = make_centroid(edge_id, reader)?;

        let mut tile = None;
        let opp_id = reader.get_opposing_edge_id(edge_id, &mut tile);

        let mut paths: Vec<Vec<PathInfo>> =
            Vec::with_capacity(usize::from(self.state.location_count));
        for path_id in 0..self.state.location_count {
            paths.push(Vec::new());
            if !self.state.best_intersection.has_converged(path_id) {
                continue;
            }
            let path = paths.last_mut().expect("just pushed");

            let status = self.dijkstras.edgestatus.get(edge_id, path_id);
            let opp_status = self.dijkstras.edgestatus.get(opp_id, path_id);

            let mut label_index = status.index();
            if status.set() != EdgeSet::Permanent
                || (opp_status.set() == EdgeSet::Permanent
                    && labels[opp_status.index() as usize].cost().cost
                        < labels[status.index() as usize].cost().cost)
            {
                label_index = opp_status.index();
            }

            let mut l = label_index;
            while l != K_INVALID_LABEL {
                let label = &labels[l as usize];
                let path_edge_id = if expansion_type == ExpansionType::Reverse {
                    reader.get_opposing_edge_id(label.edgeid(), &mut tile)
                } else {
                    label.edgeid()
                };
                path.push(PathInfo::with_all(
                    label.mode(),
                    *label.cost(),
                    path_edge_id,
                    0,
                    label.path_distance() as f32,
                    label.restriction_idx(),
                    label.transition_cost(),
                    false,
                    false,
                ));
                l = label.predecessor();
            }

            if expansion_type != ExpansionType::Reverse {
                path.reverse();
            }

            if let Some(back) = path.last_mut() {
                let edge_cost = back.elapsed_cost - back.transition_cost;
                back.elapsed_cost -= edge_cost * 0.5;
            }
        }
        Ok(paths)
    }
}
