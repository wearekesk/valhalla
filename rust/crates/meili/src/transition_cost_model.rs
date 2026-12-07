//! `valhalla/meili/transition_cost_model.h`, `src/meili/transition_cost_model.cc`: the cost of
//! moving between candidates of consecutive measurements, from the route between them.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use graph_reader::GraphReader;
use midgard::DistanceApproximator;
use proto::Location;
use sif::{CostPtr, ModeCosting, TravelMode};

use crate::config;
use crate::error::{Error, Result};
use crate::pbf::{edge_ll, edges};
use crate::routing::{Label, LabelSet, find_shortest_path};
use crate::shared::Shared;
use crate::state::StateContainer;
use crate::stateid::StateId;
use crate::viterbi_search::{Predecessors, TransitionCostFn};

/// `TransitionCostModel`
pub struct TransitionCostModel {
    graphreader: Arc<GraphReader>,
    /// `ts_.GetOrigin`: clone -> original state of the top-k search
    origins: Shared<HashMap<StateId, StateId>>,
    container: Shared<StateContainer>,
    mode_costing: ModeCosting,
    travelmode: TravelMode,
    beta: f32,
    inv_beta: f32,
    breakage_distance: f32,
    max_route_distance_factor: f32,
    max_route_time_factor: f32,
    turn_penalty_factor: f32,
    turn_cost_table: [f32; 181],
    /// The first routing failure (C++ throws out of the Viterbi search).
    error: Mutex<Option<Error>>,
}

impl std::fmt::Debug for TransitionCostModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransitionCostModel")
            .field("travelmode", &self.travelmode)
            .field("beta", &self.beta)
            .field("breakage_distance", &self.breakage_distance)
            .field("max_route_distance_factor", &self.max_route_distance_factor)
            .field("max_route_time_factor", &self.max_route_time_factor)
            .field("turn_penalty_factor", &self.turn_penalty_factor)
            .finish_non_exhaustive()
    }
}

impl TransitionCostModel {
    /// # Errors
    /// A non-positive `beta` or a negative `turn_penalty_factor`.
    pub fn new(
        graphreader: Arc<GraphReader>,
        origins: Shared<HashMap<StateId, StateId>>,
        container: Shared<StateContainer>,
        mode_costing: ModeCosting,
        travelmode: TravelMode,
        beta: f32,
        breakage_distance: f32,
        max_route_distance_factor: f32,
        max_route_time_factor: f32,
        turn_penalty_factor: f32,
    ) -> Result<Self> {
        if beta <= 0.0 {
            return Err(Error::InvalidArgument("Expect beta to be positive".into()));
        }
        if turn_penalty_factor < 0.0 {
            return Err(Error::InvalidArgument(
                "Expect turn penalty factor to be nonnegative".into(),
            ));
        }
        let mut turn_cost_table = [0.0f32; 181];
        if 0.0 < turn_penalty_factor {
            for (i, c) in turn_cost_table.iter_mut().enumerate() {
                *c = turn_penalty_factor * (-(i as f32) / 45.0f32).exp();
            }
        }
        Ok(Self {
            graphreader,
            origins,
            container,
            mode_costing,
            travelmode,
            beta,
            inv_beta: 1.0 / beta,
            breakage_distance,
            max_route_distance_factor,
            max_route_time_factor,
            turn_penalty_factor,
            turn_cost_table,
            error: Mutex::new(None),
        })
    }

    pub fn from_config(
        graphreader: Arc<GraphReader>,
        origins: Shared<HashMap<StateId, StateId>>,
        container: Shared<StateContainer>,
        mode_costing: ModeCosting,
        travelmode: TravelMode,
        config: &config::TransitionCost,
    ) -> Result<Self> {
        Self::new(
            graphreader,
            origins,
            container,
            mode_costing,
            travelmode,
            config.beta,
            config.breakage_distance_meters,
            config.max_route_distance_factor,
            config.max_route_time_factor,
            config.turn_penalty_factor,
        )
    }

    /// `CalculateTransitionCost(turn_cost, route_distance, measurement_distance, route_time,
    /// measurement_time)`: time is not used.
    pub fn calculate_transition_cost(
        &self,
        turn_cost: f32,
        route_distance: f32,
        measurement_distance: f32,
        _route_time: f32,
        _measurement_time: f32,
    ) -> f32 {
        (turn_cost + (route_distance - measurement_distance).abs()) * self.inv_beta
    }

    pub fn turn_cost_table(&self) -> &[f32; 181] {
        &self.turn_cost_table
    }

    /// The routing failure of a previous call, if any (cleared).
    pub fn take_error(&self) -> Option<Error> {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn record(&self, e: Error) {
        let mut slot = self.error.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(e);
        }
    }

