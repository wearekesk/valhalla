// GraphFilter — remove edges/nodes based on vehicle type filters
// from valhalla/mjolnir/graphfilter.h

use crate::util::BuildStage;

/// Stub — the full implementation filters the graph based on which
/// vehicle types to include (e.g., exclude pedestrian edges when
/// building auto tiles). Uses bitflags for vehicle type masks.
pub struct GraphFilter;

impl GraphFilter {
    /// Filter the graph — stub.
    pub fn filter(&self, _start_stage: BuildStage, _end_stage: BuildStage) {
        // Full implementation:
        // 1. Read edges/nodes from intermediate bins
        // 2. Mark edges/nodes based on access type
        // 3. Remove marked elements
        // 4. Aggregate remaining nodes (merge 2-way nodes)
    }
}
