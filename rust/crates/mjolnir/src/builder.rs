// GraphBuilder — converts OSM data to graph edges/nodes
// from valhalla/mjolnir/graphbuilder.h

use crate::parser::{OSMData, OSMWay, OSMWayNode};

/// Stub — the full implementation parses OSM ways, splits them at
/// intersections, creates DirectedEdges and NodeInfos, and builds
/// the tile structure.
pub struct GraphBuilder {
    /// OSM data being converted to graph.
    osm_data: OSMData,
}

impl GraphBuilder {
    /// Create a new GraphBuilder from OSM data.
    pub fn new(osm_data: OSMData) -> Self {
        Self { osm_data }
    }

    /// Build the graph — stub.
    pub fn build(&mut self) {
        // Full implementation:
        // 1. Iterate OSMData.ways
        // 2. Split ways at intersections → DirectedEdges
        // 3. Create NodeInfos for intersections
        // 4. Build GraphTile structures
    }

    /// Get the OSM ways.
    pub fn ways(&self) -> &[OSMWay] {
        &self.osm_data.ways
    }

    /// Get the OSM way nodes.
    pub fn way_nodes(&self) -> &[OSMWayNode] {
        &self.osm_data.way_nodes
    }
}
