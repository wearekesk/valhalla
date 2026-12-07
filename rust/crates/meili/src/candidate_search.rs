//! `valhalla/meili/candidate_search.h`, `src/meili/candidate_search.cc`: candidate edges near a
//! measurement, from a lazily built segment grid per tile bin.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use baldr::{GraphId, TileHierarchy};
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::util::Projector;
use midgard::{AABB2, LineSegment2, PointLL, Tiles};
use proto::{Correlation, Location, PathEdge};
use sif::CostPtr;
use sif::dynamic_cost::K_DISALLOW_SHORTCUT;

use crate::error::{Error, Result};
use crate::geometry_helpers;
use crate::grid_range_query::GridRangeQuery;
use crate::pbf::{LocationType, latlng};

/// `kSnapToNodeDistance` (meters)
const K_SNAP_TO_NODE_DISTANCE: f64 = 1.0;

/// `CandidateQuery`
pub trait CandidateQuery: Send + Sync {
    /// `Query(point, stop_type, sq_search_radius, costing)`: one `Location` per candidate, each
    /// correlated to the edge and/or its opposing edge.
    ///
    /// # Errors
    /// An invalid point.
    fn query(
        &self,
        point: &PointLL,
        stop_type: LocationType,
        sq_search_radius: f32,
        costing: Option<&CostPtr>,
    ) -> Result<Vec<Location>>;
}

/// `CandidateGridQuery::grid_t`
pub type Grid = GridRangeQuery<GraphId, PointLL>;

fn path_edge(edgeid: GraphId, dist: f64, point: &PointLL, sq_distance: f64) -> PathEdge {
    PathEdge {
        graph_id: edgeid.value,
        percent_along: dist,
        ll: Some(latlng(point.lng(), point.lat())),
        distance: sq_distance,
        begin_node: dist == 0.0,
        end_node: dist == 1.0,
        ..Default::default()
    }
}

/// `CandidateCollector::WithinSquaredDistance`
fn within_squared_distance(
    reader: &GraphReader,
    location: &PointLL,
    stop_type: LocationType,
    sq_search_radius: f32,
    edgeids: impl IntoIterator<Item = GraphId>,
    costing: Option<&CostPtr>,
) -> Vec<Location> {
    let sq_search_radius = f64::from(sq_search_radius);
    let mut candidates = Vec::new();
    let mut visited_nodes: HashSet<GraphId> = HashSet::new();
    let projector = Projector::new(location);
    let mut tile: Option<GraphTilePtr> = None;

    for edgeid in edgeids {
        if !edgeid.is_valid() {
            continue;
        }
        let Some(edge) = reader.directededge(edgeid, &mut tile) else {
            continue;
        };
        let Some(edge_tile) = tile.clone() else {
            continue;
        };

        let mut opp_tile = tile.clone();
        let (opp_edgeid, opp_edge) = reader.get_opposing_edge_with(edgeid, &mut opp_tile);
        if !opp_edgeid.is_valid() {
            continue;
        }
        let (Some(opp_edge), Some(opp_tile)) = (opp_edge, opp_tile) else {
            continue;
        };

        let Ok(edgeinfo) = edge_tile.edgeinfo(&edge) else {
            continue;
        };
        let shape = edgeinfo.lazy_shape();
        if shape.empty() {
            continue;
        }

        let mut point = PointLL::default();
        let mut sq_distance = 0.0f64;
        let mut offset = 0.0f64;
        let mut snapped_node = GraphId::INVALID;
        let mut correlated = Location {
            ll: Some(latlng(location.lng(), location.lat())),
            r#type: stop_type as i32,
            ..Default::default()
        };
        let mut path_edges: Vec<PathEdge> = Vec::new();

        let edge_included =
            costing.is_none_or(|c| c.allowed_edge(&edge, &edge_tile, edgeid, K_DISALLOW_SHORTCUT));
        if edge_included {
            let mut s = shape.clone();
            (point, sq_distance, _, offset) =
                geometry_helpers::project(&projector, &mut s, K_SNAP_TO_NODE_DISTANCE);
            if sq_distance <= sq_search_radius {
                let dist = if edge.forward() { offset } else { 1.0 - offset };
                if dist == 1.0 {
                    snapped_node = edge.endnode();
                } else if dist == 0.0 {
                    snapped_node = opp_edge.endnode();
                }
                path_edges.push(path_edge(edgeid, dist, &point, sq_distance));
            }
        }

        let oppedge_included = costing
            .is_none_or(|c| c.allowed_edge(&opp_edge, &opp_tile, opp_edgeid, K_DISALLOW_SHORTCUT));
        if oppedge_included {
            if !edge_included {
                let mut s = shape.clone();
                (point, sq_distance, _, offset) =
                    geometry_helpers::project(&projector, &mut s, K_SNAP_TO_NODE_DISTANCE);
            }
            if sq_distance <= sq_search_radius {
                let dist = if opp_edge.forward() {
                    offset
                } else {
                    1.0 - offset
                };
                if dist == 1.0 {
                    snapped_node = opp_edge.endnode();
                } else if dist == 0.0 {
                    snapped_node = edge.endnode();
                }
                path_edges.push(path_edge(opp_edgeid, dist, &point, sq_distance));
            }
        }

        if !path_edges.is_empty()
            && (!snapped_node.is_valid() || visited_nodes.insert(snapped_node))
        {
            correlated.correlation = Some(Correlation {
                edges: path_edges,
                ..Default::default()
            });
            candidates.push(correlated);
        }
    }
    candidates
}

