//! Port of `src/thor/expansion_action.cc`: records the edges a route, isochrone or matrix
//! expansion touched (with the requested `expansion_properties`) into `api.expansion`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use baldr::GraphId;
use graph_reader::GraphReader;
use loki::pbf::OptionsExt;
use midgard::{PointLL, Polyline2};
use proto::expansion::{EdgeStatus as ExpansionEdgeStatus, Geometry};
use proto::options::Action;
use proto::options::ExpansionProperties;
use proto::{Api, Expansion};

use crate::pathalgorithm::{ExpansionCallback, ExpansionEvent};

/// `expansion_properties_t`
#[derive(Debug, Clone)]
struct EdgeExpansionProps {
    prev_edgeid: GraphId,
    status: ExpansionEdgeStatus,
    duration: f32,
    shape: Vec<PointLL>,
    distance: u32,
    cost: f32,
    expansion_type: i32,
    flow_sources: u8,
    mode: i32,
    expansion_index: u32,
}

/// What the expansion callback accumulates.
#[derive(Debug, Default)]
pub struct ExpansionRecorder {
    expansion: Expansion,
    exp_props: HashSet<i32>,
    skip_opps: bool,
    dedupe: bool,
    gen_factor: f32,
    opp_edges: HashSet<u64>,
    /// insertion ordered like `ankerl::unordered_dense::map`
    edge_state: Vec<(GraphId, EdgeExpansionProps)>,
    edge_state_index: HashMap<u64, usize>,
    algo: String,
}

/// `writeExpansionProgress`
#[allow(clippy::too_many_arguments)]
fn write_expansion_progress(
    expansion: &mut Expansion,
    edgeid: GraphId,
    prev_edgeid: GraphId,
    shape: &[PointLL],
    exp_props: &HashSet<i32>,
    status: ExpansionEdgeStatus,
    duration: f32,
    distance: u32,
    cost: f32,
    expansion_type: i32,
    flow_sources: u8,
    mode: i32,
    expansion_index: u32,
) {
    let mut geom = Geometry::default();
    for p in shape {
        geom.coords.push((p.lng() * 1e6).round() as i32);
        geom.coords.push((p.lat() * 1e6).round() as i32);
    }
    expansion.geometries.push(geom);

    if exp_props.is_empty() {
        return;
    }
    let has = |p: ExpansionProperties| exp_props.contains(&(p as i32));
    if has(ExpansionProperties::Duration) {
        expansion.durations.push(duration as u32);
    }
    if has(ExpansionProperties::Distance) {
        expansion.distances.push(distance);
    }
    if has(ExpansionProperties::Cost) {
        expansion.costs.push(cost as u32);
    }
    if has(ExpansionProperties::EdgeStatus) {
        expansion.edge_status.push(status as i32);
    }
    if has(ExpansionProperties::EdgeId) {
        expansion.edge_id.push(edgeid.value);
    }
    if has(ExpansionProperties::PredEdgeId) {
        expansion.pred_edge_id.push(prev_edgeid.value);
    }
    if has(ExpansionProperties::ExpansionType) {
        expansion.expansion_type.push(expansion_type);
    }
    if has(ExpansionProperties::FlowSources) {
        expansion.flow_sources.push(u32::from(flow_sources));
    }
    if has(ExpansionProperties::TravelMode) {
        expansion.travel_modes.push(mode);
    }
    if has(ExpansionProperties::ExpansionIndex) {
        expansion.expansion_index.push(expansion_index);
    }
}

impl ExpansionRecorder {
    /// The request parameters of `thor_worker_t::expansion`.
    #[must_use]
    pub fn new(request: &Api) -> Self {
        let options = request.options.clone().unwrap_or_default();
        Self {
            exp_props: options.expansion_properties.iter().copied().collect(),
            skip_opps: options.skip_opposites,
            dedupe: options.dedupe,
            gen_factor: if options.has_generalize_case() {
                options.generalize()
            } else {
                10.0
            },
            ..Default::default()
        }
    }

