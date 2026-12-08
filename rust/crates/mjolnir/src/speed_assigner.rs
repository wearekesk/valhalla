//! Port of `src/mjolnir/speed_assigner.h`: default edge speeds from heuristics or from a
//! per country / state json configuration (`mjolnir.default_speeds_config`).

use std::collections::HashMap;

use baldr::DirectedEdge;
use baldr::graphconstants::{
    K_DRIVE_THRU_SPEED, K_DRIVEWAY_SPEED, K_MAX_ASSUMED_SPEED, K_PARKING_AISLE_SPEED,
    K_VEHICULAR_ACCESS, RoadClass, SpeedType, Surface, Use,
};

use crate::util::{BuildStats, Counter};

pub const K_TURN_CHANNEL_FACTOR: f32 = 1.25;
pub const K_RAMP_DENSITY_FACTOR: f32 = 0.8;
pub const K_RAMP_FACTOR: f32 = 0.85;
pub const K_ROUNDABOUT_FACTOR: f32 = 0.5;
pub const K_MAX_RURAL_DENSITY: u32 = 8;
pub const K_MIN_SUBURBAN_DENSITY: u32 = 5;
pub const K_MAX_SUBURBAN_DENSITY: u32 = 10;
pub const K_UNCONFIGURED_SPEED: u32 = 0;

/// Urban speeds by road class (motorway .. service/other).
pub const URBAN_RC_SPEED: [u32; 8] = [89, 73, 57, 49, 40, 35, 30, 20];

#[derive(Debug, Clone, Default)]
struct SpeedTable {
    way: [u32; 8],
    link_exiting: [u32; 5],
    link_turning: [u32; 5],
    roundabout: [u32; 8],
    service: [u32; 4],
}

fn speed_value(v: Option<&serde_json::Value>, name: &str) -> Result<u32, String> {
    match v {
        None => Err(format!("missing {name}")),
        Some(serde_json::Value::Null) => Ok(K_UNCONFIGURED_SPEED),
        Some(v) => v
            .as_u64()
            .and_then(|u| u32::try_from(u).ok())
            .ok_or_else(|| format!("{name} is not an unsigned integer")),
    }
}

fn parse_array<const N: usize>(obj: &serde_json::Value, name: &str) -> Result<[u32; N], String> {
    let arr = obj
        .get(name)
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("{name} must be an array"))?;
    if arr.len() != N {
        return Err(format!("{name} must have {N} speeds"));
    }
    let mut out = [0u32; N];
    for (i, s) in arr.iter().enumerate() {
        out[i] = speed_value(Some(s), name)?;
    }
    Ok(out)
}

impl SpeedTable {
    fn parse(obj: &serde_json::Value) -> Result<Self, String> {
        Ok(Self {
            way: parse_array(obj, "way")?,
            link_exiting: parse_array(obj, "link_exiting")?,
            link_turning: parse_array(obj, "link_turning")?,
            roundabout: parse_array(obj, "roundabout")?,
            service: [
                speed_value(obj.get("driveway"), "driveway")?,
                speed_value(obj.get("alley"), "alley")?,
                speed_value(obj.get("parking_aisle"), "parking_aisle")?,
                speed_value(obj.get("drive-through"), "drive-through")?,
            ],
        })
    }
}

/// `SpeedAssigner`.
#[derive(Debug, Clone, Default)]
pub struct SpeedAssigner {
    tables: HashMap<String, [SpeedTable; 3]>,
}

fn load_tables(config_file: &str) -> Result<HashMap<String, [SpeedTable; 3]>, String> {
    let text = std::fs::read_to_string(config_file).map_err(|e| e.to_string())?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "malformed json".to_string())?;
    let arr = doc
        .as_array()
        .ok_or_else(|| "must be a json array".to_string())?;
    let mut tables = HashMap::new();
    for cs in arr {
        let mut code = String::new();
        if let Some(c) = cs.get("iso3166-1") {
            code.push_str(c.as_str().ok_or("iso3166-1 is not a string")?);
            if code.is_empty() {
                return Err("Cannot have empty country code".into());
            }
            if let Some(s) = cs.get("iso3166-2") {
                let state = s.as_str().ok_or("iso3166-2 is not a string")?;
                if state.is_empty() {
                    return Err("Cannot have empty state code".into());
                }
                code.push('.');
                code.push_str(state);
            }
        }
        if tables.contains_key(&code) {
            return Err("Duplicate country/state entry".into());
        }
        let get = |k: &str| cs.get(k).ok_or_else(|| format!("missing {k}"));
        let t = [
            SpeedTable::parse(get("rural")?)?,
            SpeedTable::parse(get("suburban")?)?,
            SpeedTable::parse(get("urban")?)?,
        ];
        tables.insert(code, t);
    }
    Ok(tables)
}

