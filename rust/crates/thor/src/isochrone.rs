//! Port of `src/thor/isochrone.cc` / `valhalla/thor/isochrone.h` (the isotile expansion) and
//! of `src/thor/isochrone_action.cc`, plus the data half of `src/tyr/isochrone_serializer.cc`
//! (contour generation, ring grouping and the pbf `Isochrone` message). The GeoJSON and
//! GeoTIFF writers are tyr's.

use std::cell::OnceCell;
use std::sync::Arc;

use baldr::{GraphId, GraphTile, Use};
use config::Config;
use graph_reader::GraphReader;
use midgard::constants::{
    K_KM_PER_METER, K_METERS_PER_DEGREE_LAT, K_METERS_PER_KM, K_MIN_PER_SEC,
    K_MPH_TO_METERS_PER_SEC, K_SEC_PER_MINUTE, K_SECONDS_PER_MINUTE,
};
use midgard::gridded_data::{
    ContourInterval, Contours, Feature, K_OPTIMAL_GENERALIZATION, NODATA_VALUE,
};
use midgard::util::{point_in_poly, polygon_area, resample_polyline};
use midgard::{AABB2, DistanceApproximator, GriddedData, PointLL};
use proto::{Api, Options};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS;
use sif::{EdgeLabel, ModeCosting, TravelMode};

use crate::dijkstras::{Dijkstras, DijkstrasHooks, ExpandingNodeCtx, ExpansionRecommendation};
use crate::pathalgorithm::{ExpansionCallback, ExpansionType, Result, std_error, std_exception};
use loki::pbf::OptionsExt;

const METRIC_PADDING: f32 = 10.0;

/// `OriginEdgeShape`: the part of `pts` within `distance_along` of its end.
fn origin_edge_shape(pts: &[PointLL], distance_along: f64) -> Vec<PointLL> {
    let Some(&back) = pts.last() else {
        return Vec::new();
    };
    if distance_along == 0.0 {
        return vec![back, back];
    }
    let n = pts.len();
    let mut suffix_len = 0.0f64;
    // from = rbegin + 1, to = rbegin
    let mut from = n as isize - 2;
    while from >= 0 {
        let f = from as usize;
        let to = f + 1;
        let len = pts[f].distance(&pts[to]);
        suffix_len += len;
        if suffix_len >= distance_along {
            let interpolated =
                pts[f].point_along_segment(&pts[to], (suffix_len - distance_along) / len);
            let mut res: Vec<PointLL> = Vec::with_capacity(n - f);
            res.push(interpolated);
            res.extend_from_slice(&pts[to..]);
            return res;
        }
        from -= 1;
    }
    pts.to_vec()
}

/// The `Isochrone` overrides of the `Dijkstras` virtuals and the isotile they fill.
struct IsoState {
    shape_interval: f32,
    max_seconds: f32,
    max_meters: f32,
    isotile: Option<GriddedData<2>>,
    inner_expansion_callback: Option<ExpansionCallback>,
}

/// `thor::Isochrone`.
pub struct Isochrone {
    pub dijkstras: Dijkstras,
    state: IsoState,
}

impl std::fmt::Debug for Isochrone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Isochrone")
            .field("dijkstras", &self.dijkstras)
            .finish_non_exhaustive()
    }
}

