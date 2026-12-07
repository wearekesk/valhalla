//! Port of `lua/admin.lua`, the tag transform used when building the admin database. Data tables
//! come from [`AdminTables`] (`data/admin_tags.toml`).

// Kept shaped like the Lua.
#![allow(clippy::collapsible_if)]

use std::path::Path;
use std::sync::Arc;

use super::graph::{reject_lua_key, run_proc};
use super::lua::{Kv, LuaError, LuaValue, sub, tonumber};
use super::tables::{AdminTables, lookup_str};
use super::{RelationMember, RelationMembersResult, TagTransform, Tags};
use crate::error::Result;

/// Config key that named a Lua script for admins in the C++ build.
pub const ADMIN_LUA_CONFIG_KEY: &str = "mjolnir.admin_lua_name";
/// Config key naming a TOML file that replaces the embedded `data/admin_tags.toml`.
pub const ADMIN_TABLES_CONFIG_KEY: &str = "mjolnir.admin_transform_tables";

fn delete_tags(kv: &mut Kv) {
    for k in ["FIXME", "note", "source"] {
        kv.set::<LuaValue>(k, None);
    }
}

/// `filter_tags_generic(kv)`: drops `FIXME`/`note`/`source`, keeps everything.
pub fn filter_tags_generic(kv: &mut Kv) -> i32 {
    delete_tags(kv);
    0
}

/// `nodes_proc(kv, nokeys)`: keeps every node unchanged.
pub fn nodes_proc(
    _t: &AdminTables,
    _kv: &mut Kv,
    _nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    Ok(0)
}

/// `ways_proc(kv, nokeys)`.
pub fn ways_proc(
    _t: &AdminTables,
    kv: &mut Kv,
    nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    //if there were no tags passed in, ie keyvalues is empty
    if nokeys == 0 {
        return Ok(1);
    }

    //does it at least have some interesting tags
    Ok(filter_tags_generic(kv))
}

