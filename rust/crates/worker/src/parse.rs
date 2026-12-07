//! Port of `ParseApi` and `from_json` of `src/worker.cc`: fills (or, for a protobuf request,
//! validates) `Api.options` with every request parameter, its defaults and its warnings.
//!
//! rapidjson asserts throw `std::logic_error` in Valhalla (`rapidjson_fwd.h`); the type checks
//! of the `Get*` calls reproduce them as [`Error::Std`] carrying the stringified assertion.

use std::collections::HashSet;

use baldr::attributes_controller::K_EDGE_TAGGED_VALUES;
use baldr::{K_ALLOW_ALL, K_ALLOW_NONE, K_CURRENT_FLOW_MASK, K_MAX_LEVEL, K_PREDICTED_FLOW_MASK};
use errors::ValhallaError;
use midgard::PointLL;
use midgard::encoded::{Shape5Decoder, decode};
use midgard::util::circular_range_clamp;
use proto::costing::Type as CostingType;
use proto::location::Type as LocationType;
use proto::options::{Action, DateTimeType, Format};
use proto::{
    Api, CodedDescription, Contour, Costing, DirectionsType, LatLng, Levels, LinearFeatureCost,
    Location, Options, Ring, RoadClass, SearchFilter, ShapeFormat,
};
use serde_json::{Map, Value};
use sif::json::{get, get_optional};
use sif::{CostingExt, OptionsExt as _};

use crate::conversions::{
    K_ACCESS_RESTRICTION_LAYER_NAME, K_EDGE_LAYER_NAME, K_INCIDENT_LAYER_NAME, K_NODE_LAYER_NAME,
    K_SHORTCUT_LAYER_NAME, costing_enum_name, costing_enum_parse, directions_type_enum_parse,
    filter_action_enum_parse, location_type_enum_parse, options_action_enum_parse,
    options_expansion_action_enum_parse, options_expansion_properties_enum_parse,
    options_format_enum_parse, options_reverse_time_tracking_enum_parse, preferred_side_enum_parse,
    road_class_enum_parse, shape_match_enum_parse,
};
use crate::pbf::{ContourExt, LatLngExt, LocationExt, OptionsExt, SearchFilterExt, TileExt};
use crate::{Error, Result, add_warning};

/// The `Content-type` a protobuf request is sent with.
pub const PBF_CONTENT_TYPE: &str = "application/x-protobuf";

const K_MAX_ELEVATION_INTERVAL: f32 = 1000.0;
const MAX_HEIGHT_PRECISION: u32 = 2;

/// `std::min`, which keeps a NaN first argument.
fn std_min(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `std::max`, which keeps a NaN first argument.
fn std_max(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// The rapidjson assertion a type-checked `Get*` raises.
fn assert_failed(expr: &str) -> Error {
    Error::Std(expr.to_string())
}

fn get_number(v: &Value) -> Result<f64> {
    v.as_f64().ok_or_else(|| assert_failed("IsNumber()"))
}

fn get_float(v: &Value) -> Result<f32> {
    get_number(v).map(|d| d as f32)
}

fn get_array(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| assert_failed("IsArray()"))
}

fn get_object(v: &Value) -> Result<&Map<String, Value>> {
    v.as_object().ok_or_else(|| assert_failed("IsObject()"))
}

fn get_string(v: &Value) -> Result<&str> {
    v.as_str().ok_or_else(|| assert_failed("IsString()"))
}

/// `obj[name]` of a missing member asserts `false`.
fn member<'a>(obj: &'a Map<String, Value>, name: &str) -> Result<&'a Value> {
    obj.get(name).ok_or_else(|| assert_failed("false"))
}

fn index(arr: &[Value], i: usize) -> Result<&Value> {
    arr.get(i)
        .ok_or_else(|| assert_failed("index < data_.a.size"))
}

/// `rapidjson::get_optional<rapidjson::Value::ConstArray>`.
fn get_array_optional<'a>(v: &'a Value, source: &str) -> Option<&'a Vec<Value>> {
    v.pointer(source).and_then(Value::as_array)
}

/// rapidjson's `IsFloat()`: a number parsed as a double that fits a float.
fn is_float(v: &Value) -> bool {
    v.as_number().is_some_and(serde_json::Number::is_f64)
        && v.as_f64().is_some_and(|d| {
            (-3.402_823_466_385_288_6e38..=3.402_823_466_385_288_6e38).contains(&d)
        })
}

/// `rapidjson::SetValueByPointer(doc, pointer, value)` for object paths, creating (or turning
/// into objects) the parents on the way.
fn set_value_by_pointer(doc: &mut Value, pointer: &str, value: Value) {
    let mut cur = doc;
    let tokens: Vec<&str> = pointer.split('/').skip(1).collect();
    for (i, token) in tokens.iter().enumerate() {
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let obj = cur.as_object_mut().expect("made an object above");
        if i + 1 == tokens.len() {
            obj.insert((*token).to_string(), value);
            return;
        }
        cur = obj.entry((*token).to_string()).or_insert(Value::Null);
    }
}

fn lng_clamp(lng: f64) -> f64 {
    circular_range_clamp(lng, -180.0, 180.0).unwrap_or(lng)
}

fn latlng_of(lng: f64, lat: f64) -> LatLng {
    let mut ll = LatLng::default();
    ll.set_lng(lng);
    ll.set_lat(lat);
    ll
}

fn is_format_supported(action: i32, format: i32) -> bool {
    const fn bit(a: Action) -> u16 {
        1 << (a as u16)
    }
    const SUPPORT: [u16; 6] = [
        // json
        0xFFFF,
        // gpx
        bit(Action::Route) | bit(Action::OptimizedRoute) | bit(Action::TraceRoute),
        // osrm
        bit(Action::Route)
            | bit(Action::OptimizedRoute)
            | bit(Action::TraceRoute)
            | bit(Action::TraceAttributes)
            | bit(Action::Locate)
            | bit(Action::Status)
            | bit(Action::SourcesToTargets)
            | bit(Action::Expansion),
        // pbf
        bit(Action::Route)
            | bit(Action::OptimizedRoute)
            | bit(Action::TraceRoute)
            | bit(Action::Centroid)
            | bit(Action::TraceAttributes)
            | bit(Action::Status)
            | bit(Action::SourcesToTargets)
            | bit(Action::Isochrone)
            | bit(Action::Expansion),
        // geotiff
        bit(Action::Isochrone),
        // mvt
        bit(Action::Tile),
    ];
    if Action::try_from(action).is_err() {
        return false;
    }
    usize::try_from(format)
        .ok()
        .and_then(|f| SUPPORT.get(f))
        .is_some_and(|mask| mask & (1 << action) != 0)
}

