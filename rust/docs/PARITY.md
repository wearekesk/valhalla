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
| `src/baldr/accessrestriction.cc` | 123 | | missing | | |
| `src/baldr/admin.cc` | 116 | | missing | | |
| `src/baldr/attributes_controller.cc` | 300 | | missing | | |
| `src/baldr/boundingcircle.cc` | 168 | | missing | | |
| `src/baldr/compression_utils.cc` | 125 | | missing | | |
| `src/baldr/connectivity_map.cc` | 261 | | missing | | |
| `src/baldr/curler.cc` | 275 | | missing | | |
| `src/baldr/datetime.cc` | 981 | | missing | | |
| `src/baldr/directededge.cc` | 647 | | missing | | |
| `src/baldr/edgeinfo.cc` | 653 | | missing | | |
| `src/baldr/edgetracker.cc` | 36 | | missing | | |
| `src/baldr/graphid.cc` | 145 | | missing | | |
| `src/baldr/graphreader.cc` | 1171 | | missing | | |
| `src/baldr/graphtile.cc` | 1215 | | missing | | |
| `src/baldr/graphtileheader.cc` | 84 | | missing | | |
| `src/baldr/incident_singleton.h` | 385 | | missing | | |
| `src/baldr/laneconnectivity.cc` | 91 | | missing | | |
| `src/baldr/merge.cc` | 284 | | missing | | |
| `src/baldr/nodeinfo.cc` | 281 | | missing | | |
| `src/baldr/predictedspeeds.cc` | 118 | | missing | | |
| `src/baldr/shortcut_recovery.h` | 241 | | missing | | |
| `src/baldr/streetname.cc` | 66 | | missing | | |
| `src/baldr/streetname_us.cc` | 61 | | missing | | |
| `src/baldr/streetnames.cc` | 172 | | missing | | |
| `src/baldr/streetnames_factory.cc` | 33 | | missing | | |
| `src/baldr/streetnames_us.cc` | 123 | | missing | | |
| `src/baldr/tilehierarchy.cc` | 141 | | missing | | |
| `src/baldr/timedomain.cc` | 160 | | missing | | |
| `src/baldr/transitdeparture.cc` | 164 | | missing | | |
| `src/baldr/transitroute.cc` | 62 | | missing | | |
| `src/baldr/transitschedule.cc` | 37 | | missing | | |
| `src/baldr/transittransfer.cc` | 53 | | missing | | |
| `src/baldr/turn.cc` | 55 | | missing | | |
| `src/baldr/tz_alt.cpp` | 4153 | | missing | | |
| `src/baldr/verbal_text_formatter.cc` | 95 | | missing | | |
| `src/baldr/verbal_text_formatter_factory.cc` | 25 | | missing | | |
| `src/baldr/verbal_text_formatter_us.cc` | 262 | | missing | | |
| `src/baldr/verbal_text_formatter_us_co.cc` | 26 | | missing | | |
| `src/baldr/verbal_text_formatter_us_tx.cc` | 31 | | missing | | |
| `valhalla/baldr/accessrestriction.h` | 96 | | missing | | |
| `valhalla/baldr/admin.h` | 74 | | missing | | |
| `valhalla/baldr/admininfo.h` | 90 | | missing | | |
| `valhalla/baldr/attributes_controller.h` | 288 | | missing | | |
| `valhalla/baldr/boundingcircle.h` | 91 | | missing | | |
| `valhalla/baldr/complexrestriction.h` | 246 | | missing | | |
| `valhalla/baldr/compression_utils.h` | 31 | | missing | | |
| `valhalla/baldr/conditional_speed_limit.h` | 20 | | missing | | |
| `valhalla/baldr/connectivity_map.h` | 87 | | missing | | |
| `valhalla/baldr/curl_tilegetter.h` | 83 | | missing | | |
| `valhalla/baldr/curler.h` | 135 | | missing | | |
| `valhalla/baldr/datetime.h` | 349 | | missing | | |
| `valhalla/baldr/directededge.h` | 1319 | | missing | | |
| `valhalla/baldr/double_bucket_queue.h` | 270 | | missing | | |
| `valhalla/baldr/edgeinfo.h` | 383 | | missing | | |
| `valhalla/baldr/edgetracker.h` | 84 | | missing | | |
| `valhalla/baldr/graphconstants.h` | 894 | | missing | | |
| `valhalla/baldr/graphid.h` | 286 | | missing | | |
| `valhalla/baldr/graphmemory.h` | 21 | | missing | | |
| `valhalla/baldr/graphreader.h` | 1056 | | missing | | |
| `valhalla/baldr/graphtile.h` | 1126 | | missing | | |
| `valhalla/baldr/graphtileheader.h` | 763 | | missing | | |
| `valhalla/baldr/graphtileptr.h` | 20 | | missing | | |
| `valhalla/baldr/json.h` | 238 | | missing | | |
| `valhalla/baldr/landmark.h` | 155 | | missing | | |
| `valhalla/baldr/laneconnectivity.h` | 111 | | missing | | |
| `valhalla/baldr/location.h` | 73 | | missing | | |
| `valhalla/baldr/merge.h` | 144 | | missing | | |
| `valhalla/baldr/nodeinfo.h` | 552 | | missing | | |
| `valhalla/baldr/nodetransition.h` | 57 | | missing | | |
| `valhalla/baldr/openlr.h` | 453 | | missing | | |
| `valhalla/baldr/predictedspeeds.h` | 103 | | missing | | |
| `valhalla/baldr/rapidjson_fwd.h` | 22 | | missing | | |
| `valhalla/baldr/rapidjson_utils.h` | 391 | | missing | | |
| `valhalla/baldr/sign.h` | 121 | | missing | | |
| `valhalla/baldr/signinfo.h` | 115 | | missing | | |
| `valhalla/baldr/streetname.h` | 70 | | missing | | |
| `valhalla/baldr/streetname_us.h` | 44 | | missing | | |
| `valhalla/baldr/streetnames.h` | 49 | | missing | | |
| `valhalla/baldr/streetnames_factory.h` | 29 | | missing | | |
| `valhalla/baldr/streetnames_us.h` | 39 | | missing | | |
| `valhalla/baldr/tilegetter.h` | 92 | | missing | | |
| `valhalla/baldr/tilehierarchy.h` | 110 | | missing | | |
| `valhalla/baldr/time_info.h` | 278 | | missing | | |
| `valhalla/baldr/timedomain.h` | 343 | | missing | | |
| `valhalla/baldr/traffictile.h` | 228 | | missing | | |
| `valhalla/baldr/transitdeparture.h` | 226 | | missing | | |
| `valhalla/baldr/transitroute.h` | 140 | | missing | | |
| `valhalla/baldr/transitschedule.h` | 93 | | missing | | |
| `valhalla/baldr/transitstop.h` | 83 | | missing | | |
| `valhalla/baldr/transittransfer.h` | 65 | | missing | | |
| `valhalla/baldr/turn.h` | 51 | | missing | | |
| `valhalla/baldr/turnlanes.h` | 212 | | missing | | |
| `valhalla/baldr/verbal_text_formatter.h` | 69 | | missing | | |
| `valhalla/baldr/verbal_text_formatter_factory.h` | 37 | | missing | | |
| `valhalla/baldr/verbal_text_formatter_us.h` | 72 | | missing | | |
| `valhalla/baldr/verbal_text_formatter_us_co.h` | 31 | | missing | | |
| `valhalla/baldr/verbal_text_formatter_us_tx.h` | 47 | | missing | | |

