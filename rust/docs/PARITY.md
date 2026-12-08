# C++ → Rust parity matrix

Status: `missing` / `stub` / `partial` / `ported` / `verified` (verified = C++ tests for the file ported and green).
Initial status is `missing`; Gemini-era Rust files are re-triaged by each crate agent. Regenerate with `cargo xtask parity-report` once it exists.

## midgard (31 files, 9205 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/midgard/aabb2.cc` | 212 | `crates/midgard/src/aabb2.rs` | verified | `crates/midgard/tests/aabb2.rs` 15/15 |  |
| `src/midgard/ellipse.cc` | 164 | `crates/midgard/src/ellipse.rs` | verified | `crates/midgard/tests/ellipse.rs` 4/4 | Intersect returns the 0-2 points as a Vec |
| `src/midgard/linesegment2.cc` | 220 | `crates/midgard/src/linesegment2.rs` | verified | `crates/midgard/tests/linesegment2.rs` 5/5 | Intersect/ClipToPolygon return Option |
| `src/midgard/logging.cc` | 384 | `crates/midgard/src/logging.rs` | verified | `crates/midgard/tests/logging.rs` 1/1 | std_out/std_err/file (rolling)/null loggers plus a `tracing` type; level gate is runtime (`logging_level_*` features set the default) |
| `src/midgard/obb2.cc` | 86 | `crates/midgard/src/obb2.rs` | verified | `crates/midgard/tests/obb2.rs` 1/1 |  |
| `src/midgard/point2.cc` | 166 | `crates/midgard/src/point2.rs` | verified | `crates/midgard/tests/point2.rs` 9/9 |  |
| `src/midgard/point_tile_index.cc` | 142 | `crates/midgard/src/point_tile_index.rs` | verified | `crates/midgard/tests/pointtileindex.rs` 2/2 |  |
| `src/midgard/pointll.cc` | 457 | `crates/midgard/src/pointll.rs` | verified | pointll.rs 9/9; geometry.rs 1/1 (ignored, unregistered upstream); unit: ac46326 close points | PointAlongSegment close-points fix (ac46326) included |
| `src/midgard/polyline2.cc` | 400 | `crates/midgard/src/polyline2.rs` | verified | `crates/midgard/tests/polyline2.rs` 8/8 | Douglas-Peucker uses a keep mask and an explicit stack (same result as the recursive in-place erase) |
| `src/midgard/tiles.cc` | 515 | `crates/midgard/src/tiles.rs` | verified | `crates/midgard/tests/tiles.rs` 13/13 | ClosestFirst is a generator struct whose next() returns Err("Subdivisions were exhausted") |
| `src/midgard/util.cc` | 1066 | `crates/midgard/src/util.rs`, `crates/midgard/src/random.rs` | verified | `crates/midgard/tests/util_midgard.rs` 28/28 | mt19937 + libstdc++ uniform_real_distribution ported for simulate_gps; to_boundary walks inner rings in sorted tile order (C++ unordered_set order is unspecified); minimum_bounding_circle shuffles with a randomly seeded mt19937 like C++ random_device; TestRangedDefaultT uses a local copy of sif::ranged_default_t |
| `valhalla/midgard/aabb2.h` | 354 | `crates/midgard/src/aabb2.rs` | verified | `crates/midgard/tests/aabb2.rs` 15/15 |  |
| `valhalla/midgard/boost_geom_types.h` | 54 | `crates/midgard/src/bg.rs` | ported |  | Type aliases only; boolean ops are for `geo` in consumers |
| `valhalla/midgard/constants.h` | 63 | `crates/midgard/src/constants.rs` | verified | used by every midgard test |  |
| `valhalla/midgard/distanceapproximator.h` | 139 | `crates/midgard/src/distanceapproximator.rs` | verified | `crates/midgard/tests/distanceapproximator.rs` 3/3 | Generic over f32/f64 with the C++ float/double promotions |
| `valhalla/midgard/elevation_encoding.h` | 135 | `crates/midgard/src/elevation_encoding.rs` | verified | unit: abbd278 rounding | Rounding fix (abbd278) included; no upstream test file |
| `valhalla/midgard/ellipse.h` | 88 | `crates/midgard/src/ellipse.rs` | verified | `crates/midgard/tests/ellipse.rs` 4/4 |  |
| `valhalla/midgard/encoded.h` | 357 | `crates/midgard/src/encoded.rs` | verified | `crates/midgard/tests/encode.rs` 8/8 | Decoders return Result (C++ throws "Bad encoded polyline"); 7-bit encoders return Vec<u8> |
| `valhalla/midgard/gridded_data.h` | 462 | `crates/midgard/src/gridded_data.rs` | verified | `crates/midgard/tests/gridded_data.rs` 1/1 | CONREC contouring with the C++ segment joining/emplace semantics |
| `valhalla/midgard/linesegment2.h` | 122 | `crates/midgard/src/linesegment2.rs` | verified | `crates/midgard/tests/linesegment2.rs` 5/5 |  |
| `valhalla/midgard/logging.h` | 222 | `crates/midgard/src/logging.rs` | verified | `crates/midgard/tests/logging.rs` 1/1 | LOG_* -> log_error!/log_warn!/log_info!/log_debug!/log_trace! (+ logln_*) |
| `valhalla/midgard/obb2.h` | 63 | `crates/midgard/src/obb2.rs` | verified | `crates/midgard/tests/obb2.rs` 1/1 |  |
| `valhalla/midgard/point2.h` | 215 | `crates/midgard/src/point2.rs`, `crates/midgard/src/coord.rs` | verified | `crates/midgard/tests/point2.rs` 9/9 | `Coord` trait stands in for the coord_t template parameter |
| `valhalla/midgard/point_tile_index.h` | 72 | `crates/midgard/src/point_tile_index.rs` | verified | `crates/midgard/tests/pointtileindex.rs` 2/2 |  |
| `valhalla/midgard/pointll.h` | 305 | `crates/midgard/src/pointll.rs` | verified | `crates/midgard/tests/pointll.rs` 9/9 |  |
| `valhalla/midgard/polyline2.h` | 183 | `crates/midgard/src/polyline2.rs` | verified | `crates/midgard/tests/polyline2.rs` 8/8 |  |
| `valhalla/midgard/sequence.h` | 789 | `crates/midgard/src/sequence.rs` | verified | `crates/midgard/tests/sequence.rs` 4/4; util_midgard.rs SequenceSort | mem_map + sequence (PSRS parallel sort) ported; the tar reader belongs to the tile-store crate |
| `valhalla/midgard/tiles.h` | 502 | `crates/midgard/src/tiles.rs` | verified | `crates/midgard/tests/tiles.rs` 13/13 |  |
| `valhalla/midgard/util.h` | 903 | `crates/midgard/src/util.rs` | verified | `crates/midgard/tests/util_midgard.rs` 28/28 | `get_bounding_circle` is declared but never defined upstream, so not ported; throwing helpers return Result<_, MidgardError> |
| `valhalla/midgard/util_core.h` | 35 | `crates/midgard/src/util_core.rs` | verified | `crates/midgard/tests/util_midgard.rs` AppxEqual, TestSimilarAndEqual |  |
| `valhalla/midgard/vector2.h` | 330 | `crates/midgard/src/vector2.rs` | verified | `crates/midgard/tests/vector2.rs` 30/30 |  |