fn parse_exclude_layers(
    exclude_layers: Option<&Value>,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
) {
    const SUPPORTED: [&str; 5] = [
        K_EDGE_LAYER_NAME,
        K_NODE_LAYER_NAME,
        K_SHORTCUT_LAYER_NAME,
        K_ACCESS_RESTRICTION_LAYER_NAME,
        K_INCIDENT_LAYER_NAME,
    ];
    let Some(layers) = exclude_layers.and_then(Value::as_array) else {
        return;
    };
    for lyr in layers {
        if let Some(name) = lyr.as_str()
            && SUPPORTED.contains(&name)
        {
            options
                .tile_options
                .get_or_insert_with(Default::default)
                .exclude_layers
                .push(name.to_string());
            continue;
        }
        add_warning(warnings, 212, lyr.as_str().unwrap_or("not a string"));
    }
}

/// `add_date_to_locations`: pushes the request date time down into the locations; returns
/// whether any location now has one.
fn add_date_to_locations(options: &Options, locations: &mut [Location], node: &str) -> bool {
    if options.has_date_time_case() && !locations.is_empty() {
        let dt = options.date_time_type;
        if options.action == Action::SourcesToTargets as i32 {
            let wanted = if dt == DateTimeType::ArriveBy as i32 {
                "targets"
            } else {
                "sources"
            };
            if node == wanted {
                for loc in locations.iter_mut() {
                    loc.date_time = if dt == DateTimeType::Current as i32 {
                        "current".to_string()
                    } else {
                        options.date_time()
                    };
                }
            }
        } else if dt == DateTimeType::Current as i32 {
            locations[0].date_time = "current".to_string();
        } else if dt == DateTimeType::DepartAt as i32 {
            locations[0].date_time = options.date_time();
        } else if dt == DateTimeType::ArriveBy as i32 {
            let last = locations.len() - 1;
            locations[last].date_time = options.date_time();
        } else if dt == DateTimeType::Invariant as i32 {
            for loc in locations.iter_mut() {
                loc.date_time = options.date_time();
            }
        }
    }
    locations.iter().any(|l| !l.date_time.is_empty())
}

/// `parse_ring`: a protobuf ring is validated, a json one is parsed from `coord_array`.
fn parse_ring(ring: &mut Ring, coord_array: &Value) -> Result<()> {
    if !ring.coords.is_empty() {
        if ring.coords.len() < 2 {
            return Err(Error::Std(
                "Polygon coordinates must consist of [Lon, Lat] arrays.".into(),
            ));
        }
        for coord in &mut ring.coords {
            if !coord.has_lat_case() || !coord.has_lng_case() {
                return Err(Error::Std(
                    "Polygon coordinates must consist of [Lon, Lat] arrays.".into(),
                ));
            }
            coord.set_lng(lng_clamp(coord.lng()));
            if coord.lat() < -90.0 || coord.lat() > 90.0 {
                return Err(Error::Std(
                    "Latitude must be in the range [-90, 90] degrees".into(),
                ));
            }
        }
        return Ok(());
    }

    for coords in get_array(coord_array)? {
        let coords = get_array(coords)?;
        if coords.len() < 2 {
            return Err(Error::Std(
                "Polygon coordinates must consist of [Lon, Lat] arrays.".into(),
            ));
        }
        let lon = lng_clamp(get_number(&coords[0])?);
        let lat = get_number(&coords[1])?;
        if !(-90.0..=90.0).contains(&lat) {
            return Err(Error::Std(
                "Latitude must be in the range [-90, 90] degrees".into(),
            ));
        }
        ring.coords.push(latlng_of(lon, lat));
    }
    Ok(())
}

/// What `parse_location` reads from the request besides the location.
struct LocationCtx<'a> {
    action: i32,
    costing_type: i32,
    ignore_closures: Option<bool>,
    warnings: &'a mut Vec<CodedDescription>,
}

