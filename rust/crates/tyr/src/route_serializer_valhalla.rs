//! `src/tyr/route_serializer_valhalla.cc`: the Valhalla JSON route response.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use json::WriterWrapper;
use midgard::aabb2::AABB2;
use midgard::constants::K_FEET_PER_METER;
use midgard::pointll::PointLL;
use proto::directions_leg::Maneuver;
use proto::options::{HasId, HasLanguage, Units};
use proto::trip_leg::PathCost;
use proto::turn_lane::State as TurnLaneState;
use proto::{Api, Costing, Options, TripLeg, TripSignElement, costing, location};

use worker::conversions::{
    location_side_of_street_enum_name, location_type_enum_name, options_units_enum_name,
};
use crate::etp;
use crate::pbx::{self, Msg};
use crate::serializers::{
    K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, get_elevation, openlr, serialize_warnings,
    street_hint,
};

/// `Options::language()`
pub(crate) fn options_language(options: &Options) -> &str {
    match &options.has_language {
        Some(HasLanguage::Language(l)) => l,
        None => "",
    }
}

/// `Options::id()`
pub(crate) fn options_id(options: &Options) -> Option<&str> {
    match &options.has_id {
        Some(HasId::Id(id)) => Some(id),
        None => None,
    }
}

fn costing_name(costing: &Costing) -> &str {
    match &costing.has_name {
        Some(costing::HasName::Name(n)) => n,
        None => "",
    }
}

fn recost_key(options: &Options, index: usize) -> String {
    let name = options.recostings.get(index).map_or("", costing_name);
    format!("time_{name}")
}

fn elapsed_seconds(cost: &PathCost) -> f64 {
    cost.elapsed_cost.get().seconds
}

/// `travel_mode_type` (`proto_conversions.cc`): the maneuver's travel mode and travel type names.
///
/// # Panics
/// On a travel mode outside the enum, like the C++ `logic_error`.
#[must_use]
pub fn travel_mode_type(maneuver: &Maneuver) -> (&'static str, &'static str) {
    match maneuver.travel_mode {
        0 => (
            "drive",
            match maneuver.vehicle_type {
                1 => "motorcycle",
                2 => "bus",
                3 => "truck",
                4 => "motor_scooter",
                _ => "car",
            },
        ),
        1 => (
            "pedestrian",
            match maneuver.pedestrian_type {
                1 => "wheelchair",
                _ => "foot",
            },
        ),
        2 => (
            "bicycle",
            match maneuver.bicycle_type {
                1 => "cross",
                2 => "hybrid",
                3 => "mountain",
                _ => "road",
            },
        ),
        3 => (
            "transit",
            match maneuver.transit_type {
                0 => "tram",
                1 => "metro",
                3 => "bus",
                4 => "ferry",
                5 => "cable_car",
                6 => "gondola",
                7 => "funicular",
                _ => "rail",
            },
        ),
        _ => panic!("Unknown travel mode"),
    }
}

