// Multimodal A* — transit-aware pathfinding combining walking,
// cycling, and public transit.
//
// Ported from `valhalla/thor/multimodal_astar.h` and
// `multimodal_transit.h`.
//
// Handles complex routing scenarios where the traveler switches between
// different modes (e.g., walk -> bus -> walk).

use std::vec::Vec;

use baldr::GraphId;
use proto::Options;
use sif::TravelMode;

/// Multimodal routing state for a single leg of the journey.
#[derive(Clone, Debug, Default)]
pub struct MultimodalLeg {
    /// Travel mode for this leg.
    pub mode: TravelMode,
    /// Start edge of this leg.
    pub start_edge: GraphId,
    /// End edge of this leg.
    pub end_edge: GraphId,
    /// Cost of this leg.
    pub cost: f32,
    /// Time in seconds.
    pub duration: f32,
}

/// Multimodal A* algorithm stub — finds routes combining multiple travel modes.
///
/// The typical pattern is:
/// 1. Walk/cycle from origin to a transit stop
/// 2. Take transit to another stop
/// 3. Walk/cycle from destination stop to final destination
///
/// This is the most complex algorithm in the thor crate due to the
/// need to handle schedules, transfers, and mode switching.
pub struct MultimodalAlgorithm {
    /// Maximum walking distance to a transit stop (meters).
    max_walking_distance: u32,
    /// Maximum number of transfers allowed.
    max_transfers: u32,
    /// Origin and destination time constraints.
    depart_at: Option<u64>,
    arrive_by: Option<u64>,
    /// Pedestrian costing (for walk access/egress).
    pedestrian_costing: Option<Box<dyn sif::CostModel>>,
    /// Transit costing.
    transit_costing: Option<Box<dyn sif::CostModel>>,
}

impl MultimodalAlgorithm {
    /// Create a new multimodal algorithm with default settings.
    pub fn new() -> Self {
        Self {
            max_walking_distance: 800, // 800m default walk distance
            max_transfers: 4,
            depart_at: None,
            arrive_by: None,
            pedestrian_costing: None,
            transit_costing: None,
        }
    }

    /// Create with custom walking distance limit.
    pub fn with_max_walking_distance(mut self, distance: u32) -> Self {
        self.max_walking_distance = distance;
        self
    }

    /// Set departure time constraint.
    pub fn with_depart_at(mut self, depart_at: u64) -> Self {
        self.depart_at = Some(depart_at);
        self
    }

    /// Set arrival time constraint.
    pub fn with_arrive_by(mut self, arrive_by: u64) -> Self {
        self.arrive_by = Some(arrive_by);
        self
    }

    /// Set pedestrian costing model.
    pub fn with_pedestrian_costing(mut self, costing: Box<dyn sif::CostModel>) -> Self {
        self.pedestrian_costing = Some(costing);
        self
    }

    /// Set transit costing model.
    pub fn with_transit_costing(mut self, costing: Box<dyn sif::CostModel>) -> Self {
        self.transit_costing = Some(costing);
        self
    }

    /// Compute a multimodal route.
    ///
    /// # Arguments
    /// * `origin` — Origin location.
    /// * `dest` — Destination location.
    /// * `options` — Multimodal options.
    pub fn compute(
        &mut self,
        _origin: &proto::Location,
        _dest: &proto::Location,
        _options: &Options,
    ) -> Vec<MultimodalLeg> {
        // Stub: would search for transit connections, compute walk
        /// access/egress paths, and assemble legs.
        Vec::new()
    }

    /// Clear internal state.
    pub fn clear(&mut self) {
        self.depart_at = None;
        self.arrive_by = None;
    }
}
