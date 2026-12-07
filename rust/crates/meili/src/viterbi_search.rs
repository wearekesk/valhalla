//! `valhalla/meili/viterbi_search.h`, `src/meili/viterbi_search.cc`: the naive (column by
//! column) and the lazy (Dijkstra over the trellis) Viterbi searches.
//!
//! Cost models are shared closures like the C++ `std::function`s. The transition model also
//! receives the running search as [`Predecessors`] (C++ models keep a reference to the search
//! and call `Predecessor` while it is searching).
//!
//! Broken search invariants (C++ `std::logic_error`, e.g. negative costs violating the
//! principle of optimality) panic.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::priority_queue::{QueueLabel, SPQueue};
use crate::stateid::{K_INVALID_TIME, StateId};

/// `Predecessor(stateid)` of the search a transition cost is computed for.
pub trait Predecessors {
    fn predecessor(&self, stateid: StateId) -> StateId;
}

/// `IEmissionCostModel`
pub type EmissionCostFn = Arc<dyn Fn(StateId) -> f32 + Send + Sync>;
/// `ITransitionCostModel`, given the running search's predecessors.
pub type TransitionCostFn = Arc<dyn Fn(&dyn Predecessors, StateId, StateId) -> f32 + Send + Sync>;

/// `DefaultEmissionCostModel`: 0.
pub fn default_emission_cost_model() -> EmissionCostFn {
    Arc::new(|_| 0.0)
}

/// `DefaultTransitionCostModel`: 1.
pub fn default_transition_cost_model() -> TransitionCostFn {
    Arc::new(|_, _, _| 1.0)
}

/// `StateLabel`: compared by accumulated cost only.
#[derive(Debug, Clone, Copy)]
pub struct StateLabel {
    stateid: StateId,
    predecessor: StateId,
    costsofar: f64,
}

impl StateLabel {
    /// # Panics
    /// An invalid `stateid` (C++ `std::invalid_argument`).
    pub fn new(costsofar: f64, stateid: StateId, predecessor: StateId) -> Self {
        assert!(stateid.is_valid(), "expect valid stateid");
        Self {
            stateid,
            predecessor,
            costsofar,
        }
    }

    pub fn costsofar(&self) -> f64 {
        self.costsofar
    }

    pub fn stateid(&self) -> StateId {
        self.stateid
    }

    pub fn predecessor(&self) -> StateId {
        self.predecessor
    }
}

impl PartialEq for StateLabel {
    fn eq(&self, other: &Self) -> bool {
        self.costsofar == other.costsofar
    }
}

impl PartialOrd for StateLabel {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.costsofar.partial_cmp(&other.costsofar)
    }
}

impl QueueLabel for StateLabel {
    type Id = StateId;
    fn id(&self) -> StateId {
        self.stateid
    }
}

/// `CostSofar`
#[inline]
fn cost_sofar(prev_costsofar: f64, transition_cost: f32, emission_cost: f32) -> f64 {
    prev_costsofar + f64::from(transition_cost) + f64::from(emission_cost)
}

/// The members of the C++ `IViterbiSearch` base.
pub struct ViterbiBase {
    pub(crate) states_by_time: Vec<Vec<StateId>>,
    pub(crate) winner_by_time: Vec<StateId>,
    added_states: HashSet<StateId>,
    emission_cost_model: EmissionCostFn,
    transition_cost_model: TransitionCostFn,
}

impl std::fmt::Debug for ViterbiBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViterbiBase")
            .field("states_by_time", &self.states_by_time)
            .field("winner_by_time", &self.winner_by_time)
            .finish_non_exhaustive()
    }
}

impl ViterbiBase {
    fn new(emission: EmissionCostFn, transition: TransitionCostFn) -> Self {
        Self {
            states_by_time: Vec::new(),
            winner_by_time: Vec::new(),
            added_states: HashSet::new(),
            emission_cost_model: emission,
            transition_cost_model: transition,
        }
    }

    fn add_state_id(&mut self, stateid: StateId) -> bool {
        self.added_states.insert(stateid)
    }

    fn remove_state_id(&mut self, stateid: StateId) -> bool {
        self.added_states.remove(&stateid)
    }

    /// Appends to its column; the column vector grows as needed.
    fn push_to_column(columns: &mut Vec<Vec<StateId>>, stateid: StateId) {
        let t = stateid.time() as usize;
        if columns.len() <= t {
            columns.resize_with(t + 1, Vec::new);
        }
        columns[t].push(stateid);
    }