#[allow(clippy::too_many_lines)]
fn parse_location(
    location: &mut Location,
    r_loc: &Value,
    ctx: &mut LocationCtx<'_>,
    is_last_loc: bool,
) -> Result<()> {
    let ll = location.ll.unwrap_or_default();
    let mut lat = get_optional::<f64>(r_loc, "/lat");
    if location.ll.is_some() && ll.has_lat_case() {
        lat = Some(ll.lat());
    }
    let lat = lat.ok_or_else(|| Error::Std("lat is missing".into()))?;
    if !(-90.0..=90.0).contains(&lat) {
        return Err(Error::Std(
            "Latitude must be in the range [-90, 90] degrees".into(),
        ));
    }
    let mut lon = get_optional::<f64>(r_loc, "/lon");
    if location.ll.is_some() && ll.has_lng_case() {
        lon = Some(ll.lng());
    }
    let lon = lng_clamp(lon.ok_or_else(|| Error::Std("lon is missing".into()))?);
    let ll = location.ll.get_or_insert_with(Default::default);
    ll.set_lat(lat);
    ll.set_lng(lon);

    // trace attributes does not support legs or breaks at discontinuities
    let stop_type_json = get_optional::<String>(r_loc, "/type");
    if ctx.action == Action::TraceAttributes as i32 {
        location.r#type = LocationType::KVia as i32;
    } else if let Some(t) = stop_type_json {
        location.r#type = location_type_enum_parse(&t).unwrap_or(LocationType::KBreak) as i32;
    } else if ctx.action == Action::TraceRoute as i32 && !location.has_time_case() {
        location.r#type = LocationType::KVia as i32;
    }

    if let Some(name) = get_optional::<String>(r_loc, "/name") {
        location.name = name;
    }
    if let Some(street) = get_optional::<String>(r_loc, "/street") {
        location.street = street;
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/street_radius") {
        location.street_radius = v;
    }
    if let Some(v) = get_optional::<f32>(r_loc, "/street_threshold") {
        location.street_threshold = v;
    }
    if let Some(v) = get_optional::<String>(r_loc, "/date_time") {
        location.date_time = v;
    }
    if let Some(v) = get_optional::<i32>(r_loc, "/heading") {
        location.set_heading(v as u32);
    }
    if let Some(v) = get_optional::<i32>(r_loc, "/heading_tolerance") {
        location.set_heading_tolerance(v as u32);
    }
    if let Some(v) = get_optional::<i32>(r_loc, "/preferred_layer") {
        location.set_preferred_layer(v);
    }
    if let Some(v) = get_optional::<f32>(r_loc, "/node_snap_tolerance") {
        location.set_node_snap_tolerance((v as i64) as u32);
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/minimum_reachability") {
        location.set_minimum_reachability(v);
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/radius") {
        location.set_radius(v);
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/accuracy") {
        location.set_accuracy(v);
    }
    let time = get::<f64>(
        r_loc,
        "/time",
        if location.has_time_case() {
            location.time()
        } else {
            -1.0
        },
    );
    location.set_time(time);
    let rank_candidates = get::<bool>(r_loc, "/rank_candidates", !location.skip_ranking_candidates);
    location.skip_ranking_candidates = !rank_candidates;
    if let Some(side) =
        get_optional::<String>(r_loc, "/preferred_side").and_then(|s| preferred_side_enum_parse(&s))
    {
        location.preferred_side = side as i32;
    }
    let display = location.display_ll.unwrap_or_default();
    let mut dlat = get_optional::<f64>(r_loc, "/display_lat");
    if location.display_ll.is_some() && display.has_lat_case() {
        dlat = Some(display.lat());
    }
    let mut dlon = get_optional::<f64>(r_loc, "/display_lon");
    if location.display_ll.is_some() && display.has_lng_case() {
        dlon = Some(display.lng());
    }
    match (dlat, dlon) {
        (Some(dlat), Some(dlon)) if (-90.0..=90.0).contains(&dlat) => {
            let d = location.display_ll.get_or_insert_with(Default::default);
            d.set_lat(dlat);
            d.set_lng(lng_clamp(dlon));
        }
        _ => location.display_ll = None,
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/search_cutoff") {
        location.set_search_cutoff(v);
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/street_side_tolerance") {
        location.set_street_side_tolerance(v);
    }
    if let Some(v) = get_optional::<u32>(r_loc, "/street_side_max_distance") {
        location.set_street_side_max_distance(v);
    }
    if let Some(rc) =
        get_optional::<String>(r_loc, "/street_side_cutoff").and_then(|s| road_class_enum_parse(&s))
    {
        location.set_street_side_cutoff(rc as i32);
    }

    let mut exclude_closures = None;
    if let Some(search_filter) = r_loc.pointer("/search_filter") {
        let sf = location.search_filter.get_or_insert_with(Default::default);
        let min_rc = get::<String>(search_filter, "/min_road_class", "service_other".into());
        if let Some(rc) = road_class_enum_parse(&min_rc) {
            sf.set_min_road_class(rc as i32);
        }
        let max_rc = get::<String>(search_filter, "/max_road_class", "motorway".into());
        if let Some(rc) = road_class_enum_parse(&max_rc) {
            sf.set_max_road_class(rc as i32);
        }
        sf.exclude_tunnel = get::<bool>(search_filter, "/exclude_tunnel", false);
        sf.exclude_bridge = get::<bool>(search_filter, "/exclude_bridge", false);
        sf.exclude_toll = get::<bool>(search_filter, "/exclude_toll", false);
        sf.exclude_ramp = get::<bool>(search_filter, "/exclude_ramp", false);
        sf.exclude_ferry = get::<bool>(search_filter, "/exclude_ferry", false);
        sf.exclude_restricted = get::<bool>(search_filter, "/exclude_restricted", false);
        sf.set_level(get::<f32>(search_filter, "/level", K_MAX_LEVEL));
        if let Some(v) = get_optional::<bool>(search_filter, "/exclude_steps") {
            sf.set_exclude_steps(v);
        }
        exclude_closures = get_optional::<bool>(search_filter, "/exclude_closures");
    } else if let Some(sf) = location.search_filter.as_mut() {
        if sf.has_min_road_class_case() && RoadClass::try_from(sf.min_road_class()).is_err() {
            sf.clear_min_road_class();
        }
        if sf.has_max_road_class_case() && RoadClass::try_from(sf.max_road_class()).is_err() {
            sf.clear_max_road_class();
        }
        if sf.has_exclude_closures_case() {
            exclude_closures = Some(sf.exclude_closures());
        }
    }

    // if you specified both of these they may contradict so we throw up our hands
    if ctx.ignore_closures.is_some() && exclude_closures.is_some() {
        return Err(ValhallaError::from_code(143).into());
    }
    let sf: &mut SearchFilter = location.search_filter.get_or_insert_with(Default::default);
    // ignore_closures takes precedence
    sf.set_exclude_closures(
        ctx.ignore_closures
            .map_or_else(|| exclude_closures.unwrap_or(true), |i| !i),
    );
    if !sf.has_min_road_class_case() {
        sf.set_min_road_class(RoadClass::KServiceOther as i32);
    }
    if !sf.has_max_road_class_case() {
        sf.set_max_road_class(RoadClass::KMotorway as i32);
    }
    if !sf.has_level_case() {
        sf.set_level(K_MAX_LEVEL);
    }
    if !sf.has_exclude_steps_case() {
        sf.set_exclude_steps(ctx.costing_type == CostingType::Bicycle as i32);
    }

    let waiting_secs = get::<f32>(r_loc, "/waiting", 0.0);
    if location.r#type == LocationType::KBreak as i32
        || location.r#type == LocationType::KBreakThrough as i32
    {
        // waiting time is 0 on the origin and the destination
        let loc_idx = location
            .correlation
            .as_ref()
            .map_or(0, |c| c.original_index);
        location.waiting_secs = if loc_idx == 0 || is_last_loc || waiting_secs < 0.0 {
            0.0
        } else {
            waiting_secs
        };
    } else if waiting_secs != 0.0 {
        add_warning(ctx.warnings, 203, "");
    }
    Ok(())
}

/// Which list of `Options` a location node fills.
fn locations_of<'a>(options: &'a mut Options, node: &str) -> Option<&'a mut Vec<Location>> {
    Some(match node {
        "locations" => &mut options.locations,
        "shape" => &mut options.shape,
        "trace" => &mut options.trace,
        "sources" => &mut options.sources,
        "targets" => &mut options.targets,
        "exclude_locations" | "avoid_locations" => &mut options.exclude_locations,
        _ => return None,
    })
}

/// `parse_locations`: parses (json) or validates (pbf) the locations of `node`, failing with
/// `location_parse_error_code` for anything but a `valhalla_exception_t`.
fn parse_locations(
    doc: &Value,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
    node: &str,
    location_parse_error_code: u32,
    ignore_closures: Option<bool>,
    had_date_time: &mut bool,
) -> Result<()> {
    let Some(slot) = locations_of(options, node) else {
        return Ok(());
    };
    let mut locations = std::mem::take(slot);
    let mut ctx = LocationCtx {
        action: options.action,
        costing_type: options.costing_type,
        ignore_closures,
        warnings,
    };

    let result = (|| -> Result<Option<bool>> {
        let mut filter_closures = true;
        let mut loc_had_time = false;
        if let Some(request_locations) = get_array_optional(doc, &format!("/{node}")) {
            let last_loc_idx = request_locations.len() as i64 - 1;
            for r_loc in request_locations {
                locations.push(Location::default());
                let loc_idx = locations.len() - 1;
                let loc = &mut locations[loc_idx];
                loc.correlation
                    .get_or_insert_with(Default::default)
                    .original_index = loc_idx as u32;
                parse_location(loc, r_loc, &mut ctx, loc_idx as i64 == last_loc_idx)?;
                loc_had_time = loc_had_time || !loc.date_time.is_empty();
                // any location allowing closures turns the costing's closure filter off
                filter_closures = filter_closures
                    && loc
                        .search_filter
                        .as_ref()
                        .is_some_and(SearchFilterExt::exclude_closures);
            }
        } else if !locations.is_empty() {
            let last = locations.len() - 1;
            for (i, loc) in locations.iter_mut().enumerate() {
                loc.correlation
                    .get_or_insert_with(Default::default)
                    .original_index = i as u32;
                parse_location(loc, &Value::Null, &mut ctx, i == last)?;
                loc_had_time = loc_had_time || !loc.date_time.is_empty();
                filter_closures = filter_closures
                    && loc
                        .search_filter
                        .as_ref()
                        .is_some_and(SearchFilterExt::exclude_closures);
            }
        }
        if locations.is_empty() {
            return Ok(None);
        }
        // first and last locations get the default type of break no matter what
        locations[0].r#type = LocationType::KBreak as i32;
        let last = locations.len() - 1;
        locations[last].r#type = LocationType::KBreak as i32;
        // push the date time information down into the locations
        if !loc_had_time {
            *had_date_time = add_date_to_locations(options, &mut locations, node) || *had_date_time;
        }
        *had_date_time = loc_had_time || *had_date_time;
        Ok(Some(filter_closures))
    })();

    *locations_of(options, node).expect("node checked above") = locations;
    match result {
        Ok(None) => Ok(()),
        Ok(Some(filter_closures)) => {
            // a location allowing closures lets the costing through closed roads, loki's
            // search filter then decides per location
            for costing in options.costings.values_mut() {
                costing.set_filter_closures(filter_closures);
            }
            Ok(())
        }
        Err(Error::Valhalla(e)) => Err(Error::Valhalla(e)),
        Err(Error::Std(_)) => Err(ValhallaError::from_code(location_parse_error_code).into()),
    }
}

