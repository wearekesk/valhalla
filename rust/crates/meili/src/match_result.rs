// Valhalla meili — Match result data structures.
//
// Ported from `valhalla/meili/match_result.h`.
//
// Represents the output of map matching: matched coordinates, edge IDs, distances along edges,
// and segment information for constructing the final route geometry.

use baldr::GraphId;
use midgard::PointLL;
use std::fmt;

use crate::stateid::StateId;

/// Sentinel for "no edge index".
pub const K_INVALID_EDGE_INDEX: usize = usize::MAX;

/// A single matched point from the HMM.
///
/// Each GPS measurement is matched to a specific location on the road network: which edge,
/// how far along that edge, and the projected coordinate.
#[derive(Clone, Debug)]
pub struct MatchResult {
    /// Projected coordinate on the matched edge.
    pub lnglat: PointLL,
    /// Distance from the GPS measurement to the matched point (meters).
    pub distance_from: f64,
    /// The graph edge this match point lies on.
    pub edgeid: GraphId,
    /// Fractional distance along the edge (0.0 = start, 1.0 = end).
    pub distance_along: f64,
    /// Epoch time copied from the original measurement.
    pub epoch_time: f64,
    /// Sequential state ID in the HMM.
    pub stateid: StateId,
    /// Whether this was a break/break-through point.
    pub is_break_point: bool,
    /// Whether a discontinuity begins at this point.
    pub begins_discontinuity: bool,
    /// Whether a discontinuity ends at this point.
    pub ends_discontinuity: bool,
    /// Index into the full edge list (for trace_attributes), K_INVALID_EDGE_INDEX if none.
    pub edge_index: usize,
}

impl MatchResult {
    /// Create an unmatched result (no edge, no state).
    pub fn unmatched(lnglat: PointLL, epoch_time: f64, is_break_point: bool) -> Self {
        Self {
            lnglat,
            distance_from: 0.0,
            edgeid: GraphId::default(),
            distance_along: -1.0,
            epoch_time,
            stateid: StateId::new(),
            is_break_point,
            begins_discontinuity: false,
            ends_discontinuity: false,
            edge_index: K_INVALID_EDGE_INDEX,
        }
    }

    /// Whether this result has a valid state ID.
    pub fn has_state(&self) -> bool {
        self.stateid.is_valid()
    }

    /// Type of match result.
    pub fn r#type(&self) -> MatchType {
        if self.edgeid.is_valid() && self.has_state() {
            MatchType::Matched
        } else if self.edgeid.is_valid() {
            MatchType::Interpolated
        } else {
            MatchType::Unmatched
        }
    }
}

/// Type of map matching result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MatchType {
    Unmatched = 0,
    Interpolated = 1,
    Matched = 2,
}

impl fmt::Display for MatchType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MatchType::Unmatched => write!(f, "unmatched"),
            MatchType::Interpolated => write!(f, "interpolated"),
            MatchType::Matched => write!(f, "matched"),
        }
    }
}

/// A segment of the matched route, representing traversal of a single graph edge.
#[derive(Clone, Debug)]
pub struct EdgeSegment {
    /// The graph edge being traversed.
    pub edgeid: GraphId,
    /// Start fraction along the edge (0.0 to 1.0).
    pub source: f64,
    /// End fraction along the edge (0.0 to 1.0).
    pub target: f64,
    /// Index of the first match point on this segment.
    pub first_match_idx: i32,
    /// Index of the last match point on this segment.
    pub last_match_idx: i32,
    /// Turn restriction index (kInvalidRestriction if none).
    pub restriction_idx: u8,
    /// Whether there is a discontinuity across this segment.
    pub discontinuity: bool,
}

impl EdgeSegment {
    pub fn new(
        edgeid: GraphId,
        source: f64,
        target: f64,
        first_match_idx: i32,
        last_match_idx: i32,
        discontinuity: bool,
    ) -> Self {
        Self {
            edgeid,
            source,
            target,
            first_match_idx,
            last_match_idx,
            restriction_idx: baldr::kInvalidRestriction,
            discontinuity,
        }
    }
}