    fn erase_from_column(&mut self, stateid: StateId) {
        let column = &mut self.states_by_time[stateid.time() as usize];
        let pos = column
            .iter()
            .position(|s| *s == stateid)
            .expect("the state must exist in the column");
        column.remove(pos);
    }
}

/// `IViterbiSearch`
pub trait IViterbiSearch: Predecessors {
    fn base(&self) -> &ViterbiBase;
    fn base_mut(&mut self) -> &mut ViterbiBase;

    /// `Clear`: states and search.
    fn clear(&mut self);
    /// `ClearSearch`: the search only.
    fn clear_search(&mut self);
    /// `AddStateId`: false if already added.
    fn add_state_id(&mut self, stateid: StateId) -> bool;
    /// `RemoveStateId`: false if not added.
    fn remove_state_id(&mut self, stateid: StateId) -> bool;
    /// `SearchWinner`: the best state at `time`, searching as far as needed.
    fn search_winner(&mut self, time: u32) -> StateId;
    /// `AccumulatedCost`
    fn accumulated_cost(&self, stateid: StateId) -> f64;

    /// `HasStateId`
    fn has_state_id(&self, stateid: StateId) -> bool {
        self.base().added_states.contains(&stateid)
    }

    fn emission_cost_model(&self) -> EmissionCostFn {
        Arc::clone(&self.base().emission_cost_model)
    }

    fn set_emission_cost_model(&mut self, model: EmissionCostFn) {
        self.base_mut().emission_cost_model = model;
    }

    fn transition_cost_model(&self) -> TransitionCostFn {
        Arc::clone(&self.base().transition_cost_model)
    }

    fn set_transition_cost_model(&mut self, model: TransitionCostFn) {
        self.base_mut().transition_cost_model = model;
    }

    /// `SearchPathVS`: the winner at `time` and its predecessors, latest first.
    fn search_path_vs(&mut self, time: u32, allow_breaks: bool) -> StateIdIterator<'_>
    where
        Self: Sized,
    {
        search_path_vs(self, time, allow_breaks)
    }
}

/// `IViterbiSearch::SearchPathVS` over a trait object.
pub fn search_path_vs(
    vs: &mut dyn IViterbiSearch,
    time: u32,
    allow_breaks: bool,
) -> StateIdIterator<'_> {
    let winner = vs.search_winner(time);
    StateIdIterator::new(vs, time, winner, allow_breaks)
}

/// `StateIdIterator`: yields state ids backwards in time until `PathEnd()`.
pub struct StateIdIterator<'a> {
    vs: &'a mut dyn IViterbiSearch,
    time: u32,
    stateid: StateId,
    allow_breaks: bool,
}

impl<'a> StateIdIterator<'a> {
    pub fn new(
        vs: &'a mut dyn IViterbiSearch,
        time: u32,
        stateid: StateId,
        allow_breaks: bool,
    ) -> Self {
        Self::validate(time, stateid);
        Self {
            vs,
            time,
            stateid,
            allow_breaks,
        }
    }

    fn validate(time: u32, stateid: StateId) {
        if !stateid.is_valid() {
            return;
        }
        assert!(time != K_INVALID_TIME, "expect invalid stateid");
        assert!(stateid.time() == time, "time is not matched");
    }

    fn at_end(&self) -> bool {
        self.time == K_INVALID_TIME && self.stateid == StateId::default()
    }

    fn step(&mut self) {
        Self::validate(self.time, self.stateid);
        let mut stop = self.time == 0;
        if !stop && self.stateid.is_valid() {
            self.stateid = self.vs.predecessor(self.stateid);
            stop = !self.stateid.is_valid() && !self.allow_breaks;
        }
        if stop {
            self.time = K_INVALID_TIME;
            self.stateid = StateId::default();
            return;
        }
        self.time -= 1;
        if !self.stateid.is_valid() {
            self.stateid = self.vs.search_winner(self.time);
        }
    }
}

impl Iterator for StateIdIterator<'_> {
    type Item = StateId;

    fn next(&mut self) -> Option<StateId> {
        if self.at_end() {
            return None;
        }
        let current = self.stateid;
        self.step();
        Some(current)
    }
}

struct HistoryPredecessors<'a, const MAXIMIZE: bool> {
    history: &'a [Vec<StateLabel>],
}

impl<const MAXIMIZE: bool> Predecessors for HistoryPredecessors<'_, MAXIMIZE> {
    fn predecessor(&self, stateid: StateId) -> StateId {
        if !stateid.is_valid() {
            return StateId::default();
        }
        get_label(self.history, stateid).predecessor()
    }
}