fn parse_contours(doc: &Value, contours: &mut Vec<Contour>) -> Result<()> {
    if let Some(json_contours) = get_array_optional(doc, "/contours") {
        for json_contour in json_contours {
            let mut contour = Contour::default();
            if let Some(t) = get_optional::<f32>(json_contour, "/time") {
                contour.set_time(t);
            }
            if let Some(d) = get_optional::<f32>(json_contour, "/distance") {
                contour.set_distance(d);
            }
            if let Some(color) = get_optional::<String>(json_contour, "/color") {
                contour.set_color(color);
            }
            contours.push(contour);
        }
    }
    if contours
        .iter()
        .any(|c| !c.has_time_case() && !c.has_distance_case())
    {
        return Err(ValhallaError::from_code(111).into());
    }
    Ok(())
}

/// `parse_recostings`: all named costings to recost a path with, from json or pbf.
fn parse_recostings(
    doc: &Value,
    key: &str,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
) -> Result<()> {
    let mut names = HashSet::new();
    let mut check_name = |recosting: &Costing| -> Result<()> {
        if recosting.has_name.is_none() {
            Err(ValhallaError::from_code(127).into())
        } else if !names.insert(recosting.name().to_string()) {
            Err(ValhallaError::from_code(128).into())
        } else {
            Ok(())
        }
    };

    if let Some(recostings) = doc.pointer("/recostings").and_then(Value::as_array) {
        for i in 0..recostings.len() {
            let key = format!("/recostings/{i}");
            options.recostings.push(Costing::default());
            let recosting = options.recostings.last_mut().expect("pushed above");
            sif::parse_costing(doc, &key, recosting, warnings, None)?;
            check_name(recosting)?;
        }
    } else {
        for recosting in &mut options.recostings {
            check_name(recosting)?;
            let t = CostingType::try_from(recosting.r#type)
                .map_err(|_| Error::Std("Unknown costing".into()))?;
            sif::parse_costing(doc, key, recosting, warnings, Some(t))?;
        }
    }
    Ok(())
}

/// `parse_xyz`: the `/tile` coordinates.
fn parse_xyz(doc: &Value, options: &mut Options) -> Result<()> {
    let tile = options.tile_xyz.get_or_insert_with(Default::default);
    let vt_z = get::<u32>(
        doc,
        "/tile/z",
        if tile.has_z_case() {
            tile.z()
        } else {
            u32::MAX
        },
    );
    let mut throws = vt_z == u32::MAX || vt_z > 30;
    if !throws {
        tile.set_z(vt_z);
        let max_coord = 1u32 << vt_z;
        let vt_x = get::<u32>(
            doc,
            "/tile/x",
            if tile.has_x_case() {
                tile.x()
            } else {
                u32::MAX
            },
        );
        let vt_y = get::<u32>(
            doc,
            "/tile/y",
            if tile.has_y_case() {
                tile.y()
            } else {
                u32::MAX
            },
        );
        throws = vt_x == u32::MAX || vt_y == u32::MAX;
        if !throws {
            if vt_x >= max_coord || vt_y >= max_coord {
                throws = true;
            }
            tile.set_x(vt_x);
            tile.set_y(vt_y);
        }
    }
    if throws {
        return Err(ValhallaError::from_code(174).into());
    }
    Ok(())
}

/// `AllowTypes_Parse`
fn allow_types_parse(obj: &Map<String, Value>) -> u32 {
    let mut mask = K_ALLOW_NONE;
    if let Some(types) = obj.get("allow_types").and_then(Value::as_array) {
        for t in types.iter().filter_map(Value::as_str) {
            if t == "all" {
                mask |= K_ALLOW_ALL;
            }
        }
    }
    mask
}

fn shape_point(lng: f64, lat: f64) -> Location {
    Location {
        ll: Some(latlng_of(lng, lat)),
        ..Default::default()
    }
}

fn parse_line_geojson(json_feat: &Value, line_feat: &mut LinearFeatureCost) -> Result<()> {
    let json_obj = get_object(json_feat)?;
    let geometry = get_object(member(json_obj, "geometry")?)?;
    for coords_j in get_array(member(geometry, "coordinates")?)? {
        let coords = get_array(coords_j)?;
        let lng = get_float(index(coords, 0)?)?;
        let lat = get_float(index(coords, 1)?)?;
        line_feat
            .shape
            .push(shape_point(f64::from(lng), f64::from(lat)));
    }
    let props = get_object(member(json_obj, "properties")?)?;
    line_feat.cost_factor = match props.get("factor") {
        Some(f) => f64::from(get_float(f)?),
        None => 1.0,
    };
    line_feat.allow_types = allow_types_parse(props);
    Ok(())
}

fn parse_line(json_feat: &Value, line_feat: &mut LinearFeatureCost) -> Result<()> {
    let json_obj = get_object(json_feat)?;
    let shape = get_string(member(json_obj, "shape")?)?;
    let mut lazy_shape = Shape5Decoder::<PointLL>::new(shape.as_bytes());
    while !lazy_shape.empty() {
        let ll = lazy_shape.pop().map_err(|e| Error::Std(e.to_string()))?;
        line_feat.shape.push(shape_point(ll.lng(), ll.lat()));
    }
    line_feat.cost_factor = match json_obj.get("factor") {
        Some(f) => f64::from(get_float(f)?),
        None => 1.0,
    };
    line_feat.allow_types = allow_types_parse(json_obj);
    Ok(())
}

/// Rewrites a deprecated costing name into `auto` with the options it implies.
fn rewrite_deprecated_costing(doc: &mut Value, from: &str, flags: &[&str]) {
    set_value_by_pointer(doc, "/costing", Value::String("auto".into()));
    if let Some(json_options) = doc.pointer(&format!("/costing_options/{from}")).cloned() {
        set_value_by_pointer(doc, "/costing_options/auto", json_options);
    }
    for flag in flags {
        set_value_by_pointer(
            doc,
            &format!("/costing_options/auto/{flag}"),
            Value::Bool(true),
        );
    }
}

/// `from_json`: parses `doc` into `api.options`. An `api` that already has options and comes
/// with an empty document is a protobuf request whose options are validated and defaulted.
///
/// # Errors
/// The request's `valhalla_exception_t`s, and [`Error::Std`] where the C++ throws a standard
/// exception.
pub fn from_json(doc: &mut Value, action: i32, api: &mut Api) -> Result<()> {
    let pbf = if api.options.is_some() && get_object(doc)?.is_empty() {
        api.trip = None;
        api.directions = None;
        api.status = None;
        api.info = None;
        true
    } else {
        *api = Api::default();
        false
    };

    let mut options = api.options.take().unwrap_or_default();
    let mut info = api.info.take().unwrap_or_default();
    let result = parse_options(doc, action, pbf, &mut options, &mut info.warnings);
    api.options = Some(options);
    api.info = Some(info);
    result
}

#[allow(clippy::too_many_lines)]
fn parse_options(
    doc: &mut Value,
    action: i32,
    pbf: bool,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
) -> Result<()> {
    if Action::try_from(action).is_ok() {
        options.action = action;
    }

    // the matrix is verbose by default for backwards compatibility
    if options.action == Action::SourcesToTargets as i32 {
        let default = if options.has_verbose_case() {
            options.verbose()
        } else {
            true
        };
        options.set_verbose(get::<bool>(doc, "/verbose", default));
    } else {
        let default = options.verbose();
        options.set_verbose(get::<bool>(doc, "/verbose", default));
    }

    if let Some(fa) =
        get_optional::<String>(doc, "/filters/action").and_then(|s| filter_action_enum_parse(&s))
    {
        options.filter_action = fa as i32;
    }

    if let Some(attributes) = get_array_optional(doc, "/filters/attributes") {
        for attribute in attributes {
            let mut attribute = get_string(attribute)?.to_string();
            // `edge.tagged_names` was renamed
            if attribute == "edge.tagged_names" {
                attribute = K_EDGE_TAGGED_VALUES.to_string();
            }
            options.filter_attributes.push(attribute);
        }
    }

    if let Some(g) = get_optional::<f32>(doc, "/generalize") {
        options.set_generalize(g);
    }

    // the /tile parameters first, so we can exit early
    if options.action == Action::Tile as i32 {
        parse_xyz(doc, options)?;
        parse_exclude_layers(
            doc.pointer("/tile_options/exclude_layers"),
            options,
            warnings,
        );
        options.format = Format::Mvt as i32;
        return Ok(());
    }

    // move anything nested in the deprecated directions_options up to the top level
    if let Some(deprecated) = doc.pointer("/directions_options").cloned()
        && let Some(obj) = doc.as_object_mut()
    {
        {
            for key in ["units", "narrative", "format", "language"] {
                if let Some(child) = deprecated.pointer(&format!("/{key}")) {
                    // rapidjson appends the member and lookups find the first one
                    obj.entry(key).or_insert_with(|| child.clone());
                }
            }
            obj.remove("directions_options");
        }
    }

    if let Some(f) =
        get_optional::<String>(doc, "/format").and_then(|s| options_format_enum_parse(&s))
    {
        options.format = f as i32;
    }
    if let Some(id) = get_optional::<String>(doc, "/id") {
        options.set_id(id);
    }
    // jsonp is deprecated, CORS should be used instead
    if get_optional::<String>(doc, "/jsonp").is_some() {
        add_warning(warnings, 104, "");
    }
    if !is_format_supported(options.action, options.format) {
        options.format = Format::Json as i32;
        add_warning(warnings, 211, "");
    }

    if let Some(units) = get_optional::<String>(doc, "/units")
        && (units == "miles" || units == "mi")
    {
        options.units = proto::options::Units::Miles as i32;
    }

    // whether to run isochrones in reverse in the absence of time dependence
    options.reverse = get::<bool>(doc, "/reverse", false);

    if let Some(language) = get_optional::<String>(doc, "/language")
        && odin::get_locales().contains_key(&language)
    {
        options.set_language(language);
    }
    if !options.has_language_case() {
        options.set_language("en-US".to_string());
    }

    // deprecated
    if get_optional::<bool>(doc, "/narrative") == Some(false) {
        options.directions_type = DirectionsType::None as i32;
    }
    if let Some(dt) =
        get_optional::<String>(doc, "/directions_type").and_then(|s| directions_type_enum_parse(&s))
    {
        options.directions_type = dt as i32;
    }
    if let Some(rtt) = get_optional::<String>(doc, "/reverse_time_tracking")
        .and_then(|s| options_reverse_time_tracking_enum_parse(&s))
    {
        options.reverse_time_tracking = rtt as i32;
    }

    // costing defaults to none which is only valid for locate
    let mut costing_str = get::<String>(
        doc,
        "/costing",
        if pbf {
            costing_enum_name(options.costing_type).to_string()
        } else {
            "none".to_string()
        },
    );
    // auto_shorter is deprecated and becomes the shortest=true auto costing option
    if costing_str == "auto_shorter" {
        add_warning(warnings, 100, "");
        costing_str = "auto".into();
        rewrite_deprecated_costing(doc, "auto_shorter", &["shortest"]);
    }
    // hov is deprecated and becomes auto with include_hov2=true
    if costing_str == "hov" {
        add_warning(warnings, 101, "");
        costing_str = "auto".into();
        rewrite_deprecated_costing(doc, "hov", &["include_hov2"]);
    }
    // auto_data_fix is deprecated and becomes auto ignoring all the things
    if costing_str == "auto_data_fix" {
        add_warning(warnings, 102, "");
        costing_str = "auto".into();
        rewrite_deprecated_costing(
            doc,
            "auto_data_fix",
            &[
                "ignore_restrictions",
                "ignore_oneways",
                "ignore_access",
                "ignore_closures",
            ],
        );
    }

    let costing = costing_enum_parse(&costing_str)
        .ok_or_else(|| ValhallaError::new(125, &format!("'{costing_str}'")))?;
    options.costing_type = costing as i32;

    // date_time
    if let Some(t) = get_optional::<u32>(doc, "/date_time/type") {
        let t = t.wrapping_add(1);
        if let Ok(t) = i32::try_from(t)
            && DateTimeType::try_from(t).is_ok()
        {
            options.date_time_type = t;
        }
    }
    if options.date_time_type != DateTimeType::NoTime as i32 {
        let v = options.date_time_type;
        if DateTimeType::try_from(v).is_err() {
            return Err(ValhallaError::from_code(163).into());
        }
        let date_time_value = if v == DateTimeType::Current as i32 {
            "current".to_string()
        } else {
            get::<String>(doc, "/date_time/value", options.date_time())
        };
        if date_time_value.is_empty() {
            if v == DateTimeType::DepartAt as i32 {
                return Err(ValhallaError::from_code(160).into());
            } else if v == DateTimeType::ArriveBy as i32 {
                return Err(ValhallaError::from_code(161).into());
            } else if v == DateTimeType::Invariant as i32 {
                return Err(ValhallaError::from_code(165).into());
            }
        }
        if date_time_value != "current" && !baldr::datetime::is_iso_valid(&date_time_value) {
            return Err(ValhallaError::from_code(162).into());
        }
        options.set_date_time(date_time_value);
    } else if costing == CostingType::Multimodal || costing == CostingType::Transit {
        // transit without a time defaults to now
        options.date_time_type = DateTimeType::Current as i32;
        options.set_date_time("current".to_string());
    }

    // failure scenarios with respect to time dependence
    if options.date_time_type == DateTimeType::ArriveBy as i32
        || options.date_time_type == DateTimeType::Invariant as i32
    {
        if costing == CostingType::Multimodal || costing == CostingType::Transit {
            return Err(ValhallaError::from_code(141).into());
        }
        if options.action == Action::Isochrone as i32 {
            return Err(ValhallaError::from_code(142).into());
        }
    }

    // output precision of the shape (also the input precision of /height encoded polylines)
    if let Some(shape_format) = get_optional::<String>(doc, "/shape_format") {
        let f = match shape_format.as_str() {
            "polyline6" => ShapeFormat::Polyline6,
            "polyline5" => ShapeFormat::Polyline5,
            "geojson" => ShapeFormat::Geojson,
            "no_shape" if action != Action::Height as i32 => ShapeFormat::NoShape,
            _ => return Err(ValhallaError::from_code(164).into()),
        };
        options.set_shape_format(f as i32);
    } else if action == Action::SourcesToTargets as i32 {
        let f = if options.has_shape_format_case() {
            options.shape_format()
        } else {
            ShapeFormat::NoShape as i32
        };
        options.set_shape_format(f);
    }

    if let Some(v) = get_optional::<bool>(doc, "/linear_references") {
        options.linear_references = v;
    }
    if let Some(v) = get_optional::<bool>(doc, "/admin_crossings") {
        options.admin_crossings = v;
    }

    // whatever our costing is, check to see if we are going to ignore_closures
    let mut ignore_closures = if costing_str == "multimodal" {
        None
    } else {
        get_optional::<bool>(
            doc,
            &format!("/costing_options/{costing_str}/ignore_closures"),
        )
    };
    for co in options.costings.values() {
        if co.r#type == options.costing_type && co.options().has_ignore_closures_case() {
            ignore_closures = Some(co.options().ignore_closures());
            break;
        }
    }

    sif::parse_costing_options(doc, "/costing_options", options, warnings)?;

    // only /sources_to_targets parses more than one location collection with date times
    let mut had_date_time = false;

    // map matching input and the encoded polyline of /height
    if let Some(ep) = get_optional::<String>(doc, "/encoded_polyline") {
        options.set_encoded_polyline(ep);
    }
    if options.has_encoded_polyline_case() {
        // /height also takes polyline5, everything else polyline6
        let precision = if options.action == Action::Height as i32
            && options.shape_format() == ShapeFormat::Polyline5 as i32
        {
            1e-5
        } else {
            1e-6
        };
        options.shape.clear();
        let decoded = decode::<PointLL>(options.encoded_polyline().as_bytes(), precision)
            .map_err(|e| Error::Std(e.to_string()))?;
        for ll in decoded {
            let mut sll = shape_point(ll.lng(), ll.lat());
            sll.r#type = LocationType::KVia as i32;
            sll.set_time(-1.0);
            options.shape.push(sll);
        }
        // first and last always get type break
        if let Some(first) = options.shape.first_mut() {
            first.r#type = LocationType::KBreak as i32;
        }
        if let Some(last) = options.shape.last_mut() {
            last.r#type = LocationType::KBreak as i32;
        }
        let mut shape = std::mem::take(&mut options.shape);
        add_date_to_locations(options, &mut shape, "shape");
        options.shape = shape;
    } else {
        parse_locations(
            doc,
            options,
            warnings,
            "shape",
            134,
            ignore_closures,
            &mut had_date_time,
        )?;
        // if no shape then try 'trace'
        if options.shape.is_empty() {
            parse_locations(
                doc,
                options,
                warnings,
                "trace",
                135,
                ignore_closures,
                &mut had_date_time,
            )?;
        }
    }

    // begin time of timestamps built from durations (defaults to 0)
    let begin_time = get_optional::<u32>(doc, "/begin_time").map_or(0.0, f64::from);

    // durations (per shape point pair) set the times
    if let Some(durations) = get_array_optional(doc, "/durations") {
        if !options.shape.is_empty() && durations.len() != options.shape.len() - 1 {
            return Err(ValhallaError::from_code(136).into());
        }
        let first = options
            .shape
            .first_mut()
            .ok_or_else(|| Error::Std("index < current_size_".into()))?;
        first.set_time(begin_time);
        let mut current_time = begin_time;
        for (i, dur) in durations.iter().enumerate() {
            current_time += get_number(dur)?;
            options.shape[i + 1].set_time(current_time);
        }
    }

    // timestamps compute the elapsed time of matched routes
    options.use_timestamps = get::<bool>(doc, "/use_timestamps", options.use_timestamps);
    // prioritize bidirectional a* over time dependent forward when depart_at is set
    options.prioritize_bidirectional = get::<bool>(
        doc,
        "/prioritize_bidirectional",
        options.prioritize_bidirectional,
    );

    // timestamps need times in the trace (or durations)
    if options.use_timestamps && !options.shape.iter().any(LocationExt::has_time_case) {
        return Err(ValhallaError::from_code(159).into());
    }

    // elevation interval along a route or trace attributes path, [0, 1000]
    let interval =
        get_optional::<f32>(doc, "/elevation_interval").unwrap_or(options.elevation_interval);
    options.elevation_interval = std_max(std_min(interval, K_MAX_ELEVATION_INTERVAL), 0.0);

    // elevation service options
    options.range = get::<bool>(doc, "/range", options.range);
    if let Some(hp) = get_optional::<u32>(doc, "/height_precision")
        && hp <= MAX_HEIGHT_PRECISION
    {
        options.set_height_precision(hp);
    }

    // named costings to recost a path with
    parse_recostings(doc, "/recostings", options, warnings)?;

    parse_locations(
        doc,
        options,
        warnings,
        "locations",
        130,
        ignore_closures,
        &mut had_date_time,
    )?;
    parse_locations(
        doc,
        options,
        warnings,
        "sources",
        131,
        ignore_closures,
        &mut had_date_time,
    )?;
    parse_locations(
        doc,
        options,
        warnings,
        "targets",
        132,
        ignore_closures,
        &mut had_date_time,
    )?;

    // without time dependence disable the time dependent speed sources
    if options.date_time_type == DateTimeType::NoTime as i32
        && !had_date_time
        && options.shape.first().is_none_or(|s| s.time() == -1.0)
    {
        for costing in options.costings.values_mut() {
            let o = costing.mutable_options();
            let mask = o.flow_mask() & u32::from(!(K_PREDICTED_FLOW_MASK | K_CURRENT_FLOW_MASK));
            o.set_flow_mask(mask);
        }
    }

    // avoid_locations/avoid_polygons are the deprecated names
    let has_avoid_locations = get_object(doc)?.contains_key("avoid_locations");
    parse_locations(
        doc,
        options,
        warnings,
        if has_avoid_locations {
            "avoid_locations"
        } else {
            "exclude_locations"
        },
        133,
        ignore_closures,
        &mut had_date_time,
    )?;

    // matrix_locations is only supported by one to many and many to one matrices
    let matrix_locations = get_optional::<i32>(doc, "/matrix_locations");
    let one_sided = options.sources.len() == 1 || options.targets.len() == 1;
    if let Some(ml) = matrix_locations
        && one_sided
    {
        options.set_matrix_locations(ml as u32);
    } else if !options.has_matrix_locations_case() || !one_sided {
        options.set_matrix_locations(u32::MAX);
    }

    if let Some(v) = get_optional::<u32>(doc, "/expansion_max_distance") {
        options.expansion_max_distance = v;
    }

    parse_exclude_polygons(doc, options, warnings)?;
    parse_linear_cost_factors(doc, options, warnings)?;

    if let Some(v) = get_optional::<f64>(doc, "/resample_distance") {
        options.set_resample_distance(v);
    }

    // the meta action of /expansion
    if let Some(exp_action) = get_optional::<String>(doc, "/action") {
        let a = options_expansion_action_enum_parse(&exp_action)
            .ok_or_else(|| ValhallaError::new(144, &exp_action))?;
        options.set_expansion_action(a as i32);
    }
    if options.action == Action::Expansion as i32
        && options.expansion_action() == Action::NoAction as i32
    {
        return Err(ValhallaError::new(115, "action").into());
    }

    // expansion response properties
    if let Some(props) = doc
        .pointer("/expansion_properties")
        .and_then(Value::as_array)
    {
        for prop in props {
            let prop = get_string(prop)?;
            let p = options_expansion_properties_enum_parse(prop)
                .ok_or_else(|| ValhallaError::new(168, prop))?;
            options.expansion_properties.push(p as i32);
        }
    }

    options.skip_opposites = get::<bool>(doc, "/skip_opposites", options.skip_opposites);
    options.dedupe = get::<bool>(doc, "/dedupe", options.dedupe);

    parse_contours(doc, &mut options.contours)?;

    options.polygons = get::<bool>(doc, "/polygons", options.polygons);

    let denoise = get::<f32>(
        doc,
        "/denoise",
        if options.has_denoise_case() {
            options.denoise()
        } else {
            1.0
        },
    );
    options.set_denoise(std_max(std_min(denoise, 1.0), 0.0));

    options.show_locations = get::<bool>(doc, "/show_locations", options.show_locations);

    if let Some(sm) = get_optional::<String>(doc, "/shape_match") {
        let sm = shape_match_enum_parse(&sm).ok_or_else(|| ValhallaError::from_code(445))?;
        options.shape_match = sm as i32;
    }

    if let Some(v) = get_optional::<f32>(doc, "/trace_options/gps_accuracy") {
        options.set_gps_accuracy(v);
    }
    if let Some(v) = get_optional::<f32>(doc, "/trace_options/search_radius") {
        options.set_search_radius(v);
    }
    if let Some(v) = get_optional::<f32>(doc, "/trace_options/turn_penalty_factor") {
        options.set_turn_penalty_factor(v);
    }
    if let Some(v) = get_optional::<f32>(doc, "/trace_options/breakage_distance") {
        options.set_breakage_distance(v);
    }
    if let Some(v) = get_optional::<f32>(doc, "/trace_options/interpolation_distance") {
        options.set_interpolation_distance(v);
    }

    // best_paths is deprecated (map matching top k)
    if get_optional::<u32>(doc, "/best_paths").is_some() {
        add_warning(warnings, 103, "");
    }
    let best_paths = get::<u32>(doc, "/best_paths", 1).max(1);

    // alternates default to none, and multi point routes get none
    let default_alternates = if options.has_alternates_case() {
        options.alternates()
    } else {
        best_paths - 1
    };
    options.set_alternates(get::<u32>(doc, "/alternates", default_alternates));
    if options.action != Action::TraceAttributes as i32 && options.locations.len() > 2 {
        options.set_alternates(0);
    }

    options.guidance_views = get::<bool>(doc, "/guidance_views", options.guidance_views);
    options.banner_instructions =
        get::<bool>(doc, "/banner_instructions", options.banner_instructions);
    options.voice_instructions =
        get::<bool>(doc, "/voice_instructions", options.voice_instructions);
    options.turn_lanes = get::<bool>(doc, "/turn_lanes", options.turn_lanes);

    let default_exits = if options.has_roundabout_exits_case() {
        options.roundabout_exits()
    } else {
        true
    };
    options.set_roundabout_exits(get::<bool>(doc, "/roundabout_exits", default_exits));
    Ok(())
}

