//! Port of the reading side of `valhalla/mjolnir/admin.h` / `src/mjolnir/admin.cc`.
//!
//! C++ queries the SpatiaLite admin/timezone databases per tile with SQL
//! (`ST_Intersects(geom, BuildMBR(bbox))` + the `SpatialIndex` R-tree, `ORDER BY` per query) and
//! clips each hit with `GEOSClipByRect`. Here an [`AdminSource`] (SQLite via [`crate::sqlite`],
//! or FlatGeobuf via [`crate::fgb`]) returns the features whose MBR touches the box, and the exact
//! intersection test, the ordering and the clip are reproduced in Rust:
//!
//! - `ST_Intersects(polygon, rect)` is evaluated exactly (vertex-in-rect, corner-in-polygon,
//!   edge crossings), boundary contact included.
//! - A clipped [`AdminGeometry`] keeps the original polygon plus the clip rectangle; a point
//!   intersects it iff it lies in the closed rectangle and intersects the polygon (interior or
//!   boundary), which is what `GEOSPreparedIntersects` on the `GEOSClipByRect` output answers.
//! - The SQL bbox literals go through `std::to_string(double)` (`%f`, 6 decimals) in C++; the
//!   query box is rounded the same way while the clip box stays unrounded.

use std::collections::HashMap;
use std::sync::Arc;

use baldr::graphconstants::Language;
use geo_types::{Coord, LineString, MultiPolygon, Polygon, Rect};

use crate::error::{MjolnirError, Result};

/// `kTileBboxBuffer`: nodes may sit slightly outside the tile, so the clip box is padded.
pub const K_TILE_BBOX_BUFFER: f64 = 1e-3;

/// An axis-aligned box in degrees (`midgard::AABB2<PointLL>`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub minx: f64,
    pub miny: f64,
    pub maxx: f64,
    pub maxy: f64,
}

impl Aabb {
    pub fn new(minx: f64, miny: f64, maxx: f64, maxy: f64) -> Self {
        Aabb {
            minx,
            miny,
            maxx,
            maxy,
        }
    }

    /// Closed containment.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.minx && x <= self.maxx && y >= self.miny && y <= self.maxy
    }

    /// Closed box overlap.
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.minx <= o.maxx && o.minx <= self.maxx && self.miny <= o.maxy && o.miny <= self.maxy
    }

    pub fn from_rect(r: &Rect<f64>) -> Self {
        Aabb::new(r.min().x, r.min().y, r.max().x, r.max().y)
    }

    pub fn to_rect(self) -> Rect<f64> {
        Rect::new(
            Coord {
                x: self.minx,
                y: self.miny,
            },
            Coord {
                x: self.maxx,
                y: self.maxy,
            },
        )
    }

    /// The box padded by [`K_TILE_BBOX_BUFFER`] on every side.
    fn buffered(&self) -> Aabb {
        Aabb::new(
            self.minx - K_TILE_BBOX_BUFFER,
            self.miny - K_TILE_BBOX_BUFFER,
            self.maxx + K_TILE_BBOX_BUFFER,
            self.maxy + K_TILE_BBOX_BUFFER,
        )
    }

    /// The box as the SQL literal `BuildMBR(...)` sees it: each value through `%f`.
    fn sql_rounded(&self) -> Aabb {
        let r = |v: f64| format!("{v:.6}").parse::<f64>().unwrap_or(v);
        Aabb::new(r(self.minx), r(self.miny), r(self.maxx), r(self.maxy))
    }
}

/// Bounding box of a multipolygon (`None` when empty).
pub fn multipolygon_bbox(mp: &MultiPolygon<f64>) -> Option<Aabb> {
    let mut it = mp.0.iter().flat_map(|p| p.exterior().0.iter());
    let first = it.next()?;
    let mut b = Aabb::new(first.x, first.y, first.x, first.y);
    for c in it {
        b.minx = b.minx.min(c.x);
        b.miny = b.miny.min(c.y);
        b.maxx = b.maxx.max(c.x);
        b.maxy = b.maxy.max(c.y);
    }
    Some(b)
}

fn orient(a: Coord<f64>, b: Coord<f64>, c: Coord<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn on_segment(a: Coord<f64>, b: Coord<f64>, p: Coord<f64>) -> bool {
    orient(a, b, p) == 0.0
        && p.x >= a.x.min(b.x)
        && p.x <= a.x.max(b.x)
        && p.y >= a.y.min(b.y)
        && p.y <= a.y.max(b.y)
}

fn segments_intersect(p1: Coord<f64>, p2: Coord<f64>, q1: Coord<f64>, q2: Coord<f64>) -> bool {
    let d1 = orient(q1, q2, p1);
    let d2 = orient(q1, q2, p2);
    let d3 = orient(p1, p2, q1);
    let d4 = orient(p1, p2, q2);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    on_segment(q1, q2, p1)
        || on_segment(q1, q2, p2)
        || on_segment(p1, p2, q1)
        || on_segment(p1, p2, q2)
}

fn ring_segments(ring: &LineString<f64>) -> impl Iterator<Item = (Coord<f64>, Coord<f64>)> + '_ {
    ring.0.windows(2).map(|w| (w[0], w[1]))
}