/// `IndexBin`: add the shape segments of every edge in the tile bin to the grid.
fn index_bin(tile: &GraphTilePtr, bin_index: usize, reader: &GraphReader, grid: &mut Grid) {
    let Ok(edge_ids) = tile.get_bin(bin_index) else {
        return;
    };
    for &edge_id in edge_ids {
        let mut bin_tile = Some(tile.clone());
        if !reader.get_graph_tile_reuse(edge_id, &mut bin_tile) {
            continue;
        }
        let Some(bin_tile) = bin_tile else {
            continue;
        };
        let Ok(edge) = bin_tile.directededge(edge_id.id() as usize) else {
            continue;
        };
        let Ok(edgeinfo) = bin_tile.edgeinfo(edge) else {
            continue;
        };
        let mut shape = edgeinfo.lazy_shape();
        if shape.empty() {
            continue;
        }
        let Ok(mut v) = shape.pop() else {
            continue;
        };
        while !shape.empty() {
            let u = v;
            let Ok(next) = shape.pop() else {
                break;
            };
            v = next;
            grid.add_line_segment(&edge_id, &LineSegment2::new(u, v));
        }
    }
}

/// `CandidateGridQuery`: the grids are cached per bin and shared by every matcher of a factory.
pub struct CandidateGridQuery {
    reader: Arc<GraphReader>,
    bin_level: u8,
    cell_width: f32,
    cell_height: f32,
    grid_cache: Mutex<HashMap<i32, Arc<Grid>>>,
}

impl std::fmt::Debug for CandidateGridQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CandidateGridQuery")
            .field("bin_level", &self.bin_level)
            .field("cell_width", &self.cell_width)
            .field("cell_height", &self.cell_height)
            .field("size", &self.size())
            .finish_non_exhaustive()
    }
}

impl CandidateGridQuery {
    pub fn new(reader: Arc<GraphReader>, cell_width: f32, cell_height: f32) -> Self {
        let bin_level = TileHierarchy::levels().last().map_or(2, |l| l.level);
        Self {
            reader,
            bin_level,
            cell_width,
            cell_height,
            grid_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn reader(&self) -> &Arc<GraphReader> {
        &self.reader
    }

    /// The number of cached bin grids.
    pub fn size(&self) -> usize {
        self.grid_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    pub fn clear(&self) {
        self.grid_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    fn local_tiles() -> &'static Tiles<PointLL> {
        &TileHierarchy::levels()
            .last()
            .expect("the tile hierarchy has levels")
            .tiles
    }

    /// `GetGrid`: the bin's grid, built on first use; `None` when the tile is missing.
    fn get_grid(
        &self,
        bin_id: i32,
        tiles: &Tiles<PointLL>,
        bins: &Tiles<PointLL>,
    ) -> Option<Arc<Grid>> {
        if let Some(g) = self
            .grid_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&bin_id)
        {
            return Some(Arc::clone(g));
        }

        let ndiv = i32::from(tiles.nsubdivisions());
        let (row, col) = bins.get_row_column(bin_id);
        let tile_id = tiles.tile_id_col_row(col / ndiv, row / ndiv);
        let tileid = GraphId::new(tile_id as u32, u32::from(self.bin_level), 0);
        let tile = self.reader.get_graph_tile(tileid)?;

        let bin_row = row % ndiv;
        let bin_col = col % ndiv;
        let bin_index = (bin_row * ndiv) + bin_col;
        let bbox = TileHierarchy::get_graph_id_bounding_box(&tile.id()).unwrap_or_default();
        let mut grid = Grid::new(bbox, self.cell_width, self.cell_height);
        index_bin(&tile, bin_index as usize, &self.reader, &mut grid);
        let grid = Arc::new(grid);
        let mut cache = self
            .grid_cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Some(Arc::clone(cache.entry(bin_id).or_insert(grid)))
    }

    /// `RangeQuery`: the edges whose shape passes through the grid squares the range touches.
    /// Ordered by id (C++ returns an `unordered_set`, so candidate order is unspecified there).
    pub fn range_query(&self, range: &AABB2<PointLL>) -> BTreeSet<GraphId> {
        let tiles = Self::local_tiles();
        let bins = Tiles::new(&tiles.tile_bounds(), tiles.subdivision_size(), 1, true);
        let mut result = BTreeSet::new();
        for bin_id in bins.tile_list(range) {
            if let Some(grid) = self.get_grid(bin_id, tiles, &bins) {
                result.extend(grid.query(range));
            }
        }
        result
    }
}

impl CandidateQuery for CandidateGridQuery {
    fn query(
        &self,
        location: &PointLL,
        stop_type: LocationType,
        sq_search_radius: f32,
        costing: Option<&CostPtr>,
    ) -> Result<Vec<Location>> {
        if !location.is_valid() {
            return Err(Error::InvalidArgument("Expect a valid location".into()));
        }
        let range = midgard::util::expand_meters_point(location, sq_search_radius.sqrt())
            .map_err(|e| Error::InvalidArgument(e.to_string()))?;
        let edgeids = self.range_query(&range);
        Ok(within_squared_distance(
            &self.reader,
            location,
            stop_type,
            sq_search_radius,
            edgeids,
            costing,
        ))
    }
}
