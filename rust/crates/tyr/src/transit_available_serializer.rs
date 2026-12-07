//! `src/tyr/transit_available_serializer.cc`: whether transit is near each location.

use json::WriterWrapper;
use proto::Api;
use proto::location::HasRadius;

use crate::pbx::{self, Msg};
use crate::serializers::K_COORDINATE_PRECISION;

/// `serializeTransitAvailable`
#[must_use]
pub fn serialize_transit_available(request: &Api) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.start_array();
    for location in &request.options.get().locations {
        writer.set_precision(K_COORDINATE_PRECISION);
        writer.start_object();
        let ll = location.ll.get();
        writer.kv("input_lat", &pbx::lat(ll));
        writer.kv("input_lon", &pbx::lng(ll));
        let radius = match location.has_radius {
            Some(HasRadius::Radius(r)) => u64::from(r),
            None => 0,
        };
        writer.kv("radius", &radius);
        writer.kv("istransit", &location.transit_available);
        writer.end_object();
    }
    writer.end_array();
    writer.into_string()
}
