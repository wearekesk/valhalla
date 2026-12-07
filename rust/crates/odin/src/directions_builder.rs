//! Port of `odin/directionsbuilder.h` / `directionsbuilder.cc`.

use baldr::street_name::StreetNames;
use errors::ValhallaError;
use proto::directions_leg::Maneuver as DirectionsManeuver;
use proto::lat_lng::{HasLat, HasLng};
use proto::{
    Api, BoundingBox, DirectionsLeg, DirectionsRoute, DirectionsType, LatLng, Options, TravelMode,
    TripLeg, TripSign, TripSignElement,
};

use crate::enhanced_trip_path::{EnhancedTripLeg, EnhancedTripLegNode};
use crate::maneuver::Maneuver;
use crate::maneuvers_builder::ManeuversBuilder;
use crate::markup_formatter::MarkupFormatter;
use crate::narrative_builder_factory::NarrativeBuilderFactory;
use crate::sign::Sign;

// Minimum edge length to verify heading (~3 feet)
const K_MIN_LENGTH_HEADING: f32 = 0.001;

pub struct DirectionsBuilder;

impl DirectionsBuilder {
    /// Fills `api.directions` from `api.trip`: maneuvers unless `directions_type` is `none`,
    /// narrative when it is `instructions`. The error is the `what()` of the C++ exception.
    pub fn build(api: &mut Api, markup_formatter: &MarkupFormatter) -> Result<(), String> {
        let options = api.options.clone().unwrap_or_default();
        let trip = api.trip.get_or_insert_with(Default::default);
        let directions = api.directions.get_or_insert_with(Default::default);
        for trip_route in &mut trip.routes {
            directions.routes.push(DirectionsRoute::default());
            let directions_route = directions.routes.last_mut().unwrap();
            for trip_path in &mut trip_route.legs {
                directions_route.legs.push(DirectionsLeg::default());
                let trip_directions = directions_route.legs.last_mut().unwrap();

                if trip_path.node.is_empty() {
                    return Err(ValhallaError::from_code(210).message);
                }

                let mut maneuvers: Vec<Maneuver> = Vec::new();
                if options.directions_type() != DirectionsType::None {
                    Self::update_heading(trip_path);

                    maneuvers = ManeuversBuilder::new(&options, trip_path)
                        .build()
                        .map_err(|e| e.message)?;

                    if options.directions_type() == DirectionsType::Instructions {
                        let mut narrative_builder = NarrativeBuilderFactory::create(
                            &options,
                            Some(trip_path),
                            markup_formatter,
                        )?;
                        narrative_builder.build(&mut maneuvers);
                    }
                }

                Self::populate_directions_leg(&options, trip_path, &maneuvers, trip_directions);
            }
        }
        Ok(())
    }

    /// Update the heading of ~0 length edges.
    pub fn update_heading(etp: &mut TripLeg) {
        for x in 0..etp.node_size() {
            let Some(curr_edge) = etp.get_curr_edge(x) else {
                continue;
            };
            if !(curr_edge.length_km <= K_MIN_LENGTH_HEADING
                && curr_edge.begin_heading == 0
                && curr_edge.end_heading == 0)
            {
                continue;
            }
            let next = etp
                .get_next_edge(x)
                .filter(|e| e.length_km > K_MIN_LENGTH_HEADING)
                .map(|e| e.begin_heading);
            let prev = etp
                .get_prev_edge(x)
                .filter(|e| e.length_km > K_MIN_LENGTH_HEADING)
                .map(|e| e.end_heading);
            if let Some(heading) = next.or(prev) {
                let curr_edge = etp.get_curr_edge_mut(x).unwrap();
                curr_edge.begin_heading = heading;
                curr_edge.end_heading = heading;
            }
        }
    }

