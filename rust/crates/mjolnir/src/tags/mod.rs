//! Lua-free tag transform: a native port of `lua/graph.lua` and `lua/admin.lua`.
//!
//! The C++ build runs `nodes_proc` / `ways_proc` / `rels_proc` from a Lua script through
//! `LuaTagTransform::Transform`, which returns the script's output table as a string map, or an
//! empty map when the script set `filter = 1`. [`TagTransform`] is that contract; the parser only
//! ever sees the returned map.

pub mod admin;
pub mod graph;

use std::collections::BTreeMap;

/// A tag map: the input OSM tags of one object, or the transformed output.
///
/// Duplicate input keys keep the last value, as `lua_rawset` does. An empty output map means the
/// object is filtered out (C++ clears the result when Lua returns `filter = 1`).
pub type Tags = BTreeMap<String, String>;

/// One member of an OSM relation, as `rel_members_proc` sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationMember {
    /// `"n"`, `"w"` or `"r"` as in osm2pgsql.
    pub member_type: char,
    pub id: u64,
    pub role: String,
}

/// The tag transform used by the PBF parsers (the Rust replacement of `LuaTagTransform`).
pub trait TagTransform: Send + Sync {
    /// `nodes_proc`: empty result = filtered.
    fn node(&self, tags: &Tags) -> Tags;
    /// `ways_proc`: empty result = filtered.
    fn way(&self, tags: &Tags) -> Tags;
    /// `rels_proc`: empty result = filtered.
    fn relation(&self, tags: &Tags) -> Tags;
    /// `rel_members_proc`: returns `(filter, tags, member_superseded, boundary, polygon, roads)`
    /// in osm2pgsql's shape. Not used by Valhalla's own parsers.
    fn relation_members(&self, tags: &Tags, members: &[RelationMember]) -> RelationMembersResult;
}

/// The return values of `rel_members_proc`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationMembersResult {
    pub filter: bool,
    pub tags: Tags,
    pub member_superseded: Vec<i32>,
    pub boundary: bool,
    pub polygon: bool,
    pub roads: bool,
}