fn get_label(history: &[Vec<StateLabel>], stateid: StateId) -> &StateLabel {
    history
        .get(stateid.time() as usize)
        .and_then(|labels| labels.iter().find(|l| l.stateid() == stateid))
        .expect("impossible that label not found; if it happened, check SearchWinner")
}

/// `NaiveViterbiSearch<Maximize>`: computes every column completely.
#[derive(Debug)]
pub struct NaiveViterbiSearch<const MAXIMIZE: bool> {
    base: ViterbiBase,
    history: Vec<Vec<StateLabel>>,
}

impl<const MAXIMIZE: bool> Default for NaiveViterbiSearch<MAXIMIZE> {
    fn default() -> Self {
        Self::new(
            default_emission_cost_model(),
            default_transition_cost_model(),
        )
    }
}

impl<const MAXIMIZE: bool> NaiveViterbiSearch<MAXIMIZE> {
    /// `kInvalidCost`
    pub const K_INVALID_COST: f64 = if MAXIMIZE {
        f64::NEG_INFINITY
    } else {
        f64::INFINITY
    };

    pub fn new(emission: EmissionCostFn, transition: TransitionCostFn) -> Self {
        Self {
            base: ViterbiBase::new(emission, transition),
            history: Vec::new(),
        }
    }

    fn update_labels(&self, labels: &mut [StateLabel]) {
        let Some(prev_labels) = self.history.last() else {
            return;
        };
        let ctx = HistoryPredecessors::<MAXIMIZE> {
            history: &self.history,
        };
        let emission_model = &self.base.emission_cost_model;
        let transition_model = &self.base.transition_cost_model;
        for prev_label in prev_labels {
            let prev_stateid = prev_label.stateid();
            let prev_costsofar = prev_label.costsofar();
            if prev_costsofar == Self::K_INVALID_COST {
                continue;
            }
            for label in labels.iter_mut() {
                let stateid = label.stateid();
                let emission_cost = emission_model(stateid);
                if f64::from(emission_cost) == Self::K_INVALID_COST {
                    continue;
                }
                let transition_cost = transition_model(&ctx, prev_stateid, stateid);
                if f64::from(transition_cost) == Self::K_INVALID_COST {
                    continue;
                }
                let costsofar = cost_sofar(prev_costsofar, transition_cost, emission_cost);
                if costsofar == Self::K_INVALID_COST {
                    continue;
                }
                let candidate = StateLabel::new(costsofar, stateid, prev_stateid);
                // std::max(candidate, label) / std::min(candidate, label): ties keep the candidate
                let keep_old = if MAXIMIZE {
                    candidate.costsofar() < label.costsofar()
                } else {
                    label.costsofar() < candidate.costsofar()
                };
                if !keep_old {
                    *label = candidate;
                }
            }
        }
    }

    fn init_labels(&self, column: &[StateId], use_emission_cost: bool) -> Vec<StateLabel> {
        column
            .iter()
            .map(|&stateid| {
                let cost = if use_emission_cost {
                    f64::from((self.base.emission_cost_model)(stateid))
                } else {
                    Self::K_INVALID_COST
                };
                StateLabel::new(cost, stateid, StateId::default())
            })
            .collect()
    }

    fn find_winner(labels: &[StateLabel]) -> StateId {
        let mut best: Option<&StateLabel> = None;
        for label in labels {
            best = match best {
                None => Some(label),
                Some(b) => {
                    let better = if MAXIMIZE {
                        b.costsofar() < label.costsofar()
                    } else {
                        label.costsofar() < b.costsofar()
                    };
                    if better { Some(label) } else { Some(b) }
                }
            };
        }
        match best {
            Some(l) if l.costsofar() != Self::K_INVALID_COST => l.stateid(),
            _ => StateId::default(),
        }
    }
}

impl<const MAXIMIZE: bool> Predecessors for NaiveViterbiSearch<MAXIMIZE> {
    fn predecessor(&self, stateid: StateId) -> StateId {
        HistoryPredecessors::<MAXIMIZE> {
            history: &self.history,
        }
        .predecessor(stateid)
    }
}

impl<const MAXIMIZE: bool> IViterbiSearch for NaiveViterbiSearch<MAXIMIZE> {
    fn base(&self) -> &ViterbiBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ViterbiBase {
        &mut self.base
    }

    fn clear(&mut self) {
        self.base.added_states.clear();
        self.base.states_by_time.clear();
        self.clear_search();
    }

    fn clear_search(&mut self) {
        self.history.clear();
        self.base.winner_by_time.clear();
    }

    fn add_state_id(&mut self, stateid: StateId) -> bool {
        if !self.base.add_state_id(stateid) {
            return false;
        }
        ViterbiBase::push_to_column(&mut self.base.states_by_time, stateid);
        true
    }

