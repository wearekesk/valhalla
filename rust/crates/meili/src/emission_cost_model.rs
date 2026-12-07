// Valhalla meili — Emission cost model for HMM map matching.
//
// Ported from `valhalla/meili/emission_cost_model.h`.
//
// Computes the emission cost (negative log probability) of a GPS measurement given a candidate
// edge. Uses a Gaussian model where the cost is proportional to the squared distance between
// the GPS point and the edge, scaled by the GPS accuracy (sigma_z).

use midgard::PointLL;
use std::sync::Arc;
use tracing::trace;

use crate::config::EmissionCostConfig;
use crate::state::StateContainer;
use crate::stateid::StateId;

/// Emission cost model for HMM map matching.
///
/// The emission cost represents how likely a GPS measurement is to have come from a particular
/// candidate edge. It uses a Gaussian model:
///
/// cost = d² / (2 * σ²)
///
/// where d is the squared distance from GPS to edge, and σ is the GPS accuracy.
#[derive(Debug)]
pub struct EmissionCostModel {
    /// Reference to the state container.
    container: Arc<StateContainer>,
    /// GPS accuracy standard deviation (sigma_z).
    sigma_z: f32,
    /// Precomputed 1 / (2 * σ²) for efficiency.
    inv_double_sq_sigma_z: f64,
}

impl EmissionCostModel {
    /// Create a new emission cost model.
    pub fn new(container: Arc<StateContainer>, sigma_z: f32) -> Self {
        if sigma_z <= 0.0 {
            panic!("Expect sigma_z to be positive");
        }
        let inv_double_sq_sigma_z = 1.0 / (sigma_z as f64 * sigma_z as f64 * 2.0);
        trace!(sigma_z, "Created EmissionCostModel");
        Self {
            container,
            sigma_z,
            inv_double_sq_sigma_z,
        }
    }

    /// Create from config.
    pub fn from_config(container: Arc<StateContainer>, config: &EmissionCostConfig) -> Self {
        Self::new(container, config.sigma_z)
    }

    /// Calculate emission cost from a squared distance.
    ///
    /// Given the *squared* great circle distance between a measurement and its candidate edge,
    /// returns the emission cost.
    #[inline]
    pub fn calculate(&self, sq_distance: f64) -> f64 {
        sq_distance * self.inv_double_sq_sigma_z
    }

    /// Calculate emission cost for a given state.
    ///
    /// Extracts the distance from the candidate's correlation data and computes the cost.
    pub fn calculate_for_state(&self, stateid: StateId) -> f64 {
        let state = self.container.state(stateid);
        let candidate = state.candidate();
        // Get distance from the first edge in the candidate's correlation
        if let Some(edge) = candidate.edges.first() {
            self.calculate(edge.distance as f64)
        } else {
            // No edges in correlation — return 0 (default cost)
            0.0
        }
    }
}