impl SpeedAssigner {
    /// Loads the configured speed tables; any problem disables config based speeds.
    pub fn new(config_file: Option<&str>) -> Self {
        let Some(file) = config_file else {
            tracing::info!("Disabled default speeds assignment from config");
            return Self::default();
        };
        let tables = match load_tables(file) {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!("Disabled default speeds assignment from config: {e}");
                HashMap::new()
            }
        };
        tracing::info!("Enabled default speeds assignment from config: {file}");
        Self { tables }
    }

    fn config_speed(&self, e: &DirectedEdge, density: u32, country: &str, state: &str) -> u32 {
        if self.tables.is_empty() {
            return K_UNCONFIGURED_SPEED;
        }
        if e.use_type() == Use::Ferry
            || e.use_type() == Use::RailFerry
            || (e.forwardaccess() | e.reverseaccess()) & u32::from(K_VEHICULAR_ACCESS) == 0
        {
            return K_UNCONFIGURED_SPEED;
        }
        let found = self
            .tables
            .get(&format!("{country}.{state}"))
            .or_else(|| self.tables.get(country))
            .or_else(|| self.tables.get(""));
        let Some(found) = found else {
            return K_UNCONFIGURED_SPEED;
        };
        let t = &found[usize::from(density > K_MIN_SUBURBAN_DENSITY)
            + usize::from(density > K_MAX_SUBURBAN_DENSITY)];
        let rc = usize::from(e.classification().0);
        match e.use_type() {
            Use::Driveway => return t.service[0],
            Use::Alley => return t.service[1],
            Use::ParkingAisle => return t.service[2],
            Use::DriveThru => return t.service[3],
            _ => {}
        }
        if e.link() {
            if rc >= t.link_exiting.len() {
                return K_UNCONFIGURED_SPEED;
            }
            return if e.sign() {
                t.link_exiting[rc]
            } else {
                t.link_turning[rc]
            };
        }
        if e.roundabout() {
            return t
                .roundabout
                .get(rc)
                .copied()
                .unwrap_or(K_UNCONFIGURED_SPEED);
        }
        t.way.get(rc).copied().unwrap_or(K_UNCONFIGURED_SPEED)
    }

    /// `UpdateSpeed`: true when the config based speed was used.
    pub fn update_speed(
        &self,
        e: &mut DirectedEdge,
        density: u32,
        infer_turn_channels: bool,
        country_code: &str,
        state_code: &str,
    ) -> bool {
        let configured = self.config_speed(e, density, country_code, state_code);
        if configured != K_UNCONFIGURED_SPEED {
            if configured > u32::from(K_MAX_ASSUMED_SPEED) {
                BuildStats::get().increment(Counter::ExceededMaxAssignerSpeed);
            }
            e.set_speed(configured);
            e.set_speed_type(SpeedType::Classified);
            return true;
        }

        if e.link() {
            let mut speed = e.speed();
            let u = e.use_type();
            if u == Use::TurnChannel && infer_turn_channels {
                speed = ((speed as f32 * K_TURN_CHANNEL_FACTOR) + 0.5) as u32;
            } else if u == Use::Ramp && e.speed_type() != SpeedType::Tagged {
                let rc = e.classification();
                if rc == RoadClass::Motorway || rc == RoadClass::Trunk || rc == RoadClass::Primary {
                    speed = if density > K_MAX_RURAL_DENSITY {
                        ((speed as f32 * K_RAMP_DENSITY_FACTOR) + 0.5) as u32
                    } else {
                        ((speed as f32 * K_RAMP_FACTOR) + 0.5) as u32
                    };
                } else {
                    speed = ((speed as f32 * K_RAMP_FACTOR) + 0.5) as u32;
                }
            }
            e.set_speed(speed);
            return false;
        }

        if e.speed_type() == SpeedType::Tagged {
            if e.surface() >= Surface::PavedRough {
                let speed = e.speed();
                if speed >= 50 {
                    e.set_speed(speed - 10);
                } else if speed > 15 {
                    e.set_speed(speed - 5);
                }
            }
            return false;
        }

        if e.use_type() == Use::RailFerry {
            e.set_speed(65);
            return false;
        } else if e.use_type() == Use::Ferry {
            if e.leaves_tile() {
                return false;
            } else if e.length() < 2000 {
                e.set_speed(10);
            } else if e.length() < 8000 {
                e.set_speed(20);
            } else {
                e.set_speed(30);
            }
            return false;
        }

        if density > K_MAX_RURAL_DENSITY {
            let rc = usize::from(e.classification().0);
            e.set_speed(URBAN_RC_SPEED[rc.min(7)]);
        }
        if e.roundabout() {
            let speed = e.speed();
            e.set_speed(((speed as f32 * K_ROUNDABOUT_FACTOR) + 0.5) as u32);
        }
        if e.use_type() == Use::ParkingAisle {
            e.set_speed(K_PARKING_AISLE_SPEED);
        } else if e.use_type() == Use::Driveway {
            e.set_speed(K_DRIVEWAY_SPEED);
        } else if e.use_type() == Use::DriveThru {
            e.set_speed(K_DRIVE_THRU_SPEED);
        }
        if e.surface() >= Surface::PavedRough {
            let speed = e.speed();
            e.set_speed(speed / 2);
        }
        false
    }
}