impl Default for Isochrone {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

/// `std::max_element` with the "has the metric and is larger" comparator.
fn max_contour(
    contours: &[proto::Contour],
    has: impl Fn(&proto::Contour) -> Option<f32>,
) -> Option<&proto::Contour> {
    let mut it = contours.iter();
    let mut largest = it.next()?;
    for c in it {
        let less = match (has(largest), has(c)) {
            (None, Some(_)) => true,
            (Some(a), Some(b)) => a < b,
            _ => false,
        };
        if less {
            largest = c;
        }
    }
    Some(largest)
}

fn contour_time(c: &proto::Contour) -> Option<f32> {
    c.has_time.map(|proto::contour::HasTime::Time(t)| t)
}

fn contour_distance(c: &proto::Contour) -> Option<f32> {
    c.has_distance
        .map(|proto::contour::HasDistance::Distance(d)| d)
}

fn contour_color(c: &proto::Contour) -> String {
    match &c.has_color {
        Some(proto::contour::HasColor::Color(s)) => s.clone(),
        None => String::new(),
    }
}

impl Isochrone {
    /// `Isochrone(config)`: `config` is the `thor` section.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            dijkstras: Dijkstras::new(config),
            state: IsoState {
                shape_interval: 50.0,
                max_seconds: 0.0,
                max_meters: 0.0,
                isotile: None,
                inner_expansion_callback: None,
            },
        }
    }

    /// `SetInnerExpansionCallback`
    pub fn set_inner_expansion_callback(&mut self, cb: Option<ExpansionCallback>) {
        self.state.inner_expansion_callback = cb;
    }

    /// `Clear` (`Dijkstras::Clear`).
    pub fn clear(&mut self) {
        self.dijkstras.clear();
    }

    /// `Expand`: the isotile of the expansion from the request's locations.
    pub fn expand(
        &mut self,
        expansion_type: ExpansionType,
        api: &mut Api,
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
    ) -> Result<GriddedData<2>> {
        let options = api.options.clone().unwrap_or_default();
        self.state.construct_iso_tile(
            expansion_type == ExpansionType::Multimodal,
            &options,
            mode,
        )?;
        let r = self.dijkstras.expand(
            expansion_type,
            api,
            reader,
            mode_costing,
            mode,
            &mut self.state,
        );
        let grid = self
            .state
            .isotile
            .take()
            .ok_or_else(|| std_exception("No isotile"))?;
        r.map(|()| grid)
    }
}