    fn remove_state_id(&mut self, stateid: StateId) -> bool {
        if !self.base.remove_state_id(stateid) {
            return false;
        }
        self.base.erase_from_column(stateid);
        true
    }

    fn search_winner(&mut self, target: u32) -> StateId {
        if self.base.states_by_time.len() <= target as usize {
            return StateId::default();
        }
        if (target as usize) < self.base.winner_by_time.len() {
            return self.base.winner_by_time[target as usize];
        }
        for time in self.base.winner_by_time.len()..=target as usize {
            let column = self.base.states_by_time[time].clone();
            let mut labels;
            if time == 0 {
                labels = self.init_labels(&column, true);
            } else {
                labels = self.init_labels(&column, false);
                self.update_labels(&mut labels);
            }
            let mut winner = Self::find_winner(&labels);
            if !winner.is_valid() && 0 < time {
                labels = self.init_labels(&column, true);
                winner = Self::find_winner(&labels);
            }
            self.base.winner_by_time.push(winner);
            self.history.push(labels);
        }
        self.base.winner_by_time[target as usize]
    }

    fn accumulated_cost(&self, stateid: StateId) -> f64 {
        if stateid.is_valid() {
            get_label(&self.history, stateid).costsofar()
        } else {
            Self::K_INVALID_COST
        }
    }
}

struct ScannedPredecessors<'a> {
    scanned: &'a HashMap<StateId, StateLabel>,
}

impl Predecessors for ScannedPredecessors<'_> {
    fn predecessor(&self, stateid: StateId) -> StateId {
        self.scanned
            .get(&stateid)
            .map_or_else(StateId::default, StateLabel::predecessor)
    }
}

/// `ViterbiSearch`: expands the trellis lazily from the last winner, Dijkstra style.
pub struct ViterbiSearch {
    base: ViterbiBase,
    unreached_states_by_time: Vec<Vec<StateId>>,
    scanned_labels: HashMap<StateId, StateLabel>,
    queue: SPQueue<StateLabel>,
    earliest_time: u32,
}

impl std::fmt::Debug for ViterbiSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViterbiSearch")
            .field("base", &self.base)
            .field("earliest_time", &self.earliest_time)
            .finish_non_exhaustive()
    }
}

impl Default for ViterbiSearch {
    fn default() -> Self {
        Self::new(
            default_emission_cost_model(),
            default_transition_cost_model(),
        )
    }
}

impl ViterbiSearch {
    pub fn new(emission: EmissionCostFn, transition: TransitionCostFn) -> Self {
        Self {
            base: ViterbiBase::new(emission, transition),
            unreached_states_by_time: Vec::new(),
            scanned_labels: HashMap::new(),
            queue: SPQueue::new(),
            earliest_time: 0,
        }
    }

    /// `IsInvalidCost`
    fn is_invalid_cost(cost: f64) -> bool {
        cost < 0.0
    }

    fn init_queue(&mut self, time: usize) {
        self.queue.clear();
        let emission_model = Arc::clone(&self.base.emission_cost_model);
        for &stateid in &self.unreached_states_by_time[time] {
            let emission_cost = emission_model(stateid);
            if Self::is_invalid_cost(f64::from(emission_cost)) {
                continue;
            }
            self.queue.push(StateLabel::new(
                f64::from(emission_cost),
                stateid,
                StateId::default(),
            ));
        }
    }

    fn add_successors_to_queue(&mut self, stateid: StateId) {
        assert!(
            (stateid.time() as usize + 1) < self.unreached_states_by_time.len(),
            "the state at time {} is impossible to have successors",
            stateid.time()
        );
        let costsofar = self
            .scanned_labels
            .get(&stateid)
            .expect("the state must be scanned")
            .costsofar();
        assert!(
            !Self::is_invalid_cost(costsofar),
            "impossible to get invalid cost from scanned labels"
        );

        let emission_model = Arc::clone(&self.base.emission_cost_model);
        let transition_model = Arc::clone(&self.base.transition_cost_model);
        let ctx = ScannedPredecessors {
            scanned: &self.scanned_labels,
        };
        for &next_stateid in &self.unreached_states_by_time[stateid.time() as usize + 1] {
            let emission_cost = emission_model(next_stateid);
            if Self::is_invalid_cost(f64::from(emission_cost)) {
                continue;
            }
            let transition_cost = transition_model(&ctx, stateid, next_stateid);
            if Self::is_invalid_cost(f64::from(transition_cost)) {
                continue;
            }
            let next_costsofar = cost_sofar(costsofar, transition_cost, emission_cost);
            if Self::is_invalid_cost(next_costsofar) {
                continue;
            }
            self.queue
                .push(StateLabel::new(next_costsofar, next_stateid, stateid));
        }
    }