/// Where a point is relative to a ring.
#[derive(PartialEq, Eq)]
enum RingSide {
    Inside,
    Boundary,
    Outside,
}

fn ring_side(ring: &LineString<f64>, p: Coord<f64>) -> RingSide {
    let mut inside = false;
    for (a, b) in ring_segments(ring) {
        if on_segment(a, b, p) {
            return RingSide::Boundary;
        }
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x {
                inside = !inside;
            }
        }
    }
    // an unclosed ring is closed implicitly
    if let (Some(&f), Some(&l)) = (ring.0.first(), ring.0.last())
        && f != l
    {
        if on_segment(l, f, p) {
            return RingSide::Boundary;
        }
        if (l.y > p.y) != (f.y > p.y) {
            let x = l.x + (p.y - l.y) * (f.x - l.x) / (f.y - l.y);
            if p.x < x {
                inside = !inside;
            }
        }
    }
    if inside {
        RingSide::Inside
    } else {
        RingSide::Outside
    }
}

fn polygon_intersects_point(poly: &Polygon<f64>, p: Coord<f64>) -> bool {
    match ring_side(poly.exterior(), p) {
        RingSide::Boundary => true,
        RingSide::Outside => false,
        RingSide::Inside => poly
            .interiors()
            .iter()
            .all(|h| ring_side(h, p) != RingSide::Inside),
    }
}

/// `intersects(point, multipolygon)`: interior or boundary.
pub fn multipolygon_intersects_point(mp: &MultiPolygon<f64>, p: Coord<f64>) -> bool {
    mp.0.iter().any(|poly| polygon_intersects_point(poly, p))
}

