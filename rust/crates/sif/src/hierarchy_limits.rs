//! Port of `valhalla/sif/hierarchylimits.h`. The limits themselves are the
//! `valhalla::HierarchyLimits` protobuf message.

use proto::HierarchyLimits;

pub const K_UNLIMITED_TRANSITIONS: u32 = u32::MAX;
pub const K_MAX_DISTANCE: f32 = f32::MAX;
pub const K_DEFAULT_MAX_UP_TRANSITIONS: [u32; 8] = [0, 400, 100, 0, 0, 0, 0, 0];
pub const K_DEFAULT_EXPANSION_WITHIN_DIST: [f32; 8] =
    [K_MAX_DISTANCE, 100_000.0, 5000.0, 0.0, 0.0, 0.0, 0.0, 0.0];
pub const K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR: [f32; 8] =
    [K_MAX_DISTANCE, 20000.0, 5000.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// `StopExpanding(limits, dist)`: too many upward transitions and farther than the
/// expansion radius.
#[inline]
#[must_use]
pub fn stop_expanding_at(hierarchy_limits: &HierarchyLimits, dist: f32) -> bool {
    hierarchy_limits.up_transition_count > hierarchy_limits.max_up_transitions
        && dist > hierarchy_limits.expand_within_dist
}

/// `StopExpanding(limits)`: the bidirectional variant without a distance check.
#[inline]
#[must_use]
pub fn stop_expanding(hierarchy_limits: &HierarchyLimits) -> bool {
    hierarchy_limits.up_transition_count > hierarchy_limits.max_up_transitions
}

/// `RelaxHierarchyLimits`: scale limits that are not unlimited. The transition count is
/// multiplied as a float and truncated, as in C++.
pub fn relax_hierarchy_limits(
    hierarchy_limits: &mut HierarchyLimits,
    factor: f32,
    expansion_within_factor: f32,
) {
    if hierarchy_limits.max_up_transitions != K_UNLIMITED_TRANSITIONS {
        hierarchy_limits.max_up_transitions =
            (hierarchy_limits.max_up_transitions as f32 * factor) as u32;
        hierarchy_limits.expand_within_dist *= expansion_within_factor;
    }
}