fn parse_exclude_polygons(
    doc: &Value,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
) -> Result<()> {
    let key = if get_object(doc)?.contains_key("avoid_polygons") {
        "/avoid_polygons"
    } else {
        "/exclude_polygons"
    };
    if let Some(exclude_polygons) = doc.pointer(key) {
        if !(exclude_polygons.is_array() || exclude_polygons.is_object()) {
            add_warning(warnings, 204, "");
            return Ok(());
        }
        // an array of rings, or a GeoJSON FeatureCollection
        let mut array = exclude_polygons;
        if !exclude_polygons.is_array() {
            let fc = get_optional::<String>(doc, "/exclude_polygons/type");
            if let (Some(fc), Some(features)) = (fc, doc.pointer("/exclude_polygons/features"))
                && fc == "FeatureCollection"
            {
                array = features;
            }
        }
        let parsed = (|| -> Result<()> {
            for req_poly in get_array(array)? {
                // either a ring or an object, and in any case not empty
                let empty_array = req_poly.as_array().is_some_and(Vec::is_empty);
                let empty_object = req_poly.as_object().is_some_and(Map::is_empty);
                if empty_array || empty_object {
                    continue;
                }
                options.exclude_polygons.push(Ring::default());
                options.exclude_levels.push(Levels::default());
                let ring = options.exclude_polygons.last_mut().expect("pushed above");
                let levels = options.exclude_levels.last_mut().expect("pushed above");
                if req_poly.is_array() {
                    parse_ring(ring, req_poly)?;
                } else if req_poly.is_object() {
                    // a GeoJSON feature with one ring and maybe levels
                    let coordinates = req_poly.pointer("/geometry/coordinates/0");
                    let geom_type = req_poly.pointer("/geometry/type");
                    match (coordinates, geom_type) {
                        (Some(coordinates), Some(geom_type))
                            if geom_type.as_str() == Some("Polygon") && coordinates.is_array() =>
                        {
                            parse_ring(ring, coordinates)?;
                        }
                        _ => {
                            return Err(Error::Std(
                                "Expected object to have coordinates member".into(),
                            ));
                        }
                    }
                    if let Some(lvls) = req_poly
                        .pointer("/properties/levels")
                        .and_then(Value::as_array)
                    {
                        for level in lvls {
                            if is_float(level) {
                                levels.levels.push(get_float(level)?);
                            }
                        }
                    }
                }
            }
            Ok(())
        })();
        // the C++ catches every std::exception here
        return parsed.map_err(|e| {
            let what = match e {
                Error::Valhalla(v) => v.message,
                Error::Std(m) => m,
            };
            ValhallaError::new(137, &what).into()
        });
    } else if !options.exclude_polygons.is_empty() {
        for ring in &mut options.exclude_polygons {
            parse_ring(ring, &Value::Null)?;
        }
        if !options.exclude_levels.is_empty()
            && options.exclude_levels.len() != options.exclude_polygons.len()
        {
            return Err(Error::Std(
                "Expected number of exclude levels and number of exclude polygons to be equal"
                    .into(),
            ));
        }
    }
    Ok(())
}