/// `ST_Intersects(multipolygon, BuildMBR(rect))`.
pub fn multipolygon_intersects_rect(mp: &MultiPolygon<f64>, r: &Aabb) -> bool {
    let corners = [
        Coord {
            x: r.minx,
            y: r.miny,
        },
        Coord {
            x: r.maxx,
            y: r.miny,
        },
        Coord {
            x: r.maxx,
            y: r.maxy,
        },
        Coord {
            x: r.minx,
            y: r.maxy,
        },
    ];
    for poly in &mp.0 {
        let rings = std::iter::once(poly.exterior()).chain(poly.interiors().iter());
        // a vertex of the polygon inside the rect
        if poly.exterior().0.iter().any(|c| r.contains(c.x, c.y)) {
            return true;
        }
        // the rect (or part of it) inside the polygon
        if corners.iter().any(|&c| polygon_intersects_point(poly, c)) {
            return true;
        }
        for ring in rings {
            for (a, b) in ring_segments(ring) {
                for i in 0..4 {
                    if segments_intersect(a, b, corners[i], corners[(i + 1) % 4]) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Edges of a multipolygon bucketed into horizontal strips over the clip box: the role of the
/// GEOS prepared geometry. Each edge carries the index of its polygon so the crossing parity is
/// evaluated per polygon (exterior and holes together).
/// An edge `(from, to, polygon index)`.
type IndexedEdge = (Coord<f64>, Coord<f64>, u32);

#[derive(Debug)]
struct StripIndex {
    miny: f64,
    strip_height: f64,
    strips: Vec<Vec<IndexedEdge>>,
    polygon_count: usize,
}

impl StripIndex {
    fn build(mp: &MultiPolygon<f64>, clip: &Aabb) -> Self {
        let mut edges = Vec::new();
        for (pi, poly) in mp.0.iter().enumerate() {
            for ring in std::iter::once(poly.exterior()).chain(poly.interiors().iter()) {
                let pts = &ring.0;
                let mut push = |a: Coord<f64>, b: Coord<f64>| {
                    if a.y.max(b.y) >= clip.miny && a.y.min(b.y) <= clip.maxy {
                        edges.push((a, b, pi as u32));
                    }
                };
                for w in pts.windows(2) {
                    push(w[0], w[1]);
                }
                if let (Some(&f), Some(&l)) = (pts.first(), pts.last())
                    && f != l
                {
                    push(l, f);
                }
            }
        }
        let n = (edges.len() / 4).clamp(1, 4096);
        let height = (clip.maxy - clip.miny) / n as f64;
        let mut strips = vec![Vec::new(); n];
        let strip_of = |y: f64| -> usize {
            if height.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return 0;
            }
            (((y - clip.miny) / height).floor().max(0.0) as usize).min(n - 1)
        };
        for e in edges {
            let lo = strip_of(e.0.y.min(e.1.y));
            let hi = strip_of(e.0.y.max(e.1.y));
            for s in &mut strips[lo..=hi] {
                s.push(e);
            }
        }
        StripIndex {
            miny: clip.miny,
            strip_height: height,
            strips,
            polygon_count: mp.0.len(),
        }
    }

    /// Point (inside the clip box) intersects the multipolygon: interior or boundary.
    fn intersects(&self, p: Coord<f64>) -> bool {
        let n = self.strips.len();
        let s = if self.strip_height > 0.0 {
            (((p.y - self.miny) / self.strip_height).floor().max(0.0) as usize).min(n - 1)
        } else {
            0
        };
        let mut parity = vec![false; self.polygon_count];
        for &(a, b, pi) in &self.strips[s] {
            if on_segment(a, b, p) {
                return true;
            }
            if (a.y > p.y) != (b.y > p.y) {
                let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
                if p.x < x {
                    parity[pi as usize] = !parity[pi as usize];
                }
            }
        }
        parity.into_iter().any(|inside| inside)
    }
}

/// A (multi)polygon clipped to a tile box: the C++ `Geometry` (prepared, clipped GEOS geometry).
/// Cloning is cheap (the polygon and its edge index are shared).
#[derive(Debug, Clone)]
pub struct AdminGeometry {
    clip: Aabb,
    bbox: Option<Aabb>,
    polygon: Arc<MultiPolygon<f64>>,
    index: Arc<StripIndex>,
}

impl AdminGeometry {
    /// `read_wkb_and_clip`: the polygon clipped to `clip`.
    pub fn new(polygon: Arc<MultiPolygon<f64>>, clip: Aabb) -> Self {
        let bbox = multipolygon_bbox(&polygon);
        let index = Arc::new(StripIndex::build(&polygon, &clip));
        AdminGeometry {
            clip,
            bbox,
            polygon,
            index,
        }
    }

    /// `Geometry::intersects(ll)`.
    pub fn intersects(&self, lng: f64, lat: f64) -> bool {
        if !self.clip.contains(lng, lat) {
            return false;
        }
        match self.bbox {
            Some(b) if b.contains(lng, lat) => self.index.intersects(Coord { x: lng, y: lat }),
            _ => false,
        }
    }

    /// The unclipped source polygon.
    pub fn polygon(&self) -> &MultiPolygon<f64> {
        &self.polygon
    }

    /// The clip rectangle.
    pub fn clip(&self) -> Aabb {
        self.clip
    }
}

/// `std::multimap<uint32_t, Geometry>`: iteration by ascending key, equal keys in insertion order.
#[derive(Debug, Clone, Default)]
pub struct PolyMap {
    entries: Vec<(u32, AdminGeometry)>,
}

impl PolyMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// `multimap::emplace`: inserted after all existing entries with the same key.
    pub fn insert(&mut self, key: u32, geom: AdminGeometry) {
        let pos = self.entries.partition_point(|(k, _)| *k <= key);
        self.entries.insert(pos, (key, geom));
    }

    pub fn iter(&self) -> impl Iterator<Item = &(u32, AdminGeometry)> {
        self.entries.iter()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `language_poly_index`: (geometry, language tokens, is the default-language column).
pub type LanguagePolyIndex = Vec<(AdminGeometry, Vec<String>, bool)>;

/// The admin part of `GraphTileBuilder` that the admin lookup needs.
pub trait AdminBuilder {
    /// `GraphTileBuilder::AddAdmin`: index of the (deduplicated) admin record.
    fn add_admin(
        &mut self,
        country_name: &str,
        state_name: &str,
        country_iso: &str,
        state_iso: &str,
    ) -> u32;
    /// `admins_builder(index).state_offset() != 0`.
    fn admin_has_state(&self, index: u32) -> bool;
}

/// A standalone [`AdminBuilder`] with `GraphTileBuilder::AddAdmin` / `AddName` semantics: admins
/// are deduplicated on `country_iso + state_iso + state_name`, names on their text, and the
/// empty name has offset 0.
#[derive(Debug, Clone)]
pub struct AdminList {
    pub admins: Vec<baldr::Admin>,
    pub names: Vec<String>,
    name_offsets: HashMap<String, u32>,
    admin_offsets: HashMap<String, u32>,
    text_offset: u32,
}

impl Default for AdminList {
    fn default() -> Self {
        let mut name_offsets = HashMap::new();
        name_offsets.insert(String::new(), 0);
        AdminList {
            admins: Vec::new(),
            names: vec![String::new()],
            name_offsets,
            admin_offsets: HashMap::new(),
            text_offset: 1,
        }
    }
}

impl AdminList {
    pub fn new() -> Self {
        Self::default()
    }

    /// `GraphTileBuilder::AddName`.
    pub fn add_name(&mut self, name: &str) -> u32 {
        if name.is_empty() {
            return 0;
        }
        if let Some(&o) = self.name_offsets.get(name) {
            return o;
        }
        let o = self.text_offset;
        self.names.push(name.to_string());
        self.name_offsets.insert(name.to_string(), o);
        self.text_offset += name.len() as u32 + 1;
        o
    }

    /// The name stored at a text offset.
    pub fn name_at(&self, offset: u32) -> Option<&str> {
        self.name_offsets
            .iter()
            .find(|(_, o)| **o == offset)
            .map(|(n, _)| n.as_str())
    }
}

impl AdminBuilder for AdminList {
    fn add_admin(
        &mut self,
        country_name: &str,
        state_name: &str,
        country_iso: &str,
        state_iso: &str,
    ) -> u32 {
        let key = format!("{country_iso}{state_iso}{state_name}");
        if let Some(&i) = self.admin_offsets.get(&key) {
            return i;
        }
        let country_offset = self.add_name(country_name);
        let state_offset = self.add_name(state_name);
        self.admins.push(baldr::Admin::new(
            country_offset,
            state_offset,
            country_iso,
            state_iso,
        ));
        let i = (self.admins.len() - 1) as u32;
        self.admin_offsets.insert(key, i);
        i
    }

    fn admin_has_state(&self, index: u32) -> bool {
        self.admins
            .get(index as usize)
            .is_some_and(|a| a.state_offset() != 0)
    }
}

/// The non-geometry columns of one `admins` row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AdminAttributes {
    pub rowid: i64,
    pub admin_level: i64,
    pub iso_code: Option<String>,
    pub parent_admin: Option<i64>,
    pub name: Option<String>,
    pub name_en: Option<String>,
    pub drive_on_right: Option<i64>,
    pub allow_intersection_names: Option<i64>,
    pub default_language: Option<String>,
    pub supported_languages: Option<String>,
}

/// One `admins` row with its geometry.
#[derive(Debug, Clone)]
pub struct AdminFeature {
    pub attributes: AdminAttributes,
    pub geometry: Arc<MultiPolygon<f64>>,
}

/// One `tz_world` row.
#[derive(Debug, Clone)]
pub struct TimezoneFeature {
    pub rowid: i64,
    pub tzid: Option<String>,
    pub geometry: Arc<MultiPolygon<f64>>,
}

/// One `admin_access` row: the iso code and the nine access columns (NULL = `None`) in the
/// order `trunk, trunk_link, track, footway, pedestrian, bridleway, cycleway, path, motorroad`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CountryAccessRecord {
    pub admin_id: i64,
    pub iso_code: Option<String>,
    pub access: [Option<i64>; 9],
}

/// The `admin_access` access columns in `GetCountryAccess` order.
pub const COUNTRY_ACCESS_COLUMNS: [&str; 9] = [
    "trunk",
    "trunk_link",
    "track",
    "footway",
    "pedestrian",
    "bridleway",
    "cycleway",
    "path",
    "motorroad",
];

/// A store of admin / timezone polygons (SpatiaLite `.sqlite` or FlatGeobuf `.fgb`).
pub trait AdminSource {
    /// Admins whose bounding box touches `bbox`, in rowid order.
    fn admins_in_bbox(&self, bbox: &Aabb) -> Result<Vec<AdminFeature>>;
    /// Attributes of the admin with this rowid (the `country.rowid = state.parent_admin` join).
    fn admin_attributes(&self, rowid: i64) -> Option<&AdminAttributes>;
    /// Timezones whose bounding box touches `bbox`, in rowid order.
    fn timezones_in_bbox(&self, bbox: &Aabb) -> Result<Vec<TimezoneFeature>>;
    /// All `admin_access` rows in rowid order (empty when the source has none).
    fn country_access_records(&self) -> Result<Vec<CountryAccessRecord>>;
}

/// `GetMultiPolyId(polys, ll, graphtile)`: the first admin containing the point that has a
/// state, else the last one without a state, else 0.
pub fn get_multi_poly_id_with_admins(
    polys: &PolyMap,
    lng: f64,
    lat: f64,
    admins: &dyn AdminBuilder,
) -> u32 {
    let mut index = 0;
    for (key, poly) in polys.iter() {
        if poly.intersects(lng, lat) {
            if admins.admin_has_state(*key) {
                return *key;
            }
            index = *key;
        }
    }
    index
}

/// `GetMultiPolyId(polys, ll)`: the first polygon containing the point, else 0.
pub fn get_multi_poly_id(polys: &PolyMap, lng: f64, lat: f64) -> u32 {
    polys
        .iter()
        .find(|(_, p)| p.intersects(lng, lat))
        .map_or(0, |(k, _)| *k)
}

/// `GetMultiPolyIndexes`: `(language, is_default)` pairs for a point; the first entry is always
/// `("", false)`.
pub fn get_multi_poly_indexes(
    polys: &LanguagePolyIndex,
    lng: f64,
    lat: f64,
) -> Vec<(String, bool)> {
    let mut languages: Vec<(String, bool)> = vec![(String::new(), false)];
    for (poly, langs, is_default) in polys {
        if poly.intersects(lng, lat) {
            for l in langs {
                if Language::from_code(l) != Language::None {
                    if let Some(needle) = languages.iter_mut().find(|p| p.0 == *l) {
                        if *is_default {
                            needle.1 = false;
                        }
                    } else {
                        languages.push((l.clone(), *is_default));
                    }
                }
            }
        }
    }
    languages
}

/// `GetTagTokens(value, delim_str)`: split on a string; no trailing empty token.
fn tag_tokens_str(value: &str, delim: &str) -> Vec<String> {
    if delim.is_empty() {
        return vec![value.to_string()];
    }
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(pos) = value[start..].find(delim) {
        tokens.push(value[start..start + pos].to_string());
        start += pos + delim.len();
    }
    if start < value.len() {
        tokens.push(value[start..].to_string());
    }
    tokens
}

/// `ParseLanguageTokens`: split on `" - "`, or on `';'` (keeping empty tokens) when that gives a
/// single token.
pub fn parse_language_tokens(lang_tag: &str) -> Vec<String> {
    let langs = tag_tokens_str(lang_tag, " - ");
    if langs.len() == 1 {
        return langs[0].split(';').map(str::to_string).collect();
    }
    langs
}

/// `GetTimeZones`: timezone polygons intersecting the (buffered) tile box, keyed by the
/// timezone index `tz_index` returns for the TZID (the C++ `DateTime::get_tz_db().to_index`).
pub fn get_time_zones(
    db: &dyn AdminSource,
    aabb: &Aabb,
    tz_index: &dyn Fn(&str) -> u32,
) -> Result<PolyMap> {
    let bbox = aabb.buffered();
    let query = bbox.sql_rounded();
    let mut polys = PolyMap::new();
    for tz in db.timezones_in_bbox(&query)? {
        if !multipolygon_intersects_rect(&tz.geometry, &query) {
            continue;
        }
        let tz_id = tz.tzid.clone().unwrap_or_default();
        let idx = tz_index(&tz_id);
        if idx == 0 {
            return Err(MjolnirError::Runtime(format!(
                "Can't find timezone ID {tz_id}"
            )));
        }
        polys.insert(idx, AdminGeometry::new(tz.geometry, bbox));
    }
    Ok(polys)
}

/// The output of `GetAdminInfo`.
#[derive(Debug, Clone, Default)]
pub struct AdminInfo {
    pub polys: PolyMap,
    pub drive_on_right: HashMap<u32, bool>,
    pub allow_intersection_names: HashMap<u32, bool>,
    pub language_polys: LanguagePolyIndex,
}

fn push_language_polys(
    language_polys: &mut LanguagePolyIndex,
    geom: &AdminGeometry,
    default_language: &str,
    supported_languages: &str,
) {
    if !default_language.is_empty() {
        language_polys.push((geom.clone(), parse_language_tokens(default_language), true));
    }
    if !supported_languages.is_empty() {
        language_polys.push((
            geom.clone(),
            parse_language_tokens(supported_languages),
            false,
        ));
    }
}

fn text(v: Option<&String>) -> &str {
    v.map_or("", String::as_str)
}

/// `GetAdminInfo`: the admin polygons intersecting the (buffered) tile box, registered with
/// `admins` in the C++ query order (language polygons, then states, then countries).
pub fn get_admin_info(
    db: &dyn AdminSource,
    aabb: &Aabb,
    admins: &mut dyn AdminBuilder,
) -> Result<AdminInfo> {
    let bbox = aabb.buffered();
    let query = bbox.sql_rounded();
    let mut info = AdminInfo::default();

    let candidates: Vec<AdminFeature> = db
        .admins_in_bbox(&query)?
        .into_iter()
        .filter(|f| multipolygon_intersects_rect(&f.geometry, &query))
        .collect();

    // default language query: admin_level > 4 with languages,
    // order by admin_level desc, name
    let mut langs: Vec<&AdminFeature> = candidates
        .iter()
        .filter(|f| {
            f.attributes.admin_level > 4
                && (f.attributes.supported_languages.is_some()
                    || f.attributes.default_language.is_some())
        })
        .collect();
    langs.sort_by(|a, b| {
        b.attributes
            .admin_level
            .cmp(&a.attributes.admin_level)
            .then_with(|| a.attributes.name.cmp(&b.attributes.name))
    });
    for f in langs {
        let geom = AdminGeometry::new(f.geometry.clone(), bbox);
        push_language_polys(
            &mut info.language_polys,
            &geom,
            text(f.attributes.default_language.as_ref()),
            text(f.attributes.supported_languages.as_ref()),
        );
    }

    let mut add = |info: &mut AdminInfo,
                   f: &AdminFeature,
                   country_name: &str,
                   state_name: &str,
                   country_iso: &str,
                   state_iso: &str| {
        let a = &f.attributes;
        let dor = a.drive_on_right.is_none_or(|v| v != 0);
        let intersection_name = a.allow_intersection_names.is_some_and(|v| v != 0);
        let index = admins.add_admin(country_name, state_name, country_iso, state_iso);
        let geom = AdminGeometry::new(f.geometry.clone(), bbox);
        push_language_polys(
            &mut info.language_polys,
            &geom,
            text(a.default_language.as_ref()),
            text(a.supported_languages.as_ref()),
        );
        info.polys.insert(index, geom);
        info.drive_on_right.entry(index).or_insert(dor);
        info.allow_intersection_names
            .entry(index)
            .or_insert(intersection_name);
    };

    // state query: admin_level = 4 joined with its country, order by state.name, country.name
    let mut states: Vec<(&AdminFeature, &AdminAttributes)> = candidates
        .iter()
        .filter(|f| f.attributes.admin_level == 4)
        .filter_map(|f| {
            let parent = f.attributes.parent_admin?;
            db.admin_attributes(parent).map(|c| (f, c))
        })
        .collect();
    states.sort_by(|(sa, ca), (sb, cb)| {
        sa.attributes
            .name
            .cmp(&sb.attributes.name)
            .then_with(|| ca.name.cmp(&cb.name))
    });
    for (state, country) in states {
        add(
            &mut info,
            state,
            text(country.name.as_ref()),
            text(state.attributes.name.as_ref()),
            text(country.iso_code.as_ref()),
            text(state.attributes.iso_code.as_ref()),
        );
    }

    // country query: admin_level = 2, order by name
    let mut countries: Vec<&AdminFeature> = candidates
        .iter()
        .filter(|f| f.attributes.admin_level == 2)
        .collect();
    countries.sort_by(|a, b| a.attributes.name.cmp(&b.attributes.name));
    for c in countries {
        add(
            &mut info,
            c,
            text(c.attributes.name.as_ref()),
            "",
            text(c.attributes.iso_code.as_ref()),
            "",
        );
    }

    Ok(info)
}

/// `GetCountryAccess`: iso code → the nine access values (-1 for NULL). Later rows with the same
/// iso code do not replace earlier ones (`unordered_map::emplace`).
pub fn get_country_access(db: &dyn AdminSource) -> Result<HashMap<String, Vec<i32>>> {
    let mut out = HashMap::new();
    for r in db.country_access_records()? {
        let access = r
            .access
            .iter()
            .map(|v| v.map_or(-1, |x| x as i32))
            .collect();
        out.entry(r.iso_code.unwrap_or_default()).or_insert(access);
    }
    Ok(out)
}

/// Open an admin / timezone database: FlatGeobuf when the file starts with the `fgb` magic (or,
/// if unreadable, ends in `.fgb`), otherwise SQLite.
/// Returns `None` when it cannot be opened (the C++ `AdminDB::open` returning `nullopt`).
pub fn open_admin_source(path: &std::path::Path) -> Option<Box<dyn AdminSource + Send + Sync>> {
    // the Rust valhalla_build_admins / _timezones write FlatGeobuf to whatever path the config
    // names (often `*.sqlite`), so the file's magic decides; the extension is the fallback
    let mut magic = [0u8; 3];
    let sniffed = std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
        .is_ok()
        .then_some(&magic == b"fgb");
    let is_fgb = sniffed.unwrap_or_else(|| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fgb"))
    });
    if is_fgb {
        crate::fgb::FgbAdminDb::open(path)
            .ok()
            .map(|d| Box::new(d) as Box<dyn AdminSource + Send + Sync>)
    } else {
        SqliteAdminDb::open(path)
            .ok()
            .map(|d| Box::new(d) as Box<dyn AdminSource + Send + Sync>)
    }
}

struct IndexedAdmin {
    attributes: AdminAttributes,
    mbr: Option<Aabb>,
}

struct IndexedTz {
    rowid: i64,
    mbr: Option<Aabb>,
}

/// A SpatiaLite admin / timezone database read with the pure-Rust SQLite reader. Attributes and
/// MBRs are loaded at open; geometries are read per query by rowid.
pub struct SqliteAdminDb {
    db: crate::sqlite::Database,
    admins_table: Option<crate::sqlite::Table>,
    admin_geom_col: usize,
    admins: Vec<IndexedAdmin>,
    admin_by_rowid: HashMap<i64, usize>,
    tz_table: Option<crate::sqlite::Table>,
    tz_geom_col: usize,
    tzid_col: usize,
    tzs: Vec<IndexedTz>,
}

impl std::fmt::Debug for SqliteAdminDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteAdminDb")
            .field("admins", &self.admins.len())
            .field("timezones", &self.tzs.len())
            .finish_non_exhaustive()
    }
}