## sif (25 files, 12024 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/sif/autocost.cc` | 1366 | | missing | | |
| `src/sif/bicyclecost.cc` | 1116 | | missing | | |
| `src/sif/dynamiccost.cc` | 743 | | missing | | |
| `src/sif/motorcyclecost.cc` | 857 | | missing | | |
| `src/sif/motorscootercost.cc` | 846 | | missing | | |
| `src/sif/nocost.cc` | 232 | | missing | | |
| `src/sif/pedestriancost.cc` | 1245 | | missing | | |
| `src/sif/recost.cc` | 154 | | missing | | |
| `src/sif/transitcost.cc` | 800 | | missing | | |
| `src/sif/truckcost.cc` | 966 | | missing | | |
| `valhalla/sif/autocost.h` | 72 | | missing | | |
| `valhalla/sif/bicyclecost.h` | 32 | | missing | | |
| `valhalla/sif/costconstants.h` | 189 | | missing | | |
| `valhalla/sif/costfactory.h` | 141 | | missing | | |
| `valhalla/sif/dynamiccost.h` | 1804 | | missing | | |
| `valhalla/sif/edgelabel.h` | 1061 | | missing | | |
| `valhalla/sif/hierarchylimits.h` | 79 | | missing | | |
| `valhalla/sif/motorcyclecost.h` | 34 | | missing | | |
| `valhalla/sif/motorscootercost.h` | 34 | | missing | | |
| `valhalla/sif/nocost.h` | 33 | | missing | | |
| `valhalla/sif/osrm_car_duration.h` | 80 | | missing | | |
| `valhalla/sif/pedestriancost.h` | 34 | | missing | | |
| `valhalla/sif/recost.h` | 42 | | missing | | |
| `valhalla/sif/transitcost.h` | 32 | | missing | | |
| `valhalla/sif/truckcost.h` | 32 | | missing | | |