fn parse_linear_cost_factors(
    doc: &Value,
    options: &mut Options,
    warnings: &mut Vec<CodedDescription>,
) -> Result<()> {
    let Some(linear_feats) = doc.pointer("/linear_cost_factors") else {
        return Ok(());
    };
    let Some(feats) = linear_feats.as_array() else {
        add_warning(warnings, 212, "");
        return Ok(());
    };
    let parsed = (|| -> Result<()> {
        for linear_feat in feats {
            let is_geojson = get_object(linear_feat)?.contains_key("type");
            options.cost_factor_lines.push(LinearFeatureCost::default());
            let l = options.cost_factor_lines.last_mut().expect("pushed above");
            if is_geojson {
                parse_line_geojson(linear_feat, l)?;
            } else {
                parse_line(linear_feat, l)?;
            }
            if l.shape.is_empty() {
                return Err(ValhallaError::new(173, "feature coordinates are empty").into());
            }
        }
        Ok(())
    })();
    // the C++ catches every std::exception here, valhalla_exception_t included
    parsed.map_err(|e| {
        let what = match e {
            Error::Valhalla(v) => v.message,
            Error::Std(m) => m,
        };
        ValhallaError::new(173, &what).into()
    })
}

/// `ParseApi(json_request, action, api)`: an empty request keeps (and validates) the options
/// already in `api`.
///
/// # Errors
/// `100` for unparsable json, then everything [`from_json`] fails with.
pub fn parse_api(request: &str, action: Action, api: &mut Api) -> Result<()> {
    parse_api_action(request, action as i32, api)
}

