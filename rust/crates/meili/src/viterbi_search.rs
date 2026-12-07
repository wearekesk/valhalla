// Valhalla meili — Viterbi algorithm for HMM decoding.
//
// Ported from `valhalla/meili/viterbi_search.h` and `viterbi_search.cc`.
//
use crate::stateid::StateId;

/// A state label for Viterbi search with cost-so-far tracking.
#[derive(Clone, Debug)]
pub struct StateLabel {
    stateid: StateId,
    predecessor: StateId,
    cost_sofar: f64,
}

impl StateLabel {
    pub fn new(cost_sofar: f64, stateid: StateId, predecessor: StateId) -> Self {
        Self {
            cost_sofar,
            stateid,
            predecessor,
        }
    }

    pub fn cost_sofar(&self) -> f64 {
        self.cost_sofar
    }

    pub fn stateid(&self) -> StateId {
        self.stateid
    }

    pub fn predecessor(&self) -> StateId {
        self.predecessor
    }

    pub fn id(&self) -> StateId {
        self.stateid
    }

    /// Compare by cost (for priority queue ordering — lower cost = higher priority).
    pub fn compares_to(&self, other: &Self) -> std::cmp::Ordering {
        self.cost_sofar
            .partial_cmp(&other.cost_sofar)
            .unwrap_or(std::cmp::Ordering::Equal)
    }
}

impl crate::priority_queue::PQItem for StateLabel {
    fn id(&self) -> StateId {
        self.stateid
    }

    fn cost(&self) -> f64 {
        self.cost_sofar
    }

    fn compares_to(&self, other: &Self) -> std::cmp::Ordering {
        self.cost_sofar
            .partial_cmp(&other.cost_sofar)
            .unwrap_or(std::cmp::Ordering::Equal)
    }
}

/// Trait for Viterbi search interface.
pub trait IViterbiSearch: std::fmt::Debug {
    /// Clear all states.
    fn clear(&mut self);

    /// Clear search state (keep states).
    fn clear_search(&mut self);

    /// Add a state ID to the search.
    fn add_state_id(&mut self, stateid: StateId) -> bool;

    /// Remove a state ID from the search.
    fn remove_state_id(&mut self, stateid: StateId) -> bool;

    /// Search for the winner (best final state) at a given time.
    fn search_winner(&mut self, time: u32) -> StateId;

    /// Get the predecessor of a state.
    fn predecessor(&self, stateid: StateId) -> StateId;

    /// Get the accumulated cost of a state.
    fn accumulated_cost(&self, stateid: StateId) -> f64;

    /// Get emission cost model.
    fn emission_cost_model(&self) -> &dyn Fn(StateId) -> f32;

    /// Set emission cost model.
    fn set_emission_cost_model(&mut self, model: Box<dyn Fn(StateId) -> f32>);

    /// Get transition cost model.
    fn transition_cost_model(&self) -> &dyn Fn(StateId, StateId) -> f32;

    /// Set transition cost model.
    fn set_transition_cost_model(&mut self, model: Box<dyn Fn(StateId, StateId) -> f32>);

    /// Compute transition cost between two states.
    fn transition_cost(&self, lhs: StateId, rhs: StateId) -> f32;

    /// Compute emission cost for a state.
    fn emission_cost(&self, stateid: StateId) -> f32;

    /// Get states by time.
    fn states_by_time(&self) -> &[Vec<StateId>];

    /// Search path from a given time.
    fn search_path(&self, time: u32, allow_breaks: bool) -> Vec<StateId>;
}

