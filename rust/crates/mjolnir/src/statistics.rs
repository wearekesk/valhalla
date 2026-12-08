//! Port of `statistics.h`, `statistics.cc`, `statistics_database.cc` and the gathering logic of
//! `valhalla_build_statistics.cc`.
//!
//! Output (deviation): C++ writes a SpatiaLite `statistics.sqlite`; this port writes the same
//! tables (`tiledata` with a WKT `geom` column, `rclasstiledata`, `truckrclasstiledata`,
//! `countrydata`, `rclassctrydata`, `truckrclassctrydata`, `tile_exitinfo`, `tile_forkinfo`,
//! `ctry_exitinfo`, `ctry_forkinfo`) as `statistics.json`: an object of table name → array of
//! row objects with the SQLite column names. `maproulette_tasks.geojson` is written as in C++.
//!
//! Determinism: C++ shuffles the tile queue and merges per-thread maps, so its float sums depend
//! on scheduling. Here tiles are visited in (level, tile id) order on one thread and rows are
//! emitted in ascending key order, which equals a single-threaded C++ run over an unshuffled
//! queue.

#![allow(clippy::explicit_counter_loop, clippy::chunks_exact_to_as_chunks)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use baldr::graphconstants::{AccessType, K_AUTO_ACCESS, NodeType, RoadClass, SpeedType, Use};
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TileHierarchy};
use graph_reader::GraphReader;
use midgard::{AABB2, DistanceApproximator, PointLL};
use serde_json::json;

use crate::error::{MjolnirError, Result};

/// `rclasses` in the C++ table column order.
pub const RCLASSES: [RoadClass; 8] = [
    RoadClass::Motorway,
    RoadClass::Primary,
    RoadClass::Secondary,
    RoadClass::Tertiary,
    RoadClass::Trunk,
    RoadClass::Residential,
    RoadClass::ServiceOther,
    RoadClass::Unclassified,
];

/// `roadClassToString`.
pub fn road_class_to_string(rc: RoadClass) -> &'static str {
    match rc {
        RoadClass::Motorway => "Motorway",
        RoadClass::Trunk => "Trunk",
        RoadClass::Primary => "Primary",
        RoadClass::Secondary => "Secondary",
        RoadClass::Tertiary => "Tertiary",
        RoadClass::Unclassified => "Unclassified",
        RoadClass::Residential => "Residential",
        _ => "ServiceOther",
    }
}

type PerClass<T> = BTreeMap<u8, T>;

/// Per road class counters for one key (tile or country).
#[derive(Debug, Clone, Default)]
pub struct ClassStats {
    pub lengths: PerClass<f32>,
    pub int_edges: PerClass<usize>,
    pub one_way: PerClass<f32>,
    pub speed_info: PerClass<f32>,
    pub named: PerClass<f32>,
    pub hazmat: PerClass<f32>,
    pub truck_route: PerClass<f32>,
    pub height: PerClass<usize>,
    pub width: PerClass<usize>,
    pub length: PerClass<usize>,
    pub weight: PerClass<usize>,
    pub axle_load: PerClass<usize>,
}

fn get<T: Copy + Default>(m: &PerClass<T>, rc: RoadClass) -> T {
    m.get(&rc.0).copied().unwrap_or_default()
}

/// `statistics::RouletteData`.
#[derive(Debug, Clone, Default)]
pub struct RouletteData {
    pub shape_bb: BTreeMap<u64, AABB2<PointLL>>,
    pub way_shapes: BTreeMap<u64, Vec<PointLL>>,
    pub way_ids: BTreeSet<u64>,
    pub unroutable_nodes: Vec<PointLL>,
}