fn summary(api: &Api, route_index: usize, writer: &mut WriterWrapper) {
    let options = api.options.get();
    let mut route_time = 0.0f64;
    let mut route_length = 0.0f64;
    let mut route_cost = 0.0f64;
    let mut has_time_restrictions = false;
    let mut has_toll = false;
    let mut has_highway = false;
    let mut has_ferry = false;
    let mut bbox = AABB2::<PointLL>::new(10000.0, 10000.0, -10000.0, -10000.0);
    let mut recost_times = vec![0.0f64; options.recostings.len()];
    let directions_route = &api.directions.get().routes[route_index];
    let trip_route = &api.trip.get().routes[route_index];
    for (leg_index, leg) in directions_route.legs.iter().enumerate() {
        let trip_leg = &trip_route.legs[leg_index];
        let leg_summary = leg.summary.get();
        route_time += leg_summary.time;
        route_length += f64::from(leg_summary.length);
        let last_node = trip_leg.node.last().expect("trip leg nodes");
        route_cost += last_node.cost.get().elapsed_cost.get().cost;

        for (recost_time, recost) in recost_times.iter_mut().zip(&last_node.recosts) {
            if recost.elapsed_cost.is_none() || *recost_time < 0.0 {
                *recost_time = -1.0;
            } else {
                *recost_time += elapsed_seconds(recost);
            }
        }

        let leg_bbox = leg_summary.bbox.get();
        let (min_ll, max_ll) = (leg_bbox.min_ll.get(), leg_bbox.max_ll.get());
        bbox.expand(&AABB2::new(
            pbx::lng(min_ll),
            pbx::lat(min_ll),
            pbx::lng(max_ll),
            pbx::lat(max_ll),
        ));
        has_time_restrictions = has_time_restrictions || leg_summary.has_time_restrictions;
        has_toll = has_toll || leg_summary.has_toll;
        has_highway = has_highway || leg_summary.has_highway;
        has_ferry = has_ferry || leg_summary.has_ferry;
    }

    writer.start_object_named("summary");
    writer.kv("has_time_restrictions", &has_time_restrictions);
    writer.kv("has_toll", &has_toll);
    writer.kv("has_highway", &has_highway);
    writer.kv("has_ferry", &has_ferry);
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.kv("min_lat", &bbox.miny());
    writer.kv("min_lon", &bbox.minx());
    writer.kv("max_lat", &bbox.maxy());
    writer.kv("max_lon", &bbox.maxx());
    writer.set_precision(K_DEFAULT_PRECISION);
    writer.kv("time", &route_time);
    writer.set_precision(if options.units() == Units::Miles {
        4
    } else {
        3
    });
    writer.kv("length", &route_length);
    writer.set_precision(K_DEFAULT_PRECISION);
    writer.kv("cost", &route_cost);
    for (i, recost) in recost_times.iter().enumerate() {
        let key = recost_key(options, i);
        if *recost < 0.0 {
            writer.kv(&key, &());
        } else {
            writer.kv(&key, recost);
        }
    }
    writer.end_object();

    writer.kv("status_message", "Found route between points");
    writer.kv("status", &0i32);
    writer.kv("units", options_units_enum_name(options.units));
    writer.kv("language", options_language(options));
}