/// Viterbi search implementation using a priority queue for efficient exploration.
///
/// This is an incremental Viterbi algorithm that builds the search forward in time,
/// using a priority queue to explore the most promising states first.
#[derive(Debug)]
pub struct ViterbiSearch {
    /// Emission cost function: StateId -> cost.
    emission_cost_model: Box<dyn Fn(StateId) -> f32>,
    /// Transition cost function: (StateId, StateId) -> cost.
    transition_cost_model: Box<dyn Fn(StateId, StateId) -> f32>,
    /// States organized by time index.
    states_by_time: Vec<Vec<StateId>>,
    /// Labels for scanned states (state -> label).
    scanned_labels: std::collections::HashMap<StateId, StateLabel>,
    /// Priority queue for Dijkstra-like expansion.
    queue: crate::priority_queue::SPQueue<StateLabel>,
    /// Earliest time index to search from.
    earliest_time: u32,
    /// Winners by time (best state at each time).
    winner_by_time: Vec<StateId>,
}

impl ViterbiSearch {
    pub fn new(
        emission_cost: Box<dyn Fn(StateId) -> f32>,
        transition_cost: Box<dyn Fn(StateId, StateId) -> f32>,
    ) -> Self {
        Self {
            emission_cost_model: emission_cost,
            transition_cost_model: transition_cost,
            states_by_time: Vec::new(),
            scanned_labels: std::collections::HashMap::new(),
            queue: crate::priority_queue::SPQueue::new(),
            earliest_time: 0,
            winner_by_time: Vec::new(),
        }
    }

    /// Add a column of states for a new time index.
    pub fn add_column(&mut self, states: Vec<StateId>) {
        self.states_by_time.push(states);
    }

    /// Initialize the queue with the first column's states.
    pub fn init_queue(&mut self) {
        if self.states_by_time.is_empty() {
            return;
        }
        self.queue.clear();
        self.scanned_labels.clear();
        self.winner_by_time.clear();

        // Add all states from the first column
        for stateid in &self.states_by_time[0] {
            let emission_cost = (self.emission_cost_model)(*stateid);
            let label = StateLabel::new(emission_cost as f64, *stateid, StateId::new());
            self.queue.push(label.clone());
        }
    }

    /// Run the Viterbi algorithm up to the target time.
    pub fn run(&mut self, target_time: u32) -> StateId {
        if self.states_by_time.is_empty() {
            return StateId::new();
        }

        // Initialize from first column
        self.init_queue();

        // Process each time step
        for time in 1..=target_time.min(self.states_by_time.len() as u32 - 1) {
            self.process_column(time);
        }

        // Find winner at target time
        self.search_winner(target_time)
    }

    /// Process a single column (time step).
    fn process_column(&mut self, time: u32) {
        if time >= self.states_by_time.len() as u32 {
            return;
        }

        let current_states = &self.states_by_time[time as usize];
        let prev_states = &self.states_by_time[(time - 1) as usize];

        // For each state in the previous column, expand to all states in current column
        for prev_stateid in prev_states {
            // Get the best label for the previous state
            if let Some(prev_label) = self.scanned_labels.get(prev_stateid) {
                let prev_cost = prev_label.cost_sofar();

                // Try transitioning to each state in current column
                for curr_stateid in current_states {
                    let transition_cost =
                        (self.transition_cost_model)(*prev_stateid, *curr_stateid);
                    let emission_cost = (self.emission_cost_model)(*curr_stateid);
                    let total_cost = prev_cost + transition_cost as f64 + emission_cost as f64;

                    let new_label = StateLabel::new(total_cost, *curr_stateid, *prev_stateid);

                    // Update or insert into queue
                    if let Some(existing) = self.scanned_labels.get(curr_stateid) {
                        if total_cost < existing.cost_sofar() {
                            self.scanned_labels.insert(*curr_stateid, new_label);
                            self.queue.push(new_label);
                        }
                    } else {
                        self.scanned_labels.insert(*curr_stateid, new_label);
                        self.queue.push(new_label);
                    }
                }
            }
        }
    }

