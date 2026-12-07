//! Port of `src/mjolnir/pbfadminparser.cc` and `valhalla/mjolnir/osmadmindata.h`: reads the
//! admin boundary relations, their member ways and those ways' nodes from OSM PBF extracts.

use std::collections::{HashMap, HashSet};

use config::Config;
use geo_types::Coord;
use tracing::info;

use crate::error::{MjolnirError, Result};
use crate::pbfgraphparser::reader::{self, Entity, MemberType, Owned};
use crate::tags::admin::AdminTransform;
use crate::uniquenames::UniqueNames;

/// `OSMAdmin`: one admin boundary relation.
#[derive(Debug, Clone, Default)]
pub struct OSMAdmin {
    /// The relation id.
    pub id: u64,
    /// Member way ids.
    pub ways: Vec<u64>,
    /// Parallel list of way roles (outer == true, inner == false).
    pub roles: Vec<bool>,
    pub name_index: u32,
    pub name_en_index: u32,
    pub iso_code_index: u32,
    /// 2 = country, 4 = state.
    pub admin_level: u8,
    pub drive_on_right: bool,
    pub allow_intersection_names: bool,
    pub default_language_index: u32,
}

/// `OSMAdminData`.
#[derive(Debug, Default)]
pub struct OSMAdminData {
    pub osm_node_count: usize,
    pub osm_way_count: usize,
    pub node_count: usize,
    /// Unique names used by admin areas.
    pub name_offset_map: UniqueNames,
    /// Member way id -> node ids.
    pub way_map: HashMap<u64, Vec<u64>>,
    /// Node id -> (lon, lat).
    pub shape_map: HashMap<u64, Coord<f64>>,
    pub admins: Vec<OSMAdmin>,
}

/// `PBFAdminParser::Parse`: relations, then member ways, then their nodes, file by file.
/// `pt` is the `mjolnir` config section.
pub fn parse(pt: &Config, input_files: &[String]) -> Result<OSMAdminData> {
    let transform = AdminTransform::from_config(pt)?;
    let mut data = OSMAdminData::default();
    let mut members: HashSet<u64> = HashSet::new();
    let mut shape: HashSet<u64> = HashSet::new();

    info!("Parsing files: {}", input_files.join(", "));

    info!("Parsing relations...");
    for file in input_files {
        reader::for_each_batch(
            file,
            Entity::Relation,
            Some(&transform),
            |o| match o {
                Owned::Relation(r) => Some(r),
                _ => None,
            },
            |relation| {
                let Some(tags) = relation.transformed.as_ref().filter(|t| !t.is_empty()) else {
                    return Ok(());
                };
                let mut admin = OSMAdmin {
                    id: relation.id,
                    ..OSMAdmin::default()
                };
                for (k, v) in tags {
                    match k.as_str() {
                        "name" if !v.is_empty() => {
                            admin.name_index = data.name_offset_map.index(v);
                        }
                        "name:en" if !v.is_empty() => {
                            admin.name_en_index = data.name_offset_map.index(v);
                        }
                        "admin_level" => {
                            let level: i32 = midgard::util::to_int(v)
                                .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
                            admin.admin_level = level as u8;
                        }
                        "drive_on_right" => admin.drive_on_right = v == "true",
                        "allow_intersection_names" => admin.allow_intersection_names = v == "true",
                        "iso_code" if !v.is_empty() => {
                            admin.iso_code_index = data.name_offset_map.index(v);
                        }
                        "default_language" if !v.is_empty() => {
                            admin.default_language_index = data.name_offset_map.index(v);
                        }
                        _ => {}
                    }
                }
                for m in &relation.members {
                    if m.member_type == MemberType::Way {
                        members.insert(m.id);
                        admin.ways.push(m.id);
                        // assume outer
                        admin.roles.push(m.role != "inner");
                        data.osm_way_count += 1;
                    }
                }
                if admin.name_index == admin.name_en_index {
                    admin.name_en_index = 0;
                }
                data.admins.push(admin);
                Ok(())
            },
        )?;
    }
    info!(
        "Finished with {} admin polygons comprised of {} ways",
        data.admins.len(),
        data.osm_way_count
    );

    info!("Parsing ways...");
    for file in input_files {
        reader::for_each_batch(
            file,
            Entity::Way,
            None,
            |o| match o {
                Owned::Way(w) if members.contains(&w.id) => Some((w.id, w.nodes)),
                _ => None,
            },
            |(id, nodes)| {
                for &n in &nodes {
                    data.node_count += 1;
                    shape.insert(n);
                }
                // emplace: the first copy of a way wins
                data.way_map.entry(id).or_insert(nodes);
                Ok(())
            },
        )?;
    }
    info!(
        "Finished with {} ways comprised of {} nodes",
        data.way_map.len(),
        data.node_count
    );

    info!("Parsing nodes...");
    for file in input_files {
        reader::for_each_batch(
            file,
            Entity::Node,
            None,
            |o| match o {
                Owned::Node(n) if shape.contains(&n.id) => Some((n.id, n.lon(), n.lat())),
                _ => None,
            },
            |(id, x, y)| {
                data.osm_node_count += 1;
                data.shape_map.entry(id).or_insert(Coord { x, y });
                if data.shape_map.len() % 500_000 == 0 {
                    info!("Processed {} nodes on ways", data.shape_map.len());
                }
                Ok(())
            },
        )?;
    }
    info!("Finished with {} nodes", data.osm_node_count);
    Ok(data)
}