fn blob_mbr(v: &crate::sqlite::Value) -> Option<Aabb> {
    let b = v.as_blob()?;
    if b.len() < 39 || b[0] != 0 || b[38] != 0x7C {
        return None;
    }
    let little = b[1] == 1;
    let rd = |o: usize| {
        let a: [u8; 8] = b[o..o + 8].try_into().ok()?;
        Some(if little {
            f64::from_le_bytes(a)
        } else {
            f64::from_be_bytes(a)
        })
    };
    Some(Aabb::new(rd(6)?, rd(14)?, rd(22)?, rd(30)?))
}

fn read_geometry(v: &crate::sqlite::Value) -> Result<Arc<MultiPolygon<f64>>> {
    match v.as_blob() {
        Some(b) => {
            let g = crate::spatialite::parse(b)?;
            Ok(Arc::new(crate::spatialite::to_multipolygon(g.geometry)?))
        }
        // a NULL geometry reads as an empty geometry, which intersects nothing
        None => Ok(Arc::new(MultiPolygon(vec![]))),
    }
}

impl SqliteAdminDb {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        use crate::sqlite::Value;
        let db = crate::sqlite::Database::open(path)?;
        let mut me = SqliteAdminDb {
            admins_table: None,
            admin_geom_col: 0,
            admins: Vec::new(),
            admin_by_rowid: HashMap::new(),
            tz_table: None,
            tz_geom_col: 0,
            tzid_col: 0,
            tzs: Vec::new(),
            db,
        };
        if me.db.has_table("admins")? {
            let t = me.db.table("admins")?;
            let col = |n: &str| t.require_column(n);
            let (lvl, iso, parent, name, name_en, dor, ain, dl, sl, geom) = (
                col("admin_level")?,
                col("iso_code")?,
                col("parent_admin")?,
                col("name")?,
                col("name_en")?,
                col("drive_on_right")?,
                col("allow_intersection_names")?,
                col("default_language")?,
                col("supported_languages")?,
                col("geom")?,
            );
            let s = |v: &Value| v.as_text().map(str::to_string);
            let mut admins = Vec::new();
            me.db.for_each_row(&t, |r| {
                let v = &r.values;
                admins.push(IndexedAdmin {
                    attributes: AdminAttributes {
                        rowid: r.rowid,
                        admin_level: v[lvl].as_integer().unwrap_or(0),
                        iso_code: s(&v[iso]),
                        parent_admin: v[parent].as_integer(),
                        name: s(&v[name]),
                        name_en: s(&v[name_en]),
                        drive_on_right: v[dor].as_integer(),
                        allow_intersection_names: v[ain].as_integer(),
                        default_language: s(&v[dl]),
                        supported_languages: s(&v[sl]),
                    },
                    mbr: blob_mbr(&v[geom]),
                });
                Ok(())
            })?;
            me.admin_by_rowid = admins
                .iter()
                .enumerate()
                .map(|(i, a)| (a.attributes.rowid, i))
                .collect();
            me.admins = admins;
            me.admin_geom_col = geom;
            me.admins_table = Some(t);
        }
        if me.db.has_table("tz_world")? {
            let t = me.db.table("tz_world")?;
            let geom = t.require_column("geom")?;
            let tzid = t.require_column("TZID")?;
            let mut tzs = Vec::new();
            me.db.for_each_row(&t, |r| {
                tzs.push(IndexedTz {
                    rowid: r.rowid,
                    mbr: blob_mbr(&r.values[geom]),
                });
                Ok(())
            })?;
            me.tzs = tzs;
            me.tz_geom_col = geom;
            me.tzid_col = tzid;
            me.tz_table = Some(t);
        }
        if me.admins_table.is_none() && me.tz_table.is_none() {
            return Err(MjolnirError::Runtime(
                "admin db has neither an admins nor a tz_world table".into(),
            ));
        }
        Ok(me)
    }

    /// All admin attributes in rowid order.
    pub fn all_admin_attributes(&self) -> impl Iterator<Item = &AdminAttributes> {
        self.admins.iter().map(|a| &a.attributes)
    }

    /// Every admin with its geometry, in rowid order.
    pub fn all_admins(&self) -> Result<Vec<AdminFeature>> {
        self.admins_matching(|_| true)
    }

    /// Every timezone with its geometry, in rowid order.
    pub fn all_timezones(&self) -> Result<Vec<TimezoneFeature>> {
        self.timezones_matching(|_| true)
    }

    fn admins_matching(&self, keep: impl Fn(&Option<Aabb>) -> bool) -> Result<Vec<AdminFeature>> {
        let Some(t) = &self.admins_table else {
            return Ok(vec![]);
        };
        let mut out = Vec::new();
        for a in self.admins.iter().filter(|a| keep(&a.mbr)) {
            let row = self.db.get_row(t, a.attributes.rowid)?.ok_or_else(|| {
                MjolnirError::Runtime(format!("admins row {} vanished", a.attributes.rowid))
            })?;
            out.push(AdminFeature {
                attributes: a.attributes.clone(),
                geometry: read_geometry(&row.values[self.admin_geom_col])?,
            });
        }
        Ok(out)
    }

    fn timezones_matching(
        &self,
        keep: impl Fn(&Option<Aabb>) -> bool,
    ) -> Result<Vec<TimezoneFeature>> {
        let Some(t) = &self.tz_table else {
            return Ok(vec![]);
        };
        let mut out = Vec::new();
        for tz in self.tzs.iter().filter(|z| keep(&z.mbr)) {
            let row = self.db.get_row(t, tz.rowid)?.ok_or_else(|| {
                MjolnirError::Runtime(format!("tz_world row {} vanished", tz.rowid))
            })?;
            out.push(TimezoneFeature {
                rowid: tz.rowid,
                tzid: row.values[self.tzid_col].as_text().map(str::to_string),
                geometry: read_geometry(&row.values[self.tz_geom_col])?,
            });
        }
        Ok(out)
    }
}