## baldr (97 files, 26174 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/baldr/accessrestriction.cc` | 123 | `baldr/src/access_restriction.rs` | verified | access_restriction.rs | `json()` is `AccessRestriction::json` |
| `src/baldr/admin.cc` | 116 | `baldr/src/admin.rs` | ported |  |  |
| `src/baldr/attributes_controller.cc` | 300 | `baldr/src/attributes_controller.rs` | verified | attributes_controller.rs | keys generated into attribute_keys.rs |
| `src/baldr/boundingcircle.cc` | 168 | `baldr/src/bounding_circle.rs` | partial |  | read side only |
| `src/baldr/compression_utils.cc` | 125 | `baldr/src/compression_utils.rs` | verified | compression.rs |  |
| `src/baldr/connectivity_map.cc` | 261 | `crates/graph-reader/src/connectivity_map.rs` | verified | graph-reader/tests/graphreader.rs (ConnectivityMap.Basic) | libstdc++ `uniform_int_distribution` over `Mt19937` for the region colours; regions are visited in tile id order (C++ hash-map order is unspecified), so `to_geojson` feature order and colour ids may differ |
| `src/baldr/curler.cc` | 275 | `tile-store/src/http/client.rs` | ported | tile-store/tests/http_faults.rs, http_tiles.rs | reqwest + rustls/ring; TLS verification on; retries and total timeout added (feature `http`) |
| `src/baldr/datetime.cc` | 981 | `baldr/src/datetime.rs` | verified | datetime.rs 14/14 | tzdata 2026f via pinned jiff-tzdb 1.0.0; link table + index map generated from tzdata/datetime.cc |
| `src/baldr/directededge.cc` | 647 | `baldr/src/directed_edge.rs` | verified | directededge.rs, proptest_layout.rs | `json()` is `DirectedEdge::json` (exercised by gurka test_locate) |
| `src/baldr/edgeinfo.cc` | 653 | `baldr/src/edge_info.rs` | verified | edgeinfo.rs | `json()` is `EdgeInfo::json` (exercised by gurka test_locate) |
| `src/baldr/edgetracker.cc` | 36 | `baldr/src/edge_tracker.rs` | ported |  |  |
| `src/baldr/graphid.cc` | 145 | `baldr/src/graph_id.rs` | verified | graphid.rs, graphtile.rs (graphtile_id_from_string) |  |
| `src/baldr/graphreader.cc` | 1171 | `crates/graph-reader/src/reader.rs`, `tile-store/src/cache.rs` | verified | graph-reader/tests/graphreader.rs 33/34 (ConnectTimeout ignored: slow), reader_graph.rs 17, tar_index.rs | One `Send + Sync` reader per process over any `TileSource`; traffic attached from every source; `GetTileSet`/`DoesTileExist` backend-aware; Flat cache keeps the first tile put (single-flight); LRU accounts the size passed to `Put` on eviction (C++ subtracts `end_offset`, mismatching the 1024 B mmap put size); thrown errors are `try_get_graph_tile` errors, `get_graph_tile` keeps them for `take_last_error` |
| `src/baldr/graphtile.cc` | 1215 | `baldr/src/graph_tile.rs` | partial | graphtile.rs, real_tiles.rs | Initialize and DecompressTile ported; CacheTileURL/download in tile-store; GetSpeed in graph_tile.rs (graph-reader/tests/reader_graph.rs get_speed_*); AssociateOneStopIds is the lazily built `one_stops()`; admininfo, GetSigns, GetLaneConnectivity, GetNextDeparture, GetTransitDeparture, GetTransitStop/Route/Schedule, GetTransitOperatorId ported (thor tests) |
| `src/baldr/graphtileheader.cc` | 84 | `baldr/src/graph_tile_header.rs` | verified | graphtileheader.rs |  |
| `src/baldr/incident_singleton.h` | 385 | `crates/graph-reader/src/incidents.rs` | verified | graph-reader/tests/incident_loading.rs 8/8 (6 ported + GetIncidents + watcher shutdown) | Watcher owned by its reader (not a process static) and stopped when the last reader holding it drops; the service's per-actor readers share one (`GraphReader::sibling`), as C++ workers share the static; log mode maps `incident_log` with memmap2 |
| `src/baldr/laneconnectivity.cc` | 91 | `baldr/src/lane_connectivity.rs` | verified | laneconnectivity.rs |  |
| `src/baldr/merge.cc` | 284 | `crates/graph-reader/src/merge.rs`, `baldr/src/merge.rs` | ported | graph-reader/tests/reader_graph.rs (merge_collapses_chains) | no C++ unit test; edge ids instead of edge pointers |
| `src/baldr/nodeinfo.cc` | 281 | `baldr/src/node_info.rs` | verified | nodeinfo.rs, proptest_layout.rs | `json()` is `NodeInfo::json(&GraphTile, ..)` (exercised by gurka test_locate) |
| `src/baldr/predictedspeeds.cc` | 118 | `baldr/src/predicted_speeds.rs` | verified | predictedspeeds.rs | C++ may FMA-contract the DCT sum; Rust never does |
| `src/baldr/shortcut_recovery.h` | 241 | `crates/graph-reader/src/shortcut_recovery.rs` | ported | graph-reader/tests/recover_shortcut.rs 4 utrecht (ignored: fixture) + 3 synthetic | Cache belongs to the reader built with `shortcut_caching` and its siblings (`GraphReader::sibling`, the service's per-actor readers) (C++: process static) |
| `src/baldr/streetname.cc` | 66 | `baldr/src/street_name.rs` | verified | streetname.rs |  |
| `src/baldr/streetname_us.cc` | 61 | `baldr/src/street_name.rs` | verified | streetname_us.rs |  |
| `src/baldr/streetnames.cc` | 172 | `baldr/src/street_name.rs` | verified | streetnames.rs |  |
| `src/baldr/streetnames_factory.cc` | 33 | `baldr/src/street_name.rs` | verified | streetnames_factory.rs |  |
| `src/baldr/streetnames_us.cc` | 123 | `baldr/src/street_name.rs` | verified | streetnames_us.rs |  |
| `src/baldr/tilehierarchy.cc` | 141 | `baldr/src/tile_hierarchy.rs` | verified | tilehierarchy.rs, graphtile.rs |  |
| `src/baldr/timedomain.cc` | 160 | `baldr/src/time_domain.rs` | ported | via datetime.rs | `Display` = to_string() |
| `src/baldr/transitdeparture.cc` | 164 | `baldr/src/transit.rs` | verified | transitdeparture.rs |  |
| `src/baldr/transitroute.cc` | 62 | `baldr/src/transit.rs` | verified | transitroute.rs |  |
| `src/baldr/transitschedule.cc` | 37 | `baldr/src/transit.rs` | verified | transitschedule.rs |  |
| `src/baldr/transittransfer.cc` | 53 | `baldr/src/transit.rs` | ported |  |  |
| `src/baldr/turn.cc` | 55 | `baldr/src/turn.rs` | verified | turn.rs 2/2 |  |
| `src/baldr/tz_alt.cpp` | 4153 | `baldr/src/datetime.rs` | ported |  | replaced by jiff TZif evaluation; date::choose::latest / gap semantics reimplemented |
| `src/baldr/verbal_text_formatter.cc` | 95 | `baldr/src/verbal_text_formatter.rs` | verified |  |  |
| `src/baldr/verbal_text_formatter_factory.cc` | 25 | `baldr/src/verbal_text_formatter.rs` | ported |  |  |
| `src/baldr/verbal_text_formatter_us.cc` | 262 | `baldr/src/verbal_text_formatter.rs` | verified |  |  |
| `src/baldr/verbal_text_formatter_us_co.cc` | 26 | `baldr/src/verbal_text_formatter.rs` | verified |  |  |
| `src/baldr/verbal_text_formatter_us_tx.cc` | 31 | `baldr/src/verbal_text_formatter.rs` | verified |  |  |
| `valhalla/baldr/accessrestriction.h` | 96 | `baldr/src/access_restriction.rs` | verified | access_restriction.rs, proptest_layout.rs | `json()` ported |
| `valhalla/baldr/admin.h` | 74 | `baldr/src/admin.rs` | ported | real_tiles.rs |  |
| `valhalla/baldr/admininfo.h` | 90 | `baldr/src/admin_info.rs` | ported |  |  |
| `valhalla/baldr/attributes_controller.h` | 288 | `baldr/src/attributes_controller.rs` | verified | attributes_controller.rs 10/10 | Options fields passed directly |
| `valhalla/baldr/boundingcircle.h` | 91 | `baldr/src/bounding_circle.rs` | partial |  | layout, radii and get(); the builder constructor needs DistanceApproximator (Wave 1) |
| `valhalla/baldr/complexrestriction.h` | 246 | `baldr/src/complex_restriction.rs` | verified | complexrestriction.rs, graphtile.rs (view tests), proptest_layout.rs |  |
| `valhalla/baldr/compression_utils.h` | 31 | `baldr/src/compression_utils.rs` | verified | compression.rs 3/3 (+1) | miniz_oxide; z_stream callbacks -> closures; output not byte-identical to zlib |
| `valhalla/baldr/conditional_speed_limit.h` | 20 | `baldr/src/conditional_speed_limit.rs` | ported | proptest_layout.rs |  |
| `valhalla/baldr/connectivity_map.h` | 87 | `crates/graph-reader/src/connectivity_map.rs` | verified | see connectivity_map.cc |  |
| `valhalla/baldr/curl_tilegetter.h` | 83 | `tile-store/src/http/source.rs` | ported | tile-store/tests/http_tiles.rs, http_faults.rs | `HttpSource` (`{tilePath}` and remote-tar modes), feature `http`; the interrupt is per request (`tile_store::interrupt`), not per getter |
| `valhalla/baldr/curler.h` | 135 | `tile-store/src/http/client.rs` | ported | tile-store/tests/http_faults.rs | feature `http` |
| `valhalla/baldr/datetime.h` | 349 | `baldr/src/datetime.rs` | verified | datetime.rs | tz handles are `&TimeZone` (link-resolved); sys_info cache keyed by zone name |
| `valhalla/baldr/directededge.h` | 1319 | `baldr/src/directed_edge.rs` | verified | directededge.rs, proptest_layout.rs, real_tiles.rs | `json()` ported |
| `valhalla/baldr/double_bucket_queue.h` | 270 | `baldr/src/double_bucket_queue.rs` | verified | double_bucket_queue.rs 5/6 | EdgeLabel sizeof test belongs to sif (Wave 0); labels passed as slice |
| `valhalla/baldr/edgeinfo.h` | 383 | `baldr/src/edge_info.rs` | verified | edgeinfo.rs, real_tiles.rs | `json()` ported |
| `valhalla/baldr/edgetracker.h` | 84 | `baldr/src/edge_tracker.rs`, `graph-reader/src/reader.rs` | ported |  | `create(tiles, reader)` is `GraphReader::create_edge_tracker` |
| `valhalla/baldr/graphconstants.h` | 894 | `baldr/src/graphconstants.rs` | ported | graphconstants unit tests | enums are C-like newtypes that keep out-of-range values |
| `valhalla/baldr/graphid.h` | 286 | `baldr/src/graph_id.rs` | verified | graphid.rs, graphtile.rs | `json()` ported (graphid.rs GraphIdJson) |
| `valhalla/baldr/graphmemory.h` | 21 | | missing | | |
| `valhalla/baldr/graphreader.h` | 1056 | `crates/graph-reader/src/reader.rs`, `baldr/src/graph_reader.rs` | verified | see graphreader.cc | Whole public API; `graph_tile_ptr&` out-params are `&mut Option<GraphTilePtr>`, edges/nodes returned by value; `LimitedGraphReader` implemented |
| `valhalla/baldr/graphtile.h` | 1126 | `baldr/src/graph_tile.rs` | partial | graphtile.rs, real_tiles.rs | view, sections, FileSuffix, bins, edgeinfo, complex restrictions, access restrictions, IsClosed; GetSpeed/trafficspeed ported; signs and transit lookups are Wave 1 |
| `valhalla/baldr/graphtileheader.h` | 763 | `baldr/src/graph_tile_header.rs` | verified | graphtileheader.rs, proptest_layout.rs |  |
| `valhalla/baldr/graphtileptr.h` | 20 | | missing | | |
| `valhalla/baldr/json.h` | 238 | `json/src/value.rs, json/src/fmt.rs` | verified | json/tests/json.rs | `Jmap` writes keys in insertion order (see Known deviations) |
| `valhalla/baldr/landmark.h` | 155 | `baldr/src/landmark.rs` | ported |  |  |
| `valhalla/baldr/laneconnectivity.h` | 111 | `baldr/src/lane_connectivity.rs` | verified | laneconnectivity.rs |  |
| `valhalla/baldr/location.h` | 73 | | missing | | |
| `valhalla/baldr/merge.h` | 144 | `crates/graph-reader/src/merge.rs`, `baldr/src/merge.rs` | ported | see merge.cc |  |
| `valhalla/baldr/nodeinfo.h` | 552 | `baldr/src/node_info.rs` | verified | nodeinfo.rs, proptest_layout.rs, real_tiles.rs | `json()` ported |
| `valhalla/baldr/nodetransition.h` | 57 | `baldr/src/node_transition.rs` | verified | nodetransition.rs |  |
| `valhalla/baldr/openlr.h` | 453 | `baldr/src/openlr.rs` | verified | openlr.rs 7/10 + crates/tyr/tests/openlr.rs 3/3 (the TripLeg tests use tyr::route_references) |  |
| `valhalla/baldr/predictedspeeds.h` | 103 | `baldr/src/predicted_speeds.rs` | verified | predictedspeeds.rs 6/6 | includes midgard encode64/decode64 |
| `valhalla/baldr/rapidjson_fwd.h` | 22 | | missing | | |
| `valhalla/baldr/rapidjson_utils.h` | 391 | `json/src/writer.rs, config` | partial | json/tests/rapidjson_writer.rs | writer + ptree loading; JSON-pointer helpers and PrettyWriter serialize not ported |
| `valhalla/baldr/sign.h` | 121 | `baldr/src/sign.rs` | ported |  |  |
| `valhalla/baldr/signinfo.h` | 115 | `baldr/src/sign_info.rs` | ported |  | generic over Sign::Type (Wave 0); test/signinfo.cc is a mjolnir GraphBuilder test |
| `valhalla/baldr/streetname.h` | 70 | `baldr/src/street_name.rs` | verified | streetname.rs 9/9 |  |
| `valhalla/baldr/streetname_us.h` | 44 | `baldr/src/street_name.rs` | verified | streetname_us.rs 9/9 | subclass = NameLocale::Us |
| `valhalla/baldr/streetnames.h` | 49 | `baldr/src/street_name.rs` | verified | streetnames.rs 5/5 | proto ctor takes (value, is_route_number, pronunciation) triples |
| `valhalla/baldr/streetnames_factory.h` | 29 | `baldr/src/street_name.rs` | verified | streetnames_factory.rs 1/1 | RTTI check -> locale tag |
| `valhalla/baldr/streetnames_us.h` | 39 | `baldr/src/street_name.rs` | verified | streetnames_us.rs 5/5 |  |
| `valhalla/baldr/tilegetter.h` | 92 | `tile-store/src/lib.rs` | ported | | `TileSource` / `AsyncTileSource` |
| `valhalla/baldr/tilehierarchy.h` | 110 | `baldr/src/tile_hierarchy.rs` | verified | tilehierarchy.rs 3/3, graphtile.rs, real_tiles.rs | per-level tiling is `midgard::Tiles<PointLL>`; get_tiling returns Result instead of throwing |
| `valhalla/baldr/time_info.h` | 278 | `baldr/src/time_info.rs` | verified | time_tracking.rs 3/3 (graph-free part of gurka test_time_tracking) | d1a1876 local-time diff; cache passed to forward/reverse; Location/GraphReader overload is make_from_candidates |
| `valhalla/baldr/timedomain.h` | 343 | `baldr/src/time_domain.rs` | verified | via datetime.rs | Pod 8-byte layout via `bitfield!`; validating setters return Result instead of throwing; `TzConditionalEvaluator` evaluates by tz index |
| `valhalla/baldr/traffictile.h` | 228 | `baldr/src/traffic_tile.rs` | verified | traffictile.rs | speeds read with AtomicU64 relaxed loads |
| `valhalla/baldr/transitdeparture.h` | 226 | `baldr/src/transit.rs` | verified | transitdeparture.rs |  |
| `valhalla/baldr/transitroute.h` | 140 | `baldr/src/transit.rs` | verified | transitroute.rs |  |
| `valhalla/baldr/transitschedule.h` | 93 | `baldr/src/transit.rs` | verified | transitschedule.rs |  |
| `valhalla/baldr/transitstop.h` | 83 | `baldr/src/transit.rs` | verified | transitstop.rs |  |
| `valhalla/baldr/transittransfer.h` | 65 | `baldr/src/transit.rs` | ported |  |  |
| `valhalla/baldr/turn.h` | 51 | `baldr/src/turn.rs` | verified | turn.rs 2/2 | `TurnType::from_degree` = GetType, `as_str` = GetTypeString |
| `valhalla/baldr/turnlanes.h` | 212 | `baldr/src/turn_lanes.rs` | ported | proptest_layout.rs |  |
| `valhalla/baldr/verbal_text_formatter.h` | 69 | `baldr/src/verbal_text_formatter.rs` | verified | verbal_text_formatter.rs 2/2 | std::regex -> regex::bytes with (?-u); odin MarkupFormatter is a trait |
| `valhalla/baldr/verbal_text_formatter_factory.h` | 37 | `baldr/src/verbal_text_formatter.rs` | ported |  |  |
| `valhalla/baldr/verbal_text_formatter_us.h` | 72 | `baldr/src/verbal_text_formatter.rs` | verified | verbal_text_formatter_us.rs 9/9 |  |
| `valhalla/baldr/verbal_text_formatter_us_co.h` | 31 | `baldr/src/verbal_text_formatter.rs` | verified | verbal_text_formatter_us_co.rs 2/2 |  |
| `valhalla/baldr/verbal_text_formatter_us_tx.h` | 47 | `baldr/src/verbal_text_formatter.rs` | verified | verbal_text_formatter_us_tx.rs 3/3 |  |

## sif (25 files, 12024 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/sif/autocost.cc` | 1366 | `sif/src/autocost.rs` | verified | autocost::tests (INLINE_TEST), tests/parse_request.rs | auto, bus, taxi; bus/taxi simple-restriction check uses `ignore_restrictions` as in C++ |
| `src/sif/bicyclecost.cc` | 1116 | `sif/src/bicyclecost.rs` | verified | bicyclecost::tests (INLINE_TEST), tests/parse_request.rs | incl. kCycleStreet; out-of-range surface index (C++ UB) clamped |
| `src/sif/dynamiccost.cc` | 743 | `sif/src/dynamic_cost.rs`, `sif/src/parse.rs` | ported | tests/dynamic_cost.rs, tests/parse_request.rs | ParseBaseCostOptions/ParseCosting/BaseCostingOptionsConfig in parse.rs; rapidjson::get semantics in json.rs |
| `src/sif/motorcyclecost.cc` | 857 | `sif/src/motorcyclecost.rs` | verified | motorcyclecost::tests (INLINE_TEST x2), tests/parse_request.rs | incl. use_curvature |
| `src/sif/motorscootercost.cc` | 846 | `sif/src/motorscootercost.rs` | verified | motorscootercost::tests (INLINE_TEST), tests/parse_request.rs |  |
| `src/sif/nocost.cc` | 232 | `sif/src/nocost.rs` | ported | nocost::tests | no C++ tests |
| `src/sif/pedestriancost.cc` | 1245 | `sif/src/pedestriancost.rs` | verified | pedestriancost::tests (INLINE_TEST), tests/parse_request.rs | foot/wheelchair/blind, ladder, elevator levels; CreateBikeShareCost is declared but never defined in C++ |
| `src/sif/recost.cc` | 154 | `sif/src/recost.rs` | ported |  | takes a `LimitedGraphReader` (sif cannot depend on graph-reader/tile-store), `GraphReader` implements it; covered by gurka test_recost later |
| `src/sif/transitcost.cc` | 800 | `sif/src/transitcost.rs` | verified | transitcost::tests (INLINE_TEST), tests/parse_request.rs | onestop ids from baldr `GraphTile::one_stops`; time-based EdgeCost logs and returns kImpossibleCost where C++ throws |
| `src/sif/truckcost.cc` | 966 | `sif/src/truckcost.rs` | verified | truckcost::tests (INLINE_TEST), tests/parse_request.rs |  |
| `valhalla/sif/autocost.h` | 72 | `sif/src/autocost.rs` | ported |  |  |
| `valhalla/sif/bicyclecost.h` | 32 | `sif/src/bicyclecost.rs` | ported |  |  |
| `valhalla/sif/costconstants.h` | 189 | `sif/src/cost_constants.rs` | ported | tests/dynamic_cost.rs |  |
| `valhalla/sif/costfactory.h` | 141 | `sif/src/costing.rs` | verified | tests/factory.rs, tests/parse_request.rs (TestDisableHierarchy) | `Costing` enum dispatch + `CostFactory` (takes the ConditionalEvaluator; `Default` uses `TzConditionalEvaluator`) |
| `valhalla/sif/dynamiccost.h` | 1804 | `sif/src/dynamic_cost.rs`, `sif/src/parse.rs` | ported | tests/dynamic_cost.rs, tests/parse_request.rs | SpeedPenalty uses baldr `GraphTile::get_speed`; JSON_PBF_* macros as parse.rs helpers; edge_cost_transit returns Result |
| `valhalla/sif/edgelabel.h` | 1061 | `sif/src/edge_label.rs` | verified | tests/edge_label.rs | C++ bitfield packing and truncation kept |
| `valhalla/sif/hierarchylimits.h` | 79 | `sif/src/hierarchy_limits.rs` | ported | sif/tests/hierarchylimits.rs (from_request), worker/tests/hierarchylimits.rs (StandAlone Clamp 3/3) | the StandAlone Warnings case is a gurka test |
| `valhalla/sif/motorcyclecost.h` | 34 | `sif/src/motorcyclecost.rs` | ported |  |  |
| `valhalla/sif/motorscootercost.h` | 34 | `sif/src/motorscootercost.rs` | ported |  |  |
| `valhalla/sif/nocost.h` | 33 | `sif/src/nocost.rs` | ported |  |  |
| `valhalla/sif/osrm_car_duration.h` | 80 | `sif/src/osrm_car_duration.rs` | ported |  |  |
| `valhalla/sif/pedestriancost.h` | 34 | `sif/src/pedestriancost.rs` | ported |  |  |
| `valhalla/sif/recost.h` | 42 | `sif/src/recost.rs` | ported |  |  |
| `valhalla/sif/transitcost.h` | 32 | `sif/src/transitcost.rs` | ported |  |  |
| `valhalla/sif/truckcost.h` | 32 | `sif/src/truckcost.rs` | ported |  |  |

Test ports: `test/factory.cc` (1/1), `test/parse_request.cc` (67/78 here; the 11 worker cases are in `worker/tests/parse_request.rs`), `test/hierarchylimits.cc` (from_request 5/5; StandAlone Clamp 3/3 in `worker/tests/hierarchylimits.rs`; Warnings is gurka), all sif INLINE_TESTs (8/8).

## skadi (4 files, 892 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/skadi/sample.cc` | 652 | `crates/skadi/src/sample.rs`, `crates/skadi/src/source.rs` | verified | `test/sample.cc` 8/8 (`tests/sample.rs`), `test/skadi_service.cc` heights (`tests/skadi_service.rs`), 6 Rust-only unit tests | Tile loading behind `HgtSource` (`DirHgtSource` = scan + lazy raw load + `store`). Unpacks deduplicated via `OnceLock`, pool of 50 buffers recycled by `Arc` count. `elevation_url` HTTP fetch omitted (pure-Rust TLS needs `ring`/`aws-lc`, both C); Wave 2 via tile-store. Only 3601x3601 (1″) tiles, as C++. I/O errors are logged as no data where C++ throws |
| `src/skadi/util.cc` | 79 | `crates/skadi/src/util.rs` | verified | `test/util_skadi.cc` 1/1 (`tests/util_skadi.rs`) | `std::function` default arg split into `weighted_grade` / `weighted_grade_with` |
| `valhalla/skadi/sample.h` | 120 | `crates/skadi/src/sample.rs` | verified | see `sample.cc` | Templates over coord types → `Coord` trait for `(f64,f64)` / `(f32,f32)` (float math kept); `PointLL`/`Point2` impls left for Wave 2 to avoid a midgard dependency during Wave 1 |
| `valhalla/skadi/util.h` | 41 | `crates/skadi/src/util.rs` | verified | see `util.cc` | |

## mjolnir (107 files, 42445 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `lua/graph.lua` | 2509 | `mjolnir/src/tags/graph.rs` + `mjolnir/data/tags.toml` | ported | tests/lua.rs, tests/lua_tables_drift.rs | native port; tables in TOML (overridable via `mjolnir.tag_transform_tables`); drift test parses the Lua tables |
| `lua/admin.lua` | 248 | `mjolnir/src/tags/admin.rs` | ported | tests/lua.rs | |
| `src/mjolnir/graphbuilder.cc` (`GetRef` only) | — | `mjolnir/src/refs.rs` | verified | tests/refs.rs | rest of graphbuilder is Wave 3 |
| `src/mjolnir/add_predicted_speeds.cc` | 425 | `mjolnir/src/add_predicted_speeds.rs` | ported | tests/add_predicted_speeds.rs | thread-count independent |
| `src/mjolnir/admin.cc` | 494 | `mjolnir/src/admin.rs (+ sqlite.rs, spatialite.rs, fgb.rs)` | verified | tests/admin.rs, tests/build_admin.rs |  |
| `src/mjolnir/adminbuilder.cc` | 811 | `mjolnir/src/adminbuilder.rs` | ported | tests/build_admin.rs (test_build_admin part I + polygon checks of part II), unit tests | writes FlatGeobuf (user decision); GEOS buffer(0)+normalize reproduced (valid polygons keep coords; invalid via i_overlay positive-depth); WKT `%.7g` rounding kept; parent ties = highest rowid; geodesic area via geo for ordering |
| `src/mjolnir/areabuilder.cc` | 794 | `mjolnir/src/areabuilder.rs` | ported | tests/areabuilder_geom.rs | GEOS replaced by pure Rust geometry; not byte-identical (off by default) |
| `src/mjolnir/bssbuilder.cc` | 709 | `mjolnir/src/bssbuilder.rs` | verified | tests/graphparser.rs (TestImportBssNode) |  |
| `src/mjolnir/complexrestrictionbuilder.cc` | 64 | `mjolnir/src/complexrestrictionbuilder.rs` | ported |  |  |
| `src/mjolnir/convert_transit.cc` | 1303 | `mjolnir/src/convert_transit.rs` | ported | tests/ingest_transit.rs (MakeTile transit half) | creation date is today (as C++) |
| `src/mjolnir/countryaccess.cc` | 221 | `mjolnir/src/countryaccess.rs` | ported | tests/countryaccess.rs (Basic runs the build + enhancer) |  |
| `src/mjolnir/dataquality.cc` | 119 | `mjolnir/src/dataquality.rs` | ported |  |  |
| `src/mjolnir/directededgebuilder.cc` | 186 | `mjolnir/src/directededgebuilder.rs` | ported | tests/graphbuilder.rs |  |
| `src/mjolnir/edgeinfobuilder.cc` | 175 | `mjolnir/src/edgeinfobuilder.rs` | verified | tests/graphtilebuilder.rs |  |
| `src/mjolnir/elevationbuilder.cc` | 542 | `mjolnir/src/elevationbuilder.rs` | ported | tests/elevation_builder.rs (ignored upstream #3740) | portal interpolation, rounding |
| `src/mjolnir/ferry_connections.cc` | 452 | `mjolnir/src/ferry_connections.rs` | ported |  | libstdc++ heap order |
| `src/mjolnir/graphbuilder.cc` | 2405 | `mjolnir/src/graphbuilder.rs` | verified | tests/graphbuilder.rs (6/6), tests/signinfo.rs |  |
| `src/mjolnir/graphenhancer.cc` | 1474 | `mjolnir/src/graphenhancer.rs` | ported | tests/graphenhancer.rs, tests/countryaccess.rs | neighbours read pre-enhancement (C++ random shuffle) |
| `src/mjolnir/graphfilter.cc` | 1215 | `mjolnir/src/graphfilter.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `src/mjolnir/graphtilebuilder.cc` | 1550 | `mjolnir/src/graphtilebuilder.rs` | verified | tests/graphtilebuilder.rs (6/6 + byte round trip) | MD5 checksum |
| `src/mjolnir/graphvalidator.cc` | 681 | `mjolnir/src/graphvalidator.rs` | ported |  |  |
| `src/mjolnir/hierarchybuilder.cc` | 676 | `mjolnir/src/hierarchybuilder.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `src/mjolnir/idtable.h` | 109 | `mjolnir/src/idtable.rs` | verified | tests/idtable.rs (3/3) |  |
| `src/mjolnir/ingest_transit.cc` | 1038 | `mjolnir/src/ingest_transit.rs` | ported | tests/ingest_transit.rs | deterministic order (C++ unordered) |
| `src/mjolnir/landmarks.cc` | 570 | `mjolnir/src/landmarks.rs` | ported | tests/landmarks.rs | landmark DB is FlatGeobuf |
| `src/mjolnir/linkclassification.cc` | 937 | `mjolnir/src/linkclassification.rs` | ported |  |  |
| `src/mjolnir/luatagtransform.cc` | 139 | `mjolnir/src/tags/mod.rs` | ported | tests/lua.rs | no Lua: `TagTransform` trait; `graph_lua_name` is a clear error |
| `src/mjolnir/node_expander.cc` | 74 | `mjolnir/src/node_expander.rs` | ported |  |  |
| `src/mjolnir/osmaccessrestriction.cc` | 55 | `mjolnir/src/osmaccessrestriction.rs` | ported | tests/osm_structs.rs |  |
| `src/mjolnir/osmdata.cc` | 799 | `mjolnir/src/osmdata.rs` | ported | tests/osm_structs.rs | same temp file names/records; written in key order |
| `src/mjolnir/osmrestriction.cc` | 117 | `mjolnir/src/osmrestriction.rs` | ported | tests/osm_structs.rs |  |
| `src/mjolnir/osmway.cc` | 1209 | `mjolnir/src/osmway.rs` | verified | tests/names.rs |  |
| `src/mjolnir/pbfadminparser.cc` | 195 | `mjolnir/src/pbfadminparser.rs` | ported | tests/build_admin.rs | id tables are HashSets |
| `src/mjolnir/pbfgraphparser.cc` | 5567 | `mjolnir/src/pbfgraphparser.rs` (+ `pbfgraphparser/`) | verified | tests/graphparser.rs (8/8), tests/utrecht.rs (2/2) | rayon batch blob decode, sequential C++ state machine; handlers run in graph.lua assignment order (insertion-ordered `Tags`), see Known deviations |
| `src/mjolnir/restrictionbuilder.cc` | 804 | `mjolnir/src/restrictionbuilder.rs` | ported |  |  |
| `src/mjolnir/scoped_timer.h` | 45 | `mjolnir/src/util.rs (`ScopedTimer`)` | ported |  |  |
| `src/mjolnir/servicedays.cc` | 145 | `mjolnir/src/servicedays.rs` | verified | tests/servicedays.rs (3/3) |  |
| `src/mjolnir/shortcutbuilder.cc` | 805 | `mjolnir/src/shortcutbuilder.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `src/mjolnir/speed_assigner.h` | 365 | `mjolnir/src/speed_assigner.rs` | ported | tests/graphenhancer.rs |  |
| `src/mjolnir/sqlite3.cc` | 94 | `—` | ported |  | not needed: own read-only SQLite reader, FlatGeobuf output |
| `src/mjolnir/statistics.cc` | 518 | `mjolnir/src/statistics.rs` | ported |  | output is JSON, not SQLite |
| `src/mjolnir/statistics.h` | 356 | `mjolnir/src/statistics.rs` | ported |  | output is JSON, not SQLite |
| `src/mjolnir/statistics_database.cc` | 821 | `mjolnir/src/statistics.rs` | ported |  | output is JSON, not SQLite |
| `src/mjolnir/timeparsing.cc` | 677 | `mjolnir/src/timeparsing.rs` | verified | tests/timeparsing.rs (33/33) | TimeDomain bits packed locally (baldr setters private) |
| `src/mjolnir/transitbuilder.cc` | 637 | `mjolnir/src/transitbuilder.rs` | ported | tests/ingest_transit.rs |  |
| `src/mjolnir/util.cc` | 1013 | `mjolnir/src/util.rs, build_tile_set.rs` | verified | tests/util_mjolnir.rs (6/6 + 1 vs 8 thread determinism) |  |
| `src/mjolnir/valhalla_add_elevation.cc` | 135 | `cli/src/bin/valhalla_add_elevation.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_add_landmarks.cc` | 47 | `cli/src/bin/valhalla_add_landmarks.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_add_predicted_traffic.cc` | 61 | `cli/src/bin/valhalla_add_predicted_traffic.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_assign_speeds.cc` | 153 | `cli/src/bin/valhalla_assign_speeds.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_benchmark_admins.cc` | 209 | | missing | | |
| `src/mjolnir/valhalla_build_admins.cc` | 56 | `cli/src/bin/valhalla_build_admins.rs` | ported | | same flags (-h -v -c -i, positional PBFs) |
| `scripts/valhalla_build_timezones` | 58 | `mjolnir/src/timezonebuilder.rs` + `cli/src/bin/valhalla_build_timezones.rs` | ported | tests/build_timezones.rs (1 + 1 ignored real-zip) | shapefile+zip crates, FlatGeobuf `tz_world` out; `--zip`/`--output` added; the download needs the cli `http` feature; spatialite ring grouping |
| `src/mjolnir/valhalla_build_connectivity.cc` | 145 | `cli/src/bin/valhalla_build_connectivity.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_build_landmarks.cc` | 55 | `cli/src/bin/valhalla_build_landmarks.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_build_statistics.cc` | 602 | `cli/src/bin/valhalla_build_statistics.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_build_tiles.cc` | 103 | `cli/src/bin/valhalla_build_tiles.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_convert_transit.cc` | 64 | `cli/src/bin/valhalla_convert_transit.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_ingest_transit.cc` | 53 | `cli/src/bin/valhalla_ingest_transit.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_query_transit.cc` | 459 | `cli/src/bin/valhalla_query_transit.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_validate_transit.cc` | 74 | `cli/src/bin/valhalla_validate_transit.rs` | ported |  | clap, same flags |
| `src/mjolnir/valhalla_ways_to_edges.cc` | 64 | `cli/src/bin/valhalla_ways_to_edges.rs` | ported |  | clap, same flags |
| `src/mjolnir/validatetransit.cc` | 566 | `mjolnir/src/validatetransit.rs` | ported | tests/ingest_transit.rs |  |
| `src/mjolnir/way_edges_processor.cc` | 70 | `mjolnir/src/way_edges_processor.rs` | ported |  |  |
| `valhalla/mjolnir/add_predicted_speeds.h` | 29 | `mjolnir/src/add_predicted_speeds.rs` | ported | tests/add_predicted_speeds.rs | thread-count independent |
| `valhalla/mjolnir/admin.h` | 167 | `mjolnir/src/admin.rs (+ sqlite.rs, spatialite.rs, fgb.rs)` | verified | tests/admin.rs, tests/build_admin.rs |  |
| `valhalla/mjolnir/adminbuilder.h` | 14 | `mjolnir/src/adminbuilder.rs` | ported | | |
| `valhalla/mjolnir/adminconstants.h` | 277 | `mjolnir/src/adminconstants.rs` | ported | | declaration order instead of unordered_map order; duplicate Wales key dropped like unordered_map |
| `valhalla/mjolnir/areabuilder.h` | 37 | `mjolnir/src/areabuilder.rs` | ported | tests/areabuilder_geom.rs | GEOS replaced by pure Rust geometry; not byte-identical (off by default) |
| `valhalla/mjolnir/bssbuilder.h` | 29 | `mjolnir/src/bssbuilder.rs` | verified | tests/graphparser.rs (TestImportBssNode) |  |
| `valhalla/mjolnir/complexrestrictionbuilder.h` | 213 | `mjolnir/src/complexrestrictionbuilder.rs` | ported |  |  |
| `valhalla/mjolnir/convert_transit.h` | 22 | `mjolnir/src/convert_transit.rs` | ported | tests/ingest_transit.rs (MakeTile transit half) | creation date is today (as C++) |
| `valhalla/mjolnir/countryaccess.h` | 50 | `mjolnir/src/countryaccess.rs` | ported | tests/countryaccess.rs |  |
| `valhalla/mjolnir/dataquality.h` | 99 | `mjolnir/src/dataquality.rs` | ported |  |  |
| `valhalla/mjolnir/directededgebuilder.h` | 60 | `mjolnir/src/directededgebuilder.rs` | ported | tests/graphbuilder.rs |  |
| `valhalla/mjolnir/edgeinfobuilder.h` | 147 | `mjolnir/src/edgeinfobuilder.rs` | verified | tests/graphtilebuilder.rs |  |
| `valhalla/mjolnir/elevationbuilder.h` | 31 | `mjolnir/src/elevationbuilder.rs` | ported | tests/elevation_builder.rs (ignored upstream #3740) | portal interpolation, rounding |
| `valhalla/mjolnir/ferry_connections.h` | 68 | `mjolnir/src/ferry_connections.rs` | ported |  | libstdc++ heap order |
| `valhalla/mjolnir/graphbuilder.h` | 145 | `mjolnir/src/graphbuilder.rs` | verified | tests/graphbuilder.rs (6/6), tests/signinfo.rs |  |
| `valhalla/mjolnir/graphenhancer.h` | 30 | `mjolnir/src/graphenhancer.rs` | ported | tests/graphenhancer.rs, tests/countryaccess.rs | neighbours read pre-enhancement (C++ random shuffle) |
| `valhalla/mjolnir/graphfilter.h` | 24 | `mjolnir/src/graphfilter.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `valhalla/mjolnir/graphtilebuilder.h` | 706 | `mjolnir/src/graphtilebuilder.rs` | verified | tests/graphtilebuilder.rs (6/6 + byte round trip) | MD5 checksum |
| `valhalla/mjolnir/graphvalidator.h` | 25 | `mjolnir/src/graphvalidator.rs` | ported |  |  |
| `valhalla/mjolnir/hierarchybuilder.h` | 29 | `mjolnir/src/hierarchybuilder.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `valhalla/mjolnir/hilbert.h` | 59 | `mjolnir/src/hilbert.rs` | verified | tests/hilbert.rs (5/5) | |
| `valhalla/mjolnir/ingest_transit.h` | 54 | `mjolnir/src/ingest_transit.rs` | ported | tests/ingest_transit.rs | deterministic order (C++ unordered) |
| `valhalla/mjolnir/landmarks.h` | 100 | `mjolnir/src/landmarks.rs` | ported | tests/landmarks.rs | landmark DB is FlatGeobuf |
| `valhalla/mjolnir/linkclassification.h` | 23 | `mjolnir/src/linkclassification.rs` | ported |  |  |
| `valhalla/mjolnir/luatagtransform.h` | 44 | `mjolnir/src/tags/mod.rs` | ported | tests/lua.rs |  |
| `valhalla/mjolnir/node_expander.h` | 255 | `mjolnir/src/node_expander.rs` | ported |  |  |
| `valhalla/mjolnir/osmaccess.h` | 234 | `mjolnir/src/osmaccess.rs` | ported | tests/countryaccess.rs | 16 B |
| `valhalla/mjolnir/osmaccessrestriction.h` | 101 | `mjolnir/src/osmaccessrestriction.rs` | ported | tests/osm_structs.rs | 16 B |
| `valhalla/mjolnir/osmadmindata.h` | 66 | `mjolnir/src/pbfadminparser.rs` | ported | | |
| `valhalla/mjolnir/osmdata.h` | 182 | `mjolnir/src/osmdata.rs` | ported | tests/osm_structs.rs | multimaps are `MultiMap<T>` (insertion order per key) |
| `valhalla/mjolnir/osmlinguistic.h` | 94 | `mjolnir/src/osmlinguistic.rs` | ported | tests/osm_structs.rs | 8 B |
| `valhalla/mjolnir/osmnode.h` | 512 | `mjolnir/src/osmnode.rs` | ported | tests/osm_structs.rs, graphparser.rs | 32 B |
| `valhalla/mjolnir/osmnodelinguistic.h` | 346 | `mjolnir/src/osmnodelinguistic.rs` | ported | tests/osm_structs.rs | 72 B |
| `valhalla/mjolnir/osmrestriction.h` | 181 | `mjolnir/src/osmrestriction.rs` | ported | tests/osm_structs.rs | 288 B |
| `valhalla/mjolnir/osmway.h` | 2757 | `mjolnir/src/osmway.rs` | verified | tests/names.rs, osm_structs.rs, graphparser.rs | 320 B |
| `valhalla/mjolnir/pbfadminparser.h` | 29 | `mjolnir/src/pbfadminparser.rs` | ported | | |
| `valhalla/mjolnir/pbfgraphparser.h` | 89 | `mjolnir/src/pbfgraphparser.rs` | verified | tests/graphparser.rs | `PBFGraphParser::parse_*` + `*_with(&dyn TagTransform)` |
| `valhalla/mjolnir/restrictionbuilder.h` | 28 | `mjolnir/src/restrictionbuilder.rs` | ported |  |  |
| `valhalla/mjolnir/servicedays.h` | 71 | `mjolnir/src/servicedays.rs` | verified | tests/servicedays.rs (3/3) |  |
| `valhalla/mjolnir/shortcutbuilder.h` | 23 | `mjolnir/src/shortcutbuilder.rs` | ported | tests/hierarchy_shortcuts_filter.rs |  |
| `valhalla/mjolnir/sqlite3.h` | 44 | `—` | ported |  | not needed: own read-only SQLite reader, FlatGeobuf output |
| `valhalla/mjolnir/timeparsing.h` | 13 | `mjolnir/src/timeparsing.rs` | verified | tests/timeparsing.rs |  |
| `valhalla/mjolnir/transitbuilder.h` | 36 | `mjolnir/src/transitbuilder.rs` | ported | tests/ingest_transit.rs |  |
| `valhalla/mjolnir/uniquenames.h` | 86 | `mjolnir/src/uniquenames.rs` | verified | tests/uniquenames.rs | stores raw bytes (BSS protobuf) |
| `valhalla/mjolnir/util.h` | 425 | `mjolnir/src/util.rs, build_tile_set.rs` | verified | tests/util_mjolnir.rs (6/6 + 1 vs 8 thread determinism) |  |
| `valhalla/mjolnir/validatetransit.h` | 60 | `mjolnir/src/validatetransit.rs` | ported | tests/ingest_transit.rs |  |
| `valhalla/mjolnir/way_edges_processor.h` | 30 | `mjolnir/src/way_edges_processor.rs` | ported |  |  |

## loki (24 files, 7582 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/loki/height_action.cc` | 92 | crates/loki/src/worker.rs | ported | loki_worker_height | `tyr::serializeHeight` renders `(heights, ranges)`; `skadi::Sample` from `LokiDeps` |
| `src/loki/isochrone_action.cc` | 82 | crates/loki/src/worker.rs | ported | loki_worker_matrix_and_isochrone |  |
| `src/loki/linear_cost_factors.cc` | 184 | crates/loki/src/linear_cost_factors.rs | ported |  | `thor::RouteMatcher::FormPath` injected (`RouteMatcher`); failed lines warn 216 (53821e1) |
| `src/loki/locate_action.cc` | 49 | crates/loki/src/worker.rs | ported | loki_worker_locate_and_trace | `tyr::serializeLocate` (incl. verbose) is D2's |
| `src/loki/matrix_action.cc` | 163 | crates/loki/src/worker.rs | ported | loki_service_test_failure_requests, loki_worker_matrix_and_isochrone | valhalla_exception_t kept (dfd20a9) |
| `src/loki/node_search.cc` | 469 | crates/loki/src/node_search.rs | verified | node_search.rs (4/4) |  |
| `src/loki/polygon_search.cc` | 475 | crates/loki/src/polygon_search.rs | ported | polygon_search.rs (synthetic) | flatbush -> static_aabb2d_index; flood fill start bin depends on hash order like C++ |
| `src/loki/reach.cc` | 252 | crates/loki/src/reach.rs | ported | reach.rs; thor tests/reach.rs (check_all_reach, with `DijkstrasReach`; utrecht fixture) | `exact` drives `thor::Dijkstras` through the `ReachExpansion` trait; ankerl swap-erase order kept (`DenseSet`) |
| `src/loki/route_action.cc` | 184 | crates/loki/src/worker.rs | ported | loki_service_test_failure_requests, test_hierarchy_warning, loki_worker_with_configured_deps | `graph_reader::ConnectivityMap` from `LokiDeps` |
| `src/loki/search.cc` | 1214 | crates/loki/src/search.rs | ported | search.rs (synthetic, 14) | pps grouped by tile id instead of tile pointer; stable sorts |
| `src/loki/status_action.cc` | 78 | crates/loki/src/worker.rs | ported | loki_worker_status | draining/shutting down (102) is the service's |
| `src/loki/street_name.cc` | 290 | crates/loki/src/street_name.rs | verified | street_name_hint.rs (19/19) | utf8proc -> caseless + unicode-normalization + unicode-general-category |
| `src/loki/tile_action.cc` | 950 | crates/loki/src/tile.rs, mvt.rs | ported | tile.rs (synthetic, 8) | vtzero-ordered writer over prost vector_tile.proto; boost line/box intersection rounds to the grid |
| `src/loki/trace_route_action.cc` | 249 | crates/loki/src/worker.rs | ported | loki_worker_locate_and_trace |  |
| `src/loki/transit_available_action.cc` | 48 | crates/loki/src/worker.rs | ported |  | `tyr::serializeTransitAvailable` is D2's |
| `src/loki/worker.cc` | 656 | crates/loki/src/worker.rs | ported | loki_service.rs (10, osrm ignored) | config/limits/parse_location/parse_costing; `work`/`run_service` are the service crate's (`service::handle`, osrm/valhalla failure requests in service/tests/loki_service.rs); `LokiDeps::from_config` builds the sif factory, connectivity map and sampler like the constructor; `status` returns 199 when `to_geojson` fails |
| `valhalla/loki/linear_cost_factors.h` | 35 | crates/loki/src/linear_cost_factors.rs | ported |  |  |
| `valhalla/loki/node_search.h` | 32 | crates/loki/src/node_search.rs | verified |  |  |
| `valhalla/loki/polygon_search.h` | 27 | crates/loki/src/polygon_search.rs | ported |  |  |
| `valhalla/loki/reach.h` | 107 | crates/loki/src/reach.rs | ported |  |  |
| `valhalla/loki/search.h` | 54 | crates/loki/src/search.rs | ported |  |  |
| `valhalla/loki/street_name.h` | 39 | crates/loki/src/street_name.rs | verified |  |  |
| `valhalla/loki/tiles.h` | 1712 | crates/loki/src/tile.rs | ported |  | attribute tables, layer builders, mvt_local_path, make_temp_name |
| `valhalla/loki/worker.h` | 141 | crates/loki/src/worker.rs | ported |  | uses `graph_reader::GraphReader` directly; tests build it over `graph_reader::MemorySource` |

## thor (46 files, 18145 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/thor/alternates.cc` | 199 | crates/thor/src/alternates.rs | ported | crates/thor/tests/alternates.rs 3/3 (ignored: utrecht); bidirectional_astar.rs alternates | std::sort ported (stdsort.rs) so equal-cost connections keep the libstdc++ order |
| `src/thor/bidirectional_astar.cc` | 1549 | crates/thor/src/bidirectional_astar.rs | ported | crates/thor/tests/bidirectional_astar.rs 7 synthetic; astar.rs (BiDi*, IsBridgingEdgeRestricted) | forward/reverse alternate in lockstep on one thread; costing passed as `&dyn DynamicCost` (Arc clone per search) |
| `src/thor/centroid.cc` | 261 | crates/thor/src/centroid.rs | ported | dijkstras.rs centroid_path_intersection_masks, centroid_meets_on_a_shared_edge | `1 << path_id` int shift reproduced (count mod 32, sign extended); the action (`ThorWorker::centroid`, route_action.rs) is tested in thor_actions.rs |
| `src/thor/costmatrix.cc` | 1463 | crates/thor/src/costmatrix.rs | ported | matrix.rs (10 synthetic, 7 utrecht ignored); dijkstras.rs expansion_costmatrix_statuses_and_index | Reached maps as HashMap<edge, Vec<loc>>; costing only held during SourceToTarget so matrix_action can change it in place |
| `src/thor/dijkstras.cc` | 1007 | crates/thor/src/dijkstras.rs | ported | dijkstras.rs, isochrone.rs | Virtuals via `DijkstrasHooks`; implements `loki::reach::ReachExpansion` (`DijkstrasReach`); multimodal changes the transit/pedestrian costing via `Arc::get_mut` |
| `src/thor/expansion_action.cc` | 231 | crates/thor/src/expansion_action.rs | ported | dijkstras.rs expansion_*; thor_actions.rs expansion_of_a_route_tracks_and_then_detaches | `ThorWorker::expansion` installs the shared callback on every path/matrix algorithm and the isochrone, runs the action and detaches it from all of them (C++ leaves it on the two time distance matrices); dedupe keeps the ankerl insertion order |
| `src/thor/isochrone.cc` | 346 | crates/thor/src/isochrone.rs | ported | isochrone.rs 7 (+1 utrecht ignored) | GriddedData cannot be shifted in place: rebuilt on the shifted bounds (needs midgard `shift_tile_bounds`) |
| `src/thor/isochrone_action.cc` | 52 | crates/thor/src/isochrone.rs | ported | isochrone.rs | `ThorWorker::isochrones` returns intervals + grid; contours, GroupContours and the pbf of isochrone_serializer.cc are in isochrone.rs, GeoJSON/GeoTIFF are tyr |
| `src/thor/map_matcher.cc` | 307 | crates/thor/src/map_matcher.rs | ported | crates/thor/tests/map_matcher.rs 4 synthetic | meili's MatchResult/EdgeSegment; segments returned as indices |
| `src/thor/matrix_action.cc` | 167 | crates/thor/src/matrix_action.rs | ported | matrix.rs matrix_action_select_optimal; thor_actions.rs matrix_through_the_worker | `ThorWorker::matrix`; `matrix_with_costing` is its part after `parse_costing` |
| `src/thor/multimodal_astar.cc` | 620 | crates/thor/src/multimodal_astar.rs | ported | crates/thor/tests/multimodal_astar.rs 10/10 (8 ignored paris_bss, 1 utrecht) + 9 synthetic |  |
| `src/thor/multimodal_transit.cc` | 838 | crates/thor/src/multimodal.rs | ported | crates/thor/tests/multimodal_astar.rs transit synthetic | `get_best_path_mut` mutates the transit/pedestrian costings like C++ |
| `src/thor/optimized_route_action.cc` | 76 | crates/thor/src/optimized_route_action.rs | ported | dijkstras.rs optimized_route_reorders_locations; thor_actions.rs optimized_route_through_the_worker | `ThorWorker::optimized_route`; `optimize_locations` is the part between `parse_costing` and `path_depart_at` |
| `src/thor/optimizer.cc` | 196 | crates/thor/src/optimizer.rs | verified | optimizer.rs 1/1 (+2) | mt19937_64 + libstdc++ generate_canonical<float,24>; libstdc++ std::shuffle seeded like random_device |
| `src/thor/route_action.cc` | 780 | crates/thor/src/route_action.rs | ported | crates/thor/tests/route_action.rs 13 synthetic; multipoint_routes.rs 13/13 (ignored: utrecht) | algorithm chosen as `PathAlgorithmKind`; costing mutations through `Arc::get_mut`; `centroid()` here too |
| `src/thor/route_matcher.cc` | 586 | crates/thor/src/route_matcher.rs | ported | crates/thor/tests/route_matcher.rs 9 synthetic | `ThorRouteMatcher` implements loki's RouteMatcher |
| `src/thor/status_action.cc` | 16 | | missing | | |
| `src/thor/timedistancebssmatrix.cc` | 558 | crates/thor/src/timedistancebssmatrix.rs | ported | matrix_bss.rs (1 synthetic, 4 paris_bss ignored) | Shadowed opp_edge_id kept (invalid id to AllowedReverse/EdgeCost); extra empty date_times appended like C++ |
| `src/thor/timedistancematrix.cc` | 629 | crates/thor/src/timedistancematrix.rs | ported | matrix.rs |  |
| `src/thor/trace_attributes_action.cc` | 102 | crates/thor/src/trace_attributes_action.rs | ported | thor_actions.rs trace_attributes_edge_walk | returns the map match results for `tyr::serializeTraceAttributes` |
| `src/thor/trace_route_action.cc` | 465 | crates/thor/src/trace_route_action.rs | ported | thor_actions.rs trace_route_map_snap_through_meili | the worker owns meili's MapMatcherFactory, the request's MapMatcher and its measurements like C++ |
| `src/thor/triplegbuilder.cc` | 2339 | crates/thor/src/triplegbuilder.rs | ported | crates/thor/tests/triplegbuilder.rs 6 synthetic | intermediates taken by shared slice |
| `src/thor/triplegbuilder_utils.h` | 359 | crates/thor/src/triplegbuilder_utils.rs | ported |  | |
| `src/thor/unidirectional_astar.cc` | 932 | crates/thor/src/unidirectional_astar.rs, timedep_forward.rs, timedep_reverse.rs | ported | crates/thor/tests/unidirectional_astar.rs 9 synthetic; timedep_paths.rs 6/6 (2 ignored utrecht); trivial_paths.rs 1/1 (ignored utrecht); astar.rs |  |
| `src/thor/worker.cc` | 375 | crates/thor/src/worker.rs | ported | crates/thor/tests/thor_worker.rs 4/4 (+1; 2 ignored utrecht); worker_nullptr_tiles.rs 2/2 (+2 synthetic; 2 ignored whitelion) | all members of thor_worker_t (the actions are `impl ThorWorker` in their modules); a missing `meili` section is taken as empty; check/parse_hierarchy_limits (src/worker.cc) ported here |
| `valhalla/thor/alternates.h` | 23 | crates/thor/src/alternates.rs | ported |  |  |
| `valhalla/thor/astarheuristic.h` | 88 | crates/thor/src/astarheuristic.rs | ported | | used by the route algorithms and costmatrix |
| `valhalla/thor/bidirectional_astar.h` | 311 | crates/thor/src/bidirectional_astar.rs | ported |  |  |
| `valhalla/thor/centroid.h` | 182 | crates/thor/src/centroid.rs | ported |  |  |
| `valhalla/thor/costmatrix.h` | 315 | crates/thor/src/costmatrix.rs | ported |  |  |
| `valhalla/thor/dijkstras.h` | 288 | crates/thor/src/dijkstras.rs | ported |  |  |
| `valhalla/thor/edgestatus.h` | 178 | crates/thor/src/edgestatus.rs | verified | crates/thor/tests/edgestatus.rs 2/2 | `EdgeStatusRef` (slot, index) replaces `EdgeStatusInfo*`; shared by every thor algorithm |
| `valhalla/thor/isochrone.h` | 129 | crates/thor/src/isochrone.rs | ported |  |  |
| `valhalla/thor/map_matcher.h` | 45 | crates/thor/src/map_matcher.rs | ported |  |  |
| `valhalla/thor/matrixalgorithm.h` | 285 | crates/thor/src/matrixalgorithm.rs | ported |  |  |
| `valhalla/thor/multimodal_astar.h` | 172 | crates/thor/src/multimodal_astar.rs | ported |  |  |
| `valhalla/thor/multimodal_transit.h` | 214 | crates/thor/src/multimodal.rs | ported |  |  |
| `valhalla/thor/optimizer.h` | 151 | crates/thor/src/optimizer.rs | verified | optimizer.rs |  |
| `valhalla/thor/pathalgorithm.h` | 216 | crates/thor/src/pathalgorithm.rs | ported | crates/thor/tests/astar.rs 40/40 (14 run, 26 ignored: fixtures) | also holds `ExpansionCallback`/`ExpansionEvent`, `InterruptFn` and the thor `Result` (C++ std exceptions as the 499 the worker makes of them) shared by every algorithm |
| `valhalla/thor/pathinfo.h` | 64 | crates/thor/src/pathalgorithm.rs | ported |  |  |
| `valhalla/thor/route_matcher.h` | 60 | crates/thor/src/route_matcher.rs | ported |  |  |
| `valhalla/thor/timedistancebssmatrix.h` | 257 | crates/thor/src/timedistancebssmatrix.rs | ported |  |  |
| `valhalla/thor/timedistancematrix.h` | 281 | crates/thor/src/timedistancematrix.rs | ported |  |  |
| `valhalla/thor/triplegbuilder.h` | 64 | crates/thor/src/triplegbuilder.rs | ported |  |  |
| `valhalla/thor/unidirectional_astar.h` | 217 | crates/thor/src/unidirectional_astar.rs | ported |  |  |
| `valhalla/thor/worker.h` | 152 | crates/thor/src/worker.rs | ported |  |  |

## meili (27 files, 5476 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/meili/candidate_search.cc` | 263 | `crates/meili/src/candidate_search.rs` | ported | mapmatch_synthetic.rs (candidate_search_finds_both_directions) | Range-query edges are iterated in GraphId order (C++ `unordered_set`, unspecified), which fixes candidate/state order; grid cache behind a Mutex so one query serves all matchers |
| `src/meili/config.cc` | 112 | `crates/meili/src/config.rs` | verified | mapmatch_config.rs 5/5 | CHECK_THROWS -> Error::InvalidArgument with the C++ messages |
| `src/meili/geometry_helpers.cc` | 99 | `crates/meili/src/geometry_helpers.rs` | ported | mapmatch_synthetic.rs (project_snaps_to_ends_within_snap_distance) | `project` (helpers::Project) and `project_points` for midgard's unregistered geometry.cc test |
| `src/meili/map_matcher.cc` | 901 | `crates/meili/src/map_matcher.rs` | ported | mapmatch_synthetic.rs 5 OfflineMatch tests; mapmatch.cc 0/34 (needs tyr actor + loki/thor/odin workers + utrecht, Wave 4/T3) | Routing failures inside the Viterbi search are recorded by the transition model and returned after the search (C++ throws through it); interrupt returns Error::Interrupted |
| `src/meili/map_matcher_factory.cc` | 93 | `crates/meili/src/map_matcher_factory.rs` | verified | map_matcher_factory.rs 2/2 | CostFactory with TzConditionalEvaluator; C++ 3000-iteration leak loop runs 3 times |
| `src/meili/match_route.cc` | 280 | `crates/meili/src/match_route.rs` | ported | mapmatch_synthetic.rs (segments, discontinuities) | ValidateRoute is a debug_assert |
| `src/meili/routing.cc` | 637 | `crates/meili/src/routing.rs` | ported | routing.rs 4/4; mapmatch_synthetic.rs (find_shortest_path_along_the_line) | Destination sets per node/edge iterate in ascending index order (C++ `unordered_set<uint16_t>`); `edge_dests[id]` insertion of empty sets kept |
| `src/meili/topk_search.cc` | 144 | `crates/meili/src/topk_search.rs` | verified | viterbi_search.rs TestTopKSearch (brute force) | TopKSearch takes the search in remove_path (C++ holds a reference); enlarged models share the evs via Arc |
| `src/meili/transition_cost_model.cc` | 155 | `crates/meili/src/transition_cost_model.rs` | ported | mapmatch_synthetic.rs | Gets the running search's Predecessor at call time (Predecessors trait) instead of holding the search |
| `src/meili/viterbi_search.cc` | 621 | `crates/meili/src/viterbi_search.rs` | verified | viterbi_search.rs 3 (2 ported + paths/breaks) | Cost models are Arc closures; logic_error invariants panic |
| `valhalla/meili/candidate_search.h` | 90 | `crates/meili/src/candidate_search.rs` | ported | mapmatch_synthetic.rs |  |
| `valhalla/meili/config.h` | 76 | `crates/meili/src/config.rs` | verified | mapmatch_config.rs 5/5 |  |
| `valhalla/meili/emission_cost_model.h` | 51 | `crates/meili/src/emission_cost_model.rs` | ported | mapmatch_synthetic.rs |  |
| `valhalla/meili/geometry_helpers.h` | 22 | `crates/meili/src/geometry_helpers.rs` | ported | mapmatch_synthetic.rs |  |
| `valhalla/meili/grid_range_query.h` | 141 | `crates/meili/src/grid_range_query.rs` | verified | grid_range_query.rs 2/2 | Query returns a BTreeSet (C++ unordered_set) |
| `valhalla/meili/grid_traversal.h` | 186 | `crates/meili/src/grid_traversal.rs` | verified | grid_traversal.rs 1/1 |  |
| `valhalla/meili/map_matcher.h` | 142 | `crates/meili/src/map_matcher.rs` | ported | mapmatch_synthetic.rs | state_container() returns a read guard |
| `valhalla/meili/map_matcher_factory.h` | 62 | `crates/meili/src/map_matcher_factory.rs` | verified | map_matcher_factory.rs 2/2 |  |
| `valhalla/meili/match_result.h` | 166 | `crates/meili/src/match_result.rs` | ported | mapmatch_synthetic.rs (top-k distinctness) | operator== keeps the std::search-vs-cend() comparison |
| `valhalla/meili/measurement.h` | 86 | `crates/meili/src/measurement.rs` | ported | mapmatch_synthetic.rs | constructor returns Result |
| `valhalla/meili/priority_queue.h` | 59 | `crates/meili/src/priority_queue.rs` | verified | queue.rs 3/3 + tie order | boost::heap::fibonacci_heap ported (root order, consolidate, cut to front, boost cascading_cut) so equal costs pop like C++ |
| `valhalla/meili/routing.h` | 370 | `crates/meili/src/routing.rs` | verified | routing.rs 4/4 | Label wraps sif::EdgeLabel (needs pub EdgeLabel::set_mode) |
| `valhalla/meili/state.h` | 199 | `crates/meili/src/state.rs` | ported | mapmatch_synthetic.rs | routes set once through a OnceLock (C++ mutable members) |
| `valhalla/meili/stateid.h` | 69 | `crates/meili/src/stateid.rs` | ported | viterbi_search.rs |  |
| `valhalla/meili/topk_search.h` | 170 | `crates/meili/src/topk_search.rs` | verified | viterbi_search.rs TestTopKSearch |  |
| `valhalla/meili/transition_cost_model.h` | 96 | `crates/meili/src/transition_cost_model.rs` | ported | mapmatch_synthetic.rs |  |
| `valhalla/meili/viterbi_search.h` | 186 | `crates/meili/src/viterbi_search.rs` | verified | viterbi_search.rs | StateIdIterator is a Rust Iterator over &mut dyn IViterbiSearch |

## odin (26 files, 18557 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/odin/directionsbuilder.cc` | 443 | `crates/odin/src/directions_builder.rs` | verified | instructions.rs 6/10, turnlanes.rs 4/4, worker.rs 5 | The 4 validate_osrm_* instructions tests need tyr::serializeDirections and belong in tyr; returns the C++ what() as Err |
| `src/odin/enhancedtrippath.cc` | 1976 | `crates/odin/src/enhanced_trip_path.rs` | verified | enhancedtrippath.rs 14/14 | Extension traits on the prost TripLeg/Edge/Node/IntersectingEdge/Admin messages |
| `src/odin/maneuver.cc` | 1570 | `crates/odin/src/maneuver.rs` | verified | via maneuversbuilder.rs, narrativebuilder.rs | No dedicated C++ test file |
| `src/odin/maneuversbuilder.cc` | 4097 | `crates/odin/src/maneuvers_builder.rs` | verified | maneuversbuilder.rs 19/19 (+2) | std::list -> Vec with index iterators; errors 210/211/212 returned as Err |
| `src/odin/markup_formatter.cc` | 124 | `crates/odin/src/markup_formatter.rs` | verified | markup_formatter.rs 3 (no C++ file) | Implements baldr MarkupFormatter trait |
| `src/odin/narrative_builder_factory.cc` | 46 | `crates/odin/src/narrative_builder_factory.rs` | verified | narrativebuilder.rs, narrative_builder_smoke.rs | Also exposes form_verbal_alert_approach_instruction for tyr OSRM voiceInstructions |
| `src/odin/narrative_dictionary.cc` | 626 | `crates/odin/src/narrative_dictionary.rs` | verified | narrative_dictionary.rs 57/57 | Subset inheritance flattened |
| `src/odin/narrativebuilder.cc` | 4958 | `crates/odin/src/narrative_builder.rs (+ narrative_builder/{road,transit}.rs)` | verified | narrativebuilder.rs 200/201 (+1 DISABLED_ ignored as in gtest), narrative_builder_smoke.rs 5 | cs-CZ/hi-IN/it-IT/ru-RU subclasses are a language enum; glibc time/number formats on every platform (C++ __APPLE__ branches not ported); panics where C++ throws on unreachable inputs |
| `src/odin/sign.cc` | 62 | `crates/odin/src/sign.rs` | verified | sign.rs 6/6 |  |
| `src/odin/signs.cc` | 436 | `crates/odin/src/signs.rs` | verified | signs.rs 19/19 | Stable sort (libstdc++ insertion sort for <=16 elements is stable too) |
| `src/odin/transitrouteinfo.cc` | 58 | `crates/odin/src/transit_route_info.rs` | verified | via narrativebuilder.rs |  |
| `src/odin/util.cc` | 262 | `crates/odin/src/util.rs` | verified | util_odin.rs 7/7 | Locales embedded via build.rs include_str!; std::locale replaced by an LC_TIME/LC_NUMERIC table generated from glibc 2.39 localedata |
| `src/odin/worker.cc` | 125 | `crates/odin/src/worker.rs` | verified | worker.rs 5 | OdinWorker::narrate fills api.directions (serialization is tyr); any error or panic -> 202 like C++ |
| `valhalla/odin/directionsbuilder.h` | 59 | `crates/odin/src/directions_builder.rs` | verified | instructions.rs 6/10, turnlanes.rs 4/4, worker.rs 5 | The 4 validate_osrm_* instructions tests need tyr::serializeDirections and belong in tyr; returns the C++ what() as Err |
| `valhalla/odin/enhancedtrippath.h` | 897 | `crates/odin/src/enhanced_trip_path.rs` | verified | enhancedtrippath.rs 14/14 | Extension traits on the prost TripLeg/Edge/Node/IntersectingEdge/Admin messages |
| `valhalla/odin/maneuver.h` | 547 | `crates/odin/src/maneuver.rs` | verified | via maneuversbuilder.rs, narrativebuilder.rs | No dedicated C++ test file |
| `valhalla/odin/maneuversbuilder.h` | 336 | `crates/odin/src/maneuvers_builder.rs` | verified | maneuversbuilder.rs 19/19 (+2) | std::list -> Vec with index iterators; errors 210/211/212 returned as Err |
| `valhalla/odin/markup_formatter.h` | 70 | `crates/odin/src/markup_formatter.rs` | verified | markup_formatter.rs 3 (no C++ file) | Implements baldr MarkupFormatter trait |
| `valhalla/odin/narrative_builder_factory.h` | 39 | `crates/odin/src/narrative_builder_factory.rs` | verified | narrativebuilder.rs, narrative_builder_smoke.rs | Also exposes form_verbal_alert_approach_instruction for tyr OSRM voiceInstructions |
| `valhalla/odin/narrative_dictionary.h` | 660 | `crates/odin/src/narrative_dictionary.rs` | verified | narrative_dictionary.rs 57/57 | Subset inheritance flattened |
| `valhalla/odin/narrativebuilder.h` | 765 | `crates/odin/src/narrative_builder.rs (+ narrative_builder/{road,transit}.rs)` | verified | narrativebuilder.rs 200/201 (+1 DISABLED_ ignored as in gtest), narrative_builder_smoke.rs 5 | cs-CZ/hi-IN/it-IT/ru-RU subclasses are a language enum; glibc time/number formats on every platform (C++ __APPLE__ branches not ported); panics where C++ throws on unreachable inputs |
| `valhalla/odin/sign.h` | 72 | `crates/odin/src/sign.rs` | verified | sign.rs 6/6 |  |
| `valhalla/odin/signs.h` | 144 | `crates/odin/src/signs.rs` | verified | signs.rs 19/19 | Stable sort (libstdc++ insertion sort for <=16 elements is stable too) |
| `valhalla/odin/transitrouteinfo.h` | 38 | `crates/odin/src/transit_route_info.rs` | verified | via narrativebuilder.rs |  |
| `valhalla/odin/util.h` | 102 | `crates/odin/src/util.rs` | verified | util_odin.rs 7/7 | Locales embedded via build.rs include_str!; std::locale replaced by an LC_TIME/LC_NUMERIC table generated from glibc 2.39 localedata |
| `valhalla/odin/worker.h` | 45 | `crates/odin/src/worker.rs` | verified | worker.rs 5 | OdinWorker::narrate fills api.directions (serialization is tyr); any error or panic -> 202 like C++ |

## tyr (19 files, 7369 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/tyr/actor.cc` | 396 | `crates/valhalla/src/actor.rs` | ported | valhalla/tests/actor.rs (Basic on the protobuf, Route, TraceAttributes, SupportedFormats; Tile ignored: utrecht; Basic json; summary.rs, shape_attributes.rs 3) | `valhalla::Actor`; odin/tyr through the `Backend` trait, wired by `Actor::new`; `run(api)` is the action after `ParseApi` that the http service uses |
| `src/tyr/expansion_serializer.cc` | 99 | `crates/tyr/src/expansion_serializer.rs` | ported | serializers_misc.rs (expansion GeoJSON) | `serialize_expansion(&mut Api, algo) -> Vec<u8>` |
| `src/tyr/height_serializer.cc` | 124 | `crates/tyr/src/height_serializer.rs` | ported | serializers_misc.rs 2 | `serialize_height(&Api, &[f64], &[f64]) -> String` |
| `src/tyr/isochrone_serializer.cc` | 549 | `crates/tyr/src/isochrone_serializer.rs` | verified | isochrone_geotiff.rs 6/6, isochrone_basic.rs (Isochrones.Basic 5 cases) | contours/grouping/pbf reuse thor::isochrone; GeoTIFF via an own pure-Rust TIFF writer (PackBits, separate planes, GDAL tags, GeoKeys, upper-left tiepoint fix); field order follows libtiff 4.5 `TIFFWriteDirectorySec`; adds XResolution/YResolution/ResolutionUnit and ExtraSamples (Known deviations); validated with tiffinfo/tiffdump/tiffcp and a raw-IFD spec test |
| `src/tyr/locate_serializer.cc` | 343 | `crates/tyr/src/locate_serializer.rs` | ported |  | verbose included; baldr `json()` methods (DirectedEdge/NodeInfo/EdgeInfo/AccessRestriction/GraphId) are private here; `nodes` order emulates libstdc++ unordered_set |
| `src/tyr/matrix_serializer.cc` | 321 | `crates/tyr/src/matrix_serializer.rs` | ported | matrix_utrecht.rs 2 (matrix.cc default/slim JSON), serializers_misc.rs | json, osrm, pbf |
| `src/tyr/route_serializer.cc` | 87 | `crates/tyr/src/route_serializer.rs` | ported | unit: gpx | `serialize_directions(&mut Api) -> Vec<u8>`; GPX |
| `src/tyr/route_serializer_osrm.cc` | 2489 | `crates/tyr/src/route_serializer_osrm.rs` | ported | 7/7 INLINE_TESTs + 5 unit; tyr/tests/instructions.rs (the 4 validate_osrm_* of instructions.cc) | alert-approach voiceInstruction through odin::form_verbal_alert_approach_instruction; local copies of odin turn-lane helpers |
| `src/tyr/route_serializer_osrm.h` | 44 | `crates/tyr/src/route_serializer_osrm.rs` | ported |  |  |
| `src/tyr/route_serializer_valhalla.cc` | 734 | `crates/tyr/src/route_serializer_valhalla.rs` | ported | route_serializer_valhalla.rs 4 |  |
| `src/tyr/route_serializer_valhalla.h` | 13 | `crates/tyr/src/route_serializer_valhalla.rs` | ported |  |  |
| `src/tyr/route_summary_cache.cc` | 150 | `crates/tyr/src/route_summary_cache.rs` | ported | unit 2 | first-seen segment order + stable sort where C++ order is unspecified |
| `src/tyr/route_summary_cache.h` | 95 | `crates/tyr/src/route_summary_cache.rs` | ported |  |  |
| `src/tyr/serializers.cc` | 582 | `crates/tyr/src/serializers.rs` | ported | openlr.rs 4; unit 3 | also `serialize_error`/`jsonify_error` from src/worker.cc; status bbox re-emitted through an own JSON parser |
| `src/tyr/trace_serializer.cc` | 750 | `crates/tyr/src/trace_serializer.rs` | ported | trace_serializer.rs 3; valhalla/tests/shape_attributes.rs 3 (through the actor) | `serialize_trace_attributes(&mut Api, &AttributesController, &mut [MapMatchResult]) -> Vec<u8>` |
| `src/tyr/transit_available_serializer.cc` | 37 | `crates/tyr/src/transit_available_serializer.rs` | ported | serializers_misc.rs 1 |  |
| `valhalla/tyr/actor.h` | 234 | `crates/valhalla/src/actor.rs` | ported | valhalla/tests/actor.rs |  |
| `valhalla/tyr/serializer_constants.h` | 24 | `crates/tyr/src/route_serializer_osrm.rs` | ported |  |  |
| `valhalla/tyr/serializers.h` | 298 | `crates/tyr/src/serializers.rs` | ported |  | get_elevation/update_bridge_elevations, osrm waypoint helpers in `serializers::osrm` |

## top-level (19 files, 4398 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/argparse_utils.h` | 77 | `cli/src/lib.rs` | ported | cli/tests/args.rs (3) | logs to stderr via tracing |
| `src/config.cc` | 52 | `config/src/lib.rs` | verified | config/tests/configuration*.rs |  |
| `src/exceptions.cc` | 194 | `errors/src/lib.rs, errors/src/tables.rs` | ported | errors unit tests | add_warning maps to errors::warning |
| `src/filesystem_utils.cc` | 68 | | missing | | |
| `src/proto_conversions.cc` | 478 | `crates/worker/src/conversions.rs` | verified | conversions unit tests (round trips, language tags, travel modes) | enum names take the raw prost `i32`; incidentTypeToString/travel_mode_type return `Err` where C++ throws |
| `src/valhalla_expand_bounding_box.cc` | 76 | | missing | | |
| `src/valhalla_export_edges.cc` | 338 | | missing | | |
| `src/valhalla_loki_worker.cc` | 24 | | missing | | non-goal: ZMQ worker mode, replaced by the http service |
| `src/valhalla_odin_worker.cc` | 24 | | missing | | non-goal: ZMQ worker mode, replaced by the http service |
| `src/valhalla_service.cc` | 260 | `crates/service/src/*`, `crates/cli/src/bin/valhalla_service.rs` | ported | service/tests/http.rs (9: status codes, CORS, content types, GET/POST/pbf, draining, body limit, timeout, disconnect interrupt, graceful shutdown, one-shot), loki_service.rs (3), skadi_service.rs (1) | axum instead of prime_server: one actor per concurrent request on a blocking thread over one shared reader; client disconnect/timeout interrupt thor and odin; SIGTERM drains `drain_seconds` (status 102) then stops; also `/tile/{z}/{x}/{y}` |
| `src/valhalla_thor_worker.cc` | 24 | | missing | | non-goal: ZMQ worker mode, replaced by the http service |
| `src/worker.cc` | 1780 | `crates/worker/src/{parse,service,statsd}.rs` | verified | worker/tests/parse_request.rs (11 C++ cases + 12), hierarchylimits.rs (StandAlone clamps 3/3), statsd.rs (1 + 1); service/tests/loki_service.rs | `ParseApi` (json, pbf, http), every option/default/warning/error; rapidjson asserts as `Error::Std`; `serialize_error`'s json body is tyr's (`record_error` keeps its statistics); check/parse_hierarchy_limits are in thor/src/worker.rs; statsd client hand-written (cpp-statsd-client format, AF_INET) |
| `valhalla/config.h` | 48 | `config/src/lib.rs` | verified | config/tests/configuration*.rs | version macros not ported |
| `valhalla/exceptions.h` | 51 | `errors/src/lib.rs` | ported | errors unit tests |  |
| `valhalla/filesystem_utils.h` | 113 | | missing | | |
| `valhalla/macro.h` | 9 | | missing | | |
| `valhalla/proto_conversions.h` | 596 | `crates/worker/src/conversions.rs`, `crates/thor/src/triplegbuilder_utils.rs` | ported | conversions unit tests | the `GetTripLeg*` baldr mappings are thor's |
| `valhalla/valhalla.h` | 5 | | missing | | |
| `valhalla/worker.h` | 181 | `crates/worker/src/lib.rs`, `crates/worker/src/service.rs` | ported | worker tests | `service_worker_t` is `ServiceWorker`; MIME constants and CORS/attachment headers |

## Known deviations

Intentional differences from the C++ behaviour. Everything not listed here is meant to match C++ exactly.

| Area | C++ | Rust | Rationale |
|---|---|---|---|
| Lua tag iteration order (`mjolnir::tags::Tags`, `lua::Kv`, pbfgraphparser handlers) | `LuaTagTransform::Transform` copies the graph.lua result into an `ankerl::unordered_dense::map` in LuaJIT `lua_next` order, and the parser's handlers run in that order | Insertion order: input tags in PBF order, keys graph.lua adds appended in the order it assigns them, overwrites keep their position, `nil` removes | LuaJIT's hash part order depends on the string hash, which LuaJIT 2.1 seeds per process (`LUAJIT_SECURITY_STRHASH`), on table sizing and on collision chains, so C++ output is not reproducible run to run where order matters. Order matters where handlers write the same field: `use`=platform overrides `road_class` (graph.lua assigns `use` later, so it wins), `tagged_internal_intersection` vs a user `internal_intersection`, `turn:lanes` vs `turn:lanes:forward`, the `guidance_view:*` base/forward pairs; where values are concatenated: `name:<lang>`/`*:pronunciation*` lists (language order of names and linguistic records); conditional access restrictions (insertion order into `access_restrictions`); and the `UniqueNames` indices assigned along the way (internal, not in tiles). Rust follows the order graph.lua's code expresses. Tests: `mjolnir/tests/lua.rs` (`transform_*`), gurka `test_parse_osm` `parse_ways_conflicting_handlers_follow_lua_assignment_order` |
| `json::Jmap` key order (OSRM route/trace serializer, OSRM waypoints, worker error JSON, connectivity GeoJSON, mjolnir statistics, polygon-search debug) | `std::unordered_map`, so libstdc++ hash order | Insertion order | The order is hash-defined in C++ and not part of the API; emulating libstdc++'s `_Hash_bytes` and bucket growth is out of scope. Output is semantically equal; tests of these outputs compare parsed documents (`test_utils::json_equality`). Outputs written with the rapidjson writer (Valhalla route JSON, matrix, isochrone, locate, height, status, expansion) keep the C++ byte order |
| Isochrone GeoTIFF fields | libtiff writes only what valhalla sets: no XResolution/YResolution/ResolutionUnit, no ExtraSamples for the second band | Adds XResolution = YResolution = 1/1, ResolutionUnit = 1 (none) and, with two bands, ExtraSamples = [0] | TIFF 6.0 requires the resolution fields for grayscale images and ExtraSamples for samples beyond the photometric channels (libtiff warns on every read of the C++ file). Pixel data, GeoKeys, scale and tiepoint are unchanged. GTRasterTypeGeoKey stays absent as in C++ (GeoTIFF 1.1 recommends but does not require it) |
| odin locale data | The host C library's locales via `std::locale` (glibc or macOS libc) | A table generated from glibc 2.39 `localedata/locales` (Ubuntu 24.04, the upstream CI image) for all 35 narrative locales, `LC_NUMERIC` narrowed as libstdc++ 13 does (U+202F to space; empty separator or `grouping -1` disables grouping) | Same output on every platform, equal to upstream CI. Differs from C++ on hosts with another glibc version or macOS |
| `GraphReader::set_interrupt` | One reader per worker thread, so the interrupt is that worker's | A reader may be shared by actors (see the next row); the interrupt is stored per calling thread and carried into the IO task (`tile_store::interrupt`) | Keeps the C++ per-request semantics without per-thread readers. Fetches a request makes from other threads (e.g. rayon) are not interruptible. Test: `tile-store/tests/http_tiles.rs` `interrupt_is_per_request` |
| `valhalla_service` graph readers and `mjolnir.max_concurrent_reader_users` | Each loki/thor worker thread owns a `GraphReader`, each with its own tile cache and a curl pool of `max_concurrent_reader_users` transfers, so a service allows threads × that many remote fetches at once | A loaded `mjolnir.tile_extract` gets a reader per actor, as in C++, with the plain `max_concurrent_reader_users`; the readers share the mmap'd extract, the incident watcher and the shortcut recovery cache (`GraphReader::sibling`). `tile_dir`, `tile_url` and `tile_store` get one reader shared by the `concurrency` actors, with `max_concurrent_reader_users` × concurrency transfer slots (`service::run::shared_reader_config`). `httpd.service.graph_reader_per_actor: true`/`false` forces either; per-actor readers of a remote source each resolve their own store with the plain value. One-shot mode keeps the plain value. An unset key keeps the tile store's default (64) | Over the extract the page cache holds the tiles once, and per-actor caches remove contention on shared tile state (see PERFORMANCE.md, "The HTTP request path"). Over a directory or remote store a shared cache keeps memory and downloads from being multiplied by the actor count; multiplying the slots keeps the C++ fetch concurrency. Otherwise the `valhalla_build_config` default of 1 would queue every remote fetch of the process behind one slot. Tests: `service` `run::tests::shared_reader_users_scale_with_concurrency`, `tests/real_tiles.rs` `reader_per_actor_for_tile_extract_only` |
| `ComplexRestriction` time fields without a time domain (`restrictionbuilder`) | `ComplexRestriction()` leaves the `begin_*`/`end_*`/`dow`/`dt_type` bitfields uninitialized; `CreateComplexRestriction` sets them only when the restriction has a time domain, so restrictions with `has_dt = 0` serialize stack contents (seen as `dow = 0x7c`, `begin_mins = 51`, `end_mins = 63` on levels 0 and 1) | Zero | Undefined behaviour in C++ with no defined value to match; readers ignore these fields when `has_dt = 0`, so routing is identical. Tiles differ from C++ in those bits and therefore in the header checksum |
| Build threads (`mjolnir.concurrency`) | Each tool reads `mjolnir.concurrency` (default: hardware threads), overridden by `-j` | `-j N` sizes rayon's global pool for every stage; without it `RAYON_NUM_THREADS`, else all cores. A `mjolnir.concurrency` in the config is ignored with a warning | One process-wide pool instead of a pool per stage. Output does not depend on the thread count (`cargo xtask determinism`), so the setting only trades memory for speed and belongs on the command line |

## New Rust-only crates (Wave 0)

| Crate | Purpose | Status | Tests |
|---|---|---|---|
| `errors` | `ValhallaError` mirroring `src/exceptions.cc` (codes, HTTP status, messages, OSRM error) | ported | unit tests |
| `json` | `baldr/json.h` DOM and a rapidjson-compatible `Writer` (Grisu2 `dtoa`, `SetMaxDecimalPlaces`) | verified | `json.rs`, `rapidjson_writer.rs` (rapidjson's own dtoa/writer cases) |
| `config` | boost ptree-style dotted access over JSON config | verified | `configuration.rs` |
| `worker` | `src/worker.cc` + `src/proto_conversions.cc`: ParseApi, enum tables, service helpers, statsd | verified | `parse_request.rs`, `hierarchylimits.rs`, `statsd.rs` |
| `service` | the HTTP service replacing prime_server (`valhalla_service`), with tracing spans and optional OTLP export (`docs/OBSERVABILITY.md`) | ported | `http.rs`, `loki_service.rs`, `skadi_service.rs`, `real_tiles.rs` |
| `tile-store` | `TileSource`/`AsyncTileSource`, `TileKey`, `StoreError`, `DirSource`, `TarSource`, tile caches, `LayeredSource`, `mjolnir.*` resolution; remote backends behind features `http`, `s3`, `gcs`, `azure` (default build is local-only) | ported | `dir_source.rs`, `tar.rs`, `cache.rs`, `equivalence.rs`, `http_tiles.rs`, `http_faults.rs`, `object.rs` |
| `graph-reader` | `baldr::GraphReader` (`graph_reader::GraphReader`) over `tile-store`: tile caches, every graph helper of `graphreader.h`, shortcut recovery, incidents, connectivity map, `merge`; own crate because `tile-store` depends on `baldr` | verified | `graphreader.rs`, `reader_graph.rs`, `recover_shortcut.rs`, `incident_loading.rs`, `tar_index.rs` |

## Removed Gemini modules (Wave 0)

`baldr::{reader, double_bucket_queue, tile_header, constants}`, `sif::{auto,bicycle,pedestrian}_costing`, `sif::cost_factory`, and all of `loki/src/*` and `thor/src/*` were stubs built on the old 8-byte `DirectedEdge` and `CostModel(&EdgeLabel)` shapes. They are deleted; the matching C++ rows stay `missing`.