/// [`parse_api`] with the raw action value (`Options::Action_ARRAYSIZE` for none).
///
/// # Errors
/// See [`parse_api`].
pub fn parse_api_action(request: &str, action: i32, api: &mut Api) -> Result<()> {
    let mut document = if request.is_empty() {
        Value::Object(Map::new())
    } else {
        from_slice_first_wins(request.as_bytes())?
    };
    from_json(&mut document, action, api)
}

/// `from_string`: parses json keeping the first of duplicate object keys, the member rapidjson's
/// lookups find, where serde_json keeps the last.
fn from_slice_first_wins(json: &[u8]) -> Result<Value> {
    use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};

    struct FirstWins;

    impl<'de> DeserializeSeed<'de> for FirstWins {
        type Value = Value;
        fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
            d.deserialize_any(self)
        }
    }

    impl<'de> Visitor<'de> for FirstWins {
        type Value = Value;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("json")
        }
        fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
            Ok(Value::Bool(v))
        }
        fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
            Ok(Value::from(v))
        }
        fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
            Ok(Value::from(v))
        }
        fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
            Ok(Value::from(v))
        }
        fn visit_str<E>(self, v: &str) -> Result<Value, E> {
            Ok(Value::String(v.to_owned()))
        }
        fn visit_string<E>(self, v: String) -> Result<Value, E> {
            Ok(Value::String(v))
        }
        fn visit_unit<E>(self) -> Result<Value, E> {
            Ok(Value::Null)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
            let mut v = Vec::new();
            while let Some(e) = seq.next_element_seed(FirstWins)? {
                v.push(e);
            }
            Ok(Value::Array(v))
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
            let mut m = Map::new();
            while let Some(k) = map.next_key::<String>()? {
                let v = map.next_value_seed(FirstWins)?;
                m.entry(k).or_insert(v);
            }
            Ok(Value::Object(m))
        }
    }

    let mut de = serde_json::Deserializer::from_slice(json);
    let parsed = FirstWins
        .deserialize(&mut de)
        .and_then(|v| de.end().map(|()| v));
    parsed.map_err(|_| ValhallaError::from_code(100).into())
}