impl AdminSource for SqliteAdminDb {
    fn admins_in_bbox(&self, bbox: &Aabb) -> Result<Vec<AdminFeature>> {
        self.admins_matching(|m| m.is_some_and(|m| m.intersects(bbox)))
    }

    fn admin_attributes(&self, rowid: i64) -> Option<&AdminAttributes> {
        self.admin_by_rowid
            .get(&rowid)
            .map(|&i| &self.admins[i].attributes)
    }

    fn timezones_in_bbox(&self, bbox: &Aabb) -> Result<Vec<TimezoneFeature>> {
        self.timezones_matching(|m| m.is_some_and(|m| m.intersects(bbox)))
    }

    fn country_access_records(&self) -> Result<Vec<CountryAccessRecord>> {
        if !self.db.has_table("admin_access")? {
            return Ok(vec![]);
        }
        let t = self.db.table("admin_access")?;
        let id = t.require_column("admin_id")?;
        let iso = t.require_column("iso_code")?;
        let cols = COUNTRY_ACCESS_COLUMNS
            .iter()
            .map(|c| t.require_column(c))
            .collect::<Result<Vec<_>>>()?;
        let mut out = Vec::new();
        self.db.for_each_row(&t, |r| {
            let mut access = [None; 9];
            for (slot, &c) in access.iter_mut().zip(&cols) {
                *slot = r.values[c].as_integer();
            }
            out.push(CountryAccessRecord {
                admin_id: r.values[id].as_integer().unwrap_or(0),
                iso_code: r.values[iso].as_text().map(str::to_string),
                access,
            });
            Ok(())
        })?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> MultiPolygon<f64> {
        MultiPolygon(vec![Polygon::new(
            LineString::from(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]),
            vec![],
        )])
    }

