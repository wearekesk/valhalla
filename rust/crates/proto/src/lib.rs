// Valhalla proto — Protobuf definitions for the routing engine API.
//
// Re-export all generated proto types.
// prost-build generates a single `valhalla.rs` when all files share the same package.

include!(concat!(env!("OUT_DIR"), "/valhalla.rs"));