## skadi (4 files, 892 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/skadi/sample.cc` | 652 | | missing | | |
| `src/skadi/util.cc` | 79 | | missing | | |
| `valhalla/skadi/sample.h` | 120 | | missing | | |
| `valhalla/skadi/util.h` | 41 | | missing | | |

## mjolnir (107 files, 42445 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/mjolnir/add_predicted_speeds.cc` | 425 | | missing | | |
| `src/mjolnir/admin.cc` | 494 | | missing | | |
| `src/mjolnir/adminbuilder.cc` | 811 | | missing | | |
| `src/mjolnir/areabuilder.cc` | 794 | | missing | | |
| `src/mjolnir/bssbuilder.cc` | 709 | | missing | | |
| `src/mjolnir/complexrestrictionbuilder.cc` | 64 | | missing | | |
| `src/mjolnir/convert_transit.cc` | 1303 | | missing | | |
| `src/mjolnir/countryaccess.cc` | 221 | | missing | | |
| `src/mjolnir/dataquality.cc` | 119 | | missing | | |
| `src/mjolnir/directededgebuilder.cc` | 186 | | missing | | |
| `src/mjolnir/edgeinfobuilder.cc` | 175 | | missing | | |
| `src/mjolnir/elevationbuilder.cc` | 542 | | missing | | |
| `src/mjolnir/ferry_connections.cc` | 452 | | missing | | |
| `src/mjolnir/graphbuilder.cc` | 2405 | | missing | | |
| `src/mjolnir/graphenhancer.cc` | 1474 | | missing | | |
| `src/mjolnir/graphfilter.cc` | 1215 | | missing | | |
| `src/mjolnir/graphtilebuilder.cc` | 1550 | | missing | | |
| `src/mjolnir/graphvalidator.cc` | 681 | | missing | | |
| `src/mjolnir/hierarchybuilder.cc` | 676 | | missing | | |
| `src/mjolnir/idtable.h` | 109 | | missing | | |
| `src/mjolnir/ingest_transit.cc` | 1038 | | missing | | |
| `src/mjolnir/landmarks.cc` | 570 | | missing | | |
| `src/mjolnir/linkclassification.cc` | 937 | | missing | | |
| `src/mjolnir/luatagtransform.cc` | 139 | | missing | | |
| `src/mjolnir/node_expander.cc` | 74 | | missing | | |
| `src/mjolnir/osmaccessrestriction.cc` | 55 | | missing | | |
| `src/mjolnir/osmdata.cc` | 799 | | missing | | |
| `src/mjolnir/osmrestriction.cc` | 117 | | missing | | |
| `src/mjolnir/osmway.cc` | 1209 | | missing | | |
| `src/mjolnir/pbfadminparser.cc` | 195 | | missing | | |
| `src/mjolnir/pbfgraphparser.cc` | 5567 | | missing | | |
| `src/mjolnir/restrictionbuilder.cc` | 804 | | missing | | |
| `src/mjolnir/scoped_timer.h` | 45 | | missing | | |
| `src/mjolnir/servicedays.cc` | 145 | | missing | | |
| `src/mjolnir/shortcutbuilder.cc` | 805 | | missing | | |
| `src/mjolnir/speed_assigner.h` | 365 | | missing | | |
| `src/mjolnir/sqlite3.cc` | 94 | | missing | | |
| `src/mjolnir/statistics.cc` | 518 | | missing | | |
| `src/mjolnir/statistics.h` | 356 | | missing | | |
| `src/mjolnir/statistics_database.cc` | 821 | | missing | | |
| `src/mjolnir/timeparsing.cc` | 677 | | missing | | |
| `src/mjolnir/transitbuilder.cc` | 637 | | missing | | |
| `src/mjolnir/util.cc` | 1013 | | missing | | |
| `src/mjolnir/valhalla_add_elevation.cc` | 135 | | missing | | |
| `src/mjolnir/valhalla_add_landmarks.cc` | 47 | | missing | | |
| `src/mjolnir/valhalla_add_predicted_traffic.cc` | 61 | | missing | | |
| `src/mjolnir/valhalla_assign_speeds.cc` | 153 | | missing | | |
| `src/mjolnir/valhalla_benchmark_admins.cc` | 209 | | missing | | |
| `src/mjolnir/valhalla_build_admins.cc` | 56 | | missing | | |
| `src/mjolnir/valhalla_build_connectivity.cc` | 145 | | missing | | |
| `src/mjolnir/valhalla_build_landmarks.cc` | 55 | | missing | | |
| `src/mjolnir/valhalla_build_statistics.cc` | 602 | | missing | | |
| `src/mjolnir/valhalla_build_tiles.cc` | 103 | | missing | | |
| `src/mjolnir/valhalla_convert_transit.cc` | 64 | | missing | | |
| `src/mjolnir/valhalla_ingest_transit.cc` | 53 | | missing | | |
| `src/mjolnir/valhalla_query_transit.cc` | 459 | | missing | | |
| `src/mjolnir/valhalla_validate_transit.cc` | 74 | | missing | | |
| `src/mjolnir/valhalla_ways_to_edges.cc` | 64 | | missing | | |
| `src/mjolnir/validatetransit.cc` | 566 | | missing | | |
| `src/mjolnir/way_edges_processor.cc` | 70 | | missing | | |
| `valhalla/mjolnir/add_predicted_speeds.h` | 29 | | missing | | |
| `valhalla/mjolnir/admin.h` | 167 | | missing | | |
| `valhalla/mjolnir/adminbuilder.h` | 14 | | missing | | |
| `valhalla/mjolnir/adminconstants.h` | 277 | | missing | | |
| `valhalla/mjolnir/areabuilder.h` | 37 | | missing | | |
| `valhalla/mjolnir/bssbuilder.h` | 29 | | missing | | |
| `valhalla/mjolnir/complexrestrictionbuilder.h` | 213 | | missing | | |
| `valhalla/mjolnir/convert_transit.h` | 22 | | missing | | |
| `valhalla/mjolnir/countryaccess.h` | 50 | | missing | | |
| `valhalla/mjolnir/dataquality.h` | 99 | | missing | | |
| `valhalla/mjolnir/directededgebuilder.h` | 60 | | missing | | |
| `valhalla/mjolnir/edgeinfobuilder.h` | 147 | | missing | | |
| `valhalla/mjolnir/elevationbuilder.h` | 31 | | missing | | |
| `valhalla/mjolnir/ferry_connections.h` | 68 | | missing | | |
| `valhalla/mjolnir/graphbuilder.h` | 145 | | missing | | |
| `valhalla/mjolnir/graphenhancer.h` | 30 | | missing | | |
| `valhalla/mjolnir/graphfilter.h` | 24 | | missing | | |
| `valhalla/mjolnir/graphtilebuilder.h` | 706 | | missing | | |
| `valhalla/mjolnir/graphvalidator.h` | 25 | | missing | | |
| `valhalla/mjolnir/hierarchybuilder.h` | 29 | | missing | | |
| `valhalla/mjolnir/hilbert.h` | 59 | | missing | | |
| `valhalla/mjolnir/ingest_transit.h` | 54 | | missing | | |
| `valhalla/mjolnir/landmarks.h` | 100 | | missing | | |
| `valhalla/mjolnir/linkclassification.h` | 23 | | missing | | |
| `valhalla/mjolnir/luatagtransform.h` | 44 | | missing | | |
| `valhalla/mjolnir/node_expander.h` | 255 | | missing | | |
| `valhalla/mjolnir/osmaccess.h` | 234 | | missing | | |
| `valhalla/mjolnir/osmaccessrestriction.h` | 101 | | missing | | |
| `valhalla/mjolnir/osmadmindata.h` | 66 | | missing | | |
| `valhalla/mjolnir/osmdata.h` | 182 | | missing | | |
| `valhalla/mjolnir/osmlinguistic.h` | 94 | | missing | | |
| `valhalla/mjolnir/osmnode.h` | 512 | | missing | | |
| `valhalla/mjolnir/osmnodelinguistic.h` | 346 | | missing | | |
| `valhalla/mjolnir/osmrestriction.h` | 181 | | missing | | |
| `valhalla/mjolnir/osmway.h` | 2757 | | missing | | |
| `valhalla/mjolnir/pbfadminparser.h` | 29 | | missing | | |
| `valhalla/mjolnir/pbfgraphparser.h` | 89 | | missing | | |
| `valhalla/mjolnir/restrictionbuilder.h` | 28 | | missing | | |
| `valhalla/mjolnir/servicedays.h` | 71 | | missing | | |
| `valhalla/mjolnir/shortcutbuilder.h` | 23 | | missing | | |
| `valhalla/mjolnir/sqlite3.h` | 44 | | missing | | |
| `valhalla/mjolnir/timeparsing.h` | 13 | | missing | | |
| `valhalla/mjolnir/transitbuilder.h` | 36 | | missing | | |
| `valhalla/mjolnir/uniquenames.h` | 86 | | missing | | |
| `valhalla/mjolnir/util.h` | 425 | | missing | | |
| `valhalla/mjolnir/validatetransit.h` | 60 | | missing | | |
| `valhalla/mjolnir/way_edges_processor.h` | 30 | | missing | | |