    fn iterative_search(&mut self, target: u32, request_new_start: bool) -> u32 {
        assert!(
            (target as usize) < self.unreached_states_by_time.len(),
            "{}",
            if self.unreached_states_by_time.is_empty() {
                "empty states: add some states at least before searching".to_string()
            } else {
                format!(
                    "the target time is beyond the maximum allowed time {}",
                    self.unreached_states_by_time.len() - 1
                )
            }
        );

        if (target as usize) < self.base.winner_by_time.len() {
            return target;
        }

        let source: u32;
        if !request_new_start
            && self
                .base
                .winner_by_time
                .last()
                .is_some_and(StateId::is_valid)
        {
            source = (self.base.winner_by_time.len() - 1) as u32;
            let winner = self.base.winner_by_time[source as usize];
            self.add_successors_to_queue(winner);
        } else {
            source = self.base.winner_by_time.len() as u32;
            self.init_queue(source as usize);
        }

        let mut searched_time = source;
        while !self.queue.is_empty() {
            let label = *self.queue.top();
            let stateid = label.stateid();
            self.queue.pop();

            if stateid.time() < self.earliest_time {
                continue;
            }

            let inserted = self.scanned_labels.insert(stateid, label).is_none();
            assert!(
                inserted,
                "the principle of optimality is violated in the viterbi search, probably negative costs occurred"
            );

            let column = &mut self.unreached_states_by_time[stateid.time() as usize];
            let pos = column
                .iter()
                .position(|s| *s == stateid)
                .expect("the state must exist in the column");
            column.remove(pos);
            if column.is_empty() {
                self.earliest_time = stateid.time() + 1;
            }

            if self.base.winner_by_time.len() <= stateid.time() as usize {
                assert!(
                    stateid.time() as usize == self.base.winner_by_time.len(),
                    "found a state from the future time {}",
                    stateid.time()
                );
                self.base.winner_by_time.push(stateid);
            }

            searched_time = searched_time.max(stateid.time());
            if target <= searched_time {
                break;
            }

            self.add_successors_to_queue(stateid);
        }

        if self.base.winner_by_time.len() <= searched_time as usize {
            self.base
                .winner_by_time
                .resize(searched_time as usize + 1, StateId::default());
        }

        searched_time
    }
}

impl Predecessors for ViterbiSearch {
    fn predecessor(&self, stateid: StateId) -> StateId {
        ScannedPredecessors {
            scanned: &self.scanned_labels,
        }
        .predecessor(stateid)
    }
}

impl IViterbiSearch for ViterbiSearch {
    fn base(&self) -> &ViterbiBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ViterbiBase {
        &mut self.base
    }

    fn clear(&mut self) {
        self.base.added_states.clear();
        self.base.states_by_time.clear();
        self.clear_search();
    }

    fn clear_search(&mut self) {
        self.earliest_time = 0;
        self.queue.clear();
        self.scanned_labels.clear();
        self.base.winner_by_time.clear();
        self.unreached_states_by_time
            .clone_from(&self.base.states_by_time);
    }

    fn add_state_id(&mut self, stateid: StateId) -> bool {
        if !self.base.add_state_id(stateid) {
            return false;
        }
        ViterbiBase::push_to_column(&mut self.base.states_by_time, stateid);
        ViterbiBase::push_to_column(&mut self.unreached_states_by_time, stateid);
        true
    }

    fn remove_state_id(&mut self, stateid: StateId) -> bool {
        if !self.base.remove_state_id(stateid) {
            return false;
        }
        self.base.erase_from_column(stateid);
        true
    }

    fn search_winner(&mut self, time: u32) -> StateId {
        if (time as usize) < self.base.winner_by_time.len() {
            return self.base.winner_by_time[time as usize];
        }
        if self.unreached_states_by_time.is_empty() {
            return StateId::default();
        }
        let max_allowed_time = (self.unreached_states_by_time.len() - 1) as u32;
        let target = time.min(max_allowed_time);
        let mut searched_time = self.iterative_search(target, false);
        while searched_time < target {
            searched_time = self.iterative_search(target, true);
        }
        if (time as usize) < self.base.winner_by_time.len() {
            return self.base.winner_by_time[time as usize];
        }
        StateId::default()
    }

    fn accumulated_cost(&self, stateid: StateId) -> f64 {
        self.scanned_labels
            .get(&stateid)
            .map_or(f64::from(-1.0f32), StateLabel::costsofar)
    }
}
