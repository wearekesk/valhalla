// Valhalla proto — Protobuf definitions for the routing engine API.
//
// Re-export all generated proto types.
// prost-build generates a single `valhalla.rs` when all files share the same package.

pub use generated::*;

// prost-generated code: its doc comments and accessors are not ours to fix.
#[allow(
    clippy::doc_markdown,
    clippy::must_use_candidate,
    clippy::struct_excessive_bools
)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/valhalla.rs"));

    /// `package valhalla.mjolnir` (`transit.proto`, `transit_fetch.proto`).
    pub mod mjolnir {
        include!(concat!(env!("OUT_DIR"), "/valhalla.mjolnir.rs"));
    }
}

pub mod lenient;
