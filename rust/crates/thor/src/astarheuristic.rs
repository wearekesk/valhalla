//! Port of `valhalla/thor/astarheuristic.h`.

use midgard::{DistanceApproximator, PointLL};

/// A* cost heuristic from the distance of a node to the destination.
#[derive(Debug, Clone, Copy)]
pub struct AStarHeuristic {
    distapprox: DistanceApproximator<f64>,
    costfactor: f32,
}

impl Default for AStarHeuristic {
    fn default() -> Self {
        Self {
            distapprox: DistanceApproximator::new(&PointLL::default()),
            costfactor: 1.0,
        }
    }
}

impl AStarHeuristic {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `Init`: the destination and the factor that keeps the estimate an underestimate.
    pub fn init(&mut self, ll: &PointLL, factor: f32) {
        self.distapprox.set_test_point(ll);
        self.costfactor = factor;
    }

    /// `GetDistance`: distance (meters) to the destination.
    #[inline]
    #[must_use]
    pub fn get_distance(&self, ll: &PointLL) -> f32 {
        (self.distapprox.distance_squared(ll) as f32).sqrt()
    }

    /// `Get(distance)`.
    #[inline]
    #[must_use]
    pub fn get_from_distance(&self, distance: f32) -> f32 {
        distance * self.costfactor
    }

    /// `Get(ll)`.
    #[inline]
    #[must_use]
    pub fn get(&self, ll: &PointLL) -> f32 {
        (self.distapprox.distance_squared(ll) as f32).sqrt() * self.costfactor
    }

    /// `Get(ll, dist)`: the estimate, with the distance returned through `dist`.
    #[inline]
    pub fn get_with_distance(&self, ll: &PointLL, dist: &mut f32) -> f32 {
        *dist = (self.distapprox.distance_squared(ll) as f32).sqrt();
        *dist * self.costfactor
    }
}