    #[test]
    fn point_predicates() {
        let mut mp = square(0.0, 0.0, 10.0, 10.0);
        mp.0[0].interiors_push(LineString::from(vec![
            (4.0, 4.0),
            (6.0, 4.0),
            (6.0, 6.0),
            (4.0, 6.0),
            (4.0, 4.0),
        ]));
        let p = |x, y| multipolygon_intersects_point(&mp, Coord { x, y });
        assert!(p(1.0, 1.0));
        assert!(p(0.0, 5.0)); // boundary
        assert!(!p(5.0, 5.0)); // hole
        assert!(p(4.0, 5.0)); // hole boundary
        assert!(!p(11.0, 5.0));
    }

    #[test]
    fn rect_predicates() {
        let mp = square(0.0, 0.0, 10.0, 10.0);
        assert!(multipolygon_intersects_rect(
            &mp,
            &Aabb::new(2.0, 2.0, 3.0, 3.0)
        ));
        assert!(multipolygon_intersects_rect(
            &mp,
            &Aabb::new(-5.0, -5.0, 20.0, 20.0)
        ));
        assert!(multipolygon_intersects_rect(
            &mp,
            &Aabb::new(-5.0, 2.0, 20.0, 3.0)
        ));
        assert!(multipolygon_intersects_rect(
            &mp,
            &Aabb::new(10.0, 10.0, 12.0, 12.0)
        ));
        assert!(!multipolygon_intersects_rect(
            &mp,
            &Aabb::new(11.0, 11.0, 12.0, 12.0)
        ));
    }

