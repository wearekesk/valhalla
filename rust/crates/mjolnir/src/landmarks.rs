//! Port of `src/mjolnir/landmarks.cc` (`valhalla_build_landmarks`, `valhalla_add_landmarks`).
//!
//! The C++ landmark database is a SpatiaLite table `landmarks(id, name, type, geom)`. Like the
//! admin and timezone databases of this port it is a FlatGeobuf file here: Point features with
//! the columns `id` (Long, the SQLite rowid: 1, 2, ... in insertion order), `name` (String) and
//! `type` (Int, the `LandmarkType` value). It is written when the writable database is dropped
//! (or [`LandmarkDatabase::flush`] is called) and loaded whole when opened read-only; queries
//! return rows in id order, which is the order of the C++ full-table scan.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use baldr::landmark::{Landmark, LandmarkType, string_to_landmark_type};
use baldr::{GraphId, TileHierarchy};
use flatgeobuf::{
    ColumnType, FallibleStreamingIterator, FgbCrs, FgbReader, FgbWriter, FgbWriterOptions,
    GeometryType,
};
use geozero::{ColumnValue, PropertyProcessor, ToGeo};
use graph_reader::GraphReader;
use loki::pbf::{LocationExt, SearchFilterExt};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;

pub const LANDMARKS_LAYER: &str = "landmarks";

/// a 25m radius used to associate edges to landmarks
const K_LANDMARK_RADIUS: u32 = 25;
/// a 75m search cutoff so landmarks a bit off the road (parking) are found
const K_LANDMARK_SEARCH_CUTOFF: f32 = 75.0;
/// a slight buffer added to landmark queries to avoid near misses due to precision
const K_LANDMARK_QUERY_BUFFER: f64 = 0.000_001;

fn fgb_err(path: &Path, e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(format!("flatgeobuf {}: {e}", path.display()))
}

/// `LandmarkDatabase`.
#[derive(Debug)]
pub struct LandmarkDatabase {
    path: PathBuf,
    read_only: bool,
    rows: Vec<Landmark>,
    dirty: bool,
}

#[derive(Default)]
struct RowProps {
    id: i64,
    name: String,
    type_: i64,
}