/// libstdc++ `std::_Hash_bytes` (64-bit), used by `std::hash<double>`.
pub fn hash_bytes(data: &[u8], seed: u64) -> u64 {
    const MUL: u64 = (0xc6a4_a793u64 << 32) + 0x5bd1_e995;
    let shift_mix = |v: u64| v ^ (v >> 47);
    let len = data.len();
    let aligned = len & !7;
    let mut hash = seed ^ (len as u64).wrapping_mul(MUL);
    for chunk in data[..aligned].chunks_exact(8) {
        let d = u64::from_le_bytes(chunk.try_into().expect("8 bytes"));
        let d = shift_mix(d.wrapping_mul(MUL)).wrapping_mul(MUL);
        hash ^= d;
        hash = hash.wrapping_mul(MUL);
    }
    if len & 7 != 0 {
        let mut d = 0u64;
        for (i, &b) in data[aligned..].iter().enumerate() {
            d |= u64::from(b) << (8 * i);
        }
        hash ^= d;
        hash = hash.wrapping_mul(MUL);
    }
    hash = shift_mix(hash).wrapping_mul(MUL);
    shift_mix(hash)
}

/// `std::hash<double>` (libstdc++): 0 for ±0.0, otherwise `_Hash_bytes` of the bits.
pub fn std_hash_f64(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else {
        hash_bytes(&v.to_le_bytes(), 0xc70f_6907)
    }
}

/// `std::hash<PointLL>`: `hash_combine` of both coordinates.
pub fn hash_pointll(p: &PointLL) -> u64 {
    let mut seed = 0u64;
    midgard::util::hash_combine(&mut seed, std_hash_f64(p.lng()));
    midgard::util::hash_combine(&mut seed, std_hash_f64(p.lat()));
    seed
}

impl RouletteData {
    pub fn add_task(&mut self, bb: AABB2<PointLL>, id: u64, shape: Vec<PointLL>) {
        if self.way_ids.insert(id) {
            self.shape_bb.insert(id, bb);
        }
        self.way_shapes.entry(id).or_insert(shape);
    }

    pub fn add_node(&mut self, p: PointLL) {
        if !self.unroutable_nodes.contains(&p) {
            self.unroutable_nodes.push(p);
        }
    }

    /// `GenerateTasks`: the MapRoulette task GeoJSON (ways in id order, nodes in insertion order).
    pub fn generate_tasks_json(&self) -> String {
        let fixed = |v: f64| json::fmt::format_fixed(v, 5);
        let loop_msg = "This one way road loops back on itself. Edit it so that the road is properly accessible";
        let node_msg = "This node is either unreachable or unleavable. Edit the surrounding roads so that the node can be accessed properly";
        let mut tasks = Vec::new();
        for id in &self.way_ids {
            let coords: Vec<String> = self.way_shapes[id]
                .iter()
                .map(|p| format!("[{},{}]", fixed(p.lng()), fixed(p.lat())))
                .collect();
            tasks.push(format!(
                r#"{{"geometry":{{"coordinates":[{}],"type":"LineString"}},"properties":{{"osmid":{id},"type":"Loop"}},"type":"Feature","instruction":"{loop_msg}"}}"#,
                coords.join(",")
            ));
        }
        for p in &self.unroutable_nodes {
            tasks.push(format!(
                r#"{{"geometry":{{"coordinates":[[{}],[{}]],"type":"Point"}},"properties":{{"type":"Node","key":{}}},"type":"Feature","instruction":"{node_msg}"}}"#,
                fixed(p.lng()),
                fixed(p.lat()),
                hash_pointll(p)
            ));
        }
        format!(
            r#"{{"type":"FeatureCollection","features":[{}],"properties":{{"instructions":{{"Loop":"{loop_msg}","Node":"{node_msg}"}}}}}}"#,
            tasks.join(",")
        )
    }
}

