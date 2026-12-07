//! Port of `src/thor/trace_attributes_action.cc`: the attributes along a GPS trace or along the
//! shape of a prior route.

use std::time::Instant;

use baldr::AttributesController;
use errors::ValhallaError;
use proto::{Api, ShapeMatch};

use crate::trace_route_action::MapMatchResult;
use crate::worker::ThorWorker;

/// `AttributesController(options, true)`: filters on the request's attributes, with the
/// trace_attributes defaults when no filter is given.
fn strict_attributes_controller(options: &proto::Options) -> AttributesController {
    let action = match proto::FilterAction::try_from(options.filter_action) {
        Ok(proto::FilterAction::Include) => baldr::attributes_controller::FilterAction::Include,
        Ok(proto::FilterAction::Exclude) => baldr::attributes_controller::FilterAction::Exclude,
        _ => baldr::attributes_controller::FilterAction::NoAction,
    };
    AttributesController::from_options(
        action,
        &options.filter_attributes,
        options.elevation_interval,
        true,
    )
}

impl ThorWorker {
    /// `trace_attributes` up to serialization: the trace (or the edge walked route) goes to
    /// `request.trip`; returns the scores and match results of each map match for
    /// `tyr::serializeTraceAttributes` (with [`ThorWorker::controller`]).
    ///
    /// # Errors
    /// `443` when edge walking fails, `444` when map matching fails, `400` for an invalid
    /// `shape_match`.
    pub fn trace_attributes(
        &mut self,
        request: &mut Api,
    ) -> Result<Vec<MapMatchResult>, ValhallaError> {
        let start = Instant::now();
        let r = self.trace_attributes_impl(request);
        Self::record_latency(request, start);
        r
    }

    fn trace_attributes_impl(
        &mut self,
        request: &mut Api,
    ) -> Result<Vec<MapMatchResult>, ValhallaError> {
        // parse the request
        Self::adjust_locations(request);
        self.parse_costing(request)?;
        self.parse_measurements(request)?;
        // a copy of the options as a backup for a fallback
        let options = request.options.clone().unwrap_or_default();
        self.controller = strict_attributes_controller(&options);

        let shape_match = ShapeMatch::try_from(options.shape_match);
        let name = shape_match.map_or_else(|_| String::new(), |s| s.as_str_name().to_string());
        let edge_walk_failed = || {
            ValhallaError::new(
                443,
                &format!(
                    "{name} algorithm failed to find exact route match.  Try using \
                     shape_match:'walk_or_snap' to fallback to map-matching algorithm"
                ),
            )
        };
        let map_snap_failed = || {
            ValhallaError::new(
                444,
                &format!("{name} algorithm failed to snap the shape points to the correct shape."),
            )
        };

        let mut map_match_results: Vec<MapMatchResult> = Vec::new();
        match shape_match {
            // the exact points of a prior route: walk the edges of the shape
            Ok(ShapeMatch::EdgeWalk) => {
                if self.route_match(request).is_err() {
                    return Err(edge_walk_failed());
                }
                map_match_results.push((1.0, 0.0, Vec::new()));
            }
            // inexact shape points: snap them with the map matcher
            Ok(ShapeMatch::MapSnap) => {
                map_match_results = self.map_match(request).map_err(|_| map_snap_failed())?;
            }
            // edge walk, falling back to map matching when no route matches
            Ok(ShapeMatch::WalkOrSnap) => {
                if self.route_match(request).is_ok() {
                    map_match_results.push((1.0, 0.0, Vec::new()));
                } else {
                    tracing::warn!(
                        "{name} algorithm failed to find exact route match; Falling back to \
                         map_match..."
                    );
                    // reset the request to avoid route_match interference
                    *request = Api::default();
                    request.options = Some(options);
                    map_match_results = self.map_match(request).map_err(|_| map_snap_failed())?;
                }
            }
            Err(_) => return Err(ValhallaError::new(400, "Invalid shape_match value")),
        }
        Ok(map_match_results)
    }
}
