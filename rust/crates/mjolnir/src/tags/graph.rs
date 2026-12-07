//! Port of `lua/graph.lua`: same function names and structure, so upstream Lua diffs map
//! line-to-line. Data tables come from [`GraphTables`] (`data/tags.toml`).
//!
//! Notes on the Lua semantics reproduced here:
//! - `kv` holds the input tags plus everything the script adds; the transform returns all of it.
//! - Numbers stored in `kv` are returned as LuaJIT `tostring` (`%.14g`) strings.
//! - The script's globals (`oneway_bike`, `oneway_bus`, ...) are only ever read in the call that
//!   assigned them, so they are plain locals here.
//! - A Lua runtime error (e.g. `maxweight=.t`: `round(tonumber("."))`) filters the object, as
//!   `LuaTagTransform::Transform` catches the failed `lua_pcall` and returns an empty map.
//! - No output depends on `pairs` iteration order (each loop writes disjoint keys).

// Kept shaped like the Lua: nested ifs, identical branches, exact number compares.
#![allow(
    clippy::collapsible_if,
    clippy::if_same_then_else,
    clippy::float_cmp,
    clippy::assigning_clones
)]

use std::path::Path;
use std::sync::Arc;

use super::lua::{Kv, LuaError, LuaValue, number_to_string, round, round_opt, sub, tonumber};
use super::tables::{GraphTables, NumTable, StrTable, lookup_num, lookup_str};
use super::{RelationMember, RelationMembersResult, TagTransform, Tags};
use crate::error::{MjolnirError, Result};

/// Config key that named a Lua script in the C++ build.
pub const GRAPH_LUA_CONFIG_KEY: &str = "mjolnir.graph_lua_name";
/// Config key naming a TOML file that replaces the embedded `data/tags.toml`.
pub const GRAPH_TABLES_CONFIG_KEY: &str = "mjolnir.tag_transform_tables";

/// `round(val, n)`.
pub fn lua_round(val: f64, n: Option<i32>) -> f64 {
    round(val, n)
}

/// `restriction_prefix(restriction_str)`: the restriction type before `@`.
pub fn restriction_prefix(restriction_str: Option<&str>) -> Option<String> {
    let restriction_str = restriction_str?;

    let mut index: i64 = 0;
    let mut found = false;
    for &c in restriction_str.as_bytes() {
        if c == b'@' {
            found = true;
            break;
        }
        if c != b' ' {
            index += 1;
        }
    }

    if !found {
        return None;
    }

    Some(sub(restriction_str, 0, index))
}

/// `restriction_suffix(restriction_str)`: the date/time part after `@`.
pub fn restriction_suffix(restriction_str: Option<&str>) -> Option<String> {
    let restriction_str = restriction_str?;

    let mut index: i64 = 0;
    let mut found = false;
    for &c in restriction_str.as_bytes() {
        if found {
            if c != b' ' {
                index += 1;
                break;
            }
        } else if c == b'@' {
            found = true;
        }
        index += 1;
    }

    if !found {
        return None;
    }

    Some(sub(restriction_str, index, restriction_str.len() as i64))
}

/// `any_in(table, key)`: for a `;`-list, `"true"` if any part maps to `"true"`, else the last
/// non-nil value.
pub fn any_in(table: &StrTable, key: Option<&str>) -> Option<String> {
    let key = key?;
    if let Some(val) = table.get(key) {
        return Some(val.clone());
    }
    let mut val: Option<&String> = None;
    for key_part in key.split(';').filter(|p| !p.is_empty()) {
        val = table.get(key_part).or(val);
        if val.is_some_and(|v| v == "true") {
            break;
        }
    }
    val.cloned()
}

/// `any_in_num(table, key)`: for a `;`-list, the first value `> 0`, else the last non-nil one.
pub fn any_in_num(table: &NumTable, key: Option<&str>) -> Option<f64> {
    let key = key?;
    if let Some(val) = table.get(key) {
        return Some(*val);
    }
    let mut val: Option<f64> = None;
    for key_part in key.split(';').filter(|p| !p.is_empty()) {
        val = table.get(key_part).copied().or(val);
        if val.unwrap_or(0.0) > 0.0 {
            break;
        }
    }
    val
}

/// `numeric_prefix(num_str, allow_decimals)`: the leading digits (and at most one `.` when
/// allowed).
pub fn numeric_prefix(num_str: Option<&str>, allow_decimals: bool) -> Option<String> {
    let num_str = num_str?;

    let mut index: i64 = 0;
    let mut seen_dot = false;
    for &c in num_str.as_bytes() {
        // `tonumber(c) == nil` for a single byte: anything but a digit
        if !c.is_ascii_digit() {
            if c == b'.' {
                if !allow_decimals || seen_dot {
                    break;
                }
                seen_dot = true;
            } else {
                break;
            }
        }
        index += 1;
    }

    if index == 0 {
        return None;
    }

    Some(sub(num_str, 0, index))
}

/// `normalize_speed(speed)`: kph, `mph` converted, values below 10 dropped.
pub fn normalize_speed(speed: Option<&str>) -> Option<f64> {
    let mut num = numeric_prefix(speed, false).and_then(|p| tonumber(&p));

    if let Some(n) = num {
        let speed = speed.unwrap_or_default();
        if speed.as_bytes().ends_with(b"mph") {
            num = Some(round(n * 1.609344, None));
        }

        if num.is_some_and(|n| n < 10.0) {
            return None;
        }
    }

    num
}

/// `normalize_weight(weight)`: tonnes, with `t`/`tonne(s)`/`ton(s)`/`lb(s)`/`kg` suffixes.
pub fn normalize_weight(weight: Option<&str>) -> std::result::Result<Option<f64>, LuaError> {
    if let Some(weight) = weight {
        // weight:gsub("%s+", "")
        let w: String = weight
            .chars()
            .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r'))
            .collect();
        let num = numeric_prefix(Some(&w), true);

        if let Some(num) = num {
            let n = tonumber(&num);
            if w.ends_with('t') || w.ends_with("tonne") || w.ends_with("tonnes") {
                if format!("{num}t") == w
                    || format!("{num}tonne") == w
                    || format!("{num}tonnes") == w
                {
                    return round_opt(n, Some(2)).map(Some);
                }
            }

            if w.ends_with("ton") || w.ends_with("tons") {
                if format!("{num}ton") == w || format!("{num}tons") == w {
                    return round_opt(n, Some(2)).map(Some);
                }
            }

            if w.ends_with("lb") || w.ends_with("lbs") {
                if format!("{num}lb") == w || format!("{num}lbs") == w {
                    return round_opt(n.map(|n| n / 2000.0), Some(2)).map(Some);
                }
            }

            if w.ends_with("kg") {
                if format!("{num}kg") == w {
                    return round_opt(n.map(|n| n / 1000.0), Some(2)).map(Some);
                }
            }
            return round_opt(n, Some(2)).map(Some);
        }
    }
    Ok(None)
}

/// `measurement:gmatch("(%d+[.,]?%d*) *([a-zA-Z\"\']*)")`.
fn measurement_terms(measurement: &str) -> Vec<(String, String)> {
    let b = measurement.as_bytes();
    let mut terms = Vec::new();
    let mut src = 0;
    while src < b.len() {
        if !b[src].is_ascii_digit() {
            src += 1;
            continue;
        }
        let mut e = src;
        while e < b.len() && b[e].is_ascii_digit() {
            e += 1;
        }
        if e < b.len() && (b[e] == b'.' || b[e] == b',') {
            e += 1;
        }
        while e < b.len() && b[e].is_ascii_digit() {
            e += 1;
        }
        let item = String::from_utf8_lossy(&b[src..e]).into_owned();
        while e < b.len() && b[e] == b' ' {
            e += 1;
        }
        let unit_start = e;
        while e < b.len() && (b[e].is_ascii_alphabetic() || b[e] == b'"' || b[e] == b'\'') {
            e += 1;
        }
        let unit = String::from_utf8_lossy(&b[unit_start..e]).into_owned();
        terms.push((item, unit));
        src = e;
    }
    terms
}

/// `normalize_measurement(measurement)`: meters, with `m`/`cm`/feet/inches units, rounded to
/// two decimals.
pub fn normalize_measurement(measurement: Option<&str>) -> Option<f64> {
    if let Some(measurement) = measurement {
        let measurement = measurement.replace(',', ".");

        if let Some(num) = tonumber(&measurement) {
            return Some(round(num, Some(2)));
        }

        let mut sum = 0.0;
        let mut count = 0;
        for (item, unit) in measurement_terms(&measurement) {
            let item_num = tonumber(&item)?;

            let unit = unit.to_ascii_lowercase();

            if unit == "m" || unit == "meter" || unit == "meters" {
                sum += item_num;
            } else if unit == "cm" {
                sum += item_num * 0.01;
            } else if unit == "ft" || unit == "feet" || unit == "foot" || unit == "'" {
                sum += item_num * 0.3048;
            } else if unit == "in"
                || unit == "inches"
                || unit == "inch"
                || unit == "\""
                || unit == "''"
            {
                sum += item_num * 0.0254;
            } else {
                return None;
            }

            count += 1;
        }

        if count > 0 {
            return Some(round(sum, Some(2)));
        }
    }
    None
}

/// `is_cash_only_payment(kv)`: only `payment:cash|notes|coins` allow payment.
pub fn is_cash_only_payment(kv: &Kv) -> bool {
    let mut allows_cash_payment = false;
    let mut allows_noncash_payment = false;
    for (key, value) in kv.iter() {
        if key.as_bytes().starts_with(b"payment:") {
            let payment_type = &key.as_bytes()[8..];
            let is_cash_payment_type =
                payment_type == b"cash" || payment_type == b"notes" || payment_type == b"coins";
            let not_no = !value.to_lua_string().eq_ignore_ascii_case("no");
            if is_cash_payment_type && !allows_cash_payment {
                allows_cash_payment = not_no;
            }
            if !is_cash_payment_type && !allows_noncash_payment {
                allows_noncash_payment = not_no;
            }
        }
    }

    allows_cash_payment && !allows_noncash_payment
}

const ALL_MODES_FORWARD: [&str; 8] = [
    "auto_forward",
    "truck_forward",
    "bus_forward",
    "taxi_forward",
    "moped_forward",
    "motorcycle_forward",
    "pedestrian_forward",
    "bike_forward",
];
const ALL_MODES_BACKWARD: [&str; 8] = [
    "auto_backward",
    "truck_backward",
    "bus_backward",
    "taxi_backward",
    "moped_backward",
    "motorcycle_backward",
    "pedestrian_backward",
    "bike_backward",
];

