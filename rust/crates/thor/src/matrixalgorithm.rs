//! Port of `valhalla/thor/matrixalgorithm.h`: what the matrix algorithms share.

use std::collections::{HashMap, HashSet};

use config::Config;
use midgard::INVALID_LL;
use proto::matrix::Algorithm;
use proto::{Api, Matrix};
use sif::Cost;

use crate::pathalgorithm::{ExpansionCallback, InterruptFn, Result};

/// `thor::kAllLocations`
pub const K_ALL_LOCATIONS: u32 = u32::MAX;
/// `thor::kInvalidHeading`
pub const K_INVALID_HEADING: f32 = f32::MAX;
/// `thor::kMaxCost`
pub const K_MAX_COST: f32 = 99_999_999.999_9_f32;

/// `MatrixAlgoToString`.
#[must_use]
pub fn matrix_algo_to_string(algo: Algorithm) -> &'static str {
    match algo {
        Algorithm::CostMatrix => "costmatrix",
        Algorithm::TimeDistanceMatrix => "timedistancematrix",
        Algorithm::TimeDistanceBssMatrix => "timedistancebssmatrix",
    }
}

/// The state of the `MatrixAlgorithm` base class.
#[derive(Clone)]
pub struct MatrixBase {
    pub interrupt: Option<InterruptFn>,
    pub has_time: bool,
    pub not_thru_pruning: bool,
    pub expansion_callback: Option<ExpansionCallback>,
    pub clear_reserved_memory: bool,
}

impl std::fmt::Debug for MatrixBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatrixBase")
            .field("has_time", &self.has_time)
            .field("not_thru_pruning", &self.not_thru_pruning)
            .field("clear_reserved_memory", &self.clear_reserved_memory)
            .finish_non_exhaustive()
    }
}

impl MatrixBase {
    /// `MatrixAlgorithm(config)`: `config` is the `thor` section.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            interrupt: None,
            has_time: false,
            not_thru_pruning: true,
            expansion_callback: None,
            clear_reserved_memory: config.get_or("clear_reserved_memory", false),
        }
    }

    /// Calls the interrupt callback, if any.
    pub fn check_interrupt(&self) -> Result<()> {
        match &self.interrupt {
            Some(i) => i(),
            None => Ok(()),
        }
    }
}

/// `thor::Destination`: a matrix target of the one-to-many algorithms.
#[derive(Debug, Clone)]
pub struct Destination {
    pub settled: bool,
    pub best_cost: Cost,
    pub dest_edges_available: HashSet<u64>,
    pub distance: u32,
    pub threshold: f32,
    pub dest_edges_percent_along: HashMap<u64, f32>,
}

impl Default for Destination {
    fn default() -> Self {
        Self {
            settled: false,
            best_cost: Cost::new(K_MAX_COST, K_MAX_COST),
            dest_edges_available: HashSet::new(),
            distance: 0,
            threshold: 0.0,
            dest_edges_percent_along: HashMap::new(),
        }
    }
}

impl Destination {
    pub fn reset(&mut self) {
        self.settled = false;
        self.best_cost = Cost::new(K_MAX_COST, K_MAX_COST);
        self.dest_edges_available.clear();
    }
}

/// `add_warning(request, code)`.
pub fn add_warning(api: &mut Api, code: u32, extra: &str) {
    loki::worker::add_warning(&mut api.info, code, extra);
}

/// `check_matrix_time`: does the request carry a time, and is it one the algorithm can use?
pub fn check_matrix_time(request: &mut Api, algo: Algorithm) -> bool {
    let Some(options) = request.options.as_ref() else {
        return false;
    };
    let less_sources = options.sources.len() <= options.targets.len();

    if options.sources.iter().any(|s| !s.date_time.is_empty()) {
        if !less_sources && algo == Algorithm::TimeDistanceMatrix {
            add_warning(request, 201, "");
            return false;
        }
        return true;
    }
    if options.targets.iter().any(|t| !t.date_time.is_empty()) {
        if less_sources && algo == Algorithm::TimeDistanceMatrix {
            add_warning(request, 202, "");
            return false;
        } else if algo == Algorithm::CostMatrix {
            add_warning(request, 206, "");
            return false;
        }
        return true;
    }
    false
}

/// `reserve_pbf_arrays`: sizes the matrix arrays on the first pass.
pub fn reserve_pbf_arrays(matrix: &mut Matrix, size: usize, verbose: bool, pass: u32) {
    if pass == 0 {
        matrix.from_indices.resize(size, 0);
        matrix.to_indices.resize(size, 0);
        matrix.distances.resize(size, 0);
        matrix.times.resize(size, 0.0);
        matrix.costs.resize(size, 0.0);
        matrix.second_pass.resize(size, false);

        for _ in 0..size {
            matrix.date_times.push(String::new());
            matrix.time_zone_offsets.push(String::new());
            matrix.time_zone_names.push(String::new());
            matrix.shapes.push(String::new());
        }
        if verbose {
            matrix.begin_heading.resize(size, K_INVALID_HEADING);
            matrix.end_heading.resize(size, K_INVALID_HEADING);
            matrix.begin_lat.resize(size, INVALID_LL);
            matrix.begin_lon.resize(size, INVALID_LL);
            matrix.end_lat.resize(size, INVALID_LL);
            matrix.end_lon.resize(size, INVALID_LL);
        }
    }
}