impl IsoState {
    /// `ConstructIsoTile`
    fn construct_iso_tile(
        &mut self,
        multimodal: bool,
        options: &Options,
        mode: TravelMode,
    ) -> Result<()> {
        let contours = &options.contours;
        let max_time = max_contour(contours, contour_time);
        let has_time = max_time.and_then(contour_time).is_some();
        let max_minutes = match max_time.and_then(contour_time) {
            Some(t) => t + METRIC_PADDING,
            None => f32::MIN_POSITIVE,
        };
        let max_dist = max_contour(contours, contour_distance);
        let has_distance = max_dist.and_then(contour_distance).is_some();
        let max_km = match max_dist.and_then(contour_distance) {
            Some(d) => d + METRIC_PADDING,
            None => f32::MIN_POSITIVE,
        };

        self.max_seconds = if has_time {
            max_minutes * K_SEC_PER_MINUTE
        } else {
            max_minutes
        };
        self.max_meters = if has_distance {
            max_km * K_METERS_PER_KM
        } else {
            max_km
        };
        let mut max_distance = if multimodal {
            self.max_seconds * 70.0 * K_MPH_TO_METERS_PER_SEC
        } else if mode == TravelMode::Pedestrian {
            self.max_seconds * 5.0 * K_MPH_TO_METERS_PER_SEC
        } else if mode == TravelMode::Bicycle {
            self.max_seconds * 20.0 * K_MPH_TO_METERS_PER_SEC
        } else {
            self.max_seconds * 70.0 * K_MPH_TO_METERS_PER_SEC
        };
        max_distance = max_distance.max(self.max_meters);

        let Some(first) = options.locations.first() else {
            return Err(std_exception("No locations for the isochrone"));
        };
        let mut center_ll = loki::pbf::to_ll(first);
        let mut loc_bounds = AABB2::<PointLL>::new(
            center_ll.lng(),
            center_ll.lat(),
            center_ll.lng(),
            center_ll.lat(),
        );
        for location in &options.locations {
            loc_bounds.expand_point(&loki::pbf::to_ll(location));
        }
        let bounds_center = loc_bounds.center();
        let mut shortest_dist = center_ll.distance(&bounds_center) as f32;
        for location in &options.locations {
            let ll = loki::pbf::to_ll(location);
            let current_dist = ll.distance(&bounds_center) as f32;
            if current_dist < shortest_dist {
                shortest_dist = current_dist;
                center_ll = ll;
            }
        }

        let dlat = (f64::from(max_distance) / K_METERS_PER_DEGREE_LAT) as f32;
        let dlon = (f64::from(max_distance)
            / DistanceApproximator::<f64>::meters_per_lng_degree(center_ll.lat()))
            as f32;

        let mut grid_size = if multimodal {
            dlat / 500.0
        } else {
            dlat / 300.0
        };
        if grid_size < 0.001 {
            grid_size = 0.001;
        } else if grid_size > 0.005 {
            grid_size = 0.005;
        } else {
            let r = (grid_size * 1000.0).round() as i32;
            grid_size = r as f32 * 0.001;
        }

        self.shape_interval = (f64::from(grid_size) * K_METERS_PER_DEGREE_LAT * 0.25) as f32;

        let bounds = AABB2::<PointLL>::new(
            loc_bounds.minx() - f64::from(dlon),
            loc_bounds.miny() - f64::from(dlat),
            loc_bounds.maxx() + f64::from(dlon),
            loc_bounds.maxy() + f64::from(dlat),
        );

        let unshifted = GriddedData::<2>::new(&bounds, grid_size, [NODATA_VALUE, NODATA_VALUE]);

        // ShiftTileBounds so the location lies in the center of a cell. GriddedData cannot be
        // shifted in place here, so the grid is rebuilt on the shifted bounds.
        let grid_center = unshifted.center(unshifted.tile_id(&center_ll));
        let shift = PointLL::new(
            grid_center.lng() - center_ll.lng(),
            grid_center.lat() - center_ll.lat(),
        );
        let tb = unshifted.tile_bounds();
        let shifted_bounds = AABB2::<PointLL>::new(
            tb.minx() - shift.lng(),
            tb.miny() - shift.lat(),
            tb.maxx() - shift.lng(),
            tb.maxy() - shift.lat(),
        );
        let mut isotile =
            GriddedData::<2>::new(&shifted_bounds, grid_size, [NODATA_VALUE, NODATA_VALUE]);
        if isotile.nrows() != unshifted.nrows() || isotile.ncolumns() != unshifted.ncolumns() {
            tracing::warn!("Isochrone grid changed size when shifted");
        }

        let grid_center = isotile.center(isotile.tile_id(&center_ll));
        if (center_ll.lat() - grid_center.lat()).abs() > f64::from(0.0001f32)
            || (center_ll.lng() - grid_center.lng()).abs() > f64::from(0.0001f32)
        {
            tracing::info!(
                "Isochrone center location is not centered within a tile. Off by: {},{}",
                center_ll.lat() - grid_center.lat(),
                center_ll.lng() - grid_center.lng()
            );
        }

        for location in &options.locations {
            let tile_id = isotile.tile_id(&loki::pbf::to_ll(location));
            isotile.set_if_less_than(
                tile_id,
                &[
                    if has_time { 0.0 } else { max_minutes },
                    if has_distance { 0.0 } else { max_km },
                ],
            );
        }
        self.isotile = Some(isotile);
        Ok(())
    }

    /// `UpdateIsoTileAlongSegment`
    fn update_iso_tile_along_segment(
        &mut self,
        from: &PointLL,
        to: &PointLL,
        seconds: f32,
        meters: f32,
    ) {
        let minutes = seconds * K_MIN_PER_SEC;
        let km = meters * K_KM_PER_METER;
        let Some(isotile) = self.isotile.as_mut() else {
            return;
        };
        let tile1 = isotile.tile_id(from);
        let tile2 = isotile.tile_id(to);
        if tile1 == tile2 {
            isotile.set_if_less_than(tile1, &[minutes, km]);
        } else if isotile.are_neighbors(tile1 as u32, tile2 as u32) {
            isotile.set_if_less_than(tile1, &[minutes, km]);
            isotile.set_if_less_than(tile2, &[minutes, km]);
        } else {
            let tiles: Vec<i32> = isotile.intersect(&[*from, *to]).into_keys().collect();
            for t in tiles {
                isotile.set_if_less_than(t, &[minutes, km]);
            }
        }
    }

