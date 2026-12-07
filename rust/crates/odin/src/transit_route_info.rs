//! Port of `valhalla/odin/transitrouteinfo.h` / `src/odin/transitrouteinfo.cc`.

use std::collections::VecDeque;

use proto::TransitPlatformInfo;

/// Transit route info of a maneuver, including its list of stops.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransitRouteInfo {
    pub onestop_id: String,
    pub block_id: u32,
    pub trip_id: u32,
    pub short_name: String,
    pub long_name: String,
    pub headsign: String,
    pub color: u32,
    pub text_color: u32,
    pub description: String,
    pub operator_onestop_id: String,
    pub operator_name: String,
    pub operator_url: String,
    pub transit_stops: VecDeque<TransitPlatformInfo>,
}

impl TransitRouteInfo {
    pub fn to_parameter_string(&self) -> String {
        format!(
            "{{ \"{}\", {}, {}, \"{}\", \"{}\", \"{}\", {}, {}, \"{}\", \"{}\", \"{}\", \"{}\" }}",
            self.onestop_id,
            self.block_id,
            self.trip_id,
            self.short_name,
            self.long_name,
            self.headsign,
            self.color,
            self.text_color,
            self.description,
            self.operator_onestop_id,
            self.operator_name,
            self.operator_url
        )
    }
}
