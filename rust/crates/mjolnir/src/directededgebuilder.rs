//! Port of `valhalla/mjolnir/directededgebuilder.h` / `src/mjolnir/directededgebuilder.cc`.

use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS,
    K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS,
    K_WHEELCHAIR_ACCESS, RoadClass, SpeedType, Surface, Use,
};
use baldr::{DirectedEdge, GraphId};

use crate::error::Result;
use crate::osmway::OSMWay;

/// Arguments of the `DirectedEdgeBuilder` constructor that are not on the way.
#[derive(Debug, Clone, Copy)]
pub struct DirectedEdgeArgs {
    pub endnode: GraphId,
    pub forward: bool,
    pub length: f64,
    pub speed: u32,
    pub truck_speed: u32,
    pub use_: Use,
    pub rc: RoadClass,
    pub localidx: u32,
    pub signal: bool,
    pub stop_sign: bool,
    pub yield_sign: bool,
    pub minor: bool,
    pub restrictions: u32,
    pub bike_network: u32,
    pub reclass_ferry: bool,
    pub rc_hierarchy: RoadClass,
}

/// `DirectedEdgeBuilder(way, endnode, forward, ...)`: a directed edge initialized from a way.
pub fn build_directed_edge(way: &OSMWay, a: &DirectedEdgeArgs) -> Result<DirectedEdge> {
    let mut e = DirectedEdge::default();
    let forward = a.forward;
    e.set_endnode(a.endnode);
    e.set_use(a.use_);
    e.set_speed(a.speed);
    e.set_truck_speed(a.truck_speed);
    e.set_length(a.length)?;

    if way.ferry() && way.use_() != Use::Construction {
        e.set_use(Use::Ferry);
    }
    if way.rail() && way.use_() != Use::Construction {
        e.set_use(Use::RailFerry);
    }
    e.set_toll(way.toll());
    if a.bike_network != 0 {
        e.set_bike_network(true);
    }
    e.set_truck_route(way.truck_route());

    if a.rc_hierarchy < RoadClass::Invalid {
        e.set_hierarchy_roadclass(a.rc_hierarchy, false);
    }

    if way.ferry() {
        e.set_dest_only(false);
    } else {
        e.set_dest_only(!a.reclass_ferry && (way.destination_only() || way.no_thru_traffic()));
    }

    e.set_dest_only_hgv(way.destination_only_hgv());
    e.set_dismount(way.dismount());
    e.set_use_sidepath(way.use_sidepath());
    e.set_sac_scale(way.sac_scale());
    e.set_surface(way.surface());
    e.set_tunnel(way.tunnel());
    e.set_roundabout(way.roundabout());
    e.set_bridge(way.bridge());
    e.set_indoor(way.indoor());
    e.set_link(way.link());
    e.set_hov_type(way.hov_type());
    e.set_classification(a.rc);
    e.set_localedgeidx(a.localidx);
    e.set_restrictions(a.restrictions);
    e.set_traffic_signal(a.signal);
    e.set_stop_sign(a.stop_sign);
    e.set_yield_sign(a.yield_sign);
    // temporarily the deadend flag tells whether the stop or yield applies to the minor roads
    e.set_deadend(a.minor);
    e.set_sidewalk_left(way.sidewalk_left());
    e.set_sidewalk_right(way.sidewalk_right());

    let tagged_speed =
        way.tagged_speed() || way.forward_tagged_speed() || way.backward_tagged_speed();
    e.set_speed_type(if tagged_speed {
        SpeedType::Tagged
    } else {
        SpeedType::Classified
    });
    e.set_lit(way.lit());

    e.set_forward(forward);
    let mut fwd = 0u32;
    let mut rev = 0u32;
    let mut mode = |f: bool, b: bool, bit: u16| {
        let bit = u32::from(bit);
        if (f && forward) || (b && !forward) {
            fwd |= bit;
        }
        if (f && !forward) || (b && forward) {
            rev |= bit;
        }
    };
    mode(way.auto_forward(), way.auto_backward(), K_AUTO_ACCESS);
    mode(way.truck_forward(), way.truck_backward(), K_TRUCK_ACCESS);
    mode(way.bus_forward(), way.bus_backward(), K_BUS_ACCESS);
    mode(way.bike_forward(), way.bike_backward(), K_BICYCLE_ACCESS);
    mode(way.moped_forward(), way.moped_backward(), K_MOPED_ACCESS);
    mode(
        way.motorcycle_forward(),
        way.motorcycle_backward(),
        K_MOTORCYCLE_ACCESS,
    );
    mode(
        way.emergency_forward(),
        way.emergency_backward(),
        K_EMERGENCY_ACCESS,
    );
    mode(way.hov_forward(), way.hov_backward(), K_HOV_ACCESS);
    mode(way.taxi_forward(), way.taxi_backward(), K_TAXI_ACCESS);
    mode(
        way.pedestrian_forward(),
        way.pedestrian_backward(),
        K_PEDESTRIAN_ACCESS,
    );
    if way.use_() != Use::Steps
        && way.use_() != Use::Ladder
        && way.use_() != Use::Construction
        && way.surface() != Surface::Impassable
    {
        if way.wheelchair_tag() && way.wheelchair() {
            fwd |= u32::from(K_WHEELCHAIR_ACCESS);
            rev |= u32::from(K_WHEELCHAIR_ACCESS);
        } else if !way.wheelchair_tag() {
            if (way.pedestrian_forward() && forward) || (way.pedestrian_backward() && !forward) {
                fwd |= u32::from(K_WHEELCHAIR_ACCESS);
            }
            if (way.pedestrian_forward() && !forward) || (way.pedestrian_backward() && forward) {
                rev |= u32::from(K_WHEELCHAIR_ACCESS);
            }
        }
    }
    e.set_forwardaccess(fwd);
    e.set_reverseaccess(rev);
    Ok(e)
}
