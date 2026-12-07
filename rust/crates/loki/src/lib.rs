// Valhalla loki — Location correlation: lat/lng → graph edges.
//
// Migrated from the C++ `valhalla/loki/` module.
//
// Pipeline role: first phase of the request pipeline.
// Input: raw (lat,lon) coordinates from the API request.
// Output: `Location.correlation` — each input point correlated to one or more
//         directed edges in the routing graph with distances, headings, and
//         reachability information.
//
// See `docs/docs/contributing/architecture/loki/` for detailed architecture.

// Stub sif module — the full SIF costing module lives in its own crate
// (crates/sif/). Linear cost factors reference these types but the
// implementation is stubbed until Thor is ported.
pub mod sif {
    #[derive(Debug, Clone)]
    pub struct mode_costing_t;
    #[derive(Debug, Clone, Copy)]
    pub enum TravelMode {
        Drive,
        Walk,
        Bicycle,
    }
}

pub mod linear_cost_factors;
pub mod node_search;
pub mod polygon_search;
pub mod reach;
pub mod search;
pub mod tiles;
pub mod worker;

// Re-export key types at crate root for convenience.
pub use node_search::{edges_in_bbox, nodes_in_bbox};
pub use reach::Reach;
pub use search::{Candidate, Search};
