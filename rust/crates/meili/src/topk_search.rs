//! `valhalla/meili/topk_search.h`, `src/meili/topk_search.cc`: k best paths by cloning the
//! states of each found path and forbidding the found path itself (enlarged trellis).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::error::{Error, Result};
use crate::shared::Shared;
use crate::stateid::{K_INVALID_TIME, StateId};
use crate::viterbi_search::{EmissionCostFn, IViterbiSearch, Predecessors, TransitionCostFn};

/// `EnlargedViterbiSearch`: the clones of one removed path and the models it replaced.
struct EnlargedViterbiSearch {
    original_emission_cost_model: EmissionCostFn,
    original_transition_cost_model: TransitionCostFn,
    origin: HashMap<StateId, StateId>,
    clone: HashMap<StateId, StateId>,
    removed_origins: Shared<HashSet<StateId>>,
    clone_start_time: u32,
    clone_end_time: u32,
}

impl EnlargedViterbiSearch {
    fn get_origin(&self, stateid: StateId) -> StateId {
        self.origin.get(&stateid).copied().unwrap_or_default()
    }

    fn get_clone(&self, stateid: StateId) -> StateId {
        self.clone.get(&stateid).copied().unwrap_or_default()
    }

    fn is_removed(&self, stateid: StateId) -> bool {
        self.removed_origins.borrow().contains(&stateid)
    }

    /// `EnlargedEmissionCostModel::calculate_cost`
    fn emission_cost(&self, stateid: StateId, original_stateid: StateId) -> f32 {
        let model = &self.original_emission_cost_model;
        if original_stateid.is_valid() {
            if stateid.time() == self.clone_end_time {
                -1.0
            } else {
                model(original_stateid)
            }
        } else if stateid.time() == self.clone_start_time && self.get_clone(stateid).is_valid() {
            -1.0
        } else {
            model(stateid)
        }
    }

    /// `EnlargedTransitionCostModel::calculate_cost`
    fn transition_cost(&self, vs: &dyn Predecessors, lhs: StateId, rhs: StateId) -> f32 {
        let model = &self.original_transition_cost_model;
        let original_lhs = self.get_origin(lhs);
        let original_rhs = self.get_origin(rhs);
        if original_lhs.is_valid() {
            if original_rhs.is_valid() {
                model(vs, original_lhs, original_rhs)
            } else if self.get_clone(rhs).is_valid() {
                -1.0
            } else {
                model(vs, original_lhs, rhs)
            }
        } else if original_rhs.is_valid() {
            -1.0
        } else {
            model(vs, lhs, rhs)
        }
    }
}

fn cached<K: Copy + Eq + std::hash::Hash>(
    cache: &Mutex<HashMap<K, f32>>,
    key: K,
    calculate: impl FnOnce() -> f32,
) -> f32 {
    if let Some(&c) = cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return c;
    }
    let c = calculate();
    *cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(key)
        .or_insert(c)
}

/// `EnlargedEmissionCostModel`
fn enlarged_emission_cost_model(evs: Arc<EnlargedViterbiSearch>) -> EmissionCostFn {
    let cache: Mutex<HashMap<StateId, f32>> = Mutex::new(HashMap::new());
    Arc::new(move |stateid| {
        let original_stateid = evs.get_origin(stateid);
        if evs.is_removed(original_stateid) {
            return -1.0;
        }
        cached(&cache, stateid, || {
            evs.emission_cost(stateid, original_stateid)
        })
    })
}

/// `EnlargedTransitionCostModel`
fn enlarged_transition_cost_model(evs: Arc<EnlargedViterbiSearch>) -> TransitionCostFn {
    let cache: Mutex<HashMap<(StateId, StateId), f32>> = Mutex::new(HashMap::new());
    Arc::new(move |vs, lhs, rhs| cached(&cache, (lhs, rhs), || evs.transition_cost(vs, lhs, rhs)))
}

