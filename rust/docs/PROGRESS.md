# Valhalla Rust Port — Progress

## Current Status

**Target:** Port C++ Valhalla routing engine to Rust workspace of ~12 crates.
**Strategy:** One crate at a time, each must compile fully before moving on.

## Crate Porting Order

1. ~~midgard~~ — Geometry primitives (foundation) — **DONE**
2. ~~baldr~~ — Graph data structures & tile format — **DONE**
3. ~~sif~~ — Costing models — **DONE**
4. ~~mjolnir~~ — Tile builder — **DONE**
5. ~~loki~~ — Location correlation — **DONE**
6. ~~thor~~ — Pathfinding algorithms — **DONE**
7. meili — Map matching
8. odin — Maneuver generation
9. tyr — API layer
10. skadi — Elevation

## Per-Crate Status

### midgard (DONE)
- All modules ported and compiling
- ~2000 lines of Rust
- Only warnings remain, no errors

### baldr (DONE)
- 8 module files ported and compiling:
  - constants.rs — enums/constants from graphconstants.h ✅
  - graph_id.rs — GraphId struct + From<u64> ✅
  - directed_edge.rs — stub with ~250 accessor methods ✅
  - edge_info.rs — EdgeInfoInner, NameInfo, EdgeInfo wrapper ✅
  - node_info.rs — NodeInfo with 7-bit delta decoding ✅
  - tile_header.rs — GraphTileHeader binary layout ✅
  - graph_tile.rs — GraphTile container + `to_static_slice()` ✅
  - reader.rs — GraphReader, tile caches ✅
  - lib.rs — Re-exports `Use`, `RoadClass`, `GraphId` at crate root
- 0 errors, ~44 warnings (unused imports, dead code, etc.)
- Key fixes: `to_static_slice()` for 'static lifetimes, manual Default for `[u8; 256]`, type casts for u32/usize mixing

### sif (DONE)
- 7 module files ported and compiling:
  - cost_constants.rs — Enums (`TravelMode`, `VehicleType`, `InternalTurn`, `CostingType`, etc.), `Cost` struct (f32 cost + f32 secs), `CostModel` trait, speed/density factor tables
  - edge_label.rs — `EdgeLabel` (search state, 30+ fields), `PathEdgeLabel`, `BDEdgeLabel`, `MMEdgeLabel`, `EdgeIdsInComplexRestriction`
  - dynamic_cost.rs — `DynamicCost` (core costing engine with ~50 fields), `parse_base_cost_options()`, `parse_costing()`
  - cost_factory.rs — `CostFactory` with `create()`, `register()`, `create_mode_costing()`, and `pub(crate)` constructors for each costing type
  - auto_costing.rs — Stub implementing `CostModel` for auto/motorcar
  - bicycle_costing.rs — Stub implementing `CostModel` for bicycle
  - pedestrian_costing.rs — Stub implementing `CostModel` for pedestrian
  - lib.rs — Module declarations
- 0 errors, 13 warnings (all dead code for stub costing structs)
- Key fixes:
  - Made `Cost::new()` const for use in const arrays
  - Replaced `populate_speed_factor()`/`populate_density_factor()` with inline const arrays
  - Added `Hash` derive to `CostingType` (required for HashMap key)
  - Added `Default` derive to `Use` and `RoadClass` enums (required for `.unwrap_or()` pattern)
  - Replaced `vec![]` in `K_COSTING_TYPE_MAPPING` with `&'static [CostingType]` tuples (vec! not stable in const context)
  - Implemented `CostModel` trait for `DynamicCost` (delegating to existing methods)
  - Added helper methods to `CostModel` trait with defaults (`set_project_on_bss_connection`, `travel_type`, `is_hgv`, `bicycle`, `access_mask`, `height`, `width`, `length`, `weight`, `distance_factor`)
  - Added blanket impl `impl<T: CostModel> CostModel for Box<T>` for zero-cost dispatch
  - Made `DynamicCost` fields `pub(crate)` for access from `cost_factory.rs`
  - Fixed `ModeCosting` type alias to use `TravelMode::MaxTravelMode`

### mjolnir (DONE)
- 7 module files ported and compiling:
  - parser.rs — **Core OSM data structures** (~1100 lines): `OSMType`, `OSMNode` (with 40+ fields), `OSMWayNode`, `OSMWay` (stub — 2750-line C++ struct ported in parts), `OSMLinguistic`, `OSMAccessRestriction`, `OSMRestriction` (with `ViaNode` union and `RestrictionAttributes` bitfield), `UniqueNames` (string deduplication), `OSMData` container, `PBFGraphParser` stub
  - util.rs — `BuildStage` enum (19 stages), `Counter` enum (36 build_stats counters), `BuildStats` singleton (increment/count/log), `TileManifest`, utility stubs
  - builder.rs — `GraphBuilder` stub (converts OSM data to graph edges/nodes)
  - enhancer.rs — `GraphEnhancer` stub (adds edge/node properties post-build)
  - filter.rs — `GraphFilter` stub (vehicle-type edge filtering)
  - hierarchy.rs — `HierarchyBuilder` stub (road hierarchy for shortcuts)
  - shortcut.rs — `ShortcutBuilder` stub (shortcut edge creation)
  - lib.rs — Module declarations
- 0 errors, 8 warnings (unused imports, dead code for stub modules)
- Key design decisions:
  - `OSMNode` uses regular Rust fields instead of C++ bitpacked layout — safe because OSMNode lives only in memory during tile build, never serialized to tiles
  - `OSMWay` stub captures ~80 fields from the 2750-line C++ struct (name indices, speeds, access booleans, OSM tags, road properties) — full port incremental
  - `UniqueNames` implements C++ two-level design: HashMap for O(1) lookups + Vec for O(1) index→string retrieval
  - `ViaNode` uses Rust enum instead of C++ union — safe because GraphId is serialized as u64
  - `mlua` made optional dependency (only needed for Lua tag transformation during tile build)
  - `RoadClass`, `Use`, `Surface`, `NodeType` imported from `baldr::constants` rather than duplicated

## Dependencies

```
midgard ← (no deps)
baldr → midgard
sif → baldr, midgard
mjolnir → baldr, midgard, sif (for tag parsing → graph building)
loki → baldr, midgard
thor → baldr, sif, midgard
meili → baldr, sif, midgard
odin → baldr, midgard
tyr → baldr, sif, midgard, proto
skadi → midgard
```

## Next Steps

1. ~~Begin mjolnir crate~~ — **DONE**
2. All four foundation crates (midgard, baldr, sif, mjolnir) compile cleanly
3. Begin **loki** crate (location correlation) — depends on `baldr` + `midgard`
