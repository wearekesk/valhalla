//! `valhalla/meili/state.h`: HMM states (candidates) by measurement time.

use std::collections::HashMap;
use std::sync::OnceLock;

use proto::Location;

use crate::error::{Error, Result};
use crate::measurement::Measurement;
use crate::pbf::{edge_ll, edges};
use crate::routing::{Label, LabelSet, RoutePathIterator};
use crate::stateid::StateId;

/// The routes from one state to the states of the next column.
#[derive(Debug)]
struct StateRoute {
    labelset: LabelSet,
    label_idx: HashMap<StateId, u32>,
}

/// `State`: a candidate of one measurement. Its routes to the next column are set once by the
/// transition cost model (the C++ `mutable` members).
#[derive(Debug)]
pub struct State {
    stateid: StateId,
    candidate: Location,
    route: OnceLock<StateRoute>,
}

impl State {
    pub fn new(stateid: StateId, candidate: Location) -> Self {
        Self {
            stateid,
            candidate,
            route: OnceLock::new(),
        }
    }

    pub fn stateid(&self) -> StateId {
        self.stateid
    }

    pub fn candidate(&self) -> &Location {
        &self.candidate
    }

    /// `routed`
    pub fn routed(&self) -> bool {
        self.route.get().is_some()
    }

    /// `SetRoute`: `results` maps destination index (1-based, 0 is this state) to label index.
    /// A state is routed once; later calls are ignored.
    pub fn set_route(&self, stateids: &[StateId], results: &HashMap<u16, u32>, labelset: LabelSet) {
        let mut label_idx = HashMap::new();
        let mut dest: u16 = 1;
        let mut found = 0u16;
        for stateid in stateids {
            if let Some(&idx) = results.get(&dest) {
                label_idx.insert(*stateid, idx);
                found += 1;
            }
            dest = dest.wrapping_add(1);
        }
        tracing::trace!(
            "Found {found} destinations out of {}",
            dest.wrapping_sub(1)
        );
        let _ = self.route.set(StateRoute {
            labelset,
            label_idx,
        });
    }

    /// `last_label`: the label reaching `state`, if a route was found.
    pub fn last_label(&self, state: &State) -> Option<&Label> {
        let route = self.route.get()?;
        route
            .label_idx
            .get(&state.stateid())
            .map(|&idx| route.labelset.label(idx))
    }

    /// `RouteBegin`: the route to `state`, walked backwards.
    pub fn route_begin(&self, state: &State) -> RoutePathIterator<'_> {
        let route = self.route.get();
        let labelset = route.map(|r| &r.labelset);
        match route.and_then(|r| r.label_idx.get(&state.stateid())) {
            Some(&idx) => RoutePathIterator::new(labelset, idx),
            None => RoutePathIterator::end(labelset),
        }
    }

    /// `RouteEnd`
    pub fn route_end(&self) -> RoutePathIterator<'_> {
        RoutePathIterator::end(self.route.get().map(|r| &r.labelset))
    }
}

/// `StateContainer`: measurements, their leave times and their candidate columns.
#[derive(Debug, Default)]
pub struct StateContainer {
    measurements: Vec<Measurement>,
    leave_times: Vec<f64>,
    columns: Vec<Vec<State>>,
}

impl StateContainer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.measurements.clear();
        self.leave_times.clear();
        self.columns.clear();
    }

    pub fn state(&self, stateid: StateId) -> &State {
        &self.columns[stateid.time() as usize][stateid.id() as usize]
    }

    pub fn measurement(&self, time: u32) -> &Measurement {
        &self.measurements[time as usize]
    }

    pub fn leave_time(&self, time: u32) -> f64 {
        self.leave_times[time as usize]
    }

    pub fn set_measurement_leave_time(&mut self, time: u32, leave_time: f64) {
        self.leave_times[time as usize] = leave_time;
    }

    pub fn column(&self, time: u32) -> &[State] {
        &self.columns[time as usize]
    }

    /// The number of columns (measurements).
    pub fn size(&self) -> u32 {
        self.columns.len() as u32
    }

    /// `HasMinimumCandidates`: two measurements and a candidate somewhere.
    pub fn has_minimum_candidates(&self) -> bool {
        if self.size() < 2 {
            return false;
        }
        self.columns.iter().any(|col| !col.is_empty())
    }

    /// `geojson(stateid)`
    pub fn geojson_id(&self, s: StateId) -> String {
        if s.is_valid() {
            return self.geojson(self.state(s));
        }
        r#"{"type":"Feature","geometry":null,"properties":{}}"#.to_string()
    }

    /// `geojson(state)`
    pub fn geojson(&self, s: &State) -> String {
        let edge = &edges(s.candidate())[0];
        let ll = edge_ll(edge);
        format!(
            r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[{:.6},{:.6}]}},"properties":{{"time":{},"id":{},"edge":"{}"}}}}"#,
            ll.lng(),
            ll.lat(),
            s.stateid().time(),
            s.stateid().id(),
            baldr::GraphId::from_value(edge.graph_id)
        )
    }

    /// `NewStateId`
    pub fn new_state_id(&self) -> StateId {
        match self.columns.last() {
            None => StateId::default(),
            Some(last) => StateId::new((self.columns.len() - 1) as u32, last.len() as u32),
        }
    }

    /// `AppendMeasurement`: a new (empty) column; returns its time.
    pub fn append_measurement(&mut self, measurement: Measurement) -> u32 {
        let time = self.measurements.len() as u32;
        self.leave_times.push(measurement.epoch_time());
        self.measurements.push(measurement);
        self.columns.push(Vec::new());
        time
    }

    /// `AppendCandidate`
    ///
    /// # Errors
    /// No measurement was appended yet.
    pub fn append_candidate(&mut self, candidate: Location) -> Result<StateId> {
        let stateid = self.new_state_id();
        self.append_state(State::new(stateid, candidate))?;
        Ok(stateid)
    }

    /// `AppendState`
    ///
    /// # Errors
    /// No measurement yet, or a state id that is not the next one of the last column.
    pub fn append_state(&mut self, state: State) -> Result<()> {
        let Some(last) = self.columns.last() else {
            return Err(Error::Runtime("add measurement first".into()));
        };
        let expected_time = (self.columns.len() - 1) as u32;
        let expected_id = last.len() as u32;
        if state.stateid() != StateId::new(expected_time, expected_id) {
            return Err(Error::Runtime(format!(
                "state's stateid should be {expected_time}/{expected_id} but got {}/{}",
                state.stateid().time(),
                state.stateid().id()
            )));
        }
        self.columns
            .last_mut()
            .expect("checked above")
            .push(state);
        Ok(())
    }
}