fn locations(api: &Api, route_index: usize, writer: &mut WriterWrapper) {
    let mut index = 0usize;
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.start_array_named("locations");
    for leg in &api.directions.get().routes[route_index].legs {
        for location in leg.location.iter().skip(index) {
            index = 1;
            writer.start_object();

            writer.kv("type", location_type_enum_name(location.r#type));
            let ll = location.ll.get();
            writer.kv("lat", &pbx::lat(ll));
            writer.kv("lon", &pbx::lng(ll));
            if !location.name.is_empty() {
                writer.kv("name", &location.name);
            }
            if !location.street.is_empty() {
                writer.kv("street", &location.street);
            }
            if let Some(location::HasHeading::Heading(heading)) = location.has_heading {
                writer.kv("heading", &u64::from(heading));
            }
            if !location.date_time.is_empty() {
                writer.kv("date_time", &location.date_time);
            }
            if !location.time_zone_offset.is_empty() {
                writer.kv("time_zone_offset", &location.time_zone_offset);
            }
            if !location.time_zone_name.is_empty() {
                writer.kv("time_zone_name", &location.time_zone_name);
            }
            if location.waiting_secs != 0.0 {
                writer.kv("waiting", &(location.waiting_secs as u64));
            }
            if location.side_of_street != location::SideOfStreet::KNone as i32 {
                writer.kv(
                    "side_of_street",
                    location_side_of_street_enum_name(location.side_of_street),
                );
            }
            if !location.street.is_empty() {
                street_hint(location, writer);
            }
            writer.kv("original_index", &location.correlation.get().original_index);

            writer.end_object();
        }
    }
    writer.end_array();
}

fn turn_lanes(leg: &TripLeg, maneuver: &Maneuver, writer: &mut WriterWrapper) {
    if maneuver.begin_path_index == 0 || maneuver.begin_path_index as usize >= leg.node.len() {
        return;
    }
    let prev_edge = leg.node[maneuver.begin_path_index as usize - 1].edge.get();
    if prev_edge.turn_lanes.len() > 1 {
        writer.start_array_named("lanes");
        for turn_lane in &prev_edge.turn_lanes {
            writer.start_object();
            writer.kv("directions", &turn_lane.directions_mask);
            if turn_lane.state == TurnLaneState::KActive as i32 {
                writer.kv("active", &turn_lane.active_direction);
            } else if turn_lane.state == TurnLaneState::KValid as i32 {
                writer.kv("valid", &turn_lane.active_direction);
            }
            writer.end_object();
        }
        writer.end_array();
    }
}

fn sign_elements(name: &str, elements: &[TripSignElement], writer: &mut WriterWrapper) {
    if elements.is_empty() {
        return;
    }
    writer.start_array_named(name);
    for element in elements {
        writer.start_object();
        writer.kv("text", &element.text);
        if element.consecutive_count > 0 {
            writer.kv("consecutive_count", &element.consecutive_count);
        }
        writer.end_object();
    }
    writer.end_array();
}

fn transit_info(info: &proto::TransitRouteInfo, writer: &mut WriterWrapper) {
    writer.start_object_named("transit_info");
    if !info.onestop_id.is_empty() {
        writer.kv("onestop_id", &info.onestop_id);
    }
    if !info.short_name.is_empty() {
        writer.kv("short_name", &info.short_name);
    }
    if !info.long_name.is_empty() {
        writer.kv("long_name", &info.long_name);
    }
    if !info.headsign.is_empty() {
        writer.kv("headsign", &info.headsign);
    }
    writer.kv("color", &info.color);
    writer.kv("text_color", &info.text_color);
    if !info.description.is_empty() {
        writer.kv("description", &info.description);
    }
    if !info.operator_onestop_id.is_empty() {
        writer.kv("operator_onestop_id", &info.operator_onestop_id);
    }
    if !info.operator_name.is_empty() {
        writer.kv("operator_name", &info.operator_name);
    }
    if !info.operator_url.is_empty() {
        writer.kv("operator_url", &info.operator_url);
    }

    if !info.transit_stops.is_empty() {
        writer.start_array_named("transit_stops");
        for stop in &info.transit_stops {
            writer.start_object();
            if stop.r#type == proto::transit_platform_info::Type::KStation as i32 {
                writer.kv("type", "station");
            } else {
                writer.kv("type", "stop");
            }
            if !stop.station_onestop_id.is_empty() {
                writer.kv("onestop_id", &stop.station_onestop_id);
            }
            if !stop.station_name.is_empty() {
                writer.kv("name", &stop.station_name);
            }
            if !stop.arrival_date_time.is_empty() {
                writer.kv("arrival_date_time", &stop.arrival_date_time);
            }
            if !stop.departure_date_time.is_empty() {
                writer.kv("departure_date_time", &stop.departure_date_time);
            }
            writer.kv("assumed_schedule", &stop.assumed_schedule);
            if let Some(ll) = &stop.ll {
                writer.set_precision(K_COORDINATE_PRECISION);
                writer.kv("lat", &pbx::lat(ll));
                writer.kv("lon", &pbx::lng(ll));
            }
            writer.end_object();
        }
        writer.end_array();
    }
    writer.end_object();
}

#[allow(clippy::too_many_lines)]
fn legs(api: &Api, route_index: usize, writer: &mut WriterWrapper) {
    let options = api.options.get();
    writer.start_array_named("legs");
    let directions_legs = &api.directions.get().routes[route_index].legs;
    let length_prec = if options.units() == Units::Miles {
        4
    } else {
        3
    };
    let trip_legs = &api.trip.get().routes[route_index].legs;
    for (directions_leg, trip_leg) in directions_legs.iter().zip(trip_legs) {
        writer.start_object();
        let mut has_time_restrictions = false;
        let mut has_toll = false;
        let mut has_highway = false;
        let mut has_ferry = false;

        if !directions_leg.maneuver.is_empty() {
            writer.start_array_named("maneuvers");
        }

        let maneuver_count = directions_leg.maneuver.len();
        for (maneuver_index, maneuver) in directions_leg.maneuver.iter().enumerate() {
            writer.start_object();

            writer.kv("type", &(maneuver.r#type as u64));

            writer.kv("instruction", &maneuver.text_instruction);
            if !maneuver.verbal_transition_alert_instruction.is_empty() {
                writer.kv(
                    "verbal_transition_alert_instruction",
                    &maneuver.verbal_transition_alert_instruction,
                );
            }
            if !maneuver.verbal_succinct_transition_instruction.is_empty() {
                writer.kv(
                    "verbal_succinct_transition_instruction",
                    &maneuver.verbal_succinct_transition_instruction,
                );
            }
            if !maneuver.verbal_pre_transition_instruction.is_empty() {
                writer.kv(
                    "verbal_pre_transition_instruction",
                    &maneuver.verbal_pre_transition_instruction,
                );
            }
            if !maneuver.verbal_post_transition_instruction.is_empty() {
                writer.kv(
                    "verbal_post_transition_instruction",
                    &maneuver.verbal_post_transition_instruction,
                );
            }

            if !maneuver.street_name.is_empty() {
                writer.start_array_named("street_names");
                for name in &maneuver.street_name {
                    writer.value(&name.value);
                }
                writer.end_array();
            }
            if !maneuver.begin_street_name.is_empty() {
                writer.start_array_named("begin_street_names");
                for name in &maneuver.begin_street_name {
                    writer.value(&name.value);
                }
                writer.end_array();
            }

            // absolute bearings (degrees from north, clockwise) before and after the maneuver
            let depart_maneuver = maneuver_index == 0;
            let arrive_maneuver = maneuver_index + 1 == maneuver_count;
            if !depart_maneuver {
                let node_index = i64::from(maneuver.begin_path_index);
                let in_brg = etp::prev_edge(trip_leg, node_index, 1).map_or(0, |e| e.end_heading);
                writer.kv("bearing_before", &in_brg);
            }
            if !arrive_maneuver {
                writer.kv("bearing_after", &maneuver.begin_heading);
            }

            let end_node = &trip_leg.node[maneuver.end_path_index as usize];
            let begin_node = &trip_leg.node[maneuver.begin_path_index as usize];
            let cost = end_node.cost.get().elapsed_cost.get().cost
                - begin_node.cost.get().elapsed_cost.get().cost;

            writer.set_precision(K_DEFAULT_PRECISION);
            writer.kv("time", &maneuver.time);
            writer.set_precision(length_prec);
            writer.kv("length", &maneuver.length);
            writer.set_precision(K_DEFAULT_PRECISION);
            writer.kv("cost", &cost);
            writer.kv("begin_shape_index", &maneuver.begin_shape_index);
            writer.kv("end_shape_index", &maneuver.end_shape_index);
            for (i, end_recost) in end_node.recosts.iter().enumerate() {
                let key = recost_key(options, i);
                if end_recost.elapsed_cost.is_some() {
                    let begin_seconds = begin_node.recosts.get(i).map_or(0.0, elapsed_seconds);
                    writer.kv(&key, &(elapsed_seconds(end_recost) - begin_seconds));
                } else {
                    writer.kv(&key, &());
                }
            }

            if maneuver.portions_toll {
                writer.kv("toll", &maneuver.portions_toll);
                has_toll = true;
            }
            if maneuver.portions_highway {
                writer.kv("highway", &maneuver.portions_highway);
                has_highway = true;
            }
            if maneuver.portions_ferry {
                writer.kv("ferry", &maneuver.portions_ferry);
                has_ferry = true;
            }
            if maneuver.portions_unpaved {
                writer.kv("rough", &maneuver.portions_unpaved);
            }
            if maneuver.has_time_restrictions {
                writer.kv("has_time_restrictions", &maneuver.has_time_restrictions);
                has_time_restrictions = true;
            }

            if let Some(sign) = &maneuver.sign {
                writer.start_object_named("sign");
                sign_elements("exit_number_elements", &sign.exit_numbers, writer);
                sign_elements("exit_branch_elements", &sign.exit_onto_streets, writer);
                sign_elements("exit_toward_elements", &sign.exit_toward_locations, writer);
                sign_elements("exit_name_elements", &sign.exit_names, writer);
                writer.end_object();
            }

            if maneuver.roundabout_exit_count > 0 {
                writer.kv("roundabout_exit_count", &maneuver.roundabout_exit_count);
            }

            if !maneuver.depart_instruction.is_empty() {
                writer.kv("depart_instruction", &maneuver.depart_instruction);
            }
            if !maneuver.verbal_depart_instruction.is_empty() {
                writer.kv(
                    "verbal_depart_instruction",
                    &maneuver.verbal_depart_instruction,
                );
            }
            if !maneuver.arrive_instruction.is_empty() {
                writer.kv("arrive_instruction", &maneuver.arrive_instruction);
            }
            if !maneuver.verbal_arrive_instruction.is_empty() {
                writer.kv(
                    "verbal_arrive_instruction",
                    &maneuver.verbal_arrive_instruction,
                );
            }

            if let Some(info) = &maneuver.transit_info {
                transit_info(info, writer);
            }

            if maneuver.verbal_multi_cue {
                writer.kv("verbal_multi_cue", &maneuver.verbal_multi_cue);
            }

            let (mode, travel_type) = travel_mode_type(maneuver);
            writer.kv("travel_mode", mode);
            writer.kv("travel_type", travel_type);

            if options.turn_lanes {
                turn_lanes(trip_leg, maneuver, writer);
            }

            writer.end_object();
        }
        if !directions_leg.maneuver.is_empty() {
            writer.end_array();
        }

        if options.elevation_interval > 0.0 {
            writer.set_precision(1);
            let unit_factor = if options.units() == Units::Miles {
                K_FEET_PER_METER
            } else {
                1.0
            };
            let interval = options.elevation_interval;
            writer.kv("elevation_interval", &(interval * unit_factor));
            let elevation = get_elevation(trip_leg, interval, 0.0);
            writer.start_array_named("elevation");
            for h in &elevation {
                writer.value(&(h * unit_factor));
            }
            writer.end_array();
        }

        writer.start_object_named("summary");

        if options.admin_crossings {
            writer.start_array_named("admins");
            for admin in &trip_leg.admin {
                writer.start_object();
                writer.kv("country_code", &admin.country_code);
                writer.kv("country_text", &admin.country_text);
                writer.kv("state_code", &admin.state_code);
                writer.kv("state_text", &admin.state_text);
                writer.end_object();
            }
            writer.end_array();

            if trip_leg.admin.len() > 1 {
                writer.start_array_named("admin_crossings");
                for pair in trip_leg.node.windows(2) {
                    let (node, next_node) = (&pair[0], &pair[1]);
                    if next_node.admin_index != node.admin_index {
                        writer.start_object();
                        writer.kv("from_admin_index", &node.admin_index);
                        writer.kv("to_admin_index", &next_node.admin_index);
                        let edge = node.edge.get();
                        writer.kv("begin_shape_index", &edge.begin_shape_index);
                        writer.kv("end_shape_index", &edge.end_shape_index);
                        writer.end_object();
                    }
                }
                writer.end_array();
            }
        }

        if !directions_leg.level_changes.is_empty() {
            writer.start_array_named("level_changes");
            for level_change in &directions_leg.level_changes {
                writer.start_array();
                writer.value(&level_change.shape_index);
                writer.set_precision(level_change.precision.max(1) as i32);
                writer.value(&level_change.level);
                writer.set_precision(K_DEFAULT_PRECISION);
                writer.end_array();
            }
            writer.end_array();
        }

        let leg_summary = directions_leg.summary.get();
        writer.kv("has_time_restrictions", &has_time_restrictions);
        writer.kv("has_toll", &(has_toll || leg_summary.has_toll));
        writer.kv("has_highway", &(has_highway || leg_summary.has_highway));
        writer.kv("has_ferry", &(has_ferry || leg_summary.has_ferry));
        writer.set_precision(K_COORDINATE_PRECISION);
        let bbox = leg_summary.bbox.get();
        writer.kv("min_lat", &pbx::lat(bbox.min_ll.get()));
        writer.kv("min_lon", &pbx::lng(bbox.min_ll.get()));
        writer.kv("max_lat", &pbx::lat(bbox.max_ll.get()));
        writer.kv("max_lon", &pbx::lng(bbox.max_ll.get()));
        writer.set_precision(K_DEFAULT_PRECISION);
        writer.kv("time", &leg_summary.time);
        writer.set_precision(length_prec);
        writer.kv("length", &leg_summary.length);
        writer.set_precision(K_DEFAULT_PRECISION);
        let last_node = trip_leg.node.last().expect("trip leg nodes");
        writer.kv("cost", &last_node.cost.get().elapsed_cost.get().cost);
        for (i, recost) in last_node.recosts.iter().enumerate() {
            let key = recost_key(options, i);
            if recost.elapsed_cost.is_some() {
                writer.kv(&key, &elapsed_seconds(recost));
            } else {
                writer.kv(&key, &());
            }
        }
        writer.end_object();

        writer.kv("shape", &directions_leg.shape);

        writer.end_object();
    }
    writer.end_array();
}

/// `valhalla_serializers::serialize`: the Valhalla JSON of every route (alternates after the
/// first).
#[must_use]
pub fn serialize(api: &mut Api) -> String {
    let api: &Api = api;
    let mut writer = WriterWrapper::new(4096);

    let routes = api.directions.get().routes.len();
    for i in 0..routes {
        if i == 1 {
            writer.start_array_named("alternates");
        }

        writer.start_object();
        writer.start_object_named("trip");

        locations(api, i, &mut writer);
        legs(api, i, &mut writer);
        openlr(api, i, &mut writer);
        summary(api, i, &mut writer);

        if !api.info.get().warnings.is_empty() {
            serialize_warnings(api, &mut writer);
        }

        writer.end_object();

        // the first route's object is the outer object, closed after the alternates
        if i > 0 {
            writer.end_object();
        }
    }

    if routes > 1 {
        writer.end_array();
    }

    if let Some(id) = options_id(api.options.get()) {
        writer.kv("id", id);
    }

    writer.end_object();
    writer.into_string()
}