    /// `UpdateIsoTile`. `node_tile` is the tile of `pred`'s end node, which usually holds
    /// `pred` too.
    #[allow(clippy::too_many_arguments)]
    fn update_iso_tile(
        &mut self,
        pred: &EdgeLabel,
        reader: &GraphReader,
        node_tile: &Arc<GraphTile>,
        edgestatus: &crate::edgestatus::EdgeStatus,
        ll: &PointLL,
        secs0: f32,
        dist0: f32,
    ) -> Result<()> {
        let fetched_pred = OnceCell::new();
        let fetched_end = OnceCell::new();
        let pred_tile = if pred.edgeid().tile_base() == node_tile.id() {
            Some(node_tile)
        } else {
            fetched_pred
                .get_or_init(|| reader.get_graph_tile(pred.edgeid().tile_base()))
                .as_ref()
        };
        let (opp, t2) = match pred_tile {
            Some(t) => reader.get_opposing_edge_id_in(pred.edgeid(), t, &fetched_end),
            None => (GraphId::INVALID, None),
        };
        let es = edgestatus.get(opp, 0);
        if es.set() == crate::edgestatus::EdgeSet::Permanent && !pred.origin() {
            return Ok(());
        }

        let Some(tile) = pred_tile else {
            return Ok(());
        };
        let edge = *tile
            .directededge(pred.edgeid().id() as usize)
            .map_err(std_error)?;

        if edge.is_transit_line() || edge.use_type() == Use::Ferry {
            return Ok(());
        }

        let secs1 = pred.cost().secs;
        let dist1 = pred.path_distance() as f32;

        let len = if pred.origin() {
            pred.path_distance()
        } else {
            edge.length()
        };
        if (len as f32) < self.shape_interval * 1.5 {
            let Some(t2) = t2 else {
                return Err(std_exception("Opposing edge tile not found"));
            };
            let opp_edge = *t2.directededge(opp.id() as usize).map_err(std_error)?;
            let mut ll0 = tile.node_ll(opp_edge.endnode()).map_err(std_error)?;
            if pred.origin() {
                let mut shape = tile
                    .edgeinfo(&edge)
                    .map_err(std_error)?
                    .shape()
                    .map_err(std_error)?;
                if !edge.forward() {
                    shape.reverse();
                }
                let origin_shape = origin_edge_shape(&shape, f64::from(pred.path_distance()));
                if let Some(front) = origin_shape.first() {
                    ll0 = *front;
                }
            }
            self.update_iso_tile_along_segment(&ll0, ll, secs1, dist1);
            return Ok(());
        }

        let shape = tile
            .edgeinfo(&edge)
            .map_err(std_error)?
            .shape()
            .map_err(std_error)?;
        let mut resampled = resample_polyline(&shape, edge.length() as f32, self.shape_interval);
        if !edge.forward() {
            resampled.reverse();
        }
        if pred.origin() {
            resampled = origin_edge_shape(&resampled, f64::from(pred.path_distance()));
        }

        let mut seconds = secs0;
        let mut meters = dist0;
        let steps = resampled.len().wrapping_sub(1) as f32;
        let delta_seconds = (secs1 - secs0) / steps;
        let delta_meters = (dist1 - dist0) / steps;
        for w in resampled.windows(2) {
            seconds += delta_seconds;
            meters += delta_meters;
            self.update_iso_tile_along_segment(&w[0], &w[1], seconds, meters);
        }
        Ok(())
    }
}

impl DijkstrasHooks for IsoState {
    fn expanding_node(&mut self, ctx: &ExpandingNodeCtx<'_>) {
        let secs0 = ctx.previous.map_or(0.0, |p| p.cost().secs);
        let dist0 = ctx.previous.map_or(0.0, |p| p.path_distance() as f32);
        let ll = ctx.node.latlng(ctx.tile.header().base_ll());
        if let Err(e) = self.update_iso_tile(
            ctx.current,
            ctx.reader,
            ctx.tile,
            ctx.edgestatus,
            &ll,
            secs0,
            dist0,
        ) {
            tracing::error!("{}", e);
        }
    }