/// `rels_proc(kv, nokeys)`: keeps admin boundaries (saved as level 2 = country or 4 =
/// state/province) and linguistic boundaries.
pub fn rels_proc(
    t: &AdminTables,
    kv: &mut Kv,
    _nokeys: usize,
) -> std::result::Result<i32, LuaError> {
    let administrative = kv.is("boundary", "administrative") || kv.is("boundary", "territorial");
    if kv.is("type", "boundary") && kv.has("default_language") {
        let level_above_4 = if administrative && kv.has("admin_level") {
            // tonumber(kv["admin_level"]) > 4: comparing nil raises an error
            let level = kv
                .s("admin_level")
                .and_then(tonumber)
                .ok_or_else(|| LuaError("attempt to compare nil with number".to_owned()))?;
            level > 4.0
        } else {
            false
        };
        if level_above_4
            || kv.is("boundary", "political")
            || kv.is("political_division", "linguistic_community")
        {
            kv.set::<LuaValue>("iso_code", None);
            if !kv.has("admin_level") {
                kv.set_str("admin_level", "15"); //assign a high admin level for linguistic_community
            }
            kv.set_str("drive_on_right", "false");
            kv.set_str("allow_intersection_names", "false");

            delete_tags(kv);

            return Ok(0);
        }
    }

    if kv.is("type", "boundary")
        && administrative
        && (kv.is("admin_level", "2")
            || kv.is("admin_level", "3")
            || kv.is("admin_level", "4")
            || kv.is("admin_level", "6"))
    {
        if kv.is("admin_level", "3") {
            let name_not = |v: &str| !kv.is("name", v);
            if name_not("Guyane")
                && name_not("Guadeloupe")
                && name_not("La Réunion")
                && name_not("Martinique")
                && name_not("Mayotte")
                && name_not("Saint-Pierre-et-Miquelon")
                && name_not("Saint-Barthélemy")
                && name_not("Saint-Martin (France)")
                && name_not("Polynésie Française")
                && name_not("Wallis-et-Futuna")
                && name_not("Nouvelle-Calédonie")
                && name_not("Île de Clipperton")
                && name_not("Terres australes et antarctiques françaises")
                && !kv.is("name:en", "Metropolitan France")
                && !kv.is("name:en", "Hong Kong")
                && name_not("Metro Manila")
            {
                return Ok(1);
            } else if !kv.has("default_language")
                && !kv.is("name:en", "Hong Kong")
                && !kv.is("name", "Metro Manila")
            {
                kv.set_str("default_language", "fr");
            }
        }

        if kv.is("admin_level", "6") && !kv.is("name", "District of Columbia") {
            return Ok(1);
        }

        if kv.is("admin_level", "2") {
            if kv.is("name", "France") {
                return Ok(1);
            } else if kv.is("name:en", "Abkhazia") || kv.is("name:en", "South Ossetia") {
                kv.set_str("admin_level", "4");
            }
        }

        if kv.is("name", "Metro Manila") {
            kv.set_str("admin_level", "4");
        }

        if kv.is("admin_level", "3") {
            kv.set_str("admin_level", "2");
            if kv.is("name:en", "Metropolitan France") {
                kv.set_str("name", "France");
                kv.set_str("iso_code", "FR");
            }
        }

        if kv.is("admin_level", "6") {
            kv.set_str("admin_level", "4");
        }

        if kv.is("admin_level", "2") {
            if kv.has("ISO3166-1:alpha2") {
                kv.copy("iso_code", "ISO3166-1:alpha2");
            } else if kv.has("ISO3166-1") {
                kv.copy("iso_code", "ISO3166-1");
            }
            if kv.is("name", "British Sovereign Base Areas") && !kv.has("iso_code") {
                kv.set_str("iso_code", "GB");
            }
        } else if kv.is("admin_level", "4") {
            if let Some(iso) = kv.s("ISO3166-2").map(str::to_owned) {
                // string.find(s, '-', 1, true): 1-based position of the first '-'
                let i = iso.find('-').map(|p| p + 1);
                let len = iso.len();
                if i == Some(3) {
                    if len == 6 || len == 5 {
                        kv.set_str("iso_code", &sub(&iso, 4, -1));
                    }
                } else if i.is_none() {
                    if len == 2 || len == 3 {
                        kv.set_str("iso_code", &iso);
                    } else if len == 4 || len == 5 {
                        kv.set_str("iso_code", &sub(&iso, 3, -1));
                    }
                }
            }
        }

        let v = lookup_str(&t.drive_on_right, kv.s("name"))
            .or_else(|| lookup_str(&t.drive_on_right, kv.s("name:en")))
            .unwrap_or_else(|| "true".to_owned());
        kv.set_str("drive_on_right", &v);
        let v = lookup_str(&t.allow_intersection_names, kv.s("name"))
            .or_else(|| lookup_str(&t.allow_intersection_names, kv.s("name:en")))
            .unwrap_or_else(|| "false".to_owned());
        kv.set_str("allow_intersection_names", &v);

        delete_tags(kv);

        return Ok(0);
    }

    Ok(1)
}

/// `rel_members_proc(keyvalues, keyvaluemembers, roles, membercount)`.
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

/// The `admin.lua` tag transform.
#[derive(Debug, Clone)]
pub struct AdminTransform {
    tables: Arc<AdminTables>,
}

impl Default for AdminTransform {
    fn default() -> Self {
        Self::new()
    }
}

impl AdminTransform {
    /// With the embedded `data/admin_tags.toml`.
    pub fn new() -> Self {
        AdminTransform {
            tables: AdminTables::embedded(),
        }
    }

    pub fn with_tables(tables: AdminTables) -> Self {
        AdminTransform {
            tables: Arc::new(tables),
        }
    }

    pub fn from_toml_path(path: impl AsRef<Path>) -> Result<Self> {
        Ok(Self::with_tables(AdminTables::from_toml_path(path)?))
    }

    /// From the build config: `mjolnir.admin_transform_tables` overrides the embedded tables, and
    /// `mjolnir.admin_lua_name` is rejected since there is no Lua runtime.
    pub fn from_config(config: &config::Config) -> Result<Self> {
        reject_lua_key(config, ADMIN_LUA_CONFIG_KEY, ADMIN_TABLES_CONFIG_KEY)?;
        match config.get_optional::<String>(ADMIN_TABLES_CONFIG_KEY) {
            Some(path) if !path.is_empty() => Self::from_toml_path(path),
            _ => Ok(Self::new()),
        }
    }

    pub fn tables(&self) -> &AdminTables {
        &self.tables
    }
}

impl TagTransform for AdminTransform {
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
