// A* heuristic calculation for pathfinding.
//
// Ported from `valhalla/thor/astarheuristic.h`.
// Wraps a distance approximator and cost factor to produce
// underestimating heuristic values for A* search.

use midgard::{DistanceApproximator, PointLL};

/// Class to calculate A* cost heuristics based on distances of nodes from
/// a destination within the shortest path computation.
///
/// The cost factor must be chosen so that the heuristic UNDERESTIMATES
/// the true cost — this is critical for A* optimality guarantees.
pub struct AStarHeuristic {
    /// Distance approximator — uses Haversine with early termination.
    /// Lazily initialized via `init()`.
    distapprox: Option<DistanceApproximator<f64>>,
    /// Cost factor — multiplies distance to get cost estimate.
    /// Must be <= minimum cost-per-meter to guarantee underestimation.
    costfactor: f32,
}

impl AStarHeuristic {
    /// Default constructor — approximator is uninitialized until `init()` is called.
    pub fn new() -> Self {
        Self {
            distapprox: None,
            costfactor: 1.0,
        }
    }

    /// Initialize with a destination point and costing factor.
    ///
    /// # Arguments
    /// * `ll` — Destination latitude/longitude in degrees.
    /// * `factor` — Costing factor to multiply distance by. This must be
    ///   tied to the costing model to produce an underestimation of the
    ///   true cost to the destination.
    pub fn init(&mut self, ll: PointLL, factor: f32) {
        self.distapprox = Some(DistanceApproximator::new(&ll));
        self.costfactor = factor;
    }

    /// Get the A* heuristic cost given a current location.
    ///
    /// # Arguments
    /// * `ll` — Current latitude/longitude in degrees.
    ///
    /// # Returns
    /// Estimated cost to destination (MUST underestimate true cost).
    /// Returns 0.0 if not initialized.
    pub fn get(&self, ll: &PointLL) -> f32 {
        match &self.distapprox {
            Some(distapprox) => {
                let dist = distapprox.distance_squared(ll);
                (dist.sqrt() * self.costfactor as f64) as f32
            }
            None => 0.0,
        }
    }

    /// Get the A* heuristic and distance given a current location.
    ///
    /// # Arguments
    /// * `ll` — Current latitude/longitude in degrees.
    /// * `dist` — Output parameter for distance in meters.
    ///
    /// # Returns
    /// Estimated cost to destination. Returns (0.0, 0.0) if not initialized.
    pub fn get_with_distance(&self, ll: &PointLL) -> (f32, f32) {
        match &self.distapprox {
            Some(distapprox) => {
                let dist = distapprox.distance_squared(ll).sqrt() as f32;
                (dist * self.costfactor, dist)
            }
            None => (0.0, 0.0),
        }
    }

    /// Get just the distance to destination.
    pub fn distance(&self, ll: &PointLL) -> f32 {
        match &self.distapprox {
            Some(distapprox) => distapprox.distance_squared(ll).sqrt() as f32,
            None => 0.0,
        }
    }
}