    /// Search for the winner at a given time.
    pub fn search_winner(&mut self, time: u32) -> StateId {
        if time >= self.states_by_time.len() as u32 {
            return StateId::new();
        }

        let states = &self.states_by_time[time as usize];
        if states.is_empty() {
            return StateId::new();
        }

        // Find the state with the lowest accumulated cost
        let mut best_state = StateId::new();
        let mut best_cost = f64::MAX;

        for stateid in states {
            if let Some(label) = self.scanned_labels.get(stateid) {
                if label.cost_sofar() < best_cost {
                    best_cost = label.cost_sofar();
                    best_state = *stateid;
                }
            }
        }

        self.winner_by_time.push(best_state);
        best_state
    }

    /// Get the predecessor of a state.
    pub fn predecessor(&self, stateid: StateId) -> StateId {
        self.scanned_labels
            .get(&stateid)
            .map(|l| l.predecessor())
            .unwrap_or(StateId::new())
    }

    /// Get the accumulated cost of a state.
    pub fn accumulated_cost(&self, stateid: StateId) -> f64 {
        self.scanned_labels
            .get(&stateid)
            .map(|l| l.cost_sofar())
            .unwrap_or(f64::MAX)
    }

    /// Trace back the best path from a state.
    pub fn trace_path(&self, mut stateid: StateId) -> Vec<StateId> {
        let mut path = Vec::new();
        while stateid.is_valid() {
            path.push(stateid);
            stateid = self.predecessor(stateid);
        }
        path.reverse();
        path
    }
}

impl IViterbiSearch for ViterbiSearch {
    fn clear(&mut self) {
        self.states_by_time.clear();
        self.scanned_labels.clear();
        self.queue.clear();
        self.winner_by_time.clear();
    }

    fn clear_search(&mut self) {
        self.scanned_labels.clear();
        self.queue.clear();
        self.winner_by_time.clear();
    }

    fn add_state_id(&mut self, stateid: StateId) -> bool {
        let time = stateid.time();
        while self.states_by_time.len() as u32 <= time {
            self.states_by_time.push(Vec::new());
        }
        self.states_by_time[time as usize].push(stateid);
        true
    }

    fn remove_state_id(&mut self, stateid: StateId) -> bool {
        if let Some(column) = self.states_by_time.get_mut(stateid.time() as usize) {
            if let Some(idx) = column.iter().position(|&s| s == stateid) {
                column.remove(idx);
                true
            } else {
                false
            }
        } else {
            false
        }
    }

    fn search_winner(&mut self, time: u32) -> StateId {
        self.search_winner(time)
    }

    fn predecessor(&self, stateid: StateId) -> StateId {
        self.predecessor(stateid)
    }

    fn accumulated_cost(&self, stateid: StateId) -> f64 {
        self.accumulated_cost(stateid)
    }

    fn emission_cost_model(&self) -> &dyn Fn(StateId) -> f32 {
        &self.emission_cost_model
    }

    fn set_emission_cost_model(&mut self, model: Box<dyn Fn(StateId) -> f32>) {
        self.emission_cost_model = model;
    }

    fn transition_cost_model(&self) -> &dyn Fn(StateId, StateId) -> f32 {
        &self.transition_cost_model
    }

    fn set_transition_cost_model(&mut self, model: Box<dyn Fn(StateId, StateId) -> f32>) {
        self.transition_cost_model = model;
    }

    fn transition_cost(&self, lhs: StateId, rhs: StateId) -> f32 {
        (self.transition_cost_model)(lhs, rhs)
    }

    fn emission_cost(&self, stateid: StateId) -> f32 {
        (self.emission_cost_model)(stateid)
    }

    fn states_by_time(&self) -> &[Vec<StateId>] {
        &self.states_by_time
    }

    fn search_path(&self, time: u32, _allow_breaks: bool) -> Vec<StateId> {
        let winner = self.search_winner(time);
        if !winner.is_valid() {
            return Vec::new();
        }
        self.trace_path(winner)
    }
}

impl Default for ViterbiSearch {
    fn default() -> Self {
        Self::new(Box::new(|_| 0.0), Box::new(|_, _| 1.0))
    }
}
