// Valhalla meili — HMM state and state container.
//
// Ported from `valhalla/meili/state.h`.
//
// An HMM "state" represents a candidate edge at a specific GPS measurement index. The
// StateContainer manages all states across all measurements, organized as columns (one per
// measurement) for the Viterbi algorithm.

use baldr::GraphId;
use midgard::PointLL;
use proto::Location;
use std::collections::HashMap;
use std::fmt;
use tracing::{debug, trace};

use crate::measurement::{Location_Type, Measurement};
use crate::routing::{Label, LabelSet};
use crate::stateid::StateId;

/// A candidate edge at a specific GPS measurement index.
///
/// In the HMM map matching algorithm, each GPS measurement has multiple candidate edges.
/// Each (measurement, candidate) pair is a "state". States are linked through routes computed
/// by the shortest path algorithm for transition cost calculation.
#[derive(Clone)]
pub struct State {
    /// State identifier (time = measurement index, id = candidate index).
    stateid: StateId,
    /// The candidate edge information.
    candidate: Location,
    /// Cached route labels from this state to other states (for transition costs).
    labelset: Option<std::sync::Arc<LabelSet>>,
    /// Mapping from destination state ID to label index.
    label_idx: HashMap<StateId, u32>,
}

impl State {
    /// Create a new state.
    pub fn new(stateid: StateId, candidate: Location) -> Self {
        Self {
            stateid,
            candidate,
            labelset: None,
            label_idx: HashMap::new(),
        }
    }

    /// State identifier.
    pub fn stateid(&self) -> StateId {
        self.stateid
    }

    /// Candidate edge information.
    pub fn candidate(&self) -> &Location {
        &self.candidate
    }

    /// Whether a route has been computed from this state to others.
    pub fn routed(&self) -> bool {
        self.labelset.is_some()
    }

    /// Set the route labels from this state to the given destinations.
    pub fn set_route(
        &mut self,
        stateids: &[StateId],
        results: &HashMap<u16, u32>,
        labelset: std::sync::Arc<LabelSet>,
    ) {
        if labelset.is_empty() {
            panic!("expect valid labelset but got empty");
        }

        // Cache results: map each destination state ID to its label index
        self.label_idx.clear();
        let mut dest: u16 = 1; // dest at 0 is reserved for the origin
        let mut found = 0u16;
        for stateid in stateids {
            if let Some(&idx) = results.get(&dest) {
                self.label_idx.insert(*stateid, idx);
                found += 1;
            }
            dest += 1;
        }
        self.labelset = Some(labelset);
        trace!(
            "Found {} destinations out of {}",
            found,
            dest - 1
        );
    }

    /// Get the last label for a given state (from this state's route).
    pub fn last_label(&self, state: &State) -> Option<&Label> {
        let it = self.label_idx.get(&state.stateid)?;
        self.labelset.as_ref()?.label(*it)
    }

    /// Get a route path iterator from this state to another.
    pub fn route_begin(&self, to: &State) -> RoutePathIterator {
        match self.label_idx.get(&to.stateid) {
            Some(&idx) => RoutePathIterator {
                labelset: self.labelset.as_deref(),
                label_idx: idx,
            },
            None => RoutePathIterator {
                labelset: None,
                label_idx: None,
            },
        }
    }

    /// Get the end iterator for routes from this state.
    pub fn route_end(&self) -> RoutePathIterator {
        RoutePathIterator {
            labelset: self.labelset.as_deref(),
            label_idx: None,
        }
    }
}

impl fmt::Debug for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "State({}, {:?}, routed={})",
            self.stateid,
            self.candidate,
            self.routed()
        )
    }
}

/// Container for all HMM states across all measurements.
///
/// Organized as columns: one column per measurement, each column contains the candidate states
/// for that measurement. Also stores the original measurements and leave times.
#[derive(Debug)]
pub struct StateContainer {
    /// Original measurements, indexed by time (measurement index).
    measurements: Vec<Measurement>,
    /// Leave times for each measurement, indexed by time.
    leave_times: Vec<f64>,
    /// State columns, indexed by time (measurement index).
    columns: Vec<Vec<State>>,
}

impl StateContainer {
    /// Create a new empty state container.
    pub fn new() -> Self {
        Self {
            measurements: Vec::new(),
            leave_times: Vec::new(),
            columns: Vec::new(),
        }
    }