## loki (24 files, 7582 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/loki/height_action.cc` | 92 | | missing | | |
| `src/loki/isochrone_action.cc` | 82 | | missing | | |
| `src/loki/linear_cost_factors.cc` | 184 | | missing | | |
| `src/loki/locate_action.cc` | 49 | | missing | | |
| `src/loki/matrix_action.cc` | 163 | | missing | | |
| `src/loki/node_search.cc` | 469 | | missing | | |
| `src/loki/polygon_search.cc` | 475 | | missing | | |
| `src/loki/reach.cc` | 252 | | missing | | |
| `src/loki/route_action.cc` | 184 | | missing | | |
| `src/loki/search.cc` | 1214 | | missing | | |
| `src/loki/status_action.cc` | 78 | | missing | | |
| `src/loki/street_name.cc` | 290 | | missing | | |
| `src/loki/tile_action.cc` | 950 | | missing | | |
| `src/loki/trace_route_action.cc` | 249 | | missing | | |
| `src/loki/transit_available_action.cc` | 48 | | missing | | |
| `src/loki/worker.cc` | 656 | | missing | | |
| `valhalla/loki/linear_cost_factors.h` | 35 | | missing | | |
| `valhalla/loki/node_search.h` | 32 | | missing | | |
| `valhalla/loki/polygon_search.h` | 27 | | missing | | |
| `valhalla/loki/reach.h` | 107 | | missing | | |
| `valhalla/loki/search.h` | 54 | | missing | | |
| `valhalla/loki/street_name.h` | 39 | | missing | | |
| `valhalla/loki/tiles.h` | 1712 | | missing | | |
| `valhalla/loki/worker.h` | 141 | | missing | | |

