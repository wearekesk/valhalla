//! `src/tyr/route_serializer.cc`: route output dispatch by format, and GPX.

use std::fmt::Write as _;

use json::fmt::format_fixed;
use midgard::pointll::PointLL;
use proto::options::Format;
use proto::{Api, TripLeg};

use crate::pbx::Msg;
use crate::serializers::{decode_shape, serialize_pbf};

const DIGITS_PRECISION: usize = 6;

fn gpx_point(out: &mut String, tag: &str, p: &PointLL) {
    let _ = write!(
        out,
        r#"<{tag} lon="{}" lat="{}">"#,
        format_fixed(p.lng(), DIGITS_PRECISION),
        format_fixed(p.lat(), DIGITS_PRECISION)
    );
}

/// `pathToGPX`: the shape points as waypoints and each leg's intersections as a route.
#[must_use]
pub fn path_to_gpx(legs: &[TripLeg]) -> String {
    let mut gpx = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><gpx version="1.1" creator="libvalhalla"><metadata/>"#,
    );

    for leg in legs {
        let wpts = decode_shape(&leg.shape);
        for wpt in &wpts {
            gpx_point(&mut gpx, "wpt", wpt);
            gpx.push_str("</wpt>");
        }

        gpx.push_str("<rte>");
        let mut last_id = u64::MAX;
        for node in &leg.node {
            // the last node has no edge: it uses the last shape point
            let mut shape_idx = wpts.len().wrapping_sub(1);
            if let Some(edge) = &node.edge {
                last_id = edge.way_id;
                shape_idx = edge.begin_shape_index as usize;
            }
            gpx_point(&mut gpx, "rtept", &wpts[shape_idx]);
            let _ = write!(gpx, "<name>{last_id}</name></rtept>");
        }
        gpx.push_str("</rte>");
    }

    gpx.push_str("</gpx>");
    gpx
}

/// `serializeDirections`: the route in the request's output format.
///
/// # Panics
/// For a format routes cannot be written in (the C++ rethrows with no active exception).
#[must_use]
pub fn serialize_directions(request: &mut Api) -> Vec<u8> {
    match request.options.get().format() {
        Format::Osrm => crate::route_serializer_osrm::serialize(request).into_bytes(),
        Format::Gpx => path_to_gpx(&request.trip.get().routes[0].legs).into_bytes(),
        Format::Json => crate::route_serializer_valhalla::serialize(request).into_bytes(),
        Format::Pbf => serialize_pbf(request),
        f => panic!("unsupported directions format {f:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpx_of_one_edge() {
        let shape = [PointLL::new(5.1, 52.2), PointLL::new(5.2, 52.3)];
        let leg = TripLeg {
            shape: midgard::encoded::encode_default(&shape),
            node: vec![
                proto::trip_leg::Node {
                    edge: Some(proto::trip_leg::Edge {
                        way_id: 42,
                        begin_shape_index: 0,
                        end_shape_index: 1,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                proto::trip_leg::Node::default(),
            ],
            ..Default::default()
        };
        assert_eq!(
            path_to_gpx(&[leg]),
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?><gpx version="1.1" creator="libvalhalla"><metadata/>"#,
                r#"<wpt lon="5.100000" lat="52.200000"></wpt><wpt lon="5.200000" lat="52.300000"></wpt>"#,
                r#"<rte><rtept lon="5.100000" lat="52.200000"><name>42</name></rtept>"#,
                r#"<rtept lon="5.200000" lat="52.300000"><name>42</name></rtept></rte></gpx>"#
            )
        );
    }
}