impl PropertyProcessor for RowProps {
    fn property(
        &mut self,
        _idx: usize,
        name: &str,
        v: &ColumnValue,
    ) -> geozero::error::Result<bool> {
        let int = |v: &ColumnValue| match v {
            ColumnValue::Int(x) => i64::from(*x),
            ColumnValue::Long(x) => *x,
            ColumnValue::UInt(x) => i64::from(*x),
            ColumnValue::Short(x) => i64::from(*x),
            ColumnValue::Byte(x) => i64::from(*x),
            ColumnValue::UByte(x) => i64::from(*x),
            _ => 0,
        };
        match name {
            "id" => self.id = int(v),
            "type" => self.type_ = int(v),
            "name" => {
                if let ColumnValue::String(s) = v {
                    self.name = (*s).to_string();
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

impl LandmarkDatabase {
    /// Opens (`read_only`) or creates (replacing any existing file) the database.
    pub fn new(db_name: impl AsRef<Path>, read_only: bool) -> Result<Self> {
        let path = db_name.as_ref().to_path_buf();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent).map_err(|_| {
                MjolnirError::Runtime(format!(
                    "Can't create parent directory {}",
                    parent.display()
                ))
            })?;
        }
        if !path.exists() {
            if read_only {
                return Err(MjolnirError::Runtime(
                    "Cannot open sqlite database in read-only mode if it does not exist".into(),
                ));
            }
        } else if !read_only {
            std::fs::remove_file(&path)
                .map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
            tracing::info!(
                "deleting existing landmark database {}, creating a new one",
                path.display()
            );
        }
        let mut db = Self {
            path,
            read_only,
            rows: Vec::new(),
            dirty: !read_only,
        };
        if read_only {
            db.load()?;
        }
        Ok(db)
    }

    fn load(&mut self) -> Result<()> {
        let path = self.path.clone();
        let file =
            File::open(&path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
        let reader = FgbReader::open(BufReader::new(file)).map_err(|e| fgb_err(&path, e))?;
        if reader.header().features_count() == 0 {
            return Ok(());
        }
        let mut iter = reader.select_all().map_err(|e| fgb_err(&path, e))?;
        while let Some(feature) = iter.next().map_err(|e| fgb_err(&path, e))? {
            let mut p = RowProps::default();
            geozero::FeatureProperties::process_properties(feature, &mut p)
                .map_err(|e| fgb_err(&path, e))?;
            let (lng, lat) = match feature.to_geo().map_err(|e| fgb_err(&path, e))? {
                geo_types::Geometry::Point(pt) => (pt.x(), pt.y()),
                _ => return Err(fgb_err(&path, "expected a point geometry")),
            };
            let type_ = LandmarkType::from_u8(p.type_ as u8)
                .ok_or_else(|| fgb_err(&path, format!("invalid landmark type {}", p.type_)))?;
            self.rows
                .push(Landmark::new(p.id, &p.name, type_, lng, lat));
        }
        self.rows.sort_by_key(|l| l.id);
        Ok(())
    }

    /// `insert_landmark`.
    pub fn insert_landmark(
        &mut self,
        name: &str,
        type_: LandmarkType,
        lng: f64,
        lat: f64,
    ) -> Result<()> {
        if self.read_only {
            return Err(MjolnirError::Runtime(
                "Sqlite database connection is read-only".into(),
            ));
        }
        let id = self.rows.len() as i64 + 1;
        self.rows.push(Landmark::new(id, name, type_, lng, lat));
        self.dirty = true;
        Ok(())
    }

    /// `get_landmarks_by_bbox`: landmarks covered by the closed box, in id order.
    pub fn get_landmarks_by_bbox(
        &self,
        minlng: f64,
        minlat: f64,
        maxlng: f64,
        maxlat: f64,
    ) -> Vec<Landmark> {
        self.rows
            .iter()
            .filter(|l| l.lng >= minlng && l.lng <= maxlng && l.lat >= minlat && l.lat <= maxlat)
            .cloned()
            .collect()
    }

    /// `get_landmarks_by_ids` (ids are truncated to `int` like the C++ query string).
    pub fn get_landmarks_by_ids(&self, pkeys: &[i64]) -> Vec<Landmark> {
        let wanted: std::collections::BTreeSet<i64> =
            pkeys.iter().map(|&k| i64::from(k as i32)).collect();
        self.rows
            .iter()
            .filter(|l| wanted.contains(&l.id))
            .cloned()
            .collect()
    }

    /// Writes the database file (done automatically on drop for a writable database).
    pub fn flush(&mut self) -> Result<()> {
        if self.read_only || !self.dirty {
            return Ok(());
        }
        let path = self.path.clone();
        let opts = FgbWriterOptions {
            write_index: true,
            detect_type: false,
            crs: FgbCrs {
                code: 4326,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut fgb = FgbWriter::create_with_options(LANDMARKS_LAYER, GeometryType::Point, opts)
            .map_err(|e| fgb_err(&path, e))?;
        fgb.add_column("id", ColumnType::Long, |_, _| {});
        fgb.add_column("name", ColumnType::String, |_, c| c.nullable = true);
        fgb.add_column("type", ColumnType::Int, |_, _| {});
        for l in &self.rows {
            let mut err = None;
            fgb.add_feature_geom(
                geo_types::Geometry::Point(geo_types::Point::new(l.lng, l.lat)),
                |w| {
                    for r in [
                        w.property(0, "id", &ColumnValue::Long(l.id)),
                        w.property(1, "name", &ColumnValue::String(&l.name)),
                        w.property(2, "type", &ColumnValue::Int(i32::from(l.type_ as u8))),
                    ] {
                        if let Err(e) = r {
                            err = Some(e);
                        }
                    }
                },
            )
            .map_err(|e| fgb_err(&path, e))?;
            if let Some(e) = err {
                return Err(fgb_err(&path, e));
            }
        }
        let file =
            File::create(&path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
        let mut out = BufWriter::new(file);
        fgb.write(&mut out).map_err(|e| fgb_err(&path, e))?;
        std::io::Write::flush(&mut out)
            .map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
        self.dirty = false;
        Ok(())
    }
}

impl Drop for LandmarkDatabase {
    fn drop(&mut self) {
        if let Err(e) = self.flush() {
            tracing::error!("landmark database write error: {e}");
        }
    }
}

/// `BuildLandmarkFromPBF`: stores every node with an `amenity` of a known landmark type.
/// `pt` is the `mjolnir` config (key `landmarks` is the database path).
pub fn build_landmark_from_pbf(pt: &config::Config, input_files: &[String]) -> Result<bool> {
    let db_name: String = pt.get_or("landmarks", String::new());
    let mut db = LandmarkDatabase::new(&db_name, false)?;
    tracing::info!("Parsing nodes and storing landmarks...");
    for file in input_files {
        let reader = osmpbf::ElementReader::from_path(file)
            .map_err(|e| MjolnirError::Runtime(format!("{file}: {e}")))?;
        let mut pending: Vec<(String, LandmarkType, f64, f64)> = Vec::new();
        let mut visit = |tags: &mut dyn Iterator<Item = (&str, &str)>, lon7: i32, lat7: i32| {
            let (mut amenity, mut name) = (String::new(), String::new());
            for (k, v) in tags {
                if k == "amenity" {
                    amenity = v.to_string();
                } else if k == "name" {
                    name = v.to_string();
                }
            }
            if !amenity.is_empty()
                && let Ok(t) = string_to_landmark_type(&amenity)
            {
                pending.push((name, t, f64::from(lon7) / 1e7, f64::from(lat7) / 1e7));
            }
        };
        reader
            .for_each(|el| match el {
                osmpbf::Element::Node(n) => {
                    visit(&mut n.tags(), n.decimicro_lon(), n.decimicro_lat());
                }
                osmpbf::Element::DenseNode(n) => {
                    visit(&mut n.tags(), n.decimicro_lon(), n.decimicro_lat());
                }
                _ => {}
            })
            .map_err(|e| MjolnirError::Runtime(format!("{file}: {e}")))?;
        for (name, t, lng, lat) in pending {
            db.insert_landmark(&name, t, lng, lat)?;
        }
    }
    db.flush()?;
    tracing::info!("Successfully built landmark database from PBF");
    Ok(true)
}

/// Adapter giving loki's search access to a [`GraphReader`].
fn apply_location_defaults(location: &mut proto::Location) {
    let filter = location
        .search_filter
        .get_or_insert_with(proto::SearchFilter::default);
    if !filter.has_min_road_class_case() {
        filter.set_min_road_class(proto::RoadClass::KServiceOther as i32);
    }
    if !filter.has_max_road_class_case() {
        filter.set_max_road_class(proto::RoadClass::KMotorway as i32);
    }
    if !filter.has_exclude_closures_case() {
        filter.set_exclude_closures(true);
    }
    if !filter.has_level_case() {
        filter.set_level(baldr::K_MAX_LEVEL);
    }
    if !location.has_street_side_cutoff_case() {
        location.set_street_side_cutoff(proto::RoadClass::KServiceOther as i32);
    }
    if !location.has_node_snap_tolerance_case() {
        location.set_node_snap_tolerance(5);
    }
    if !location.has_heading_tolerance_case() {
        location.set_heading_tolerance(60);
    }
    if !location.has_street_side_tolerance_case() {
        location.set_street_side_tolerance(5);
    }
    if !location.has_street_side_max_distance_case() {
        location.set_street_side_max_distance(1000);
    }
    if !location.has_search_cutoff_case() {
        location.set_search_cutoff(baldr::K_DEFAULT_SEARCH_CUTOFF);
    }
}

/// `FindLandmarkEdges` for one tile: `(edge, landmark id)` pairs in landmark id order.
fn find_landmark_edges(
    db: &LandmarkDatabase,
    search: &mut loki::search::Search,
    cost: &sif::CostPtr,
    tile: GraphId,
) -> Result<Vec<(GraphId, u64)>> {
    let bbox = TileHierarchy::get_graph_id_bounding_box(&tile)
        .ok_or_else(|| MjolnirError::Runtime(format!("invalid tile {tile}")))?;
    let landmarks = db.get_landmarks_by_bbox(
        bbox.minx() - K_LANDMARK_QUERY_BUFFER,
        bbox.miny() - K_LANDMARK_QUERY_BUFFER,
        bbox.maxx() + K_LANDMARK_QUERY_BUFFER,
        bbox.maxy() + K_LANDMARK_QUERY_BUFFER,
    );
    let mut out = Vec::new();
    for landmark in &landmarks {
        let mut loc = proto::Location::default();
        let mut ll = proto::LatLng::default();
        loki::pbf::LatLngExt::set_lat(&mut ll, landmark.lat);
        loki::pbf::LatLngExt::set_lng(&mut ll, landmark.lng);
        loc.ll = Some(ll);
        loc.r#type = proto::location::Type::KBreak as i32;
        loc.set_radius(K_LANDMARK_RADIUS);
        loc.set_search_cutoff(K_LANDMARK_SEARCH_CUTOFF as u32);
        apply_location_defaults(&mut loc);
        let mut locs = vec![loc];
        search
            .search(&mut locs, Some(cost))
            .map_err(MjolnirError::Runtime)?;
        search.clear();
        if let Some(c) = &locs[0].correlation {
            for e in &c.edges {
                out.push((GraphId::from_value(e.graph_id), landmark.id as u64));
            }
        }
    }
    Ok(out)
}

/// `AddLandmarks`: correlates every landmark with nearby edges and adds them to the tiles as
/// tagged values, then refreshes the tileset build id. `pt` is the `mjolnir` config.
///
/// Pairs are collected per tile in parallel, concatenated in tile order and stably sorted by
/// (tile, edge index), so the result does not depend on the thread count.
pub fn add_landmarks(pt: &config::Config) -> Result<(usize, usize, usize)> {
    tracing::info!("Starting adding landmarks to tiles...");
    let num_threads = pt
        .get_or::<usize>(
            "concurrency",
            std::thread::available_parallelism().map_or(1, usize::from),
        )
        .max(1);
    let db_name: String = pt.get_or("landmarks", String::new());
    let reader = Arc::new(GraphReader::new(pt).map_err(|e| MjolnirError::Runtime(e.to_string()))?);
    let tile_dir = PathBuf::from(reader.tile_dir());

    let mut tileset = reader.get_tile_set_level(1);
    tileset.sort();
    let counts: BTreeMap<GraphId, u32> = tileset
        .iter()
        .map(|&t| {
            (
                t,
                reader
                    .get_graph_tile(t)
                    .map_or(0, |tile| tile.header().nodecount()),
            )
        })
        .collect();
    crate::cxx::sort_by_less(&mut tileset, |a, b| counts[a] > counts[b]);

    tracing::info!("Finding landmarks and their correlated edges...");
    let db = LandmarkDatabase::new(&db_name, true)?;
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(num_threads)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let evaluator: Arc<dyn baldr::ConditionalEvaluator> = Arc::new(baldr::TzConditionalEvaluator);
    let cost: sif::CostPtr = Arc::new(sif::nocost::NoCost::new(
        &proto::Costing::default(),
        evaluator,
    ));
    let per_tile: Vec<Result<Vec<(GraphId, u64)>>> = pool.install(|| {
        tileset
            .par_iter()
            .map_init(
                || loki::search::Search::new(reader.clone()),
                |search, &tile| find_landmark_edges(&db, search, &cost, tile),
            )
            .collect()
    });
    let mut pairs = Vec::new();
    for r in per_tile {
        pairs.extend(r?);
    }

    tracing::info!("Sorting landmark edge pairs by tile...");
    pairs.sort_by(|a, b| {
        a.0.tile_base()
            .cmp(&b.0.tile_base())
            .then(a.0.id().cmp(&b.0.id()))
    });

    tracing::info!("Updating tiles...");
    let mut by_tile: BTreeMap<GraphId, Vec<(GraphId, u64)>> = BTreeMap::new();
    for p in pairs {
        by_tile.entry(p.0.tile_base()).or_default().push(p);
    }
    let groups: Vec<(GraphId, Vec<(GraphId, u64)>)> = by_tile.into_iter().collect();
    let stats: Vec<Result<(usize, usize, usize)>> = pool.install(|| {
        groups
            .par_iter()
            .map(|(tile, pairs)| {
                let mut tb = GraphTileBuilder::new(&tile_dir, *tile, true, true)?;
                let (mut edges, mut landmarks) = (0usize, 0usize);
                let mut last_edge = GraphId::default();
                for (edge, id) in pairs {
                    let found = db.get_landmarks_by_ids(&[*id as i64]);
                    if found.len() != 1 {
                        return Err(MjolnirError::Runtime(format!(
                            "Incorrect result size {} of retrieved landmarks, which should be 1",
                            found.len()
                        )));
                    }
                    tb.add_landmark(*edge, &found[0])?;
                    landmarks += 1;
                    if last_edge != *edge {
                        edges += 1;
                        last_edge = *edge;
                    }
                }
                tb.store_tile_data()?;
                Ok((1, edges, landmarks))
            })
            .collect()
    });
    let (mut tiles, mut edges, mut landmarks) = (0, 0, 0);
    for s in stats {
        let (t, e, l) = s?;
        tiles += t;
        edges += e;
        landmarks += l;
    }
    tracing::info!(
        "Updated {tiles} unique tiles, {edges} unique directed edges, and wrote {landmarks} landmarks (including repeated ones)"
    );
    crate::util::set_tileset_build_id(&tile_dir)?;
    Ok((tiles, edges, landmarks))
}
