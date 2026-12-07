// Valhalla meili — Top-K search for alternative map matching paths.
//
// Ported from `valhalla/meili/topk_search.h`.
//
use crate::stateid::StateId;
use crate::viterbi_search::IViterbiSearch;

/// Top-K search for alternative map matching paths.
///
/// After finding the best match, TopKSearch can remove redundant paths and search for
/// alternative matches (k-best paths). This is used when the user requests multiple
/// possible matchings.
#[derive(Debug)]
pub struct TopKSearch {
    /// Reference to the Viterbi search.
    vs: Option<std::sync::Arc<dyn IViterbiSearch>>,
    /// Last claimed state IDs per time index.
    last_claimed_stateids: std::collections::HashMap<u32, u32>,
    /// Removed origins (state IDs that should be excluded from future searches).
    removed_origins: std::collections::HashSet<StateId>,
}

impl TopKSearch {
    /// Create a new TopKSearch.
    pub fn new(vs: std::sync::Arc<dyn IViterbiSearch>) -> Self {
        Self {
            vs: Some(vs),
            last_claimed_stateids: std::collections::HashMap::new(),
            removed_origins: std::collections::HashSet::new(),
        }
    }

    /// Clear all state.
    pub fn clear(&mut self) {
        self.last_claimed_stateids.clear();
        self.removed_origins.clear();
    }

    /// Remove a path from the search.
    pub fn remove_path(&mut self, _path: &[StateId]) {
        // Mark each state in the path as removed
        for stateid in path {
            self.removed_origins.insert(*stateid);
        }
    }

    /// Get the origin state ID for a given state.
    pub fn get_origin(&self, stateid: StateId, default: StateId) -> StateId {
        // In the full implementation, this would track clone/origin mappings.
        // For now, return the state ID itself.
        if self.removed_origins.contains(&stateid) {
            default
        } else {
            stateid
        }
    }

    /// Remove a state ID from future searches.
    pub fn remove_state_id(&mut self, stateid: StateId) {
        self.removed_origins.insert(stateid);
    }

    /// Check if a state ID has been removed.
    pub fn is_removed(&self, stateid: StateId) -> bool {
        self.removed_origins.contains(&stateid)
    }
}