fn set_all_false(kv: &mut Kv, keys: &[&str]) {
    for k in keys {
        kv.set_str(k, "false");
    }
}

fn all_false(kv: &Kv, keys: &[&str]) -> bool {
    keys.iter().all(|k| kv.is(k, "false"))
}

/// `kv[k] = value`, where `value` is an optional string.
fn set_opt(kv: &mut Kv, k: &str, v: Option<String>) {
    kv.set(k, v);
}

/// `kv[k] = value`, where `value` is an optional number.
fn set_opt_num(kv: &mut Kv, k: &str, v: Option<f64>) {
    kv.set(k, v);
}

/// `kv[k]` as an owned optional string (only string values are read this way).
fn get_s(kv: &Kv, k: &str) -> Option<String> {
    kv.s(k).map(str::to_owned)
}

/// `filter_tags_generic(kv)`: returns 1 to filter the way, 0 to keep it.
pub fn filter_tags_generic(t: &GraphTables, kv: &mut Kv) -> std::result::Result<i32, LuaError> {
    if (kv.is("highway", "construction") && !kv.has("construction")) || kv.is("highway", "proposed")
    {
        return Ok(1);
    }

    //toss actual areas, but keep pedestrian areas
    if kv.is("area", "yes") {
        if kv.is("highway", "pedestrian") {
            kv.set_str("pedestrian_area", "true");
        } else {
            return Ok(1);
        }
    }

    //figure out what basic type of road it is
    let mut forward = kv.s("highway").and_then(|h| t.highway.get(h));
    if kv.is("highway", "construction") {
        forward = kv.s("construction").and_then(|c| t.highway.get(c));
    }
    let ferry = kv.is("route", "ferry");
    let rail = kv.is("route", "shuttle_train");
    let access = any_in(&t.access, kv.s("access"));

    kv.set_str("emergency_forward", "false");
    kv.set_str("emergency_backward", "false");

    if ferry || rail || kv.has("highway") {
        if kv.is("access", "emergency")
            || kv.is("emergency", "yes")
            || kv.is("service", "emergency_access")
        {
            kv.set_str("emergency_forward", "true");
            kv.set_str("emergency_tag", "true");
        }

        if kv.is("emergency", "no") {
            kv.set_str("emergency_tag", "false");
        }
    }

    let vehicle_access = any_in(&t.vehicle, kv.s("vehicle"));
    let motor_vehicle_access =
        any_in(&t.motor_vehicle, kv.s("motor_vehicle")).or(vehicle_access.clone());
    if let Some(forward) = forward {
        for (k, v) in forward {
            kv.set_str(k, v);
        }

        // expects access=private not to be combined with other values
        if kv.is("impassable", "yes")
            || access.as_deref() == Some("false")
            || (kv.is("access", "private") && kv.is("emergency", "yes"))
            || kv.is("service", "emergency_access")
        {
            set_all_false(kv, &ALL_MODES_FORWARD);
            set_all_false(kv, &ALL_MODES_BACKWARD);
        } else if kv.is("smoothness", "impassable") {
            //don't change ped access.
            set_all_false(
                kv,
                &[
                    "auto_forward",
                    "truck_forward",
                    "bus_forward",
                    "taxi_forward",
                    "moped_forward",
                    "motorcycle_forward",
                    "bike_forward",
                ],
            );
            set_all_false(
                kv,
                &[
                    "auto_backward",
                    "truck_backward",
                    "bus_backward",
                    "taxi_backward",
                    "moped_backward",
                    "motorcycle_backward",
                    "bike_backward",
                ],
            );
        }

        //check for auto_forward overrides
        let v = any_in(&t.motor_vehicle, kv.s("motorcar")).or(motor_vehicle_access.clone());
        set_opt(kv, "auto_tag", v);
        let v = get_s(kv, "auto_tag").or(get_s(kv, "auto_forward"));
        set_opt(kv, "auto_forward", v);

        //check for truck_forward override
        let v = any_in(&t.truck, kv.s("hgv")).or(motor_vehicle_access.clone());
        set_opt(kv, "truck_tag", v);
        let v = get_s(kv, "truck_tag").or(get_s(kv, "truck_forward"));
        set_opt(kv, "truck_forward", v);

        //check for bus_forward overrides
        let v = any_in(&t.bus, kv.s("bus"))
            .or_else(|| any_in(&t.psv, kv.s("psv")))
            .or_else(|| lookup_str(&t.psv, kv.s("lanes:psv:forward")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "bus_tag", v);
        let v = get_s(kv, "bus_tag").or(get_s(kv, "bus_forward"));
        set_opt(kv, "bus_forward", v);

        //check for taxi_forward overrides
        let v = any_in(&t.taxi, kv.s("taxi"))
            .or_else(|| any_in(&t.psv, kv.s("psv")))
            .or_else(|| lookup_str(&t.psv, kv.s("lanes:psv:forward")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "taxi_tag", v);
        let v = get_s(kv, "taxi_tag").or(get_s(kv, "taxi_forward"));
        set_opt(kv, "taxi_forward", v);

        //check for ped overrides
        let v = any_in(&t.foot, kv.s("foot")).or_else(|| lookup_str(&t.foot, kv.s("pedestrian")));
        set_opt(kv, "foot_tag", v);
        let v = get_s(kv, "foot_tag").or(get_s(kv, "pedestrian_forward"));
        set_opt(kv, "pedestrian_forward", v);

        //check for bike_forward overrides
        let v = any_in(&t.bicycle, kv.s("bicycle"))
            .or_else(|| any_in(&t.cycleway, kv.s("cycleway")))
            .or_else(|| any_in(&t.bicycle, kv.s("bicycle_road")))
            .or_else(|| lookup_str(&t.bicycle, kv.s("cyclestreet")))
            .or(vehicle_access.clone());
        set_opt(kv, "bike_tag", v);
        let v = get_s(kv, "bike_tag").or(get_s(kv, "bike_forward"));
        set_opt(kv, "bike_forward", v);

        //check for moped forward overrides
        let v = any_in(&t.moped, kv.s("moped"))
            .or_else(|| any_in(&t.moped, kv.s("mofa")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "moped_tag", v);
        let v = get_s(kv, "moped_tag").or(get_s(kv, "moped_forward"));
        set_opt(kv, "moped_forward", v);

        //check for motorcycle forward overrides
        let v = any_in(&t.motor_vehicle, kv.s("motorcycle")).or(motor_vehicle_access.clone());
        set_opt(kv, "motorcycle_tag", v);
        let v = get_s(kv, "motorcycle_tag").or(get_s(kv, "motorcycle_forward"));
        set_opt(kv, "motorcycle_forward", v);

        if kv.is("access", "psv") {
            kv.set_str("taxi_forward", "true");
            kv.set_str("taxi_tag", "true");

            kv.set_str("bus_forward", "true");
            kv.set_str("bus_tag", "true");
        }

        if kv.is("motorroad", "yes") {
            kv.set_str("motorroad_tag", "true");
        }
    // its not a highway type that we know of
    } else if ferry || rail {
        //if its a ferry and these tags dont show up we want to set them to true
        let mut default_val = "true";

        // handle inverse access cases like access=no + foot=yes
        if kv.is("impassable", "yes")
            || access.as_deref() == Some("false")
            || (kv.is("access", "private")
                && (kv.is("emergency", "yes") || kv.is("service", "emergency_access")))
        {
            default_val = "false";
        }

        let ped_val = default_val;
        if kv.is("smoothness", "impassable") {
            //don't change ped access.
            default_val = "false";
        }
        let default_val = default_val.to_owned();

        //check for auto_forward overrides
        let v = any_in(&t.motor_vehicle, kv.s("motorcar")).or(motor_vehicle_access.clone());
        set_opt(kv, "auto_tag", v);
        let v = get_s(kv, "auto_tag").unwrap_or(default_val.clone());
        kv.set_str("auto_forward", &v);

        //check for truck_forward override
        let v = any_in(&t.truck, kv.s("hgv")).or(motor_vehicle_access.clone());
        set_opt(kv, "truck_tag", v);
        let v = any_in(&t.truck, kv.s("hgv"))
            .or(get_s(kv, "truck_forward"))
            .or(motor_vehicle_access.clone())
            .unwrap_or(default_val.clone());
        kv.set_str("truck_forward", &v);

        //check for bus_forward overrides
        let v = any_in(&t.bus, kv.s("bus"))
            .or_else(|| any_in(&t.psv, kv.s("psv")))
            .or_else(|| lookup_str(&t.psv, kv.s("lanes:psv:forward")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "bus_tag", v);
        let v = get_s(kv, "bus_tag").unwrap_or(default_val.clone());
        kv.set_str("bus_forward", &v);

        //check for taxi_forward overrides
        let v = any_in(&t.taxi, kv.s("taxi"))
            .or_else(|| any_in(&t.psv, kv.s("psv")))
            .or_else(|| lookup_str(&t.psv, kv.s("lanes:psv:forward")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "taxi_tag", v);
        let v = get_s(kv, "taxi_tag").unwrap_or(default_val.clone());
        kv.set_str("taxi_forward", &v);

        //check for ped overrides
        let v = any_in(&t.foot, kv.s("foot")).or_else(|| lookup_str(&t.foot, kv.s("pedestrian")));
        set_opt(kv, "foot_tag", v);
        let v = get_s(kv, "foot_tag").unwrap_or(ped_val.to_owned());
        kv.set_str("pedestrian_forward", &v);

        //check for bike_forward overrides
        let v = any_in(&t.bicycle, kv.s("bicycle"))
            .or_else(|| any_in(&t.cycleway, kv.s("cycleway")))
            .or_else(|| any_in(&t.bicycle, kv.s("bicycle_road")))
            .or_else(|| lookup_str(&t.bicycle, kv.s("cyclestreet")))
            .or(vehicle_access.clone());
        set_opt(kv, "bike_tag", v);
        let v = get_s(kv, "bike_tag").unwrap_or(default_val.clone());
        kv.set_str("bike_forward", &v);

        //check for moped forward overrides
        let v = any_in(&t.moped, kv.s("moped"))
            .or_else(|| any_in(&t.moped, kv.s("mofa")))
            .or(motor_vehicle_access.clone());
        set_opt(kv, "moped_tag", v);
        let v = get_s(kv, "moped_tag").unwrap_or(default_val.clone());
        kv.set_str("moped_forward", &v);

        //check for motorcycle forward overrides
        let v = any_in(&t.motor_vehicle, kv.s("motorcycle")).or(motor_vehicle_access.clone());
        set_opt(kv, "motorcycle_tag", v);
        let v = get_s(kv, "motorcycle_tag").unwrap_or(default_val.clone());
        kv.set_str("motorcycle_forward", &v);

        if !kv.has("bike_tag") {
            if kv.is("sac_scale", "hiking") {
                kv.set_str("bike_forward", "true");
                kv.set_str("bike_tag", "true");
            } else if kv.has("sac_scale") {
                kv.set_str("bike_forward", "false");
            }
        }

        if kv.is("access", "psv") {
            kv.set_str("taxi_forward", "true");
            kv.set_str("taxi_tag", "true");

            kv.set_str("bus_forward", "true");
            kv.set_str("bus_tag", "true");
        }

        if kv.is("motorroad", "yes") {
            kv.set_str("motorroad_tag", "true");
        }
    } else {
        // something we have no idea about
        set_all_false(kv, &ALL_MODES_FORWARD);
        set_all_false(kv, &ALL_MODES_BACKWARD);
    }

    //TODO: handle Time conditional restrictions if available for HOVs with oneway = reversible
    // expect access=permissive and access=hov not to be combined with other values
    if (kv.is("access", "permissive") || kv.is("access", "hov") || kv.is("access", "taxi"))
        && kv.is("oneway", "reversible")
    {
        // for now enable only for buses if the tag exists and they are allowed.
        if kv.is("bus_forward", "true") {
            kv.set_str("auto_forward", "false");
            kv.set_str("truck_forward", "false");
            kv.set_str("pedestrian_forward", "false");
            kv.set_str("bike_forward", "false");
            kv.set_str("moped_forward", "false");
            kv.set_str("motorcycle_forward", "false");
        } else {
            // by returning 1 we will toss this way
            return Ok(1);
        }
    }

    //service=driveway means all are routable
    if kv.is("service", "driveway") && !kv.has("access") {
        for k in [
            "auto_forward",
            "truck_forward",
            "bus_forward",
            "taxi_forward",
            "pedestrian_forward",
            "bike_forward",
            "moped_forward",
            "motorcycle_forward",
        ] {
            kv.set_str(k, "true");
        }
    }

    //check the oneway-ness and traversability against the direction of the geom
    if (kv.is("oneway", "yes") && kv.is("oneway:bicycle", "no"))
        || kv.is("bicycle:backward", "yes")
        || kv.is("bicycle:backward", "no")
    {
        kv.set_str("bike_backward", "true");
    }

    if !kv.has("bike_backward") || kv.is("bike_backward", "false") {
        let v = lookup_str(&t.bike_reverse, kv.s("cycleway"))
            .or_else(|| lookup_str(&t.bike_reverse, kv.s("cycleway:left")))
            .or_else(|| lookup_str(&t.bike_reverse, kv.s("cycleway:right")))
            .unwrap_or_else(|| "false".to_owned());
        kv.set_str("bike_backward", &v);
    }

    let mut oneway_bike: Option<String> = None;
    if kv.is("bike_backward", "true") {
        oneway_bike = lookup_str(&t.oneway, kv.s("oneway:bicycle"));
    }

    if !kv.has("oneway:bus") && kv.has("oneway:psv") {
        kv.copy("oneway:bus", "oneway:psv");
    }

    if (kv.is("oneway", "yes") && kv.is("oneway:bus", "no"))
        || kv.is("bus:backward", "yes")
        || kv.is("bus:backward", "designated")
    {
        kv.set_str("bus_backward", "true");
    }

    if !kv.has("bus_backward") || kv.is("bus_backward", "false") {
        let v = lookup_str(&t.bus_reverse, kv.s("busway"))
            .or_else(|| lookup_str(&t.bus_reverse, kv.s("busway:left")))
            .or_else(|| lookup_str(&t.bus_reverse, kv.s("busway:right")))
            .or_else(|| lookup_str(&t.psv, kv.s("lanes:psv:backward")))
            .unwrap_or_else(|| "false".to_owned());
        kv.set_str("bus_backward", &v);
    }

    let mut oneway_bus: Option<String> = None;
    if kv.is("bus_backward", "true") {
        oneway_bus = lookup_str(&t.oneway, kv.s("oneway:bus"));
        if oneway_bus.as_deref() == Some("false") && kv.is("bus:backward", "yes") {
            oneway_bus = Some("true".to_owned());
        }
    }

    if !kv.has("oneway:taxi") && kv.has("oneway:psv") {
        kv.copy("oneway:taxi", "oneway:psv");
    }

    if (kv.is("oneway", "yes") && kv.is("oneway:taxi", "no"))
        || kv.is("taxi:backward", "yes")
        || kv.is("taxi:backward", "designated")
    {
        kv.set_str("taxi_backward", "true");
    }

    if !kv.has("taxi_backward") || kv.is("taxi_backward", "false") {
        let v =
            lookup_str(&t.psv, kv.s("lanes:psv:backward")).unwrap_or_else(|| "false".to_owned());
        kv.set_str("taxi_backward", &v);
    }

    let mut oneway_taxi: Option<String> = None;
    if kv.is("taxi_backward", "true") {
        oneway_taxi = lookup_str(&t.oneway, kv.s("oneway:taxi"));
        if oneway_taxi.as_deref() == Some("false") && kv.is("taxi:backward", "yes") {
            oneway_taxi = Some("true".to_owned());
        }
    }

    if !kv.has("moped_backward") {
        kv.set_str("moped_backward", "false");
    }

    if (kv.is("oneway", "yes") && (kv.is("oneway:moped", "no") || kv.is("oneway:mofa", "no")))
        || kv.is("moped:backward", "yes")
        || kv.is("mofa:backward", "yes")
    {
        kv.set_str("moped_backward", "true");
    }

    let mut oneway_moped: Option<String> = None;
    if kv.is("moped_backward", "true") {
        oneway_moped = lookup_str(&t.oneway, kv.s("oneway:moped"))
            .or_else(|| lookup_str(&t.oneway, kv.s("oneway:mofa")));
    }

    if !kv.has("motorcycle_backward") {
        kv.set_str("motorcycle_backward", "false");
    }

    if (kv.is("oneway", "yes") && kv.is("oneway:motorcycle", "no"))
        || kv.is("motorcycle:backward", "yes")
    {
        kv.set_str("motorcycle_backward", "true");
    }

    let mut oneway_motorcycle: Option<String> = None;
    if kv.is("motorcycle_backward", "true") {
        oneway_motorcycle = lookup_str(&t.oneway, kv.s("oneway:motorcycle"));
    }

    if !kv.has("pedestrian_backward") {
        kv.set_str("pedestrian_backward", "false");
    }

    if (kv.is("oneway", "yes") && kv.is("oneway:foot", "no")) || kv.is("foot:backward", "yes") {
        kv.set_str("pedestrian_backward", "true");
    }

    let mut oneway_foot: Option<String> = None;
    if kv.is("pedestrian_backward", "true") {
        oneway_foot = lookup_str(&t.oneway, kv.s("oneway:foot"));
    }

    let oneway_reverse = get_s(kv, "oneway");
    let mut oneway_norm = lookup_str(&t.oneway, kv.s("oneway"));
    if kv.is("junction", "roundabout") || kv.is("junction", "circular") {
        oneway_norm = Some("true".to_owned());
        kv.set_str("roundabout", "true");
    } else {
        kv.set_str("roundabout", "false");
    }
    if kv.is("junction", "intersection") {
        kv.set_str("tagged_internal_intersection", "true");
    }
    set_opt(kv, "oneway", oneway_norm.clone());
    let is_true = |o: &Option<String>| o.as_deref() == Some("true");
    let is_false = |o: &Option<String>| o.as_deref() == Some("false");
    if is_true(&oneway_norm) {
        kv.set_str("auto_backward", "false");
        kv.set_str("truck_backward", "false");
        kv.set_str("emergency_backward", "false");

        if kv.is("bike_backward", "true") {
            if is_true(&oneway_bike) {
                //bike only in reverse on a bike path.
                kv.set_str("bike_forward", "false");
            } else if is_false(&oneway_bike) {
                //bike in both directions on a bike path.
                kv.set_str("bike_forward", "true");
            }
        }
        if kv.is("bus_backward", "true") {
            if is_true(&oneway_bus) {
                kv.set_str("bus_forward", "false");
            } else if is_false(&oneway_bus) {
                kv.set_str("bus_forward", "true");
            }
        }
        if kv.is("taxi_backward", "true") {
            if is_true(&oneway_taxi) {
                kv.set_str("taxi_forward", "false");
            } else if is_false(&oneway_taxi) {
                kv.set_str("taxi_forward", "true");
            }
        }
        if kv.is("moped_backward", "true") {
            if is_true(&oneway_moped) {
                kv.set_str("moped_forward", "false");
            } else if is_false(&oneway_moped) {
                kv.set_str("moped_forward", "true");
            }
        }
        if kv.is("motorcycle_backward", "true") {
            if is_true(&oneway_motorcycle) {
                kv.set_str("motorcycle_forward", "false");
            } else if is_false(&oneway_motorcycle) {
                kv.set_str("motorcycle_forward", "true");
            }
        }
        if kv.is("highway", "footway")
            || kv.is("highway", "pedestrian")
            || kv.is("highway", "steps")
            || kv.is("highway", "path")
            || kv.has("oneway:foot")
        {
            //don't apply oneway tag unless oneway:foot or pedestrian only way
            if kv.is("pedestrian_backward", "true") {
                if is_true(&oneway_foot) {
                    kv.set_str("pedestrian_forward", "false");
                } else if is_false(&oneway_foot) {
                    kv.set_str("pedestrian_forward", "true");
                }
            }
        } else {
            kv.copy("pedestrian_backward", "pedestrian_forward");
        }
    } else if oneway_norm.is_none() || is_false(&oneway_norm) {
        kv.copy("auto_backward", "auto_forward");
        kv.copy("truck_backward", "truck_forward");
        kv.copy("emergency_backward", "emergency_forward");

        // `oneway[...] == false` compares a string with a boolean: never true
        if kv.is("bike_backward", "false")
            && !kv.is("oneway:bicycle", "-1")
            && (!kv.has("oneway:bicycle") || kv.is("oneway:bicycle", "no"))
        {
            kv.copy("bike_backward", "bike_forward");
        }

        if kv.is("bus_backward", "false") && !kv.is("oneway:bus", "-1") && !kv.has("oneway:bus") {
            kv.copy("bus_backward", "bus_forward");
        }

        if kv.is("taxi_backward", "false") && !kv.is("oneway:taxi", "-1") && !kv.has("oneway:taxi")
        {
            kv.copy("taxi_backward", "taxi_forward");
        }

        if kv.is("moped_backward", "false")
            && (!kv.has("oneway:moped") || kv.is("oneway:moped", "no"))
            && (!kv.has("oneway:mofa") || kv.is("oneway:mofa", "no"))
        {
            kv.copy("moped_backward", "moped_forward");
        }

        if kv.is("motorcycle_backward", "false")
            && !kv.is("oneway:motorcycle", "-1")
            && (!kv.has("oneway:motorcycle") || kv.is("oneway:motorcycle", "no"))
        {
            kv.copy("motorcycle_backward", "motorcycle_forward");
        }

        if kv.is("pedestrian_backward", "false")
            && (!kv.has("oneway:foot") || kv.is("oneway:foot", "no"))
        {
            kv.copy("pedestrian_backward", "pedestrian_forward");
        }
    }

    //Bike forward / backward overrides.
    let lane_kind = |kv: &Kv, k: &str| {
        lookup_num(&t.shared, kv.s(k)).is_some()
            || lookup_num(&t.separated, kv.s(k)).is_some()
            || lookup_num(&t.dedicated, kv.s(k)).is_some()
    };
    if lane_kind(kv, "cycleway:both")
        || (lane_kind(kv, "cycleway:right") && lane_kind(kv, "cycleway:left"))
    {
        kv.set_str("bike_forward", "true");
        kv.set_str("bike_backward", "true");
    }

    if kv.is("busway", "lane") || (kv.is("busway:left", "lane") && kv.is("busway:right", "lane")) {
        kv.set_str("bus_forward", "true");
        kv.set_str("bus_backward", "true");
    }

    //let all the :forward overrides through
    directional_overrides(t, kv, "forward");

    //let all the :backward overrides through, some of this is redundant but the code is a mess...
    directional_overrides(t, kv, "backward");

    kv.set_str("oneway_reverse", "false");

    //flip the onewayness
    if oneway_reverse.as_deref() == Some("-1") {
        kv.set_str("oneway_reverse", "true");
        for mode in [
            "auto",
            "truck",
            "emergency",
            "bus",
            "taxi",
            "bike",
            "moped",
            "motorcycle",
            "pedestrian",
        ] {
            kv.swap(&format!("{mode}_forward"), &format!("{mode}_backward"));
        }
    }

    if kv.is("oneway:bicycle", "-1") {
        kv.swap("bike_forward", "bike_backward");
    }

    if kv.is("oneway:moped", "-1") || kv.is("oneway:mofa", "-1") {
        kv.swap("moped_forward", "moped_backward");
    }

    if kv.is("oneway:motorcycle", "-1") {
        kv.swap("motorcycle_forward", "motorcycle_backward");
    }

    if kv.is("oneway:foot", "-1") {
        kv.swap("pedestrian_forward", "pedestrian_backward");
    }

    if kv.is("oneway:bus", "-1") {
        kv.swap("bus_forward", "bus_backward");
    }

    // bus only logic
    if kv.is("lanes:bus", "1") {
        kv.set_str("bus_forward", "true");
        kv.set_str("bus_backward", "false");
    } else if kv.is("lanes:bus", "2") {
        kv.set_str("bus_forward", "true");
        kv.set_str("bus_backward", "true");
    }

    if kv.is("oneway:taxi", "-1") {
        kv.swap("taxi_forward", "taxi_backward");
    }

    if kv.is("lanes:psv", "1") {
        kv.set_str("taxi_forward", "true");
        kv.set_str("taxi_backward", "false");
    } else if kv.is("lanes:psv", "2") {
        kv.set_str("taxi_forward", "true");
        kv.set_str("taxi_backward", "true");
    }

    //if none of the modes were set we are done looking at this
    if all_false(
        kv,
        &[
            "auto_forward",
            "truck_forward",
            "bus_forward",
            "bike_forward",
            "emergency_forward",
            "moped_forward",
            "motorcycle_forward",
            "pedestrian_forward",
            "auto_backward",
            "truck_backward",
            "bus_backward",
            "bike_backward",
            "emergency_backward",
            "moped_backward",
            "motorcycle_backward",
            "pedestrian_backward",
        ],
    ) && !kv.is("highway", "bridleway")
    {
        //save bridleways for country access logic.
        return Ok(1);
    }

    for k in ["FIXME", "note", "source"] {
        kv.set::<LuaValue>(k, None);
    }

    //set a few flags
    let mut rc = lookup_num(&t.road_class, kv.s("highway"));
    if kv.is("highway", "construction") {
        rc = lookup_num(&t.road_class, kv.s("construction"));
    }

    if !kv.has("highway") && ferry {
        rc = Some(2.0); //TODO:  can we weight based on ferry types?
    } else if !kv.has("highway") && (kv.has("railway") || kv.is("route", "shuttle_train")) {
        rc = Some(2.0); //TODO:  can we weight based on rail types?
    } else if rc.is_none() {
        //service and other = 7
        rc = Some(7.0);
    }
    let rc = rc.unwrap_or(7.0);

    kv.set_num("road_class", rc);

    set_opt_num(
        kv,
        "default_speed",
        t.default_speed.get(&number_to_string(rc)).copied(),
    );

    //lower the default speed for driveways
    if kv.is("service", "driveway") {
        let ds = kv.get("default_speed").and_then(|v| match v {
            LuaValue::Num(n) => Some(*n),
            LuaValue::Str(s) => tonumber(s),
        });
        let ds =
            ds.ok_or_else(|| LuaError("attempt to perform arithmetic on a nil value".to_owned()))?;
        kv.set_num("default_speed", (ds * 0.5).floor());
    }

    let lit = lookup_str(&t.lit, kv.s("lit"));
    set_opt(kv, "lit", lit);

    let mut use_ = lookup_num(&t.use_, kv.s("service"));

    if kv.has("highway") {
        if kv.is("highway", "construction") {
            use_ = Some(43.0);
        } else if kv.is("highway", "track") {
            use_ = Some(3.0);
        } else if kv.is("highway", "living_street") {
            use_ = Some(10.0);
        } else if use_.is_none() && kv.is("highway", "service") {
            use_ = Some(11.0);
        } else if kv.is("highway", "cycleway") {
            use_ = Some(20.0);
        } else if kv.is("pedestrian_forward", "false")
            && kv.is("auto_forward", "false")
            && kv.is("auto_backward", "false")
            && (kv.is("bike_forward", "true") || kv.is("bike_backward", "true"))
        {
            use_ = Some(20.0);
        } else if kv.is("highway", "footway") && kv.is("footway", "sidewalk") {
            use_ = Some(24.0);
        } else if kv.is("highway", "footway") && kv.is("footway", "crossing") {
            use_ = Some(32.0);
        } else if kv.is("highway", "footway") {
            use_ = Some(25.0);
        } else if kv.is("highway", "elevator") {
            use_ = Some(33.0); //elevator
        } else if kv.is("highway", "steps") && kv.has("conveying") {
            use_ = Some(34.0); //escalator
        } else if kv.is("highway", "ladder") {
            use_ = Some(36.0); // ladder
        } else if kv.is("highway", "steps") {
            use_ = Some(26.0); //steps/stairs
        } else if kv.is("highway", "path") {
            use_ = Some(27.0);
        } else if kv.is("highway", "pedestrian") {
            use_ = Some(28.0);
        } else if kv.is("highway", "platform") {
            use_ = Some(35.0);
        } else if kv.is("pedestrian_forward", "true")
            && all_false(
                kv,
                &[
                    "auto_forward",
                    "auto_backward",
                    "truck_forward",
                    "truck_backward",
                    "bus_forward",
                    "bus_backward",
                    "bike_forward",
                    "bike_backward",
                    "moped_forward",
                    "moped_backward",
                    "motorcycle_forward",
                    "motorcycle_backward",
                ],
            )
        {
            use_ = Some(28.0);
        } else if kv.is("highway", "bridleway") {
            use_ = Some(29.0);
        }
    }

    if use_.is_none() && kv.has("service") {
        use_ = Some(40.0); //other
    } else if use_.is_none() {
        use_ = Some(0.0); //general road, no special use
    }

    // special use for cycle streets
    if lookup_str(&t.bicycle, kv.s("cyclestreet")).as_deref() == Some("true")
        || lookup_str(&t.bicycle, kv.s("bicycle_road")).as_deref() == Some("true")
    {
        use_ = Some(12.0);
    }

    // do not override 'construction' use
    if use_ != Some(43.0)
        && (kv.is("access", "emergency") || kv.is("emergency", "yes"))
        && all_false(
            kv,
            &[
                "auto_forward",
                "auto_backward",
                "truck_forward",
                "truck_backward",
                "bus_forward",
                "bus_backward",
                "bike_forward",
                "bike_backward",
                "moped_forward",
                "moped_backward",
                "motorcycle_forward",
                "motorcycle_backward",
            ],
        )
    {
        use_ = Some(7.0);
    }

    let use_ = use_.unwrap_or(0.0);
    kv.set_num("use", use_);

    let mut r_shoulder = lookup_str(&t.shoulder, kv.s("shoulder"))
        .or_else(|| lookup_str(&t.shoulder, kv.s("shoulder:both")));
    let mut l_shoulder = r_shoulder.clone();

    if r_shoulder.is_none() {
        let mut r = lookup_str(&t.shoulder, kv.s("shoulder:right"))
            .or_else(|| lookup_str(&t.shoulder_right, kv.s("shoulder")))
            .unwrap_or_else(|| "false".to_owned());
        let mut l = lookup_str(&t.shoulder, kv.s("shoulder:left"))
            .or_else(|| lookup_str(&t.shoulder_left, kv.s("shoulder")))
            .unwrap_or_else(|| "false".to_owned());

        //If the road is oneway and one shoulder is tagged but not the other, we set both to true so that when setting the
        //shoulder in graphbuilder, driving on the right side vs the left side doesn't cause the edge to miss the shoulder tag
        if is_true(&oneway_norm) && r == "true" && l == "false" {
            l = "true".to_owned();
        } else if is_true(&oneway_norm) && r == "false" && l == "true" {
            r = "true".to_owned();
        }
        r_shoulder = Some(r);
        l_shoulder = Some(l);
    }

    set_opt(kv, "shoulder_right", r_shoulder);
    set_opt(kv, "shoulder_left", l_shoulder);

    let mut cycle_lane_right_opposite = "false".to_owned();
    let mut cycle_lane_left_opposite = "false".to_owned();

    let cycle_lane_right: f64;
    let cycle_lane_left: f64;

    //We have special use cases for cycle lanes when on a cycleway, footway, or path
    if (use_ == 20.0 || use_ == 25.0 || use_ == 27.0)
        && (kv.is("bike_forward", "true") || kv.is("bike_backward", "true"))
    {
        let right = if kv.is("pedestrian_forward", "false") {
            3.0 //separated
        } else if kv.is("segregated", "yes") {
            2.0 //dedicated
        } else if kv.is("segregated", "no") {
            1.0 //shared
        } else if use_ == 20.0 {
            2.0 //If no segregated tag but it is tagged as a cycleway then we assume separated lanes
        } else {
            1.0 //If no segregated tag and it's tagged as a footway or path then we assume shared lanes
        };
        cycle_lane_right = right;
        cycle_lane_left = right;
    } else {
        //Set flags if any of the lanes are marked "opposite" (contraflow)
        cycle_lane_right_opposite =
            lookup_str(&t.bike_reverse, kv.s("cycleway")).unwrap_or_else(|| "false".to_owned());
        cycle_lane_left_opposite = cycle_lane_right_opposite.clone();

        if cycle_lane_right_opposite == "false" {
            cycle_lane_right_opposite = lookup_str(&t.bike_reverse, kv.s("cycleway:right"))
                .unwrap_or_else(|| "false".to_owned());
            cycle_lane_left_opposite = lookup_str(&t.bike_reverse, kv.s("cycleway:left"))
                .unwrap_or_else(|| "false".to_owned());
        }

        //Figure out which side of the road has what cyclelane
        let lane = |kv: &Kv, k: &str, buffer_key: &str| {
            lookup_num(&t.shared, kv.s(k))
                .or_else(|| lookup_num(&t.separated, kv.s(k)))
                .or_else(|| lookup_num(&t.dedicated, kv.s(k)))
                .or_else(|| lookup_num(&t.buffer, kv.s(buffer_key)))
                .unwrap_or(0.0)
        };
        let mut right = lane(kv, "cycleway", "cycleway:both:buffer");
        let mut left = right;

        if right == 0.0 {
            right = lane(kv, "cycleway:right", "cycleway:right:buffer");
            left = lane(kv, "cycleway:left", "cycleway:left:buffer");
        }

        //If we have the oneway:bicycle=no tag and there are not "opposite_lane/opposite_track" tags then there are certain situations where
        //the cyclelane is considered a two-way. (Based off of some examples on wiki.openstreetmap.org/wiki/Bicycle)
        if kv.is("oneway:bicycle", "no")
            && cycle_lane_right_opposite == "false"
            && cycle_lane_left_opposite == "false"
        {
            if right == 2.0 || right == 3.0 {
                //Example M1 or M2d but on the right side
                if is_true(&oneway_norm) {
                    left = right;
                    cycle_lane_left_opposite = "true".to_owned();

                //Example L1b
                } else if left == 0.0 {
                    left = right;
                }
            } else if left == 2.0 || left == 3.0 {
                //Example M2d
                if is_true(&oneway_norm) {
                    right = left;
                    cycle_lane_right_opposite = "true".to_owned();

                //Example L1b but on the left side
                } else if right == 0.0 {
                    right = left;
                }
            }
        }
        cycle_lane_right = right;
        cycle_lane_left = left;
    }

    kv.set_num("cycle_lane_right", cycle_lane_right);
    kv.set_num("cycle_lane_left", cycle_lane_left);

    kv.set_str("cycle_lane_right_opposite", &cycle_lane_right_opposite);
    kv.set_str("cycle_lane_left_opposite", &cycle_lane_left_opposite);

    let mut highway_type = get_s(kv, "highway");
    if kv.is("highway", "construction") {
        highway_type = get_s(kv, "construction");
    }

    if highway_type.is_some_and(|h| h.contains("_link")) {
        //*_link
        kv.set_str("link", "true"); //do we need to add more?  turnlane?
    }

    if kv.is("highway", "via_ferrata") && !kv.has("sac_scale") {
        kv.set_str("sac_scale", "difficult_alpine_hiking");
    }

    //- TODO(nils): "private" also has directionality which we don't parse and handle yet
    let private = any_in(&t.private, kv.s("access"))
        .or_else(|| any_in(&t.private, kv.s("motor_vehicle")))
        .or_else(|| any_in(&t.private, kv.s("motorcar")))
        .or_else(|| any_in(&t.private, kv.s("vehicle")))
        .unwrap_or_else(|| "false".to_owned());
    kv.set_str("private", &private);
    let private_hgv = any_in(&t.private, kv.s("hgv")).unwrap_or(private);
    kv.set_str("private_hgv", &private_hgv);
    let v = any_in(&t.no_thru_traffic, kv.s("access")).unwrap_or_else(|| "false".to_owned());
    kv.set_str("no_thru_traffic", &v);
    kv.set_str("ferry", if ferry { "true" } else { "false" });
    let rail = kv.is("auto_forward", "true")
        && (kv.is("railway", "rail") || kv.is("route", "shuttle_train"));
    kv.set_str("rail", if rail { "true" } else { "false" });

    if kv.is("maxspeed", "none") {
        //- special case unlimited speed limit (german autobahn)
        kv.set_str("max_speed", "unlimited");
    } else if kv.is("maxspeed", "walk") {
        kv.set_num("max_speed", 5.0);
    } else {
        let v = normalize_speed(kv.s("maxspeed"));
        set_opt_num(kv, "max_speed", v);
    }

    for (out, tag) in [
        ("advisory_speed", "maxspeed:advisory"),
        ("average_speed", "maxspeed:practical"),
        ("backward_speed", "maxspeed:backward"),
        ("forward_speed", "maxspeed:forward"),
    ] {
        let v = normalize_speed(kv.s(tag));
        set_opt_num(kv, out, v);
    }
    let v = any_in(&t.wheelchair, kv.s("wheelchair"));
    set_opt(kv, "wheelchair", v);

    //lower the default speed for tracks
    if kv.is("highway", "track") {
        kv.set_num("default_speed", 5.0);
        if kv.has("tracktype") {
            if kv.is("tracktype", "grade1") {
                kv.set_num("default_speed", 20.0);
            } else if kv.is("tracktype", "grade2") {
                kv.set_num("default_speed", 15.0);
            } else if kv.is("tracktype", "grade3") {
                kv.set_num("default_speed", 12.0);
            } else if kv.is("tracktype", "grade4") {
                kv.set_num("default_speed", 10.0);
            }
        }
    }

    //use unsigned_ref if all the conditions are met.
    if (!kv.has("name")
        && !kv.has("name:en")
        && !kv.has("alt_name")
        && !kv.has("official_name")
        && !kv.has("ref")
        && !kv.has("int_ref"))
        && (kv.is("highway", "motorway")
            || kv.is("highway", "trunk")
            || kv.is("highway", "primary"))
        && kv.has("unsigned_ref")
    {
        kv.copy("ref", "unsigned_ref");
    }

    for (out, tag) in [
        ("lanes", "lanes"),
        ("forward_lanes", "lanes:forward"),
        ("backward_lanes", "lanes:backward"),
    ] {
        let mut lane_count = numeric_prefix(kv.s(tag), false).and_then(|p| tonumber(&p));
        if lane_count.is_some_and(|l| l > 15.0) {
            lane_count = None;
        }
        set_opt_num(kv, out, lane_count);
    }

    let v = lookup_str(&t.bridge, kv.s("bridge")).unwrap_or_else(|| "false".to_owned());
    kv.set_str("bridge", &v);

    kv.set_str("hov_tag", "true");
    if kv.is("hov", "no") {
        kv.set_str("hov_forward", "false");
        kv.set_str("hov_backward", "false");
    } else {
        kv.copy("hov_forward", "auto_forward");
        kv.copy("hov_backward", "auto_backward");
    }

    // hov restrictions
    if (kv.has("hov") && !kv.is("hov", "no")) || kv.has("hov:lanes") || kv.has("hov:minimum") {
        let mut only_hov_allowed = kv.is("hov", "designated");

        // If "hov:lanes" is specified ensure all lanes are tagged "designated"
        if only_hov_allowed {
            if let Some(lanes) = kv.s("hov:lanes") {
                for lane in lanes.split('|') {
                    if lane != "designated" {
                        only_hov_allowed = false;
                    }
                }
            }
        }

        // I want to be strict with the "hov:minimum" tag: I will only accept the
        // values 2 or 3. We want to be strict because routing onto an HOV lane
        // without the correct number of occupants is illegal.
        if only_hov_allowed {
            if kv.is("hov:minimum", "2") {
                kv.set_str("hov_type", "HOV2");
            } else if kv.is("hov:minimum", "3") {
                kv.set_str("hov_type", "HOV3");
            } else {
                only_hov_allowed = false;
            }
        }

        // HOV lanes are sometimes time-conditional and can change direction. We avoid
        // these. Also, we expect "hov_type" to be set.
        if only_hov_allowed {
            let avoid_these_hovs = kv.is("oneway", "alternating")
                || kv.is("oneway", "reversible")
                || kv.is("oneway", "false")
                || kv.has("oneway:conditional")
                || kv.has("access:conditional");
            only_hov_allowed = !avoid_these_hovs;
        }

        if only_hov_allowed {
            // If we get here we know the way is a true hov-only-lane (not mixed).
            // As a result, none of the following costings can use it.
            if !kv.has("auto_tag") {
                kv.set_str("auto_forward", "false");
                kv.set_str("auto_backward", "false");
            }

            if !kv.has("truck_tag") {
                kv.set_str("truck_forward", "false");
                kv.set_str("truck_backward", "false");
            }

            if !kv.has("foot_tag") {
                kv.set_str("pedestrian_forward", "false");
                kv.set_str("pedestrian_backward", "false");
            }

            if !kv.has("bike_tag") {
                kv.set_str("bike_forward", "false");
                kv.set_str("bike_backward", "false");
            }
        } else {
            // This is not an hov-only lane.
            kv.set_str("hov_forward", "false");
            kv.set_str("hov_backward", "false");
        }
    }

    let v = lookup_str(&t.tunnel, kv.s("tunnel")).unwrap_or_else(|| "false".to_owned());
    kv.set_str("tunnel", &v);
    let v = lookup_str(&t.toll, kv.s("toll")).unwrap_or_else(|| "false".to_owned());
    kv.set_str("toll", &v);

    //truck goodies
    let v = normalize_measurement(kv.s("maxheight"))
        .or_else(|| normalize_measurement(kv.s("maxheight:physical")));
    set_opt_num(kv, "maxheight", v);
    let v = normalize_measurement(kv.s("maxwidth"))
        .or_else(|| normalize_measurement(kv.s("maxwidth:physical")));
    set_opt_num(kv, "maxwidth", v);
    let v = normalize_measurement(kv.s("maxlength"));
    set_opt_num(kv, "maxlength", v);
    let v = normalize_weight(kv.s("maxweight"))?;
    set_opt_num(kv, "maxweight", v);
    let v = normalize_weight(kv.s("maxaxleload"))?;
    set_opt_num(kv, "maxaxleload", v);
    let v = kv.s("maxaxles").and_then(tonumber);
    set_opt_num(kv, "maxaxles", v);

    //forward/backward only tags
    for (out, tag) in [
        ("maxheight_forward", "maxheight:forward"),
        ("maxheight_backward", "maxheight:backward"),
        ("maxlength_forward", "maxlength:forward"),
        ("maxlength_backward", "maxlength:backward"),
    ] {
        let v = normalize_measurement(kv.s(tag));
        set_opt_num(kv, out, v);
    }
    for (out, tag) in [
        ("maxweight_forward", "maxweight:forward"),
        ("maxweight_backward", "maxweight:backward"),
    ] {
        let v = normalize_weight(kv.s(tag))?;
        set_opt_num(kv, out, v);
    }
    for (out, tag) in [
        ("maxwidth_forward", "maxwidth:forward"),
        ("maxwidth_backward", "maxwidth:backward"),
    ] {
        let v = normalize_measurement(kv.s(tag));
        set_opt_num(kv, out, v);
    }

    //TODO: hazmat really should have subcategories
    for (out, suffix) in [
        ("hazmat", ""),
        ("hazmat_forward", ":forward"),
        ("hazmat_backward", ":backward"),
    ] {
        let v = [
            "hazmat",
            "hazmat:water",
            "hazmat:A",
            "hazmat:B",
            "hazmat:C",
            "hazmat:D",
            "hazmat:E",
        ]
        .iter()
        .find_map(|k| lookup_str(&t.hazmat, kv.s(&format!("{k}{suffix}"))));
        set_opt(kv, out, v);
    }

    for k in [
        "maxspeed:hgv",
        "maxspeed:hgv:forward",
        "maxspeed:hgv:backward",
    ] {
        let v = normalize_speed(kv.s(k));
        set_opt_num(kv, k, v);
    }

    let access_restriction_tags = [
        ("maxweight", true),
        ("maxheight", true),
        ("maxlength", true),
        ("maxwidth", true),
        ("hazmat", true),
        ("maxaxles", false),
        ("maxaxleload", false),
    ];

    let directions = ["forward", "backward"];

    for (restr_key, directed) in access_restriction_tags {
        // find out if there are exemptions
        let conditional_tag = format!("{restr_key}:conditional");
        let except_destination =
            lookup_num(&t.conditional_access_restriction, kv.s(&conditional_tag)).unwrap_or(0.0);
        if except_destination == 1.0 {
            if let Some(v) = kv.get(restr_key) {
                let v = format!("{}~", v.to_lua_string()); // parse this later in graphparser
                kv.set_str(restr_key, &v);
            }
        }
        if directed {
            for direction in directions {
                let key = format!("{restr_key}_{direction}");
                let tag = format!("{restr_key}:{direction}");
                let conditional_tag = format!("{tag}:conditional");
                let except_destination =
                    lookup_num(&t.conditional_access_restriction, kv.s(&conditional_tag))
                        .unwrap_or(0.0);
                if except_destination == 1.0 && kv.has(&tag) {
                    // tostring(nil) is "nil"
                    let v = kv
                        .get(&key)
                        .map_or_else(|| "nil".to_owned(), LuaValue::to_lua_string);
                    kv.set_str(&key, &format!("{v}~"));
                }
            }
        }
    }

    if kv.has("hgv:national_network")
        || kv.has("hgv:state_network")
        || any_in(&t.truck_hgv, kv.s("hgv")).is_some()
    {
        kv.set_str("truck_route", "true");
    }

    let nref = kv.has("ncn_ref");
    let rref = kv.has("rcn_ref");
    let lref = kv.has("lcn_ref");
    let mut bike_mask: i32 = 0;
    if nref || kv.is("ncn", "yes") {
        bike_mask = 1;
    }
    if rref || kv.is("rcn", "yes") {
        bike_mask |= 2;
    }
    if lref || kv.is("lcn", "yes") {
        bike_mask |= 4;
    }
    if kv.is("mtb", "yes") {
        bike_mask |= 8;
    }

    kv.copy("bike_national_ref", "ncn_ref");
    kv.copy("bike_regional_ref", "rcn_ref");
    kv.copy("bike_local_ref", "lcn_ref");
    kv.set_num("bike_network_mask", f64::from(bike_mask));

    // Explicitly turn off access for construction type. It's done for backward compatibility
    // of valhalla tiles and valhalla routing. In case we allow non-zero access then older
    // versions of router will work with new tiles incorrectly. They would start to route
    // on roads under construction because they're not aware about new 'Use::kConstruction'
    // and use only access mode to check if an edge is routable or not.
    if kv.is("highway", "construction") {
        set_all_false(kv, &ALL_MODES_FORWARD);
        set_all_false(kv, &ALL_MODES_BACKWARD);
        for k in [
            "hov_forward",
            "hov_backward",
            "emergency_forward",
            "emergency_backward",
        ] {
            kv.set_str(k, "false");
        }
    }

    Ok(0)
}

/// The `:forward` / `:backward` override block of `filter_tags_generic`.
fn directional_overrides(t: &GraphTables, kv: &mut Kv, dir: &str) {
    let tag = |k: &str| format!("{k}:{dir}");
    let access_dir = {
        let key = get_s(kv, &tag("motor_vehicle")).or_else(|| get_s(kv, &tag("vehicle")));
        any_in(&t.motor_vehicle, key.as_deref())
    };
    let v = any_in(&t.motor_vehicle, kv.s(&tag("motorcar")))
        .or(access_dir.clone())
        .or(get_s(kv, &format!("auto_{dir}")));
    set_opt(kv, &format!("auto_{dir}"), v);
    let v = any_in(&t.truck, kv.s(&tag("hgv")))
        .or(access_dir.clone())
        .or(get_s(kv, &format!("truck_{dir}")));
    set_opt(kv, &format!("truck_{dir}"), v);
    let v = any_in(&t.bus, kv.s(&tag("bus")))
        .or_else(|| any_in(&t.psv, kv.s(&tag("psv"))))
        .or(access_dir.clone())
        .or(get_s(kv, &format!("bus_{dir}")));
    set_opt(kv, &format!("bus_{dir}"), v);
    let v = any_in(&t.taxi, kv.s(&tag("taxi")))
        .or_else(|| any_in(&t.psv, kv.s(&tag("psv"))))
        .or(access_dir.clone())
        .or(get_s(kv, &format!("taxi_{dir}")));
    set_opt(kv, &format!("taxi_{dir}"), v);
    let v = any_in(&t.moped, kv.s(&tag("moped")))
        .or_else(|| any_in(&t.moped, kv.s(&tag("mofa"))))
        .or(access_dir.clone())
        .or(get_s(kv, &format!("moped_{dir}")));
    set_opt(kv, &format!("moped_{dir}"), v);
    let v = any_in(&t.motor_vehicle, kv.s(&tag("motorcycle")))
        .or(access_dir)
        .or(get_s(kv, &format!("motorcycle_{dir}")));
    set_opt(kv, &format!("motorcycle_{dir}"), v);
    if kv.has(&tag("foot")) {
        let v = any_in(&t.foot, kv.s(&tag("foot")));
        set_opt(kv, &format!("pedestrian_{dir}"), v);
    }
    let bk = get_s(kv, &tag("bicycle")).or_else(|| get_s(kv, &tag("vehicle")));
    if bk.is_some() {
        let v = any_in(&t.bicycle, bk.as_deref());
        set_opt(kv, &format!("bike_{dir}"), v);
    }
}

/// `nodes_proc(kv, nokeys)`: always keeps the node (returns 0) and adds the access mask and
/// barrier flags.
pub fn nodes_proc(
    t: &GraphTables,
    kv: &mut Kv,
    _nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    //normalize a few tags that we care about
    let initial_access = any_in(&t.access, kv.s("access"));
    let mut access = initial_access.clone().unwrap_or_else(|| "true".to_owned());

    // expect access=private not to be combined with other values
    if kv.is("impassable", "yes")
        || (kv.is("access", "private")
            && (kv.is("emergency", "yes") || kv.is("service", "emergency_access")))
    {
        access = "false".to_owned();
    }

    let mut hov_tag: Option<f64> = None;
    if (kv.has("hov") && !kv.is("hov", "no")) || kv.has("hov:lanes") || kv.has("hov:minimum") {
        hov_tag = Some(128.0);
    }

    let foot_tag = any_in_num(&t.foot_node, kv.s("foot"));
    let mut wheelchair_tag = any_in_num(&t.wheelchair_node, kv.s("wheelchair"));
    let mut bike_tag = any_in_num(&t.bicycle_node, kv.s("bicycle"));
    let mut truck_tag = any_in_num(&t.truck_node, kv.s("hgv"));
    let mut auto_tag = any_in_num(&t.motor_vehicle_node, kv.s("motorcar"));
    let motor_vehicle_tag = any_in_num(&t.motor_vehicle_node, kv.s("motor_vehicle"));
    let mut moped_tag = any_in_num(&t.moped_node, kv.s("moped"))
        .or_else(|| any_in_num(&t.moped_node, kv.s("mofa")));
    let mut motorcycle_tag = any_in_num(&t.motor_cycle_node, kv.s("motorcycle"));

    if auto_tag.is_none() {
        auto_tag = motor_vehicle_tag;
    }
    let mut bus_tag;
    let mut taxi_tag;

    if kv.is("access", "psv") {
        bus_tag = Some(64.0);
        taxi_tag = Some(32.0);
    } else {
        bus_tag = any_in_num(&t.bus_node, kv.s("bus"));
        taxi_tag = any_in_num(&t.taxi_node, kv.s("taxi"));
    }

    if bus_tag.is_none() {
        bus_tag = any_in_num(&t.psv_bus_node, kv.s("psv"));
    }
    //if bus was not set and car is
    if bus_tag.is_none() && auto_tag == Some(1.0) {
        bus_tag = Some(64.0);
    }

    //if wheelchair was not set and foot is
    if wheelchair_tag.is_none() && foot_tag == Some(2.0) {
        wheelchair_tag = Some(256.0);
    }

    //if hov was not set and car is
    if hov_tag.is_none() && auto_tag == Some(1.0) {
        hov_tag = Some(128.0);
    }

    if taxi_tag.is_none() {
        taxi_tag = any_in_num(&t.psv_taxi_node, kv.s("psv"));
    }
    //if taxi was not set and car is
    if taxi_tag.is_none() && auto_tag == Some(1.0) {
        taxi_tag = Some(32.0);
    }

    //if truck was not set and car is
    if truck_tag.is_none() && auto_tag == Some(1.0) {
        truck_tag = Some(8.0);
    }

    //must shut these off if motor_vehicle = 0
    if motor_vehicle_tag == Some(0.0) {
        hov_tag = hov_tag.or(Some(0.0));
        bus_tag = bus_tag.or(Some(0.0));
        taxi_tag = taxi_tag.or(Some(0.0));
        truck_tag = truck_tag.or(Some(0.0));
        moped_tag = moped_tag.or(Some(0.0));
        motorcycle_tag = motorcycle_tag.or(Some(0.0));
    }

    let mut emergency_tag: Option<f64> = None;
    if kv.is("access", "emergency")
        || kv.is("emergency", "yes")
        || kv.is("service", "emergency_access")
    {
        emergency_tag = Some(16.0);
    }

    //do not shut off bike access if there is a highway crossing.
    if bike_tag == Some(0.0) && kv.is("highway", "crossing") {
        bike_tag = Some(4.0);
    }

    //if tag exists use it, otherwise access allowed for all modes unless access = false or kv["hov"] == "designated" or kv["vehicle"] == "no")
    //if access=private use allowed modes, but consider private_access tag as true.
    let mut auto = auto_tag.unwrap_or(1.0);
    let mut truck = truck_tag.unwrap_or(8.0);
    let mut bus = bus_tag.unwrap_or(64.0);
    let mut taxi = taxi_tag.or(auto_tag).unwrap_or(32.0);
    let mut foot = foot_tag.unwrap_or(2.0);
    let mut wheelchair = wheelchair_tag.unwrap_or(256.0);
    let mut bike = bike_tag.unwrap_or(4.0);
    let mut emergency = emergency_tag.unwrap_or(16.0);
    let mut hov = hov_tag.or(auto_tag).unwrap_or(128.0);
    let mut moped = moped_tag.unwrap_or(512.0);
    let mut motorcycle = motorcycle_tag.unwrap_or(1024.0);

    //if access = false use tag if exists, otherwise no access for that mode.
    if access == "false"
        || kv.is("vehicle", "no")
        || kv.is("smoothness", "impassable")
        || kv.is("hov", "designated")
    {
        auto = auto_tag.unwrap_or(0.0);
        truck = truck_tag.unwrap_or(0.0);
        bus = bus_tag.unwrap_or(0.0);
        taxi = taxi_tag.unwrap_or(0.0);

        //don't change ped if kv["vehicle"] == "no"
        if access == "false" || kv.is("hov", "designated") {
            foot = foot_tag.unwrap_or(0.0);
        }

        wheelchair = wheelchair_tag.unwrap_or(0.0);
        bike = bike_tag.unwrap_or(0.0);
        moped = moped_tag.unwrap_or(0.0);
        motorcycle = motorcycle_tag.unwrap_or(0.0);
        emergency = emergency_tag.unwrap_or(0.0);
        hov = hov_tag.unwrap_or(0.0);
    }

    //check for gates, bollards, walls and sump_busters
    let barrier = |v: &str| kv.is("barrier", v);
    let mut gate = barrier("gate")
        || barrier("yes")
        || barrier("lift_gate")
        || barrier("swing_gate")
        || barrier("sliding_beam");
    let mut bollard = false;
    let mut sump_buster = false;
    let mut wall = false;

    if !gate {
        //if there was a bollard cars can't get through it
        bollard = barrier("bollard")
            || barrier("block")
            || kv.is("bollard", "removable")
            || barrier("kissing_gate")
            || barrier("motorcycle_barrier")
            || barrier("cycle_barrier")
            || barrier("chain")
            || barrier("bar");

        //if sump_buster then no access for auto, hov, and taxi unless a tag exists.
        sump_buster = barrier("sump_buster");

        //if there is a kind of wall, there is no access for all profiles unless a tag exists
        wall = barrier("fence")
            || barrier("barrier_board")
            || barrier("wall")
            || barrier("jersey_barrier")
            || barrier("debris");

        //save the following as gates.
        if bollard && kv.is("bollard", "rising") {
            gate = true;
            bollard = false;
        }

        //bollard = true shuts off access when access is not originally specified.
        if bollard && initial_access.is_none() {
            auto = auto_tag.unwrap_or(0.0);
            truck = truck_tag.unwrap_or(0.0);
            bus = bus_tag.unwrap_or(0.0);
            taxi = taxi_tag.unwrap_or(0.0);
            foot = foot_tag.unwrap_or(2.0);
            wheelchair = wheelchair_tag.unwrap_or(256.0);
            bike = bike_tag.unwrap_or(4.0);
            moped = moped_tag.unwrap_or(0.0);
            motorcycle = motorcycle_tag.unwrap_or(0.0);
            emergency = emergency_tag.unwrap_or(0.0);
            hov = hov_tag.unwrap_or(0.0);
        //sump_buster = true shuts off access unless the tag exists.
        } else if sump_buster {
            auto = auto_tag.unwrap_or(0.0);
            truck = truck_tag.unwrap_or(8.0);
            bus = bus_tag.unwrap_or(64.0);
            taxi = taxi_tag.unwrap_or(0.0);
            foot = foot_tag.unwrap_or(2.0);
            wheelchair = wheelchair_tag.unwrap_or(256.0);
            bike = bike_tag.unwrap_or(4.0);
            moped = moped_tag.unwrap_or(512.0);
            motorcycle = motorcycle_tag.unwrap_or(1024.0);
            emergency = emergency_tag.unwrap_or(16.0);
            hov = hov_tag.unwrap_or(0.0);
        //wall = true shuts off access unless a tag exists.
        } else if wall {
            auto = auto_tag.unwrap_or(0.0);
            truck = truck_tag.unwrap_or(0.0);
            bus = bus_tag.unwrap_or(0.0);
            taxi = taxi_tag.unwrap_or(0.0);
            foot = foot_tag.unwrap_or(0.0);
            wheelchair = wheelchair_tag.unwrap_or(0.0);
            bike = bike_tag.unwrap_or(0.0);
            moped = moped_tag.unwrap_or(0.0);
            motorcycle = motorcycle_tag.unwrap_or(0.0);
            emergency = emergency_tag.unwrap_or(0.0);
            hov = hov_tag.unwrap_or(0.0);
        }
    }

    //if nothing blocks access at this node assume access is allowed.
    if !gate
        && !bollard
        && !sump_buster
        && !wall
        && access == "true"
        && (kv.is("highway", "crossing")
            || kv.is("railway", "crossing")
            || kv.is("footway", "crossing")
            || kv.is("cycleway", "crossing")
            || kv.is("foot", "crossing")
            || kv.is("bicycle", "crossing")
            || kv.is("pedestrian", "crossing")
            || kv.has("crossing"))
    {
        auto = auto_tag.unwrap_or(1.0);
        truck = truck_tag.unwrap_or(8.0);
        bus = bus_tag.unwrap_or(64.0);
        taxi = taxi_tag.unwrap_or(32.0);
        foot = foot_tag.unwrap_or(2.0);
        wheelchair = wheelchair_tag.unwrap_or(256.0);
        bike = bike_tag.unwrap_or(4.0);
        moped = moped_tag.unwrap_or(512.0);
        motorcycle = motorcycle_tag.unwrap_or(1024.0);
        emergency = emergency_tag.unwrap_or(16.0);
        hov = hov_tag.unwrap_or(128.0);
    }

    //store the gate and bollard info
    let tostring = |b: bool| if b { "true" } else { "false" };
    kv.set_str("gate", tostring(gate));
    kv.set_str("bollard", tostring(bollard));
    kv.set_str("sump_buster", tostring(sump_buster));

    if kv.is("barrier", "border_control") {
        kv.set_str("border_control", "true");
    } else if kv.is("barrier", "toll_booth") {
        kv.set_str("toll_booth", "true");
        if is_cash_only_payment(kv) {
            kv.set_str("cash_only_toll", "true");
        }
    } else if kv.is("highway", "toll_gantry") {
        kv.set_str("toll_gantry", "true");
    } else if kv.is("entrance", "yes") && kv.is("indoor", "yes") {
        kv.set_str("building_entrance", "true");
    } else if kv.is("highway", "elevator") {
        kv.set_str("elevator", "true");
    }

    if kv.is("amenity", "bicycle_rental")
        || (kv.is("shop", "bicycle") && kv.is("service:bicycle:rental", "yes"))
    {
        kv.set_str("bicycle_rental", "true");
    }

    if kv.is("traffic_signals:direction", "forward") {
        kv.set_str("forward_signal", "true");

        if !kv.has("public_transport") && kv.has("name") {
            kv.set_str("junction", "named");
        }
    }

    if kv.is("traffic_signals:direction", "backward") {
        kv.set_str("backward_signal", "true");

        if !kv.has("public_transport") && kv.has("name") {
            kv.set_str("junction", "named");
        }
    }

    if kv.is("highway", "stop") {
        if kv.is("direction", "both") {
            kv.set_str("forward_stop", "true");
            kv.set_str("backward_stop", "true");
        } else if kv.is("direction", "forward") {
            kv.set_str("forward_stop", "true");
        } else if kv.is("direction", "backward") || kv.is("direction", "reverse") {
            kv.set_str("backward_stop", "true");
        } else if kv.has("direction") && !kv.has("stop") {
            kv.set::<LuaValue>("highway", None);
        }
    }

    if kv.is("highway", "give_way") {
        if kv.is("direction", "both") {
            kv.set_str("forward_yield", "true");
            kv.set_str("backward_yield", "true");
        } else if kv.is("direction", "forward") {
            kv.set_str("forward_yield", "true");
        } else if kv.is("direction", "backward") || kv.is("direction", "reverse") {
            kv.set_str("backward_yield", "true");
        } else if kv.has("direction") && !kv.has("give_way") {
            kv.set::<LuaValue>("highway", None);
        }
    }

    if !kv.has("public_transport") && kv.has("name") {
        if kv.is("highway", "traffic_signals") {
            if !kv.is("junction", "yes") {
                kv.set_str("junction", "named");
            }
        } else if kv.is("junction", "yes") || kv.is("reference_point", "yes") {
            kv.set_str("junction", "named");
        }
    }

    let private = any_in(&t.private, kv.s("access"))
        .or_else(|| any_in(&t.private, kv.s("motor_vehicle")))
        .unwrap_or_else(|| "false".to_owned());
    kv.set_str("private", &private);

    //store a mask denoting access
    let mask = [
        auto, emergency, truck, bike, foot, wheelchair, bus, hov, moped, motorcycle, taxi,
    ]
    .iter()
    .fold(0i32, |acc, v| acc | tobit(*v));
    kv.set_num("access_mask", f64::from(mask));

    //if no information about access is given.
    let no_info = initial_access.is_none()
        && auto_tag.is_none()
        && truck_tag.is_none()
        && bus_tag.is_none()
        && taxi_tag.is_none()
        && foot_tag.is_none()
        && wheelchair_tag.is_none()
        && bike_tag.is_none()
        && moped_tag.is_none()
        && motorcycle_tag.is_none()
        && emergency_tag.is_none()
        && hov_tag.is_none();
    kv.set_num("tagged_access", if no_info { 0.0 } else { 1.0 });

    Ok(0)
}

/// LuaJIT `bit.tobit`: the number modulo 2^32 as a signed 32-bit integer.
fn tobit(n: f64) -> i32 {
    (n as i64) as i32
}

/// `ways_proc(kv, nokeys)`.
pub fn ways_proc(
    t: &GraphTables,
    kv: &mut Kv,
    nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    //if there were no tags passed in, ie keyvalues is empty
    if nokeys == 0 {
        return Ok(1);
    }

    //does it at least have some interesting tags
    filter_tags_generic(t, kv)
}

/// `rels_proc(kv, nokeys)`: keeps restrictions, routes, connectivity and pedestrian areas.
pub fn rels_proc(
    t: &GraphTables,
    kv: &mut Kv,
    _nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    if kv.is("type", "connectivity") {
        return Ok(0);
    }

    if kv.is("type", "route") || kv.is("type", "restriction") {
        if kv.has("restriction:probable")
            && (kv.has("restriction") || kv.has("restriction:conditional"))
        {
            kv.set::<LuaValue>("restriction:probable", None);
        }

        let r = |k: Option<&str>| lookup_num(&t.restriction, k);
        let mut restrict = r(kv.s("restriction"))
            .or_else(|| r(restriction_prefix(kv.s("restriction:conditional")).as_deref()))
            .or_else(|| r(restriction_prefix(kv.s("restriction:probable")).as_deref()));

        let typed_keys = [
            "restriction:hgv",
            "restriction:emergency",
            "restriction:taxi",
            "restriction:motorcar",
            "restriction:bus",
            "restriction:bicycle",
            "restriction:hazmat",
            "restriction:motorcycle",
            "restriction:foot",
        ];
        let restrict_type = typed_keys.iter().find_map(|k| r(kv.s(k)));

        //restrictions with type win over just restriction key.  people enter both.
        if restrict_type.is_some() {
            restrict = restrict_type;
        }

        if kv.is("type", "restriction")
            || kv.has("restriction:conditional")
            || kv.has("restriction:probable")
        {
            if let Some(restrict) = restrict {
                let v = restriction_suffix(kv.s("restriction:conditional"));
                set_opt(kv, "restriction:conditional", v);
                let v = restriction_suffix(kv.s("restriction:probable"));
                set_opt(kv, "restriction:probable", v);

                for k in [
                    "restriction:hgv",
                    "restriction:emergency",
                    "restriction:taxi",
                    "restriction:motorcar",
                    "restriction:motorcycle",
                    "restriction:bus",
                    "restriction:bicycle",
                    "restriction:hazmat",
                    "restriction:foot",
                ] {
                    let v = r(kv.s(k));
                    set_opt_num(kv, k, v);
                }

                if restrict_type.is_none() {
                    kv.set_num("restriction", restrict);
                } else {
                    kv.set::<LuaValue>("restriction", None);
                }
            } else {
                return Ok(1);
            }
            return Ok(0);
        } else if kv.is("route", "bicycle") || kv.is("route", "mtb") {
            let mut bike_mask: i32 = 0;

            if kv.is("network", "mtb") || kv.is("route", "mtb") {
                bike_mask = 8;
            }

            if kv.is("network", "ncn") {
                bike_mask |= 1;
            } else if kv.is("network", "rcn") {
                bike_mask |= 2;
            } else if kv.is("network", "lcn") {
                bike_mask |= 4;
            }

            kv.set_num("bike_network_mask", f64::from(bike_mask));

            kv.set::<LuaValue>("day_on", None);
            kv.set::<LuaValue>("day_off", None);
            kv.set::<LuaValue>("restriction", None);

            return Ok(0);
        //has a restriction but type is not restriction...ignore
        } else if restrict.is_some() {
            return Ok(1);
        }
        kv.set::<LuaValue>("day_on", None);
        kv.set::<LuaValue>("day_off", None);
        kv.set::<LuaValue>("restriction", None);
        return Ok(0);
    }

    if kv.is("type", "multipolygon") && kv.is("highway", "pedestrian") && kv.is("area", "yes") {
        return Ok(0);
    }

    Ok(1)
}

/// `rel_members_proc(keyvalues, keyvaluemembers, roles, membercount)`: filters every relation and
/// supersedes no member.
pub fn rel_members_proc(keyvalues: &Tags, membercount: usize) -> RelationMembersResult {
    RelationMembersResult {
        filter: 1,
        tags: keyvalues.clone(),
        member_superseded: vec![0; membercount],
        boundary: 0,
        polygon: 0,
        roads: 0,
    }
}

/// Runs one `*_proc` like `LuaTagTransform::Transform`: the output table when the filter flag
/// is 0, else (or on a Lua error) an empty map.
pub(crate) fn run_proc<T: ?Sized>(
    func: &str,
    tables: &T,
    tags: &Tags,
    proc_fn: impl FnOnce(&T, &mut Kv, usize) -> std::result::Result<i32, LuaError>,
) -> Tags {
    let mut kv = Kv::from_tags(tags);
    match proc_fn(tables, &mut kv, tags.len()) {
        Ok(0) => kv.into_tags(),
        Ok(_) => Tags::new(),
        Err(e) => {
            tracing::error!("Exception in Lua function: {func}: {e}");
            Tags::new()
        }
    }
}

/// The `graph.lua` tag transform.
#[derive(Debug, Clone)]
pub struct DefaultTransform {
    tables: Arc<GraphTables>,
}

impl Default for DefaultTransform {
    fn default() -> Self {
        Self::new()
    }
}

impl DefaultTransform {
    /// With the embedded `data/tags.toml`.
    pub fn new() -> Self {
        DefaultTransform {
            tables: GraphTables::embedded(),
        }
    }

    pub fn with_tables(tables: GraphTables) -> Self {
        DefaultTransform {
            tables: Arc::new(tables),
        }
    }

    /// With the tables of a TOML file in the `data/tags.toml` format.
    pub fn from_toml_path(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self::with_tables(GraphTables::from_toml_path(path)?))
    }

    /// From the build config: `mjolnir.tag_transform_tables` overrides the embedded tables, and
    /// `mjolnir.graph_lua_name` is rejected since there is no Lua runtime.
    pub fn from_config(config: &config::Config) -> Result<Self> {
        reject_lua_key(config, GRAPH_LUA_CONFIG_KEY, GRAPH_TABLES_CONFIG_KEY)?;
        match config.get_optional::<String>(GRAPH_TABLES_CONFIG_KEY) {
            Some(path) if !path.is_empty() => Self::from_toml_path(path),
            _ => Ok(Self::new()),
        }
    }

    pub fn tables(&self) -> &GraphTables {
        &self.tables
    }
}

/// Errors out when the config names a Lua script.
pub(crate) fn reject_lua_key(
    config: &config::Config,
    lua_key: &str,
    tables_key: &str,
) -> Result<()> {
    if config.contains(lua_key) {
        return Err(MjolnirError::Runtime(format!(
            "{lua_key} is set, but this build has no Lua runtime: Lua tag transform scripts are not \
             supported. Put the data tables in a TOML file named by {tables_key}, or implement \
             mjolnir::tags::TagTransform for custom logic."
        )));
    }
    Ok(())
}

impl TagTransform for DefaultTransform {
    fn node(&self, tags: &Tags) -> Tags {
        run_proc("nodes_proc", self.tables.as_ref(), tags, nodes_proc)
    }

    fn way(&self, tags: &Tags) -> Tags {
        run_proc("ways_proc", self.tables.as_ref(), tags, ways_proc)
    }

    fn relation(&self, tags: &Tags) -> Tags {
        run_proc("rels_proc", self.tables.as_ref(), tags, rels_proc)
    }

    fn relation_members(&self, tags: &Tags, members: &[RelationMember]) -> RelationMembersResult {
        rel_members_proc(tags, members.len())
    }
}