    #[test]
    fn clipped_geometry() {
        let g = AdminGeometry::new(
            Arc::new(square(0.0, 0.0, 10.0, 10.0)),
            Aabb::new(0.0, 0.0, 5.0, 5.0),
        );
        assert!(g.intersects(5.0, 5.0));
        assert!(!g.intersects(6.0, 6.0));
    }

    #[test]
    fn language_tokens() {
        assert_eq!(parse_language_tokens("fr - nl"), vec!["fr", "nl"]);
        assert_eq!(parse_language_tokens("ru;be"), vec!["ru", "be"]);
        assert_eq!(parse_language_tokens("de"), vec!["de"]);
        assert_eq!(parse_language_tokens("a;;b"), vec!["a", "", "b"]);
    }

    #[test]
    fn multimap_order() {
        let g = AdminGeometry::new(
            Arc::new(square(0.0, 0.0, 1.0, 1.0)),
            Aabb::new(0.0, 0.0, 1.0, 1.0),
        );
        let mut m = PolyMap::new();
        m.insert(3, g.clone());
        m.insert(1, g.clone());
        m.insert(
            3,
            AdminGeometry::new(Arc::new(square(5.0, 5.0, 6.0, 6.0)), g.clip()),
        );
        let keys: Vec<u32> = m.iter().map(|(k, _)| *k).collect();
        assert_eq!(keys, vec![1, 3, 3]);
        assert!(m.iter().nth(2).unwrap().1.polygon().0[0].exterior().0[0].x > 4.0);
    }

    #[test]
    fn admin_list_dedup() {
        let mut l = AdminList::new();
        assert_eq!(l.add_admin("Netherlands", "", "NL", ""), 0);
        assert_eq!(l.add_admin("Belgium", "Flanders", "BE", "VLG"), 1);
        assert_eq!(l.add_admin("Netherlands", "", "NL", ""), 0);
        assert!(!l.admin_has_state(0));
        assert!(l.admin_has_state(1));
        assert_eq!(l.name_at(l.admins[1].state_offset()), Some("Flanders"));
    }
}