    fn should_expand(
        &mut self,
        _reader: &GraphReader,
        pred: &EdgeLabel,
        previous: Option<&EdgeLabel>,
        route_type: ExpansionType,
        expansion_callback: &mut Option<ExpansionCallback>,
    ) -> Result<ExpansionRecommendation> {
        if route_type == ExpansionType::Multimodal && pred.cost().cost > self.max_seconds * 2.0 {
            return Ok(ExpansionRecommendation::PruneExpansion);
        }
        let time = previous.map_or(0.0, |p| p.cost().secs);
        let dist = previous.map_or(0, EdgeLabel::path_distance);

        let recommendation = if time > self.max_seconds && dist as f32 > self.max_meters {
            ExpansionRecommendation::PruneExpansion
        } else {
            ExpansionRecommendation::ContinueExpansion
        };

        let padding_secs = METRIC_PADDING * K_SECONDS_PER_MINUTE as f32;
        let padding_meters = METRIC_PADDING * K_METERS_PER_KM;
        if self.inner_expansion_callback.is_some()
            && (time <= self.max_seconds - padding_secs
                || dist as f32 <= self.max_meters - padding_meters)
        {
            if expansion_callback.is_none() {
                expansion_callback.clone_from(&self.inner_expansion_callback);
            }
        } else if expansion_callback.is_some() {
            *expansion_callback = None;
        }
        Ok(recommendation)
    }

    fn expansion_hints(&self) -> (u32, u32) {
        (20000, K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS)
    }
}

// ---------------------------------------------------------------------------------------------
// isochrone_action.cc
// ---------------------------------------------------------------------------------------------

/// The result of `thor_worker_t::isochrones` before serialization.
#[derive(Debug, Clone)]
pub struct IsochroneResult {
    /// `(metric index, value, metric name, color)` per requested contour metric
    pub intervals: Vec<ContourInterval>,
    pub grid: GriddedData<2>,
}

/// `thor_worker_t::isochrones` from `parse_costing` on: `mode_costing`/`mode` are the request's
/// costings. Returns `None` for an `/expansion` request.
pub fn isochrones(
    isochrone_gen: &mut Isochrone,
    request: &mut Api,
    reader: &GraphReader,
    mode_costing: &mut ModeCosting,
    mode: TravelMode,
) -> Result<Option<IsochroneResult>> {
    crate::worker::ThorWorker::adjust_locations(request);
    let options = request.options.get_or_insert_with(Options::default);
    let costing = sif::parse::costing_enum_name_i32(options.costing_type);

    let mut intervals: Vec<ContourInterval> = Vec::new();
    for contour in &options.contours {
        if let Some(t) = contour_time(contour) {
            intervals.push((0, t, "time".to_string(), contour_color(contour)));
        }
        if let Some(d) = contour_distance(contour) {
            intervals.push((1, d, "distance".to_string(), contour_color(contour)));
        }
    }

    if !options.has_generalize_case() {
        options.has_generalize = Some(proto::options::HasGeneralize::Generalize(
            K_OPTIMAL_GENERALIZATION,
        ));
    }

    let reverse =
        options.reverse || options.date_time_type == proto::options::DateTimeType::ArriveBy as i32;
    let expansion_type = if costing == "multimodal" || costing == "transit" {
        ExpansionType::Multimodal
    } else if reverse {
        ExpansionType::Reverse
    } else {
        ExpansionType::Forward
    };
    let action = options.action;
    let grid = isochrone_gen.expand(expansion_type, request, reader, mode_costing, mode)?;

    if action == proto::options::Action::Expansion as i32 {
        return Ok(None);
    }
    Ok(Some(IsochroneResult { intervals, grid }))
}

impl crate::worker::ThorWorker {
    /// `isochrones` up to serialization (`tyr::serializeIsochrones` is tyr's). Returns `None`
    /// for an `/expansion` request.
    ///
    /// # Errors
    /// Costing errors and the errors of the expansion.
    pub fn isochrones(&mut self, request: &mut Api) -> Result<Option<IsochroneResult>> {
        let start = std::time::Instant::now();
        let r = (|| {
            self.parse_costing(request)?;
            isochrones(
                &mut self.isochrone_gen,
                request,
                &self.reader,
                &mut self.mode_costing,
                self.mode,
            )
        })();
        Self::record_latency(request, start);
        r
    }
}