    /// Clear all states and measurements.
    pub fn clear(&mut self) {
        self.measurements.clear();
        self.leave_times.clear();
        self.columns.clear();
    }

    /// Get a state by its ID.
    pub fn state(&self, stateid: StateId) -> &State {
        &self.columns[stateid.time() as usize][stateid.id() as usize]
    }

    /// Get the measurement for a given time index.
    pub fn measurement(&self, time: u32) -> &Measurement {
        &self.measurements[time as usize]
    }

    /// Get the leave time for a given time index.
    pub fn leave_time(&self, time: u32) -> f64 {
        self.leave_times[time as usize]
    }

    /// Set the leave time for a given time index.
    pub fn set_measurement_leave_time(&mut self, time: u32, leave_time: f64) {
        if time as usize < self.leave_times.len() {
            self.leave_times[time as usize] = leave_time;
        }
    }

    /// Get the column of states for a given time index.
    pub fn column(&self, time: u32) -> &[State] {
        &self.columns[time as usize]
    }

    /// Number of measurements (time columns).
    pub fn size(&self) -> u32 {
        self.columns.len() as u32
    }

    /// Check if we have at least 2 measurements with at least one having candidates.
    pub fn has_minimum_candidates(&self) -> bool {
        if self.columns.len() < 2 {
            return false;
        }
        self.columns.iter().any(|col| !col.is_empty())
    }

    /// Generate a new StateId for the next candidate.
    pub fn new_state_id(&self) -> StateId {
        if self.columns.is_empty() {
            return StateId::new();
        }
        let time = (self.columns.len() - 1) as u32;
        let id = self.columns[time as usize].len() as u32;
        StateId::new_with(time, id)
    }

    /// Append a measurement and return its time index.
    pub fn append_measurement(&mut self, measurement: Measurement) -> u32 {
        let time = self.measurements.len() as u32;
        self.measurements.push(measurement);
        self.leave_times.push(f64::NAN); // Will be set later
        self.columns.push(Vec::new());
        time
    }

    /// Append a candidate state and return its StateId.
    pub fn append_candidate(&mut self, candidate: Location) -> StateId {
        let stateid = self.new_state_id();
        self.append_state(State::new(stateid, candidate));
        stateid
    }

    /// Append a pre-built state.
    pub fn append_state(&mut self, mut state: State) {
        if self.columns.is_empty() {
            panic!("add measurement first");
        }
        let expected_time = (self.columns.len() - 1) as u32;
        let expected_id = self.columns[expected_time as usize].len() as u32;
        let expected = StateId::new_with(expected_time, expected_id);
        if state.stateid() != expected {
            panic!(
                "state's stateid should be {}/{} but got {}/{}",
                expected_time,
                expected_id,
                state.stateid().time(),
                state.stateid().id()
            );
        }
        // Ensure stateid is correct after move
        state.stateid = expected;
        self.columns[expected_time as usize].push(state);
    }

    /// Generate GeoJSON for a state.
    pub fn geojson(&self, s: StateId) -> String {
        if s.is_valid() {
            self.geojson_state(s)
        } else {
            r#"{"type":"Feature","geometry":null,"properties":{}}"#.to_string()
        }
    }

    /// Generate GeoJSON for a state reference.
    fn geojson_state(&self, s: State) -> String {
        let coords = &s.candidate();
        let ll = coords.ll();
        format!(
            r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[{:.6},{:.6}]}},"properties":{{"time":{},"id":{},"edge":"{}"}}}}"#,
            ll.lng(),
            ll.lat(),
            s.stateid().time(),
            s.stateid().id(),
            s.candidate().graph_id()
        )
    }
}

impl Default for StateContainer {
    fn default() -> Self {
        Self::new()
    }
}

/// Iterator over route path labels from a state.
///
/// Walks backwards through the predecessor chain of labels.
pub struct RoutePathIterator<'a> {
    labelset: Option<&'a LabelSet>,
    label_idx: Option<u32>,
}

impl<'a> Iterator for RoutePathIterator<'a> {
    type Item = &'a Label;

    fn next(&mut self) -> Option<Self::Item> {
        let idx = self.label_idx?;
        let labelset = self.labelset?;
        let label = labelset.label(idx)?;
        self.label_idx = label.predecessor();
        Some(label)
    }
}