## thor (46 files, 18145 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/thor/alternates.cc` | 199 | | missing | | |
| `src/thor/bidirectional_astar.cc` | 1549 | | missing | | |
| `src/thor/centroid.cc` | 261 | | missing | | |
| `src/thor/costmatrix.cc` | 1463 | | missing | | |
| `src/thor/dijkstras.cc` | 1007 | | missing | | |
| `src/thor/expansion_action.cc` | 231 | | missing | | |
| `src/thor/isochrone.cc` | 346 | | missing | | |
| `src/thor/isochrone_action.cc` | 52 | | missing | | |
| `src/thor/map_matcher.cc` | 307 | | missing | | |
| `src/thor/matrix_action.cc` | 167 | | missing | | |
| `src/thor/multimodal_astar.cc` | 620 | | missing | | |
| `src/thor/multimodal_transit.cc` | 838 | | missing | | |
| `src/thor/optimized_route_action.cc` | 76 | | missing | | |
| `src/thor/optimizer.cc` | 196 | | missing | | |
| `src/thor/route_action.cc` | 780 | | missing | | |
| `src/thor/route_matcher.cc` | 586 | | missing | | |
| `src/thor/status_action.cc` | 16 | | missing | | |
| `src/thor/timedistancebssmatrix.cc` | 558 | | missing | | |
| `src/thor/timedistancematrix.cc` | 629 | | missing | | |
| `src/thor/trace_attributes_action.cc` | 102 | | missing | | |
| `src/thor/trace_route_action.cc` | 465 | | missing | | |
| `src/thor/triplegbuilder.cc` | 2339 | | missing | | |
| `src/thor/triplegbuilder_utils.h` | 359 | | missing | | |
| `src/thor/unidirectional_astar.cc` | 932 | | missing | | |
| `src/thor/worker.cc` | 375 | | missing | | |
| `valhalla/thor/alternates.h` | 23 | | missing | | |
| `valhalla/thor/astarheuristic.h` | 88 | | missing | | |
| `valhalla/thor/bidirectional_astar.h` | 311 | | missing | | |
| `valhalla/thor/centroid.h` | 182 | | missing | | |
| `valhalla/thor/costmatrix.h` | 315 | | missing | | |
| `valhalla/thor/dijkstras.h` | 288 | | missing | | |
| `valhalla/thor/edgestatus.h` | 178 | | missing | | |
| `valhalla/thor/isochrone.h` | 129 | | missing | | |
| `valhalla/thor/map_matcher.h` | 45 | | missing | | |
| `valhalla/thor/matrixalgorithm.h` | 285 | | missing | | |
| `valhalla/thor/multimodal_astar.h` | 172 | | missing | | |
| `valhalla/thor/multimodal_transit.h` | 214 | | missing | | |
| `valhalla/thor/optimizer.h` | 151 | | missing | | |
| `valhalla/thor/pathalgorithm.h` | 216 | | missing | | |
| `valhalla/thor/pathinfo.h` | 64 | | missing | | |
| `valhalla/thor/route_matcher.h` | 60 | | missing | | |
| `valhalla/thor/timedistancebssmatrix.h` | 257 | | missing | | |
| `valhalla/thor/timedistancematrix.h` | 281 | | missing | | |
| `valhalla/thor/triplegbuilder.h` | 64 | | missing | | |
| `valhalla/thor/unidirectional_astar.h` | 217 | | missing | | |
| `valhalla/thor/worker.h` | 152 | | missing | | |

