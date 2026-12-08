//! Port of `valhalla/baldr/accessrestriction.h` / `src/baldr/accessrestriction.cc` (16 bytes).

use crate::bitfield;
use crate::graphconstants::AccessType;

/// A per-edge access restriction (max height, timed access, ...).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct AccessRestriction {
    w0: u64,
    value: u64,
}

const _: () = assert!(std::mem::size_of::<AccessRestriction>() == 16);

bitfield! { AccessRestriction {
    w0: u64 {
        pub edgeindex -> u32, pub set_edgeindex: 22,
        pub access_type -> AccessType, set_access_type: 6,
        pub modes -> u32, set_modes: 12,
        pub except_destination -> bool, pub set_except_destination: 1,
        spare -> u64, set_spare: 23,
    }
}}

/// Names of `AccessType` values, indexed by value (`kTypeToString`).
pub const ACCESS_TYPE_STRINGS: [&str; 10] = [
    "hazmat",
    "max_height",
    "max_width",
    "max_length",
    "max_weight",
    "max_axle_load",
    "timed_allowed",
    "timed_denied",
    "destination_allowed",
    "max_axles",
];

impl AccessRestriction {
    #[must_use]
    pub fn new(
        edgeindex: u32,
        access_type: AccessType,
        modes: u32,
        value: u64,
        except_destination: bool,
    ) -> Self {
        let mut r = Self { w0: 0, value };
        r.set_edgeindex(edgeindex);
        r.set_access_type(access_type);
        r.set_modes(modes);
        r.set_except_destination(except_destination);
        r
    }

    /// The restriction value; meaning depends on the type (e.g. centimeters, a time domain).
    #[must_use]
    pub fn value(&self) -> u64 {
        self.value
    }

    pub fn set_value(&mut self, v: u64) {
        self.value = v;
    }

    /// The C++ `operator<`: edge index, modes, type, value.
    #[must_use]
    pub fn cpp_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.edgeindex()
            .cmp(&other.edgeindex())
            .then(self.modes().cmp(&other.modes()))
            .then(self.access_type().cmp(&other.access_type()))
            .then(self.value().cmp(&other.value()))
    }
}

/// `AccessType` names in `AccessRestriction::json`, by value.
const ACCESS_RESTRICTION_TYPES: [&str; 10] = [
    "hazmat",
    "max_height",
    "max_width",
    "max_length",
    "max_weight",
    "max_axle_load",
    "timed_allowed",
    "timed_denied",
    "destination_allowed",
    "max_axles",
];

impl AccessRestriction {
    /// `AccessRestriction::json`
    pub fn json(&self, writer: &mut json::WriterWrapper) {
        use crate::graphconstants::{
            K_AUTO_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_MOPED_ACCESS,
            K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS,
            K_WHEELCHAIR_ACCESS,
        };
        let access_type = self.access_type();
        let restriction_type = ACCESS_RESTRICTION_TYPES
            .get(usize::from(access_type.0))
            .copied()
            .unwrap_or("unsupported");
        let modes = self.modes();
        let has = |mask: u16| modes & u32::from(mask) != 0;

        writer.start_object();
        writer.kv("type", restriction_type);
        writer.kv("edge_index", &u64::from(self.edgeindex()));
        writer.kv("bus", &has(K_BUS_ACCESS));
        writer.kv("car", &has(K_AUTO_ACCESS));
        writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
        writer.kv("HOV", &has(K_HOV_ACCESS));
        writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
        writer.kv("taxi", &has(K_TAXI_ACCESS));
        writer.kv("truck", &has(K_TRUCK_ACCESS));
        writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
        writer.kv("moped", &has(K_MOPED_ACCESS));
        writer.kv("motorcycle", &has(K_MOTORCYCLE_ACCESS));
        writer.kv("except_destination", &self.except_destination());

        match access_type {
            AccessType::TimedAllowed | AccessType::TimedDenied | AccessType::DestinationAllowed => {
                writer.start_object_named("value");
                writer.kv("time_domain", &self.value());
                writer.end_object();
            }
            AccessType::MaxAxles => writer.kv("value", &self.value()),
            AccessType::Hazmat => writer.kv("value", &(self.value() != 0)),
            _ => {
                writer.set_precision(2);
                writer.kv("value", &(self.value() as f64 * 0.01));
                writer.set_precision(3);
            }
        }
        writer.end_object();
    }
}
