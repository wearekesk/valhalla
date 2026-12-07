//! `valhalla/meili/match_result.h`: what a match returns per measurement and per edge.

use std::fmt;

use baldr::{GraphId, K_INVALID_RESTRICTION};
use midgard::PointLL;

use crate::error::{Error, Result};
use crate::stateid::StateId;

/// `kInvalidEdgeIndex`
pub const K_INVALID_EDGE_INDEX: usize = usize::MAX;

/// `MatchResult::Type`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MatchResultType {
    Unmatched = 0,
    Interpolated = 1,
    Matched = 2,
}

/// `MatchResult`: where a measurement was matched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchResult {
    pub lnglat: PointLL,
    pub distance_from: f64,
    pub edgeid: GraphId,
    pub distance_along: f64,
    pub epoch_time: f64,
    pub stateid: StateId,
    pub is_break_point: bool,
    pub begins_discontinuity: bool,
    pub ends_discontinuity: bool,
    pub edge_index: usize,
}

/// The value-initialized aggregate: no edge, no state, no edge index.
impl Default for MatchResult {
    fn default() -> Self {
        Self {
            lnglat: PointLL::default(),
            distance_from: 0.0,
            edgeid: GraphId::INVALID,
            distance_along: 0.0,
            epoch_time: 0.0,
            stateid: StateId::default(),
            is_break_point: false,
            begins_discontinuity: false,
            ends_discontinuity: false,
            edge_index: K_INVALID_EDGE_INDEX,
        }
    }
}

impl MatchResult {
    /// The aggregate initialization of the C++ (discontinuity flags false, no edge index).
    pub fn new(
        lnglat: PointLL,
        distance_from: f64,
        edgeid: GraphId,
        distance_along: f64,
        epoch_time: f64,
        stateid: StateId,
        is_break_point: bool,
    ) -> Self {
        Self {
            lnglat,
            distance_from,
            edgeid,
            distance_along,
            epoch_time,
            stateid,
            is_break_point,
            begins_discontinuity: false,
            ends_discontinuity: false,
            edge_index: K_INVALID_EDGE_INDEX,
        }
    }

    pub fn has_state(&self) -> bool {
        self.stateid.is_valid()
    }

    /// `GetType`
    pub fn get_type(&self) -> MatchResultType {
        if self.edgeid.is_valid() && self.has_state() {
            MatchResultType::Matched
        } else if self.edgeid.is_valid() {
            MatchResultType::Interpolated
        } else {
            MatchResultType::Unmatched
        }
    }
}

impl fmt::Display for MatchResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "lnglat: {:.6},{:.6}, distance_from: {:.3}, edgeid: {}, distance_along: {:.3}, epoch_time: {:.3}, stateid.time: {}, stateid.id: {}, is_break_point:{}, begins_discontinuity:{}, ends_discontinuity:{}, edge_index: {}",
            self.lnglat.lng(),
            self.lnglat.lat(),
            self.distance_from,
            self.edgeid,
            self.distance_along,
            self.epoch_time,
            self.stateid.time(),
            self.stateid.id(),
            u8::from(self.is_break_point),
            u8::from(self.begins_discontinuity),
            u8::from(self.ends_discontinuity),
            self.edge_index
        )
    }
}

/// `EdgeSegment`: the matched part `[source, target]` of an edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeSegment {
    pub edgeid: GraphId,
    pub source: f64,
    pub target: f64,
    pub first_match_idx: i32,
    pub last_match_idx: i32,
    pub restriction_idx: u8,
    pub discontinuity: bool,
}

impl EdgeSegment {
    /// `EdgeSegment(edgeid, source = 0, target = 1, first = -1, last = -1, disconnect = false,
    /// restriction_idx = -1)`. `restriction_idx` is stored in a `uint8_t` like the C++.
    ///
    /// # Errors
    /// An invalid edge id or `source`/`target` outside `0 <= source <= target <= 1`.
    pub fn new(
        edgeid: GraphId,
        source: f64,
        target: f64,
        first_match_idx: i32,
        last_match_idx: i32,
        disconnect: bool,
        restriction_idx: i32,
    ) -> Result<Self> {
        if !edgeid.is_valid() {
            return Err(Error::InvalidArgument("Invalid edgeid".into()));
        }
        if !(0.0 <= source && source <= target && target <= 1.0) {
            return Err(Error::InvalidArgument(format!(
                "Expect 0 <= source <= target <= 1, but you got source = {source:.6} and target = {target:.6}"
            )));
        }
        Ok(Self {
            edgeid,
            source,
            target,
            first_match_idx,
            last_match_idx,
            restriction_idx: restriction_idx as u8,
            discontinuity: disconnect,
        })
    }