## meili (27 files, 5476 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/meili/candidate_search.cc` | 263 | | missing | | |
| `src/meili/config.cc` | 112 | | missing | | |
| `src/meili/geometry_helpers.cc` | 99 | | missing | | |
| `src/meili/map_matcher.cc` | 901 | | missing | | |
| `src/meili/map_matcher_factory.cc` | 93 | | missing | | |
| `src/meili/match_route.cc` | 280 | | missing | | |
| `src/meili/routing.cc` | 637 | | missing | | |
| `src/meili/topk_search.cc` | 144 | | missing | | |
| `src/meili/transition_cost_model.cc` | 155 | | missing | | |
| `src/meili/viterbi_search.cc` | 621 | | missing | | |
| `valhalla/meili/candidate_search.h` | 90 | | missing | | |
| `valhalla/meili/config.h` | 76 | | missing | | |
| `valhalla/meili/emission_cost_model.h` | 51 | | missing | | |
| `valhalla/meili/geometry_helpers.h` | 22 | | missing | | |
| `valhalla/meili/grid_range_query.h` | 141 | | missing | | |
| `valhalla/meili/grid_traversal.h` | 186 | | missing | | |
| `valhalla/meili/map_matcher.h` | 142 | | missing | | |
| `valhalla/meili/map_matcher_factory.h` | 62 | | missing | | |
| `valhalla/meili/match_result.h` | 166 | | missing | | |
| `valhalla/meili/measurement.h` | 86 | | missing | | |
| `valhalla/meili/priority_queue.h` | 59 | | missing | | |
| `valhalla/meili/routing.h` | 370 | | missing | | |
| `valhalla/meili/state.h` | 199 | | missing | | |
| `valhalla/meili/stateid.h` | 69 | | missing | | |
| `valhalla/meili/topk_search.h` | 170 | | missing | | |
| `valhalla/meili/transition_cost_model.h` | 96 | | missing | | |
| `valhalla/meili/viterbi_search.h` | 186 | | missing | | |