// ---------------------------------------------------------------------------------------------
// isochrone_serializer.cc (data part)
// ---------------------------------------------------------------------------------------------

/// `GenerateContours` with the request's `polygons`, `denoise` and `generalize`. `intervals`
/// are sorted in place like the C++ (larger first).
#[must_use]
pub fn generate_contours(
    options: &Options,
    intervals: &mut [ContourInterval],
    grid: &GriddedData<2>,
) -> Contours {
    grid.generate_contours(
        intervals,
        options.polygons,
        options.denoise(),
        if options.has_generalize_case() {
            options.generalize()
        } else {
            0.0
        },
    )
}

/// `GroupContours`: with polygons, each exterior ring (positive area) followed by the inner
/// rings that lie in it; otherwise one group per ring. Returns indices into `contours`.
#[must_use]
pub fn group_contours(polygons: bool, contours: &Feature) -> Vec<Vec<usize>> {
    let mut results: Vec<Vec<usize>> = Vec::new();
    if !polygons || contours.len() < 2 {
        return (0..contours.len()).map(|i| vec![i]).collect();
    }

    let mut inner: Vec<usize> = Vec::new();
    for (i, c) in contours.iter().enumerate() {
        if polygon_area(c) > 0.0 {
            results.push(vec![i]);
        } else {
            inner.push(i);
        }
    }

    if results.len() == 1 {
        results[0].extend(inner);
        return results;
    }

    for i in inner {
        let Some(inner_pt) = contours[i].first() else {
            continue;
        };
        let mut found_exterior = false;
        for j in (0..results.len()).rev() {
            let ext = &contours[results[j][0]];
            if point_in_poly(inner_pt, ext) {
                results[j].push(i);
                found_exterior = true;
                break;
            }
        }
        if !found_exterior {
            tracing::warn!("No exterior ring contour found for inner contour.");
        }
    }
    results
}

/// `serializeIsochronePbf` up to `serializePbf`: fills `request.isochrone`.
pub fn fill_isochrone_pbf(request: &mut Api, intervals: &[ContourInterval], contours: &Contours) {
    let isochrone = request.isochrone.get_or_insert_with(Default::default);
    for (contour, interval) in contours.iter().zip(intervals) {
        let mut interval_pbf = proto::isochrone::Interval {
            metric: if interval.2 == "time" {
                proto::isochrone::MetricType::Time as i32
            } else {
                proto::isochrone::MetricType::Distance as i32
            },
            metric_value: interval.1,
            contours: Vec::new(),
        };
        for feature in contour {
            for group in group_contours(true, feature) {
                let mut contour_pbf = proto::isochrone::Contour::default();
                for ring in group {
                    let mut geom = proto::isochrone::Geometry::default();
                    for p in &feature[ring] {
                        geom.coords.push((p.lng() * 1e6).round() as i32);
                        geom.coords.push((p.lat() * 1e6).round() as i32);
                    }
                    contour_pbf.geometries.push(geom);
                }
                interval_pbf.contours.push(contour_pbf);
            }
        }
        isochrone.intervals.push(interval_pbf);
    }
}

/// `getIntervalColor`: the contour's color, or one computed from its index.
#[must_use]
pub fn interval_color(intervals: &[ContourInterval], interval_idx: usize) -> String {
    if !intervals[interval_idx].3.is_empty() {
        return format!("#{}", intervals[interval_idx].3);
    }
    let h = interval_idx as f32 * (150.0 / intervals.len() as f32);
    let c = 0.5f32;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = 0.25f32;
    let color = if h < 60.0 {
        (m + c, m + x, m)
    } else if h < 120.0 {
        (m + x, m + c, m)
    } else {
        (m, m + c, m + x)
    };
    format!(
        "#{:x}{:x}{:x}",
        (color.0 * 255.0 + 0.5) as i32,
        (color.1 * 255.0 + 0.5) as i32,
        (color.2 * 255.0 + 0.5) as i32
    )
}