/// The parts of an http request `ParseApi` looks at.
#[derive(Debug, Clone, Default)]
pub struct HttpRequest<'a> {
    pub method: &'a str,
    /// The path, e.g. `/route`.
    pub path: &'a str,
    /// The decoded query parameters in request order; repeated keys become json arrays.
    pub query: &'a [(String, String)],
    pub content_type: Option<&'a str>,
    pub body: &'a [u8],
}

/// `ParseApi(http_request, api)`: the action comes from the path, the request from the
/// `json` query parameter, the body or a protobuf body, plus the remaining query parameters.
///
/// # Errors
/// `101` for methods other than GET and POST, `103` for an unparsable protobuf body, `100` for
/// unparsable json, then everything [`from_json`] fails with.
pub fn parse_http_api(request: &HttpRequest<'_>, api: &mut Api) -> Result<()> {
    if request.method != "POST" && request.method != "GET" {
        return Err(ValhallaError::from_code(101).into());
    }

    // a service request
    *api = Api::default();
    api.info.get_or_insert_with(Default::default).is_service = true;

    // Options::Action_ARRAYSIZE when the path names no action
    let action = request
        .path
        .strip_prefix('/')
        .and_then(options_action_enum_parse)
        .map_or(Action::Tile as i32 + 1, |a| a as i32);

    if request.content_type == Some(PBF_CONTENT_TYPE) {
        *api = proto::lenient::decode::<Api>(request.body)
            .map_err(|_| ValhallaError::from_code(103))?;
        let mut dummy = Value::Object(Map::new());
        return from_json(&mut dummy, action, api);
    }

    let json = request
        .query
        .iter()
        .find(|(k, _)| k == "json")
        .map(|(_, v)| v.as_str());
    let mut document = match json {
        Some(j) if !j.is_empty() => from_slice_first_wins(j.as_bytes())?,
        _ if !request.body.is_empty() => from_slice_first_wins(request.body)?,
        _ => Value::Object(Map::new()),
    };

    // the remaining query parameters join the document
    let mut keys: Vec<&str> = Vec::new();
    for (k, _) in request.query {
        if !keys.contains(&k.as_str()) {
            keys.push(k);
        }
    }
    for key in keys {
        let values: Vec<&String> = request
            .query
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v)
            .collect();
        if key == "json" || key.is_empty() || values.first().is_none_or(|v| v.is_empty()) {
            continue;
        }
        let value = if values.len() == 1 {
            Value::String(values[0].clone())
        } else {
            Value::Array(values.iter().map(|v| Value::String((*v).clone())).collect())
        };
        let obj = document
            .as_object_mut()
            .ok_or_else(|| assert_failed("IsObject()"))?;
        // rapidjson appends the member and lookups find the first one
        obj.entry(key).or_insert(value);
    }

    from_json(&mut document, action, api)
}
