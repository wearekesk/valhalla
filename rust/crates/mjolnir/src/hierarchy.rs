// HierarchyBuilder — creates shortcut edges for faster routing
// from valhalla/mjolnir/hierarchybuilder.h

/// Stub — the full implementation builds the road hierarchy by:
/// 1. Classifying edges into levels (0=highways, 1=arterials, 2=local)
/// 2. Contracting graph nodes to create shortcut edges
/// 3. Marking shortcuts in DirectedEdge structures
///
/// Shortcuts allow BidirectionalAStar to skip thousands of local
/// edges, reducing edges-per-route from ~3M to ~500k for long routes.
pub struct HierarchyBuilder;

impl HierarchyBuilder {
    /// Build hierarchy — stub.
    pub fn build(&self) {
        // Full implementation reads filtered graph, assigns hierarchy
        // levels, and writes shortcut edges to intermediate files.
    }
}
