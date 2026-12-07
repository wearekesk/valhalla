// ShortcutBuilder — creates shortcut edges for the hierarchy
// from valhalla/mjolnir/shortcutbuilder.h

/// Stub — the full implementation creates shortcut edges by contracting
/// non-intersection nodes. Each shortcut is a DirectedEdge with
/// is_shortcut() = true, pointing to the original base edges via
/// superseded() flags.
///
/// Shortcuts are critical for performance: without them, a 1000km
/// route touches ~3M edges with UnidirectionalAStar. With shortcuts,
/// BidirectionalAStar touches only ~800k edges.
pub struct ShortcutBuilder;

impl ShortcutBuilder {
    /// Build shortcuts — stub.
    pub fn build(&self) {
        // Full implementation:
        // 1. Identify contractible nodes (non-intersection, non-corner)
        // 2. For each contractible node, create shortcut edges
        //    from pred_edge → edge (bypassing the contracted node)
        // 3. Mark original edges as superseded()
        // 4. Assign hierarchy level (0 or 1) based on edge class
    }
}