    /// `ClockDistance`
    fn clock_distance(container: &StateContainer, lhs: u32, rhs: u32) -> f32 {
        let mut clk_dist = -1.0f64;
        let lhs_leave_time = container.leave_time(lhs);
        let rhs_epoch = container.measurement(rhs).epoch_time();
        if 0.0 <= lhs_leave_time && 0.0 <= rhs_epoch {
            clk_dist = rhs_epoch - lhs_leave_time;
        }
        clk_dist as f32
    }

    /// `operator()`: routes from `lhs` to its next column on first use; -1 when `rhs` was not
    /// reached.
    pub fn cost(&self, vs: &dyn Predecessors, lhs: StateId, rhs: StateId) -> f32 {
        let container = self.container.borrow();
        let left = container.state(lhs);
        let right = container.state(rhs);
        if !left.routed()
            && let Err(e) = self.update_route(vs, &container, lhs, rhs)
        {
            self.record(e);
            return -1.0;
        }
        if let Some(label) = left.last_label(right) {
            let left_measurement = container.measurement(lhs.time());
            let right_measurement = container.measurement(rhs.time());
            return self.calculate_transition_cost(
                label.turn_cost(),
                label.cost().cost,
                left_measurement.distance(right_measurement),
                label.cost().secs,
                Self::clock_distance(&container, lhs.time(), rhs.time()),
            );
        }
        -1.0
    }

    fn costing(&self) -> Result<&CostPtr> {
        self.mode_costing
            .get(self.travelmode.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| Error::Runtime("no costing for the travel mode".into()))
    }

    /// `UpdateRoute`
    fn update_route(
        &self,
        vs: &dyn Predecessors,
        container: &StateContainer,
        lhs: StateId,
        rhs: StateId,
    ) -> Result<()> {
        let left = container.state(lhs);
        let right = container.state(rhs);

        // the label we arrived at the left state with, so turns and u-turns carry over
        let mut edgelabel: Option<Label> = None;
        let prev_stateid = vs.predecessor(left.stateid());
        if prev_stateid.is_valid() {
            let original_prev_stateid = self
                .origins
                .borrow()
                .get(&prev_stateid)
                .copied()
                .unwrap_or_default();
            let prev_state = container.state(if original_prev_stateid.is_valid() {
                original_prev_stateid
            } else {
                prev_stateid
            });
            if !prev_state.routed() {
                return Err(Error::Logic(
                    "The predecessor of current state must have been routed. Check if you have misused the TransitionCost method"
                        .into(),
                ));
            }
            edgelabel = prev_state.last_label(left).copied();
        }

        let right_column = container.column(right.stateid().time());
        let mut locations: Vec<&Location> = Vec::with_capacity(1 + right_column.len());
        locations.push(left.candidate());
        if tracing::enabled!(tracing::Level::TRACE) {
            let ll = edge_ll(&edges(left.candidate())[0]);
            tracing::trace!(
                "Routing from: {}.{} [{:.6},{:.6}],",
                left.stateid().time(),
                left.stateid().id(),
                ll.lng(),
                ll.lat()
            );
        }
        let mut unreached_stateids = Vec::with_capacity(right_column.len());
        for state in right_column {
            locations.push(state.candidate());
            unreached_stateids.push(state.stateid());
        }

        let left_measurement = container.measurement(lhs.time());
        let right_measurement = container.measurement(rhs.time());
        let approximator = DistanceApproximator::new(right_measurement.lnglat());

        let max_route_distance = (left_measurement.distance(right_measurement)
            * self.max_route_distance_factor)
            .min(self.breakage_distance);
        let max_route_distance = max_route_distance.max(1.0).ceil();

        let mut max_route_time =
            Self::clock_distance(container, lhs.time(), rhs.time()) * self.max_route_time_factor;
        if 0.0 <= max_route_time {
            max_route_time = max_route_time.ceil();
        }

        let mut labelset = LabelSet::new(max_route_distance, 1.0)?;
        let results = find_shortest_path(
            &self.graphreader,
            &locations,
            0,
            &mut labelset,
            &approximator,
            right_measurement.search_radius(),
            self.costing()?,
            edgelabel.as_ref(),
            &self.turn_cost_table,
            max_route_distance,
            max_route_time,
        )?;

        left.set_route(&unreached_stateids, &results, labelset);
        Ok(())
    }

    /// The model as a Viterbi transition cost closure.
    pub fn as_fn(self: &Arc<Self>) -> TransitionCostFn {
        let model = Arc::clone(self);
        Arc::new(move |vs, lhs, rhs| model.cost(vs, lhs, rhs))
    }
}