    /// The `track_expansion` lambda.
    pub fn track(&mut self, reader: &GraphReader, e: &ExpansionEvent) {
        self.algo = e.algorithm.to_string();

        let Some(tile) = reader.get_graph_tile(e.edgeid) else {
            tracing::error!(
                "thor_worker_t::expansion error, tile no longer available{}",
                e.edgeid.tile_base().value
            );
            return;
        };

        if self.skip_opps {
            let mut opp_tile = Some(tile.clone());
            let opp_edgeid = reader.get_opposing_edge_id(e.edgeid, &mut opp_tile);
            if opp_edgeid.is_valid() && self.opp_edges.contains(&opp_edgeid.value) {
                return;
            }
            self.opp_edges.insert(e.edgeid.value);
        }

        let Ok(edge) = tile.directededge(e.edgeid.id() as usize).copied() else {
            return;
        };
        let Ok(mut shape) = tile
            .edgeinfo(&edge)
            .and_then(|ei| ei.shape().map_err(|m| baldr::Error::Runtime(m.to_string())))
        else {
            return;
        };
        if !edge.forward() {
            shape.reverse();
        }
        Polyline2::<PointLL>::generalize_points(
            &mut shape,
            f64::from(self.gen_factor),
            &HashSet::new(),
            false,
        );

        if self.dedupe {
            if let Some(&i) = self.edge_state_index.get(&e.edgeid.value) {
                // keep only the properties of the last/highest status of the edge
                if (e.status as i32) > (self.edge_state[i].1.status as i32) {
                    return;
                }
            }
            let props = EdgeExpansionProps {
                prev_edgeid: e.prev_edgeid,
                status: e.status,
                duration: e.duration,
                shape,
                distance: e.distance,
                cost: e.cost,
                expansion_type: e.expansion_type as i32,
                flow_sources: e.flow_sources,
                mode: e.mode,
                expansion_index: e.expansion_index,
            };
            match self.edge_state_index.get(&e.edgeid.value) {
                Some(&i) => self.edge_state[i].1 = props,
                None => {
                    self.edge_state_index
                        .insert(e.edgeid.value, self.edge_state.len());
                    self.edge_state.push((e.edgeid, props));
                }
            }
        } else {
            write_expansion_progress(
                &mut self.expansion,
                e.edgeid,
                e.prev_edgeid,
                &shape,
                &self.exp_props,
                e.status,
                e.duration,
                e.distance,
                e.cost,
                e.expansion_type as i32,
                e.flow_sources,
                e.mode,
                e.expansion_index,
            );
        }
    }

    /// Writes the deduplicated edges and returns the expansion and the last algorithm name.
    #[must_use]
    pub fn finish(mut self) -> (Expansion, String) {
        if self.dedupe {
            for (edgeid, p) in &self.edge_state {
                write_expansion_progress(
                    &mut self.expansion,
                    *edgeid,
                    p.prev_edgeid,
                    &p.shape,
                    &self.exp_props,
                    p.status,
                    p.duration,
                    p.distance,
                    p.cost,
                    p.expansion_type,
                    p.flow_sources,
                    p.mode,
                    p.expansion_index,
                );
            }
        }
        (self.expansion, self.algo)
    }
}

/// `thor_worker_t::expansion` up to serialization. `run` installs the callback on the
/// algorithms, runs the `expansion_action` (route, isochrone or matrix) and removes it again;
/// its errors are swallowed like the C++ does. Returns the algorithm name for
/// `tyr::serializeExpansion`; the edges are written to `request.expansion`.
pub fn expansion(
    request: &mut Api,
    run: &mut dyn FnMut(&mut Api, &ExpansionCallback) -> crate::pathalgorithm::Result<()>,
) -> String {
    let recorder = Arc::new(Mutex::new(ExpansionRecorder::new(request)));
    let rec = Arc::clone(&recorder);
    let callback: ExpansionCallback = Arc::new(Mutex::new(
        move |reader: &GraphReader, e: &ExpansionEvent| {
            rec.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .track(reader, e);
        },
    ));

    // we swallow errors because we want to see what the expansion did anyway
    let _ = run(request, &callback);
    drop(callback);

    let recorder = match Arc::try_unwrap(recorder) {
        Ok(m) => m
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        Err(shared) => std::mem::take(
            &mut *shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        ),
    };
    let (exp, algo) = recorder.finish();
    let target = request.expansion.get_or_insert_with(Default::default);
    target.costs.extend(exp.costs);
    target.durations.extend(exp.durations);
    target.distances.extend(exp.distances);
    target.edge_status.extend(exp.edge_status);
    target.edge_id.extend(exp.edge_id);
    target.pred_edge_id.extend(exp.pred_edge_id);
    target.expansion_type.extend(exp.expansion_type);
    target.geometries.extend(exp.geometries);
    target.flow_sources.extend(exp.flow_sources);
    target.travel_modes.extend(exp.travel_modes);
    target.expansion_index.extend(exp.expansion_index);
    algo
}

impl crate::worker::ThorWorker {
    /// `expansion` up to serialization: tracks the expansion of the `expansion_action` (route,
    /// isochrone or matrix) into `request.expansion`. Returns the algorithm name for
    /// `tyr::serializeExpansion`.
    pub fn expansion(&mut self, request: &mut Api) -> String {
        // upstream binds no variable to the scope timer, so it records right away
        Self::record_latency(request, std::time::Instant::now());
        let exp_action = request
            .options
            .as_ref()
            .map_or(0, loki::pbf::OptionsExt::expansion_action);

        expansion(request, &mut |api: &mut Api, cb: &ExpansionCallback| {
            // tell all the algorithms how to track expansion
            self.set_track_expansion(Some(cb));
            let r = if exp_action == Action::Route as i32 {
                self.route(api)
            } else if exp_action == Action::Isochrone as i32 {
                self.isochrones(api).map(|_| ())
            } else if exp_action == Action::SourcesToTargets as i32 {
                self.matrix(api)
            } else {
                Ok(())
            };
            // and to stop tracking it
            self.set_track_expansion(None);
            r
        })
    }
}