    pub fn populate_directions_leg(
        options: &Options,
        etp: &TripLeg,
        maneuvers: &[Maneuver],
        trip_directions: &mut DirectionsLeg,
    ) {
        trip_directions.trip_id = etp.trip_id;
        trip_directions.leg_id = etp.leg_id;
        trip_directions.leg_count = etp.leg_count;
        trip_directions.level_changes.clone_from(&etp.level_changes);

        trip_directions.location.clone_from(&etp.location);

        for maneuver in maneuvers {
            trip_directions
                .maneuver
                .push(Self::populate_maneuver(options, maneuver));
        }

        let summary = trip_directions.summary.get_or_insert_with(Default::default);
        summary.length = etp.get_length(options.units());
        summary.time = etp
            .get_enhanced_node(etp.get_last_node_index())
            .cost()
            .elapsed_cost
            .unwrap_or_default()
            .seconds;
        let bbox = etp.bbox();
        let min_ll = bbox.min_ll.unwrap_or_default();
        let max_ll = bbox.max_ll.unwrap_or_default();
        summary.bbox = Some(BoundingBox {
            min_ll: Some(lat_lng(lat(&min_ll), lng(&min_ll))),
            max_ll: Some(lat_lng(lat(&max_ll), lng(&max_ll))),
        });

        trip_directions.shape.clone_from(&etp.shape);

        let mut has_time_restrictions = false;
        for node in &etp.node {
            has_time_restrictions = node.edge().has_time_restrictions || has_time_restrictions;
        }
        summary.has_time_restrictions = has_time_restrictions;

        let etp_summary = etp.summary();
        summary.has_toll = etp_summary.has_toll;
        summary.has_highway = etp_summary.has_highway;
        summary.has_ferry = etp_summary.has_ferry;
    }

    fn populate_maneuver(options: &Options, maneuver: &Maneuver) -> DirectionsManeuver {
        let mut trip_maneuver = DirectionsManeuver {
            r#type: maneuver.r#type() as i32,
            text_instruction: maneuver.instruction().to_string(),
            begin_path_index: maneuver.begin_node_index(),
            end_path_index: maneuver.end_node_index(),
            street_name: street_names(maneuver.street_names()),
            begin_street_name: street_names(maneuver.begin_street_names()),
            length: maneuver.length(options.units()),
            time: maneuver.time(),
            begin_cardinal_direction: maneuver.begin_cardinal_direction() as i32,
            begin_heading: maneuver.begin_heading(),
            turn_degree: maneuver.turn_degree(),
            begin_shape_index: maneuver.begin_shape_index(),
            end_shape_index: maneuver.end_shape_index(),
            ..Default::default()
        };
        if maneuver.portions_toll() {
            trip_maneuver.portions_toll = true;
        }
        if maneuver.portions_highway() {
            trip_maneuver.portions_highway = true;
        }
        if maneuver.ferry() {
            trip_maneuver.portions_ferry = true;
        }

        trip_maneuver.has_time_restrictions = maneuver.has_time_restrictions();

        if maneuver.portions_unpaved() {
            trip_maneuver.portions_unpaved = true;
        }

        if maneuver.has_verbal_succinct_transition_instruction() {
            trip_maneuver.verbal_succinct_transition_instruction = maneuver
                .verbal_succinct_transition_instruction()
                .to_string();
        }
        if maneuver.has_verbal_transition_alert_instruction() {
            trip_maneuver.verbal_transition_alert_instruction =
                maneuver.verbal_transition_alert_instruction().to_string();
        }
        if maneuver.has_verbal_pre_transition_instruction() {
            trip_maneuver.verbal_pre_transition_instruction =
                maneuver.verbal_pre_transition_instruction().to_string();
        }
        if maneuver.has_verbal_post_transition_instruction() {
            trip_maneuver.verbal_post_transition_instruction =
                maneuver.verbal_post_transition_instruction().to_string();
        }

        if maneuver.has_exit_sign()
            || maneuver.has_guide_sign()
            || maneuver.has_junction_name_sign()
        {
            let signs = maneuver.signs();
            let mut trip_sign = TripSign::default();
            if maneuver.has_exit_number_sign() {
                trip_sign.exit_numbers = sign_elements(signs.exit_number_list());
            }
            if maneuver.has_exit_branch_sign() {
                trip_sign.exit_onto_streets = sign_elements(signs.exit_branch_list());
            }
            if maneuver.has_exit_toward_sign() {
                trip_sign.exit_toward_locations = sign_elements(signs.exit_toward_list());
            }
            if maneuver.has_exit_name_sign() {
                trip_sign.exit_names = sign_elements(signs.exit_name_list());
            }
            if maneuver.has_guide_branch_sign() {
                trip_sign.guide_onto_streets = sign_elements(signs.guide_branch_list());
            }
            if maneuver.has_guide_toward_sign() {
                trip_sign.guide_toward_locations = sign_elements(signs.guide_toward_list());
            }
            if maneuver.has_junction_name_sign() {
                trip_sign.junction_names = sign_elements(signs.junction_name_list());
            }
            trip_maneuver.sign = Some(trip_sign);
        }

        trip_maneuver
            .guidance_views
            .clone_from(maneuver.guidance_views());

        if maneuver.roundabout_exit_count() > 0 {
            trip_maneuver.roundabout_exit_count = maneuver.roundabout_exit_count();
        }

        trip_maneuver.roundabout_exit_street_names =
            street_names(maneuver.roundabout_exit_street_names());

        if !maneuver.depart_instruction().is_empty() {
            trip_maneuver.depart_instruction = maneuver.depart_instruction().to_string();
        }
        if !maneuver.verbal_depart_instruction().is_empty() {
            trip_maneuver.verbal_depart_instruction =
                maneuver.verbal_depart_instruction().to_string();
        }
        if !maneuver.arrive_instruction().is_empty() {
            trip_maneuver.arrive_instruction = maneuver.arrive_instruction().to_string();
        }
        if !maneuver.verbal_arrive_instruction().is_empty() {
            trip_maneuver.verbal_arrive_instruction =
                maneuver.verbal_arrive_instruction().to_string();
        }

        if maneuver.is_transit() {
            let transit_route = maneuver.transit_info();
            let mut info = proto::TransitRouteInfo::default();
            if !transit_route.onestop_id.is_empty() {
                info.onestop_id.clone_from(&transit_route.onestop_id);
            }
            if !transit_route.short_name.is_empty() {
                info.short_name.clone_from(&transit_route.short_name);
            }
            if !transit_route.long_name.is_empty() {
                info.long_name.clone_from(&transit_route.long_name);
            }
            if !transit_route.headsign.is_empty() {
                info.headsign.clone_from(&transit_route.headsign);
            }
            info.color = transit_route.color;
            info.text_color = transit_route.text_color;
            if !transit_route.description.is_empty() {
                info.description.clone_from(&transit_route.description);
            }
            if !transit_route.operator_onestop_id.is_empty() {
                info.operator_onestop_id
                    .clone_from(&transit_route.operator_onestop_id);
            }
            if !transit_route.operator_name.is_empty() {
                info.operator_name.clone_from(&transit_route.operator_name);
            }
            if !transit_route.operator_url.is_empty() {
                info.operator_url.clone_from(&transit_route.operator_url);
            }
            info.transit_stops = transit_route.transit_stops.iter().cloned().collect();
            trip_maneuver.transit_info = Some(info);
        }

        if maneuver.has_verbal_multi_cue() {
            trip_maneuver.verbal_multi_cue = true;
        }

        if maneuver.to_stay_on() {
            trip_maneuver.to_stay_on = true;
        }

        trip_maneuver.travel_mode = maneuver.travel_mode() as i32;
        trip_maneuver.bss_maneuver_type = maneuver.bss_maneuver_type() as i32;
        trip_maneuver.bss_info = Some(maneuver.bss_info().clone());
        trip_maneuver.landmarks.clone_from(maneuver.landmarks());

        match maneuver.travel_mode() {
            TravelMode::KDrive => trip_maneuver.vehicle_type = maneuver.vehicle_type() as i32,
            TravelMode::KPedestrian => {
                trip_maneuver.pedestrian_type = maneuver.pedestrian_type() as i32;
            }
            TravelMode::KBicycle => trip_maneuver.bicycle_type = maneuver.bicycle_type() as i32,
            TravelMode::KTransit => trip_maneuver.transit_type = maneuver.transit_type() as i32,
        }

        trip_maneuver
    }
}