impl fmt::Display for EdgeSegment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "EdgeSegment({}: {:.3}..{:.3}, idx [{}, {}], discontinuity={})",
            self.edgeid,
            self.source,
            self.target,
            self.first_match_idx,
            self.last_match_idx,
            self.discontinuity
        )
    }
}

/// Complete match results: list of matched points + route segments + score.
///
/// This is the final output of the OfflineMatch algorithm. It contains:
/// - `results`: Matched point for each GPS measurement
/// - `segments`: Route segments (edges) connecting the matched points
/// - `score`: Relative quality measure (lower = better match)
/// - `edges`: Unique edges in order (deduplicated from segments)
#[derive(Clone, Debug)]
pub struct MatchResults {
    /// Matched points for each measurement.
    pub results: Vec<MatchResult>,
    /// Route segments connecting matched points.
    pub segments: Vec<EdgeSegment>,
    /// Unique edges in the route (deduplicated, in order).
    pub edges: Vec<GraphId>,
    /// Accumulated cost score (lower = better match).
    pub score: f32,
    /// Iterator range for edge sequence comparison (used in deduplication).
    e1: usize,
    e2: usize,
}

impl MatchResults {
    /// Create from results, segments, and score.
    pub fn new(results: Vec<MatchResult>, segments: Vec<EdgeSegment>, score: f32) -> Self {
        // Build unique edge list (preserving order, deduplicating consecutive same edges)
        let mut edges = Vec::with_capacity(segments.len());
        for segment in &segments {
            if edges.is_empty() || edges.last() != Some(&segment.edgeid) {
                edges.push(segment.edgeid);
            }
        }

        // Set up iterator range for edge comparison
        // e1 points to first edge unless first segment starts at edge end
        // e2 points to last edge unless last segment ends at edge start
        let (e1, e2) = if segments.is_empty() {
            (0, 0)
        } else if segments.first().unwrap().source < 1.0 {
            (0, edges.len())
        } else {
            (1, edges.len())
        };

        let (e1, e2) = if segments.is_empty() {
            (e1, edges.len())
        } else if segments.last().unwrap().target > 0.0 {
            (e1, edges.len())
        } else {
            (e1, edges.len() - 1)
        };

        Self {
            results,
            segments,
            edges,
            score,
            e1,
            e2,
        }
    }

    /// Check if this match result sequence contains or is contained by another.
    ///
    /// Used for deduplication of alternative paths.
    pub fn contains_sequence(&self, other: &Self) -> bool {
        if other.edges.len() <= self.edges.len() && self.e2 - self.e1 >= other.edges.len() {
            // Check if other's edge sequence appears in self's edge sequence
            for i in self.e1..=(self.e2 - other.edges.len()) {
                if &self.edges[i..i + other.edges.len()] == other.edges.as_slice() {
                    return true;
                }
            }
            false
        } else if self.edges.len() <= other.edges.len() && other.e2 - other.e1 >= self.edges.len() {
            // Check if self's edge sequence appears in other's edge sequence
            for i in other.e1..=(other.e2 - self.edges.len()) {
                if &other.edges[i..i + self.edges.len()] == self.edges.as_slice() {
                    return true;
                }
            }
            false
        } else {
            false
        }
    }
}

impl fmt::Display for MatchResults {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "MatchResults(score={:.3}, {} points, {} segments, {} edges):",
            self.score,
            self.results.len(),
            self.segments.len(),
            self.edges.len()
        )?;
        for r in &self.results {
            writeln!(f, "  {}", r)?;
        }
        for s in &self.segments {
            writeln!(f, "  {}", s)?;
        }
        Ok(())
    }
}

impl fmt::Display for MatchResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "MatchResult({:.6},{:.6} dist_from={:.3} edge={} along={:.3} type={})",
            self.lnglat.lng(),
            self.lnglat.lat(),
            self.distance_from,
            self.edgeid,
            self.distance_along,
            self.r#type()
        )
    }
}
