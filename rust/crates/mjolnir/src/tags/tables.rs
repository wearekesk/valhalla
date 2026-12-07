//! The data tables of `graph.lua` / `admin.lua`, loaded from `data/tags.toml` /
//! `data/admin_tags.toml` (embedded) or from an override file.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;

use crate::error::{MjolnirError, Result};

/// The embedded `data/tags.toml`.
pub const EMBEDDED_GRAPH_TABLES: &str = include_str!("../../data/tags.toml");
/// The embedded `data/admin_tags.toml`.
pub const EMBEDDED_ADMIN_TABLES: &str = include_str!("../../data/admin_tags.toml");

/// A Lua table of strings (`["yes"] = "true"`).
pub type StrTable = BTreeMap<String, String>;
/// A Lua table of numbers (`["yes"] = 1`).
pub type NumTable = BTreeMap<String, f64>;

/// Every top-level data table of `graph.lua`, with the Lua names.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GraphTables {
    pub highway: BTreeMap<String, StrTable>,
    pub road_class: NumTable,
    pub restriction: NumTable,
    /// Keyed by the road class number as a string (`[0] = 105` in Lua).
    pub default_speed: NumTable,
    pub access: StrTable,
    pub private: StrTable,
    pub no_thru_traffic: StrTable,
    pub sidewalk: StrTable,
    #[serde(rename = "use")]
    pub use_: NumTable,
    pub motor_vehicle: StrTable,
    /// `vehicle = motor_vehicle` in Lua.
    pub vehicle: StrTable,
    pub moped: StrTable,
    pub foot: StrTable,
    pub wheelchair: StrTable,
    pub bus: StrTable,
    pub taxi: StrTable,
    pub psv: StrTable,
    pub truck: StrTable,
    pub truck_hgv: StrTable,
    pub hazmat: StrTable,
    pub shoulder: StrTable,
    pub shoulder_right: StrTable,
    pub shoulder_left: StrTable,
    pub bicycle: StrTable,
    pub cycleway: StrTable,
    pub bike_reverse: StrTable,
    pub bus_reverse: StrTable,
    pub shared: NumTable,
    pub buffer: NumTable,
    pub dedicated: NumTable,
    pub separated: NumTable,
    pub oneway: StrTable,
    pub bridge: StrTable,
    pub tunnel: StrTable,
    pub toll: StrTable,
    pub lit: StrTable,
    pub conditional_access_restriction: NumTable,
    pub motor_vehicle_node: NumTable,
    pub bicycle_node: NumTable,
    pub foot_node: NumTable,
    pub wheelchair_node: NumTable,
    pub moped_node: NumTable,
    pub motor_cycle_node: NumTable,
    pub bus_node: NumTable,
    pub taxi_node: NumTable,
    pub truck_node: NumTable,
    pub psv_bus_node: NumTable,
    pub psv_taxi_node: NumTable,
}

/// Every top-level data table of `admin.lua`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AdminTables {
    pub drive_on_right: StrTable,
    pub allow_intersection_names: StrTable,
}

impl GraphTables {
    pub fn from_toml_str(text: &str) -> Result<Self> {
        toml::from_str(text)
            .map_err(|e| MjolnirError::Runtime(format!("invalid tag transform tables: {e}")))
    }

    pub fn from_toml_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| {
            MjolnirError::io(
                format!("reading tag transform tables {}", path.display()),
                e,
            )
        })?;
        Self::from_toml_str(&text)
    }

    /// The embedded tables, parsed once.
    pub fn embedded() -> Arc<GraphTables> {
        static TABLES: OnceLock<Arc<GraphTables>> = OnceLock::new();
        TABLES
            .get_or_init(|| {
                Arc::new(
                    Self::from_toml_str(EMBEDDED_GRAPH_TABLES)
                        .expect("embedded data/tags.toml is valid"),
                )
            })
            .clone()
    }
}

impl AdminTables {
    pub fn from_toml_str(text: &str) -> Result<Self> {
        toml::from_str(text)
            .map_err(|e| MjolnirError::Runtime(format!("invalid admin transform tables: {e}")))
    }

    pub fn from_toml_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|e| {
            MjolnirError::io(
                format!("reading admin transform tables {}", path.display()),
                e,
            )
        })?;
        Self::from_toml_str(&text)
    }

    /// The embedded tables, parsed once.
    pub fn embedded() -> Arc<AdminTables> {
        static TABLES: OnceLock<Arc<AdminTables>> = OnceLock::new();
        TABLES
            .get_or_init(|| {
                Arc::new(
                    Self::from_toml_str(EMBEDDED_ADMIN_TABLES)
                        .expect("embedded data/admin_tags.toml is valid"),
                )
            })
            .clone()
    }
}

/// `t[key]` for a key that may be `nil`.
pub fn lookup<'a, V>(t: &'a BTreeMap<String, V>, key: Option<&str>) -> Option<&'a V> {
    key.and_then(|k| t.get(k))
}

/// `t[key]` for a string table, cloned.
pub fn lookup_str(t: &StrTable, key: Option<&str>) -> Option<String> {
    lookup(t, key).cloned()
}

/// `t[key]` for a number table.
pub fn lookup_num(t: &NumTable, key: Option<&str>) -> Option<f64> {
    lookup(t, key).copied()
}
