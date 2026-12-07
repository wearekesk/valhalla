//! Port of `src/thor/triplegbuilder_utils.h` (the multimodal node builder), plus the pieces of
//! `valhalla/proto_conversions.h` the trip leg builder needs that the proto crate does not
//! provide.

// the binary searches keep the C++ shape
#![allow(clippy::manual_midpoint, clippy::comparison_chain)]

use baldr::attributes_controller as keys;
use baldr::datetime as dt;
use baldr::graph_tile::GraphTile;
use baldr::{
    AttributesController, DirectedEdge, GraphId, NodeInfo, NodeType, TransitSchedule, Use,
};
use errors::ValhallaError;
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::constants::{K_SECONDS_PER_DAY, K_SECONDS_PER_MINUTE};
use prost::Message;
use proto::{Location, TransitPlatformInfo, trip_leg};
use sif::{ModeCosting, TravelMode};

use crate::pathalgorithm::{std_error, std_exception};

/// NUL terminated bytes of the text list starting at `offset`.
fn text_at(textlist: &[u8], offset: usize) -> &[u8] {
    let rest = &textlist[offset.min(textlist.len())..];
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    &rest[..end]
}

/// The lane masks of the turn lanes of edge `idx`.
pub fn turnlanes(tile: &GraphTile, idx: u32) -> Vec<u16> {
    let offset = tile.turnlanes_offset(idx);
    if offset == 0 {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(text_at(tile.textlist(), offset as usize)).into_owned();
    baldr::TurnLanes::lanemasks(&text).unwrap_or_default()
}

// ---- proto_conversions.h ----

/// `GetRoadClass`
pub fn road_class(rc: baldr::RoadClass) -> i32 {
    i32::from(rc.0.min(7))
}

/// `GetTripLegSpeedType`
pub fn speed_type(t: baldr::SpeedType) -> i32 {
    i32::from(t.0 & 1)
}

/// `GetTripLegHovType`
pub fn hov_type(t: baldr::HOVEdgeType) -> i32 {
    i32::from(t.0 & 1)
}

/// `GetTripLegSurface`
pub fn surface(s: baldr::Surface) -> i32 {
    i32::from(s.0.min(7))
}

/// `GetTripLegVehicleType`
pub fn vehicle_type(t: u8) -> i32 {
    if t <= sif::VehicleType::MotorScooter.0 {
        i32::from(t)
    } else {
        0
    }
}

/// `GetTripLegPedestrianType`
pub fn pedestrian_type(t: u8) -> i32 {
    if t <= sif::PedestrianType::Blind.0 {
        i32::from(t)
    } else {
        0
    }
}

/// `GetTripLegBicycleType`
pub fn bicycle_type(t: u8) -> i32 {
    if t <= sif::BicycleType::Mountain.0 {
        i32::from(t)
    } else {
        0
    }
}

/// `GetTripLegTransitType`
pub fn transit_type(t: baldr::TransitType) -> i32 {
    i32::from(t.0.min(7))
}

/// `GetTripLegTraversability`
pub fn traversability(t: baldr::Traversability) -> i32 {
    i32::from(t.0 & 3)
}

/// `GetTripLegSideOfStreet`
pub fn side_of_street(sos: i32) -> i32 {
    if (0..=2).contains(&sos) { sos } else { 0 }
}

/// `GetTripLegNodeType`
pub fn node_type(t: NodeType) -> Result<i32, ValhallaError> {
    if t.0 <= NodeType::Elevator.0 {
        Ok(i32::from(t.0))
    } else {
        Err(std_exception(format!(
            "proto_conversions.h Unhandled NodeType: {}",
            t.0
        )))
    }
}

/// `GetTripPronunciationAlphabet`: baldr's alphabets start at 1 with `kNone` last.
pub fn pronunciation_alphabet(a: u8) -> i32 {
    if (1..=4).contains(&a) {
        i32::from(a)
    } else {
        0
    }
}

/// `GetTripLanguageTag(Language)`: tags 1..=72 share their values; the rest are unspecified.
pub fn language_tag(l: u8) -> i32 {
    if (1..=72).contains(&l) {
        i32::from(l)
    } else {
        0
    }
}

/// `GetTripLegCycleLane`
pub fn cycle_lane(c: baldr::CycleLane) -> i32 {
    i32::from(c.0 & 3)
}

/// `GetTripLegSacScale`
pub fn sac_scale(s: baldr::SacScale) -> i32 {
    i32::from(s.0.min(6))
}

/// `GetTripLegUse`
pub fn trip_leg_use(u: Use) -> i32 {
    match u.0 {
        24 => trip_leg::Use::KFootwayUse as i32,
        v @ (0..=12 | 20 | 21 | 25..=34 | 36 | 40..=43 | 50..=54) => i32::from(v),
        _ => trip_leg::Use::KRoadUse as i32,
    }
}

// ---- MultimodalBuilder ----

fn set_ll(ll: &mut Option<proto::LatLng>, p: midgard::PointLL) {
    *ll = Some(proto::LatLng {
        has_lat: Some(proto::lat_lng::HasLat::Lat(p.lat())),
        has_lng: Some(proto::lat_lng::HasLng::Lng(p.lng())),
    });
}

/// `MultimodalBuilder`: transit and bike share details of trip nodes.
#[derive(Debug)]
pub struct MultimodalBuilder {
    pub arrival_time: String,
    pub block_id: u32,
    pub assumed_schedule: bool,
    pub prev_transit_node_type: i32,
}

impl Default for MultimodalBuilder {
    fn default() -> Self {
        Self {
            arrival_time: String::new(),
            block_id: 0,
            assumed_schedule: false,
            prev_transit_node_type: proto::transit_platform_info::Type::KStop as i32,
        }
    }
}

impl MultimodalBuilder {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        origin: &Location,
        time_info: &baldr::TimeInfo,
        trip_node: &mut trip_leg::Node,
        trip_id: u32,
        node: &NodeInfo,
        startnode: GraphId,
        directededge: &DirectedEdge,
        edge: GraphId,
        start_tile: &GraphTilePtr,
        graphtile: &GraphTilePtr,
        mode_costing: &ModeCosting,
        controller: &AttributesController,
        reader: &GraphReader,
    ) -> Result<(), ValhallaError> {
        Self::add_bss_node(trip_node, node, directededge, start_tile, mode_costing)?;
        Self::add_transit_nodes(
            trip_node, node, startnode, start_tile, graphtile, controller,
        )?;
        self.add_transit_info(
            origin,
            time_info,
            trip_node,
            trip_id,
            node,
            directededge,
            edge,
            start_tile,
            graphtile,
            controller,
            reader,
        )
    }

    fn add_bss_node(
        trip_node: &mut trip_leg::Node,
        node: &NodeInfo,
        directededge: &DirectedEdge,
        start_tile: &GraphTilePtr,
        mode_costing: &ModeCosting,
    ) -> Result<(), ValhallaError> {
        let pedestrian = &mode_costing[TravelMode::Pedestrian.0 as usize];
        let bicycle = &mode_costing[TravelMode::Bicycle.0 as usize];
        if let (true, Some(ped), Some(bike)) =
            (node.node_type() == NodeType::BikeShare, pedestrian, bicycle)
        {
            let edgeinfo = start_tile.edgeinfo(directededge).map_err(std_error)?;
            let tags = edgeinfo.get_tags().map_err(std_error)?;
            let info = trip_node.bss_info.get_or_insert_with(Default::default);
            if let Some((_, v)) = tags.iter().find(|(t, _)| *t == baldr::TaggedValue::BssInfo) {
                // bad data is treated as missing data
                if let Ok(parsed) = proto::BikeShareStationInfo::decode(v.as_slice()) {
                    *info = parsed;
                }
            }
            info.rent_cost = ped.bss_cost().secs;
            info.return_cost = bike.bss_cost().secs;
        }
        Ok(())
    }

    fn add_transit_nodes(
        trip_node: &mut trip_leg::Node,
        node: &NodeInfo,
        startnode: GraphId,
        start_tile: &GraphTilePtr,
        graphtile: &GraphTilePtr,
        controller: &AttributesController,
    ) -> Result<(), ValhallaError> {
        let stop_index = || -> Result<u32, ValhallaError> {
            Ok(start_tile
                .node(startnode.id() as usize)
                .map_err(std_error)?
                .stop_index())
        };
        if node.node_type() == NodeType::TransitStation {
            let station = start_tile
                .get_transit_stop(stop_index()?)
                .map_err(std_error)?;
            let info = trip_node
                .transit_station_info
                .get_or_insert_with(Default::default);
            if let Some(station) = station {
                if controller.enabled(keys::K_NODE_TRANSIT_STATION_INFO_ONESTOP_ID)
                    && station.one_stop_offset() != 0
                {
                    info.onestop_id = graphtile
                        .get_name(station.one_stop_offset())
                        .map_err(std_error)?;
                }
                if controller.enabled(keys::K_NODE_TRANSIT_STATION_INFO_NAME)
                    && station.name_offset() != 0
                {
                    info.name = graphtile
                        .get_name(station.name_offset())
                        .map_err(std_error)?;
                }
                info.ll.get_or_insert_with(Default::default);
                if controller.enabled(keys::K_NODE_TRANSIT_STATION_INFO_LAT_LON) {
                    set_ll(&mut info.ll, node.latlng(start_tile.header().base_ll()));
                }
            }
        }
        if node.node_type() == NodeType::TransitEgress {
            let egress = start_tile
                .get_transit_stop(stop_index()?)
                .map_err(std_error)?;
            let info = trip_node
                .transit_egress_info
                .get_or_insert_with(Default::default);
            if let Some(egress) = egress {
                if controller.enabled(keys::K_NODE_TRANSIT_EGRESS_INFO_ONESTOP_ID)
                    && egress.one_stop_offset() != 0
                {
                    info.onestop_id = graphtile
                        .get_name(egress.one_stop_offset())
                        .map_err(std_error)?;
                }
                if controller.enabled(keys::K_NODE_TRANSIT_EGRESS_INFO_NAME)
                    && egress.name_offset() != 0
                {
                    info.name = graphtile
                        .get_name(egress.name_offset())
                        .map_err(std_error)?;
                }
                info.ll.get_or_insert_with(Default::default);
                if controller.enabled(keys::K_NODE_TRANSIT_EGRESS_INFO_LAT_LON) {
                    set_ll(&mut info.ll, node.latlng(start_tile.header().base_ll()));
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_transit_info(
        &mut self,
        origin: &Location,
        time_info: &baldr::TimeInfo,
        trip_node: &mut trip_leg::Node,
        trip_id: u32,
        node: &NodeInfo,
        directededge: &DirectedEdge,
        edge: GraphId,
        start_tile: &GraphTilePtr,
        graphtile: &GraphTilePtr,
        controller: &AttributesController,
        reader: &GraphReader,
    ) -> Result<(), ValhallaError> {
        if !node.is_transit() {
            return Ok(());
        }
        let platform = start_tile
            .get_transit_stop(node.stop_index())
            .map_err(std_error)?;
        let info: &mut TransitPlatformInfo = trip_node
            .transit_platform_info
            .get_or_insert_with(Default::default);
        let ty_enabled = controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_TYPE);
        if directededge.use_type() == Use::Rail {
            if ty_enabled {
                info.r#type = proto::transit_platform_info::Type::KStation as i32;
            }
            self.prev_transit_node_type = proto::transit_platform_info::Type::KStation as i32;
        } else if directededge.use_type() == Use::PlatformConnection {
            if ty_enabled {
                info.r#type = self.prev_transit_node_type;
            }
        } else {
            if ty_enabled {
                info.r#type = proto::transit_platform_info::Type::KStop as i32;
            }
            self.prev_transit_node_type = proto::transit_platform_info::Type::KStop as i32;
        }

        if let Some(platform) = platform {
            if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_ONESTOP_ID)
                && platform.one_stop_offset() != 0
            {
                info.onestop_id = graphtile
                    .get_name(platform.one_stop_offset())
                    .map_err(std_error)?;
            }
            if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_NAME)
                && platform.name_offset() != 0
            {
                info.name = graphtile
                    .get_name(platform.name_offset())
                    .map_err(std_error)?;
            }
            // station name and info for all platforms
            let first = node.edge_index() as usize;
            let edges = start_tile.directed_edges();
            for idx in 0..node.edge_count() as usize {
                let de = &edges[first + idx];
                if de.use_type() == Use::PlatformConnection {
                    let endnode = de.endnode();
                    let endtile = reader.get_graph_tile(endnode).ok_or_else(|| {
                        std_exception(format!(
                            "TripLegBuilder::Build failed, tile no longer available {}",
                            endnode.tile_base()
                        ))
                    })?;
                    let ni2 = endtile.node(endnode.id() as usize).map_err(std_error)?;
                    if let Some(station) = endtile
                        .get_transit_stop(ni2.stop_index())
                        .map_err(std_error)?
                    {
                        if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_STATION_ONESTOP_ID)
                            && station.one_stop_offset() != 0
                        {
                            info.station_onestop_id = endtile
                                .get_name(station.one_stop_offset())
                                .map_err(std_error)?;
                        }
                        if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_STATION_NAME)
                            && station.name_offset() != 0
                        {
                            info.station_name =
                                endtile.get_name(station.name_offset()).map_err(std_error)?;
                        }
                    }
                    break;
                }
            }
            info.ll.get_or_insert_with(Default::default);
            if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_LAT_LON) {
                set_ll(&mut info.ll, node.latlng(start_tile.header().base_ll()));
            }
        }

        if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_ARRIVAL_DATE_TIME)
            && !self.arrival_time.is_empty()
        {
            info.arrival_date_time.clone_from(&self.arrival_time);
        }

        if trip_id != 0 {
            let lineid = graphtile
                .directededge(edge.id() as usize)
                .map_err(std_error)?
                .lineid();
            let departure = graphtile
                .get_transit_departure(
                    lineid,
                    trip_id,
                    (time_info.second_of_week % u64::from(K_SECONDS_PER_DAY)) as u32,
                )
                .map_err(std_error)?;

            self.assumed_schedule = false;
            if !origin.date_time.is_empty() {
                let origin_pivot_days =
                    dt::days_from_pivot_date(dt::get_formatted_date(&origin.date_time));
                let date_created = graphtile.header().date_created();
                let days_from_creation = origin_pivot_days.wrapping_sub(date_created);
                // upstream dereferences the departure here without a null check
                let end_day = match departure {
                    Some(d) => graphtile
                        .get_transit_schedule(d.schedule_index())
                        .map_err(std_error)?
                        .map_or(0, TransitSchedule::end_day),
                    None => 0,
                };
                if date_created > origin_pivot_days || days_from_creation > end_day {
                    if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_ASSUMED_SCHEDULE) {
                        info.assumed_schedule = true;
                    }
                    self.assumed_schedule = true;
                }
            }

            if let Some(d) = departure {
                let round_up_mins = |seconds: u32| {
                    let remainder = seconds % K_SECONDS_PER_MINUTE;
                    if remainder != 0 {
                        seconds.wrapping_add(K_SECONDS_PER_MINUTE - remainder)
                    } else {
                        seconds
                    }
                };
                let tz = dt::get_tz_db().from_index(node.timezone() as usize);
                let duration = |seconds: u32| -> String {
                    let mut s = tz.map_or_else(String::new, |tz| {
                        dt::get_duration(&time_info.date_time(), seconds, tz)
                    });
                    if let Some(found) = s.rfind(' ') {
                        s.truncate(found);
                    }
                    s
                };
                let dtime = duration(round_up_mins(
                    d.departure_time().wrapping_sub(time_info.day_seconds()),
                ));
                if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_DEPARTURE_DATE_TIME) {
                    info.departure_date_time = dtime;
                }
                self.arrival_time = duration(round_up_mins(
                    d.departure_time()
                        .wrapping_add(d.elapsed_time())
                        .wrapping_sub(time_info.day_seconds()),
                ));
                self.block_id = d.blockid();
            }
        } else {
            self.arrival_time.clear();
            self.block_id = 0;
            if controller.enabled(keys::K_NODE_TRANSIT_PLATFORM_INFO_ASSUMED_SCHEDULE)
                && self.assumed_schedule
            {
                info.assumed_schedule = true;
            }
            self.assumed_schedule = false;
        }
        Ok(())
    }
}
