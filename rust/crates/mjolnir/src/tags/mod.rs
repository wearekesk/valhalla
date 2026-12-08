//! Lua-free tag transform: a native port of `lua/graph.lua` and `lua/admin.lua`.
//!
//! The C++ build runs `nodes_proc` / `ways_proc` / `rels_proc` from a Lua script through
//! `LuaTagTransform::Transform`, which returns the script's output table as a string map, or an
//! empty map when the script set `filter = 1` (or raised an error). [`TagTransform`] is that
//! contract; the parser only ever sees the returned map.
//!
//! The data tables live in `data/tags.toml` / `data/admin_tags.toml` ([`tables`]); the logic in
//! [`graph`] / [`admin`] mirrors the Lua functions one-to-one. [`DefaultTransform`] is graph.lua,
//! [`AdminTransform`] is admin.lua.

pub mod admin;
pub mod graph;
pub mod lua;
pub mod tables;

pub use admin::AdminTransform;
pub use graph::DefaultTransform;
pub use tables::{AdminTables, GraphTables};

/// A tag map: the input OSM tags of one object, or the transformed output.
///
/// Duplicate input keys keep the last value at the first key's position, as `lua_rawset` does.
/// Iteration is in insertion order (`ankerl::unordered_dense::map` in C++ is too); see
/// [`lua::Kv`] for the order of a transformed map. An empty output map means the object is
/// filtered out (C++ clears the result when Lua returns `filter = 1`).
pub type Tags = indexmap::IndexMap<String, String>;

/// One member of an OSM relation, as `rel_members_proc` sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationMember {
    /// `'n'`, `'w'` or `'r'` as in osm2pgsql.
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
    /// `rel_members_proc` (osm2pgsql's member hook; Valhalla's own parsers never call it).
    fn relation_members(&self, tags: &Tags, members: &[RelationMember]) -> RelationMembersResult;
}

/// The six return values of `rel_members_proc`:
/// `filter, keyvalues, membersuperseeded, boundary, polygon, roads`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationMembersResult {
    pub filter: i32,
    pub tags: Tags,
    /// One flag per member (all 0 in graph.lua and admin.lua).
    pub member_superseded: Vec<i32>,
    pub boundary: i32,
    pub polygon: i32,
    pub roads: i32,
}