/// `statistics`: tile and country aggregates.
#[derive(Debug, Clone, Default)]
pub struct Statistics {
    pub tiles: BTreeMap<u64, ClassStats>,
    pub countries: BTreeMap<String, ClassStats>,
    pub tile_ids: BTreeSet<u64>,
    pub iso_codes: BTreeSet<String>,
    pub tile_areas: BTreeMap<u64, f32>,
    pub tile_geometries: BTreeMap<u64, AABB2<PointLL>>,
    pub tile_exit_signs: BTreeMap<u64, usize>,
    pub tile_exit_count: BTreeMap<u64, usize>,
    pub tile_fork_signs: BTreeMap<u64, usize>,
    pub tile_fork_count: BTreeMap<u64, usize>,
    pub ctry_exit_signs: BTreeMap<String, usize>,
    pub ctry_exit_count: BTreeMap<String, usize>,
    pub ctry_fork_signs: BTreeMap<String, usize>,
    pub ctry_fork_count: BTreeMap<String, usize>,
    pub roulette_data: RouletteData,
}

#[derive(Debug, Clone, Copy, Default)]
struct Hgv {
    hazmat: bool,
    axle_load: bool,
    height: bool,
    length: bool,
    weight: bool,
    width: bool,
}

fn auto(edge: &DirectedEdge, forward: bool) -> u32 {
    let a = u32::from(K_AUTO_ACCESS);
    if forward {
        edge.forwardaccess() & a
    } else {
        edge.reverseaccess() & a
    }
}

impl Statistics {
    fn tile(&mut self, id: u64) -> &mut ClassStats {
        self.tiles.entry(id).or_default()
    }
    fn ctry(&mut self, iso: &str) -> &mut ClassStats {
        self.countries.entry(iso.to_string()).or_default()
    }

    fn is_unroutable_node(&mut self, tile: &GraphTile, node: &NodeInfo) -> Result<bool> {
        let (mut inbound, mut outbound) = (0usize, 0usize);
        for i in 0..node.edge_count() {
            let e = tile.directededge((node.edge_index() + i) as usize)?;
            let u = e.use_type();
            if e.shortcut() != 0
                || u == Use::TransitConnection
                || u == Use::EgressConnection
                || u == Use::PlatformConnection
            {
                continue;
            }
            if auto(e, true) != 0 {
                outbound += 1;
            }
            if auto(e, false) != 0 {
                inbound += 1;
            }
        }
        if (outbound == 0 && inbound >= 2) || (outbound >= 2 && inbound == 0) {
            self.roulette_data
                .add_node(node.latlng(tile.header().base_ll()));
            return Ok(true);
        }
        Ok(false)
    }