## odin (26 files, 18557 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/odin/directionsbuilder.cc` | 443 | | missing | | |
| `src/odin/enhancedtrippath.cc` | 1976 | | missing | | |
| `src/odin/maneuver.cc` | 1570 | | missing | | |
| `src/odin/maneuversbuilder.cc` | 4097 | | missing | | |
| `src/odin/markup_formatter.cc` | 124 | | missing | | |
| `src/odin/narrative_builder_factory.cc` | 46 | | missing | | |
| `src/odin/narrative_dictionary.cc` | 626 | | missing | | |
| `src/odin/narrativebuilder.cc` | 4958 | | missing | | |
| `src/odin/sign.cc` | 62 | | missing | | |
| `src/odin/signs.cc` | 436 | | missing | | |
| `src/odin/transitrouteinfo.cc` | 58 | | missing | | |
| `src/odin/util.cc` | 262 | | missing | | |
| `src/odin/worker.cc` | 125 | | missing | | |
| `valhalla/odin/directionsbuilder.h` | 59 | | missing | | |
| `valhalla/odin/enhancedtrippath.h` | 897 | | missing | | |
| `valhalla/odin/maneuver.h` | 547 | | missing | | |
| `valhalla/odin/maneuversbuilder.h` | 336 | | missing | | |
| `valhalla/odin/markup_formatter.h` | 70 | | missing | | |
| `valhalla/odin/narrative_builder_factory.h` | 39 | | missing | | |
| `valhalla/odin/narrative_dictionary.h` | 660 | | missing | | |
| `valhalla/odin/narrativebuilder.h` | 765 | | missing | | |
| `valhalla/odin/sign.h` | 72 | | missing | | |
| `valhalla/odin/signs.h` | 144 | | missing | | |
| `valhalla/odin/transitrouteinfo.h` | 38 | | missing | | |
| `valhalla/odin/util.h` | 102 | | missing | | |
| `valhalla/odin/worker.h` | 45 | | missing | | |

## tyr (19 files, 7369 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/tyr/actor.cc` | 396 | | missing | | |
| `src/tyr/expansion_serializer.cc` | 99 | | missing | | |
| `src/tyr/height_serializer.cc` | 124 | | missing | | |
| `src/tyr/isochrone_serializer.cc` | 549 | | missing | | |
| `src/tyr/locate_serializer.cc` | 343 | | missing | | |
| `src/tyr/matrix_serializer.cc` | 321 | | missing | | |
| `src/tyr/route_serializer.cc` | 87 | | missing | | |
| `src/tyr/route_serializer_osrm.cc` | 2489 | | missing | | |
| `src/tyr/route_serializer_osrm.h` | 44 | | missing | | |
| `src/tyr/route_serializer_valhalla.cc` | 734 | | missing | | |
| `src/tyr/route_serializer_valhalla.h` | 13 | | missing | | |
| `src/tyr/route_summary_cache.cc` | 150 | | missing | | |
| `src/tyr/route_summary_cache.h` | 95 | | missing | | |
| `src/tyr/serializers.cc` | 582 | | missing | | |
| `src/tyr/trace_serializer.cc` | 750 | | missing | | |
| `src/tyr/transit_available_serializer.cc` | 37 | | missing | | |
| `valhalla/tyr/actor.h` | 234 | | missing | | |
| `valhalla/tyr/serializer_constants.h` | 24 | | missing | | |
| `valhalla/tyr/serializers.h` | 298 | | missing | | |

## top-level (19 files, 4398 lines)

| C++ file | Lines | Rust file | Status | Tests | Notes |
|---|---|---|---|---|---|
| `src/argparse_utils.h` | 77 | | missing | | |
| `src/config.cc` | 52 | | missing | | |
| `src/exceptions.cc` | 194 | | missing | | |
| `src/filesystem_utils.cc` | 68 | | missing | | |
| `src/proto_conversions.cc` | 478 | | missing | | |
| `src/valhalla_expand_bounding_box.cc` | 76 | | missing | | |
| `src/valhalla_export_edges.cc` | 338 | | missing | | |
| `src/valhalla_loki_worker.cc` | 24 | | missing | | |
| `src/valhalla_odin_worker.cc` | 24 | | missing | | |
| `src/valhalla_service.cc` | 260 | | missing | | |
| `src/valhalla_thor_worker.cc` | 24 | | missing | | |
| `src/worker.cc` | 1780 | | missing | | |
| `valhalla/config.h` | 48 | | missing | | |
| `valhalla/exceptions.h` | 51 | | missing | | |
| `valhalla/filesystem_utils.h` | 113 | | missing | | |
| `valhalla/macro.h` | 9 | | missing | | |
| `valhalla/proto_conversions.h` | 596 | | missing | | |
| `valhalla/valhalla.h` | 5 | | missing | | |
| `valhalla/worker.h` | 181 | | missing | | |