/// `TopKSearch`. The C++ class holds a reference to its Viterbi search; here the search is
/// passed to [`TopKSearch::remove_path`].
#[derive(Debug, Default)]
pub struct TopKSearch {
    last_claimed_stateids: HashMap<u32, u32>,
    evss: usize,
    initial_origins: Shared<HashMap<StateId, StateId>>,
    removed_origins: Shared<HashSet<StateId>>,
}

impl TopKSearch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.last_claimed_stateids.clear();
        self.evss = 0;
        self.initial_origins.borrow_mut().clear();
        self.removed_origins.borrow_mut().clear();
    }

    /// The clone -> original state map, shared with the transition cost model.
    pub fn initial_origins(&self) -> Shared<HashMap<StateId, StateId>> {
        self.initial_origins.clone()
    }

    /// `RemovePath`: clone every state of `path` into `vs` and install cost models that forbid
    /// `path` itself but allow every other path through the clones.
    ///
    /// # Errors
    /// A clone id collides with a state already in `vs`.
    pub fn remove_path(&mut self, vs: &mut dyn IViterbiSearch, path: &[StateId]) -> Result<()> {
        let mut origin = HashMap::new();
        let mut clone: HashMap<StateId, StateId> = HashMap::new();
        let mut clone_order = Vec::new();
        let mut clone_start_time = K_INVALID_TIME;
        let mut clone_end_time = K_INVALID_TIME;
        {
            let mut initial_origins = self.initial_origins.borrow_mut();
            for &orig in path {
                if !orig.is_valid() {
                    continue;
                }
                // claim a fresh id at this time, counting down from the maximum id
                let time = orig.time();
                let id = match self.last_claimed_stateids.get_mut(&time) {
                    Some(id) => {
                        *id = id.wrapping_sub(1);
                        *id
                    }
                    None => {
                        self.last_claimed_stateids.insert(time, u32::MAX);
                        u32::MAX
                    }
                };
                let cloned = StateId::new(time, id);
                if clone.insert(orig, cloned).is_none() {
                    clone_order.push(orig);
                }
                if !cloned.is_valid() {
                    return Err(Error::Logic("generate invalid stateid?".into()));
                }
                origin.insert(cloned, orig);
                let initial = initial_origins.get(&orig).copied().unwrap_or(orig);
                initial_origins.insert(cloned, initial);

                if clone_start_time == K_INVALID_TIME || time < clone_start_time {
                    clone_start_time = time;
                }
                if clone_end_time == K_INVALID_TIME || clone_end_time < time {
                    clone_end_time = time;
                }
            }
        }

        let evs = Arc::new(EnlargedViterbiSearch {
            original_emission_cost_model: vs.emission_cost_model(),
            original_transition_cost_model: vs.transition_cost_model(),
            origin,
            clone,
            removed_origins: self.removed_origins.clone(),
            clone_start_time,
            clone_end_time,
        });
        vs.set_emission_cost_model(enlarged_emission_cost_model(Arc::clone(&evs)));
        vs.set_transition_cost_model(enlarged_transition_cost_model(Arc::clone(&evs)));
        self.evss += 1;

        for orig in clone_order {
            if !vs.add_state_id(evs.clone[&orig]) {
                return Err(Error::Runtime(
                    "generated clone state IDs must be unique".into(),
                ));
            }
        }
        Ok(())
    }

    /// `GetOrigin`: the original state of a clone, `not_found` otherwise.
    pub fn get_origin(&self, stateid: StateId, not_found: StateId) -> StateId {
        self.initial_origins
            .borrow()
            .get(&stateid)
            .copied()
            .unwrap_or(not_found)
    }

    /// `RemoveStateId`: forbid a state in every enlarged search.
    pub fn remove_state_id(&mut self, stateid: StateId) {
        self.removed_origins.borrow_mut().insert(stateid);
    }

    pub fn is_removed(&self, stateid: StateId) -> bool {
        self.removed_origins.borrow().contains(&stateid)
    }

    /// The number of removed paths (`evss_.size()`).
    pub fn removed_paths(&self) -> usize {
        self.evss
    }
}