    /// `EdgeSegment(edgeid, source, target)` with the other defaults.
    pub fn simple(edgeid: GraphId, source: f64, target: f64) -> Result<Self> {
        Self::new(
            edgeid,
            source,
            target,
            -1,
            -1,
            false,
            i32::from(K_INVALID_RESTRICTION as i8),
        )
    }
}

impl fmt::Display for EdgeSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "edgeid: {}, source: {:.3}, target: {:.3}, first match idx: {}, last match idx: {}, discontinuity: {}",
            self.edgeid,
            self.source,
            self.target,
            self.first_match_idx,
            self.last_match_idx,
            u8::from(self.discontinuity)
        )
    }
}

/// `MatchResults`: one matched path.
#[derive(Debug, Clone)]
pub struct MatchResults {
    pub results: Vec<MatchResult>,
    pub segments: Vec<EdgeSegment>,
    /// The distinct consecutive edge ids of `segments`.
    pub edges: Vec<u64>,
    pub score: f32,
    /// `[e1, e2)` of `edges`: the edges without a first segment that only touches its end and
    /// a last one that only touches its start.
    pub e1: usize,
    pub e2: usize,
}

/// The distinct consecutive edges of `segments` and the `[e1, e2)` range (`path_t` too).
pub(crate) fn edges_range(segments: &[EdgeSegment]) -> (Vec<u64>, usize, usize) {
    let mut edges: Vec<u64> = Vec::with_capacity(segments.len());
    for segment in segments {
        if edges.last() != Some(&segment.edgeid.value) {
            edges.push(segment.edgeid.value);
        }
    }
    let e1 = match segments.first() {
        Some(s) if s.source >= 1.0 => 1,
        _ => 0,
    };
    let e2 = match segments.last() {
        Some(s) if s.target <= 0.0 => edges.len() - 1,
        _ => edges.len(),
    };
    (edges, e1, e2)
}

/// `std::search(first, last, s_first, s_last)`: the start of the first occurrence of
/// `needle` in `hay`, `hay.len()` when absent (an empty needle is found at 0).
pub(crate) fn search(hay: &[u64], needle: &[u64]) -> usize {
    if needle.is_empty() {
        return 0;
    }
    if needle.len() > hay.len() {
        return hay.len();
    }
    (0..=hay.len() - needle.len())
        .find(|&i| hay[i..i + needle.len()] == *needle)
        .unwrap_or(hay.len())
}

impl MatchResults {
    pub fn new(results: Vec<MatchResult>, segments: Vec<EdgeSegment>, score: f32) -> Self {
        let (edges, e1, e2) = edges_range(&segments);
        Self {
            results,
            segments,
            edges,
            score,
            e1,
            e2,
        }
    }

    fn core(&self) -> &[u64] {
        if self.e1 >= self.e2 {
            &[]
        } else {
            &self.edges[self.e1..self.e2]
        }
    }
}

impl PartialEq for MatchResults {
    /// One path's edges (trimmed) contain the other's: the C++ compares `std::search` results
    /// against `edges.cend()` (not `e2`), so a match that starts inside `[e1, e2)` counts.
    fn eq(&self, p: &Self) -> bool {
        let found_in = |hay: &MatchResults, needle: &MatchResults| {
            // the iterator std::search returns: e1 + pos when found (or for an empty needle),
            // e2 when absent
            let pos = search(hay.core(), needle.core());
            let result = if pos == hay.core().len() && !needle.core().is_empty() {
                hay.e2
            } else {
                hay.e1 + pos
            };
            result != hay.edges.len()
        };
        (p.edges.len() <= self.edges.len() && found_in(self, p))
            || (self.edges.len() <= p.edges.len() && found_in(p, self))
    }
}

impl fmt::Display for MatchResults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "MatchResults:")?;
        for r in &self.results {
            writeln!(f, "{r}")?;
        }
        writeln!(f, "EdgeSegments:")?;
        for s in &self.segments {
            writeln!(f, "{s}")?;
        }
        Ok(())
    }
}