fn lat(ll: &LatLng) -> f64 {
    match ll.has_lat {
        Some(HasLat::Lat(v)) => v,
        None => 0.0,
    }
}

fn lng(ll: &LatLng) -> f64 {
    match ll.has_lng {
        Some(HasLng::Lng(v)) => v,
        None => 0.0,
    }
}

fn lat_lng(lat: f64, lng: f64) -> LatLng {
    LatLng {
        has_lat: Some(HasLat::Lat(lat)),
        has_lng: Some(HasLng::Lng(lng)),
    }
}

fn pronunciation(p: Option<&baldr::street_name::Pronunciation>) -> Option<proto::Pronunciation> {
    p.map(|p| proto::Pronunciation {
        alphabet: p.alphabet,
        value: p.value.clone(),
    })
}

fn street_names(names: &StreetNames) -> Vec<proto::StreetName> {
    names
        .iter()
        .map(|street_name| proto::StreetName {
            value: street_name.value().to_string(),
            is_route_number: street_name.is_route_number(),
            pronunciation: pronunciation(street_name.pronunciation()),
            ..Default::default()
        })
        .collect()
}

fn sign_elements(signs: &[Sign]) -> Vec<TripSignElement> {
    signs
        .iter()
        .map(|sign| TripSignElement {
            text: sign.text().to_string(),
            is_route_number: sign.is_route_number(),
            consecutive_count: sign.consecutive_count(),
            pronunciation: pronunciation(sign.pronunciation()),
            ..Default::default()
        })
        .collect()
}
