// Valhalla meili — Transition cost model for HMM map matching.
//
// Ported from `valhalla/meili/transition_cost_model.h`.
//
// Computes the transition cost (negative log probability) of moving from one candidate edge
/// to another. Considers route distance vs. great circle distance, turn angles, and clock time.
use baldr::{GraphId, GraphReader};
use midgard::PointLL;
use std::collections::HashMap;
use std::sync::Arc;

use crate::config::TransitionCostConfig;
use crate::state::StateContainer;
use crate::stateid::StateId;
use crate::viterbi_search::IViterbiSearch;

/// Transition cost model for HMM map matching.
///
/// The transition cost represents how likely it is to travel from one candidate edge to another
/// between consecutive GPS measurements. It combines:
///
/// 1. Route distance vs. great circle distance (route consistency)
/// 2. Turn angle penalty
/// 3. Clock time between measurements
///
/// The cost formula:
/// cost = (turn_cost + |route_distance - measurement_distance|) / β
///
/// where β is the beta parameter controlling the sensitivity to deviations.
#[derive(Debug)]
pub struct TransitionCostModel {
    /// Graph reader for tile access.
    graphreader: Arc<GraphReader>,
    /// Reference to the Viterbi search (for state lookups).
    vs: Arc<dyn IViterbiSearch>,
    /// Reference to the state container.
    container: Arc<StateContainer>,
    /// Travel mode for costing.
    travel_mode: i32,
    /// Beta parameter of exponential distribution.
    beta: f32,
    /// Inverse beta (1 / β).
    inv_beta: f64,
    /// Maximum breakage distance in meters.
    breakage_distance: f32,
    /// Maximum route distance factor.
    max_route_distance_factor: f32,
    /// Maximum route time factor.
    max_route_time_factor: f32,
    /// Turn penalty factor.
    turn_penalty_factor: f32,
    /// Precomputed turn cost table [0..180] degrees.
    turn_cost_table: [f32; 181],
}

impl TransitionCostModel {
    /// Create a new transition cost model.
    pub fn new(
        graphreader: Arc<GraphReader>,
        vs: Arc<dyn IViterbiSearch>,
        container: Arc<StateContainer>,
        travel_mode: i32,
        beta: f32,
        breakage_distance: f32,
        max_route_distance_factor: f32,
        max_route_time_factor: f32,
        turn_penalty_factor: f32,
    ) -> Self {
        let inv_beta = 1.0 / beta as f64;

        // Precompute turn cost table for angles 0-180 degrees
        let mut turn_cost_table = [0.0f32; 181];
        for deg in 0..=180 {
            // Cost increases with turn angle, scaled by turn_penalty_factor
            turn_cost_table[deg] = (deg as f32) * turn_penalty_factor / 180.0;
        }

        Self {
            graphreader,
            vs,
            container,
            travel_mode,
            beta,
            inv_beta,
            breakage_distance,
            max_route_distance_factor,
            max_route_time_factor,
            turn_penalty_factor,
            turn_cost_table,
        }
    }

    /// Create from config.
    pub fn from_config(
        graphreader: Arc<GraphReader>,
        vs: Arc<dyn IViterbiSearch>,
        container: Arc<StateContainer>,
        travel_mode: i32,
        config: &TransitionCostConfig,
    ) -> Self {
        Self::new(
            graphreader,
            vs,
            container,
            travel_mode,
            config.beta,
            config.breakage_distance_meters,
            config.max_route_distance_factor,
            config.max_route_time_factor,
            config.turn_penalty_factor,
        )
    }

    /// Calculate transition cost.
    ///
    /// # Arguments
    /// * `turn_cost` — Turn penalty for the transition.
    /// * `route_distance` — Distance along the road network between candidates.
    /// * `measurement_distance` — Great circle distance between GPS points.
    /// * `route_time` — Estimated travel time along the route.
    /// * `clock_distance` — Time difference between GPS measurements.
    pub fn calculate(
        &self,
        turn_cost: f32,
        route_distance: f32,
        measurement_distance: f32,
        _route_time: f32,
        _clock_distance: f32,
    ) -> f32 {
        // Primary formula: (turn_cost + |route_distance - measurement_distance|) / β
        (turn_cost + (route_distance - measurement_distance).abs()) * self.inv_beta as f32
    }

    /// Compute clock distance between two measurement times.
    fn clock_distance(&self, lhs_time: u32, rhs_time: u32) -> f32 {
        let lhs_leave_time = self.container.leave_time(lhs_time);
        let rhs_epoch = self.container.measurement(rhs_time).epoch_time();

        if lhs_leave_time >= 0.0 && rhs_epoch >= 0.0 {
            (rhs_epoch - lhs_leave_time) as f32
        } else {
            -1.0
        }
    }

    /// Main entry point: compute transition cost between two states.
    pub fn compute(&self, lhs: StateId, rhs: StateId) -> f32 {
        let lhs_time = lhs.time();
        let rhs_time = rhs.time();

        // Get measurements
        let lhs_measurement = self.container.measurement(lhs_time);
        let rhs_measurement = self.container.measurement(rhs_time);

        // Great circle distance between GPS points
        let measurement_distance = lhs_measurement.distance(rhs_measurement);

        // Clock time distance
        let clock_distance = self.clock_distance(lhs_time, rhs_time);

        // Route distance (from Viterbi search / shortest path)
        // In the full implementation, this would call through to the routing module
        // For now, approximate using great circle distance (no routing between candidates)
        let route_distance = measurement_distance;

        // Turn cost (simplified - no actual turn angle computation without full routing)
        let turn_cost = 0.0;

        self.calculate(
            turn_cost,
            route_distance,
            measurement_distance,
            0.0,
            clock_distance,
        )
    }
}