    fn check_exit_info(
        &mut self,
        tile: &GraphTile,
        node: &NodeInfo,
        edge: &DirectedEdge,
    ) -> Result<()> {
        if node.node_type() != NodeType::MotorWayJunction {
            return Ok(());
        }
        let tile_id = tile.id().value;
        let iso = tile.admin(node.admin_index() as usize)?.country_iso();
        let mut fork = true;
        let mut signs = Vec::new();
        for i in 0..node.edge_count() {
            let other = tile.directededge((node.edge_index() + i) as usize)?;
            if auto(other, true) != 0 && auto(other, false) == 0 && !other.link() {
                fork = false;
                break;
            }
            signs.push(usize::from(other.sign()));
        }
        if fork {
            for s in &signs {
                *self.tile_fork_signs.entry(tile_id).or_default() += s;
                *self.tile_fork_count.entry(tile_id).or_default() += 1;
            }
            for s in &signs {
                *self.ctry_fork_signs.entry(iso.clone()).or_default() += s;
                *self.ctry_fork_count.entry(iso.clone()).or_default() += 1;
            }
        } else {
            let s = usize::from(edge.sign());
            *self.tile_exit_signs.entry(tile_id).or_default() += s;
            *self.tile_exit_count.entry(tile_id).or_default() += 1;
            *self.ctry_exit_signs.entry(iso.clone()).or_default() += s;
            *self.ctry_exit_count.entry(iso).or_default() += 1;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add_statistics(
        &mut self,
        edge: &DirectedEdge,
        tileid: u32,
        iso: &str,
        hgv: Hgv,
        tile: &GraphTile,
        node: &NodeInfo,
    ) -> Result<()> {
        let rc = edge.classification().0;
        let t = u64::from(tileid);
        let mut len = if tileid == edge.endnode().tileid() {
            edge.length() as f32 * 0.5
        } else {
            edge.length() as f32 * 0.25
        };
        macro_rules! both {
            ($field:ident, $v:expr) => {{
                *self.tile(t).$field.entry(rc).or_default() += $v;
                *self.ctry(iso).$field.entry(rc).or_default() += $v;
            }};
        }
        if edge.truck_route() {
            both!(truck_route, len);
        }
        if hgv.hazmat {
            both!(hazmat, len);
        }
        if hgv.axle_load {
            both!(axle_load, 1);
        }
        if hgv.height {
            both!(height, 1);
        }
        if hgv.length {
            both!(length, 1);
        }
        if hgv.weight {
            both!(weight, 1);
        }
        if hgv.width {
            both!(width, 1);
        }
        let rclass = edge.classification();
        if edge.link() && (rclass == RoadClass::Motorway || rclass == RoadClass::Trunk) {
            self.check_exit_info(tile, node, edge)?;
        }
        if !edge.link() {
            len *= 0.5;
            self.is_unroutable_node(tile, node)?;
            both!(one_way, len);
            if edge.internal() {
                both!(int_edges, 1);
            }
            if edge.speed_type() == SpeedType::Tagged {
                both!(speed_info, len);
            }
            if tile.edgeinfo(edge)?.name_count() > 0 {
                both!(named, len);
            }
            self.iso_codes.insert(iso.to_string());
            *self.ctry(iso).lengths.entry(rc).or_default() += len;
            self.tile_ids.insert(t);
            *self.tile(t).lengths.entry(rc).or_default() += len;
        }
        Ok(())
    }

    fn add_tile(&mut self, tile: &GraphTile) -> Result<()> {
        let tile_id = tile.id();
        let mut level = tile_id.level();
        let levels = TileHierarchy::levels();
        let max = u32::from(levels.last().expect("levels").level);
        if level == max + 1 {
            level = max;
        }
        let tiles = &levels[level as usize].tiles;
        let tileid = tile_id.tileid();
        for node in tile.nodes() {
            let iso = tile.admin(node.admin_index() as usize)?.country_iso();
            let mut idx = node.edge_index();
            for j in 0..node.edge_count() {
                let de = tile.directededge(idx as usize)?;
                let mut hgv = Hgv::default();
                if de.access_restriction() != 0 {
                    let (res, _) = tile.get_access_restrictions_all(idx);
                    if res.is_empty() {
                        tracing::error!(
                            "Directed edge marked as having access restriction but none found ; tile level = {}",
                            tile_id.level()
                        );
                    }
                    for r in res {
                        match r.access_type() {
                            AccessType::Hazmat => hgv.hazmat = true,
                            AccessType::MaxAxleLoad => hgv.axle_load = true,
                            AccessType::MaxHeight => hgv.height = true,
                            AccessType::MaxLength => hgv.length = true,
                            AccessType::MaxWeight => hgv.weight = true,
                            AccessType::MaxWidth => hgv.width = true,
                            _ => {}
                        }
                    }
                }
                let directededge = tile.directededge((node.edge_index() + j) as usize)?;
                if directededge.shortcut() == 0 {
                    self.add_statistics(directededge, tileid, &iso, hgv, tile, node)?;
                }
                idx += 1;
            }
        }
        let bb = tiles.tile_bounds_id(tileid as i32);
        let lat_km = midgard::constants::K_METERS_PER_DEGREE_LAT
            * f64::from(midgard::constants::K_KM_PER_METER);
        let area = ((bb.maxy() - bb.miny()) * lat_km)
            * ((bb.maxx() - bb.minx())
                * DistanceApproximator::<f64>::meters_per_lng_degree(bb.center().lat())
                * f64::from(midgard::constants::K_KM_PER_METER));
        self.tile_areas.insert(u64::from(tileid), area as f32);
        self.tile_geometries.insert(u64::from(tileid), bb);
        Ok(())
    }

    /// The tables of `statistics.sqlite`, as JSON.
    pub fn to_json(&self) -> serde_json::Value {
        let empty = ClassStats::default();
        let wkt = |b: &AABB2<PointLL>| {
            let f = |v: f64| format!("{v:.6}");
            format!(
                "POLYGON (({} {}, {} {}, {} {}, {} {}, {} {}))",
                f(b.minx()),
                f(b.miny()),
                f(b.minx()),
                f(b.maxy()),
                f(b.maxx()),
                f(b.maxy()),
                f(b.maxx()),
                f(b.miny()),
                f(b.minx()),
                f(b.miny())
            )
        };
        let mut tiledata = Vec::new();
        let mut rclasstiledata = Vec::new();
        let mut truckrclasstiledata = Vec::new();
        for id in &self.tile_ids {
            let s = self.tiles.get(id).unwrap_or(&empty);
            let total: f32 = RCLASSES
                .iter()
                .fold(0.0, |acc, &rc| acc + get(&s.lengths, rc));
            let mut row = json!({
                "tileid": id,
                "tilearea": self.tile_areas.get(id).copied().unwrap_or(0.0),
                "totalroadlen": total,
            });
            let cols = [
                "motorway",
                "pmary",
                "secondary",
                "tertiary",
                "trunk",
                "residential",
                "serviceother",
                "unclassified",
            ];
            for (c, &rc) in cols.iter().zip(RCLASSES.iter()) {
                row[c] = json!(get(&s.lengths, rc));
            }
            row["geom"] = self
                .tile_geometries
                .get(id)
                .map_or(serde_json::Value::Null, |b| json!(wkt(b)));
            tiledata.push(row);
            for &rc in &RCLASSES {
                rclasstiledata.push(json!({
                    "tileid": id, "type": road_class_to_string(rc),
                    "oneway": get(&s.one_way, rc), "maxspeed": get(&s.speed_info, rc),
                    "internaledges": get(&s.int_edges, rc), "named": get(&s.named, rc),
                }));
                truckrclasstiledata.push(json!({
                    "tileid": id, "type": road_class_to_string(rc),
                    "hazmat": get(&s.hazmat, rc), "truck_route": get(&s.truck_route, rc),
                    "height": get(&s.height, rc), "width": get(&s.width, rc), "length": get(&s.length, rc),
                    "weight": get(&s.weight, rc), "axle_load": get(&s.axle_load, rc),
                }));
            }
        }
        let mut countrydata = Vec::new();
        let mut rclassctrydata = Vec::new();
        let mut truckrclassctrydata = Vec::new();
        for iso in &self.iso_codes {
            let s = self.countries.get(iso).unwrap_or(&empty);
            let mut row = json!({ "isocode": iso });
            let cols = [
                "motorway",
                "pmary",
                "secondary",
                "tertiary",
                "trunk",
                "residential",
                "serviceother",
                "unclassified",
            ];
            for (c, &rc) in cols.iter().zip(RCLASSES.iter()) {
                row[c] = json!(get(&s.lengths, rc));
            }
            countrydata.push(row);
            for &rc in &RCLASSES {
                rclassctrydata.push(json!({
                    "isocode": iso, "type": road_class_to_string(rc),
                    "oneway": get(&s.one_way, rc), "maxspeed": get(&s.speed_info, rc),
                    "internaledges": get(&s.int_edges, rc), "named": get(&s.named, rc),
                }));
                truckrclassctrydata.push(json!({
                    "isocode": iso, "type": road_class_to_string(rc),
                    "hazmat": get(&s.hazmat, rc), "truck_route": get(&s.truck_route, rc),
                    "height": get(&s.height, rc), "width": get(&s.width, rc), "length": get(&s.length, rc),
                    "weight": get(&s.weight, rc), "axle_load": get(&s.axle_load, rc),
                }));
            }
        }
        let pct_tile = |signs: &BTreeMap<u64, usize>,
                        count: &BTreeMap<u64, usize>|
         -> Vec<serde_json::Value> {
            signs
                .iter()
                .map(|(k, &v)| json!({ "tileid": k, "exitsign": v as f32 / count[k] as f32 }))
                .collect()
        };
        let pct_ctry = |signs: &BTreeMap<String, usize>,
                        count: &BTreeMap<String, usize>|
         -> Vec<serde_json::Value> {
            signs
                .iter()
                .map(|(k, &v)| json!({ "isocode": k, "exitsign": v as f32 / count[k] as f32 }))
                .collect()
        };
        json!({
            "tiledata": tiledata,
            "rclasstiledata": rclasstiledata,
            "truckrclasstiledata": truckrclasstiledata,
            "countrydata": countrydata,
            "rclassctrydata": rclassctrydata,
            "truckrclassctrydata": truckrclassctrydata,
            "tile_exitinfo": pct_tile(&self.tile_exit_signs, &self.tile_exit_count),
            "tile_forkinfo": pct_tile(&self.tile_fork_signs, &self.tile_fork_count),
            "ctry_exitinfo": pct_ctry(&self.ctry_exit_signs, &self.ctry_exit_count),
            "ctry_forkinfo": pct_ctry(&self.ctry_fork_signs, &self.ctry_fork_count),
        })
    }
}

/// `BuildStatistics`: gathers statistics over every tile (all levels plus transit) and writes
/// `statistics.json` and `maproulette_tasks.geojson` into `out_dir`.
pub fn build_statistics(config: &config::Config, out_dir: &Path) -> Result<Statistics> {
    let reader = GraphReader::new(&config.get_child("mjolnir")?)
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let mut queue = Vec::new();
    let levels = TileHierarchy::levels();
    let max = levels.last().expect("levels").level;
    for tier in levels {
        let count = tier.tiles.tile_count();
        let mut push_level = |level: u32| {
            for id in 0..count {
                let tid = GraphId::new(id, level, 0);
                if reader.does_tile_exist(tid) {
                    queue.push(tid);
                }
            }
        };
        push_level(u32::from(tier.level));
        if tier.level == max {
            push_level(u32::from(tier.level) + 1);
        }
    }
    tracing::info!(
        "Gathering information about the tiles in {}",
        config.get_or::<String>("mjolnir.tile_dir", String::new())
    );
    let mut stats = Statistics::default();
    for tid in queue {
        let Some(tile) = reader.get_graph_tile(tid) else {
            continue;
        };
        stats.add_tile(&tile)?;
        if reader.over_committed() {
            reader.trim();
        }
    }
    tracing::info!("Finished");
    let sp = out_dir.join("statistics.json");
    let text = serde_json::to_string_pretty(&stats.to_json())
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    std::fs::write(&sp, text).map_err(|e| MjolnirError::io(sp.display().to_string(), e))?;
    tracing::info!("Statistics database saved to {}", sp.display());
    let rp = out_dir.join("maproulette_tasks.geojson");
    let tasks = stats.roulette_data.generate_tasks_json();
    std::fs::write(&rp, tasks + "\n").map_err(|e| MjolnirError::io(rp.display().to_string(), e))?;
    tracing::info!(
        "MapRoulette tasks saved to maproulette_tasks.geojson\n{} tasks generated",
        stats.roulette_data.way_ids.len() + stats.roulette_data.unroutable_nodes.len()
    );
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn std_hash_double_zero_is_zero() {
        assert_eq!(std_hash_f64(0.0), 0);
        assert_eq!(std_hash_f64(-0.0), 0);
        assert_ne!(std_hash_f64(1.0), std_hash_f64(2.0));
    }
}
