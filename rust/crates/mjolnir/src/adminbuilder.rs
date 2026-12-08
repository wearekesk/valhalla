//! Port of `src/mjolnir/adminbuilder.cc` (`BuildAdminFromPBF`).
//!
//! The C++ assembles each admin relation's member ways into rings, repairs every ring / polygon
//! with `GEOSBuffer(geom, 0, 8)` + `GEOSNormalize`, writes the multipolygon as WKT with
//! `std::setprecision(7)` and loads it into a SpatiaLite database, where SQL fills
//! `parent_admin` (`ST_Covers`), propagates `drive_on_right` / `allow_intersection_names` from the
//! parent, sets `supported_languages` and fills the `admin_access` table.
//!
//! Here the same rows are computed in Rust and written as FlatGeobuf (see [`crate::fgb`]), which
//! [`crate::admin::open_admin_source`] reads back:
//! - `GEOSBuffer(_, 0)`: a valid polygon keeps its coordinates (repeated points removed, as
//!   GEOS's offset curve builder does); an invalid one is resolved with `i_overlay`, keeping the
//!   regions of positive depth with each ring labelled by its own GEOS `isCCW` orientation, which
//!   is how GEOS's buffer builder labels them. `GEOSNormalize` is reproduced exactly.
//! - The WKT round trip rounds every coordinate to 7 significant digits (`%.7g`).
//! - `parent_admin` picks the covering admin with the highest `admin_level` below the child's;
//!   ties go to the highest rowid (SQLite walks `IdxLevel` backwards for the `ORDER BY ... DESC
//!   LIMIT 1`).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use config::Config;
use geo::kernels::{Kernel, RobustKernel};
use geo::{Covers, GeodesicArea, Intersects, Orientation, RemoveRepeatedPoints, Validation};
use geo_types::{Coord, Line, LineString, MultiPolygon, Polygon};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;
use tracing::{debug, error, info, warn};

use crate::admin::{AdminAttributes, AdminFeature, CountryAccessRecord, multipolygon_bbox};
use crate::adminconstants::{K_COUNTRY_ACCESS, K_SUPPORTED_LANGUAGES};
use crate::error::{MjolnirError, Result};
use crate::pbfadminparser::{self, OSMAdmin, OSMAdminData};

type Ring = Vec<Coord<f64>>;

fn key(c: Coord<f64>) -> (u64, u64) {
    (c.x.to_bits(), c.y.to_bits())
}

/// `Coordinate::compareTo`: x first, then y.
fn cmp_coord(a: Coord<f64>, b: Coord<f64>) -> Ordering {
    a.x.partial_cmp(&b.x)
        .unwrap_or(Ordering::Equal)
        .then(a.y.partial_cmp(&b.y).unwrap_or(Ordering::Equal))
}

/// `LineString::compareToSameClass`.
fn cmp_ring(a: &[Coord<f64>], b: &[Coord<f64>]) -> Ordering {
    for (p, q) in a.iter().zip(b) {
        let c = cmp_coord(*p, *q);
        if c != Ordering::Equal {
            return c;
        }
    }
    a.len().cmp(&b.len())
}

/// `Polygon::compareToSameClass`.
fn cmp_polygon(a: &Polygon<f64>, b: &Polygon<f64>) -> Ordering {
    cmp_ring(&a.exterior().0, &b.exterior().0)
        .then(a.interiors().len().cmp(&b.interiors().len()))
        .then_with(|| {
            for (h1, h2) in a.interiors().iter().zip(b.interiors()) {
                let c = cmp_ring(&h1.0, &h2.0);
                if c != Ordering::Equal {
                    return c;
                }
            }
            Ordering::Equal
        })
}

/// GEOS `Orientation::isCCW` on a closed ring (the "rising segment" algorithm). Rings with fewer
/// than 3 distinct positions (which GEOS rejects) are reported as not CCW.
pub(crate) fn is_ccw(ring: &[Coord<f64>]) -> bool {
    if ring.len() < 4 {
        return false;
    }
    let n_pts = ring.len() - 1;
    let mut up_hi = ring[0];
    let mut up_low: Option<Coord<f64>> = None;
    let mut prev_y = up_hi.y;
    let mut i_up_hi = 0usize;
    for (i, p) in ring.iter().enumerate().take(n_pts + 1).skip(1) {
        let py = p.y;
        if py > prev_y && py >= up_hi.y {
            i_up_hi = i;
            up_hi = *p;
            up_low = Some(ring[i - 1]);
        }
        prev_y = py;
    }
    // flat ring
    let Some(up_low) = up_low.filter(|_| i_up_hi != 0) else {
        return false;
    };
    let mut i_down_low = i_up_hi;
    loop {
        i_down_low = (i_down_low + 1) % n_pts;
        if i_down_low == i_up_hi || ring[i_down_low].y != up_hi.y {
            break;
        }
    }
    let down_low = ring[i_down_low];
    let i_down_hi = if i_down_low > 0 {
        i_down_low - 1
    } else {
        n_pts - 1
    };
    let down_hi = ring[i_down_hi];
    if up_hi == down_hi {
        if up_low == up_hi || down_low == up_hi || up_low == down_low {
            return false;
        }
        RobustKernel::orient2d(up_low, up_hi, down_low) == Orientation::CounterClockwise
    } else {
        down_hi.x - up_hi.x < 0.0
    }
}

/// GEOS `Polygon::normalize(ring, clockwise)`.
fn normalize_ring(ring: &mut Ring, clockwise: bool) {
    if ring.is_empty() {
        return;
    }
    let original_len = ring.len();
    let mut c: Ring = ring[..ring.len() - 1].to_vec();
    if c.is_empty() {
        return;
    }
    let mut min = 0;
    for i in 1..c.len() {
        if cmp_coord(c[i], c[min]) == Ordering::Less {
            min = i;
        }
    }
    c.rotate_left(min);
    c.push(c[0]);
    if original_len >= 4 && is_ccw(&c) == clockwise {
        c.reverse();
    }
    *ring = c;
}

/// GEOS `Polygon::normalize`: shell clockwise, holes counter-clockwise and sorted descending.
fn normalize_polygon(p: Polygon<f64>) -> Polygon<f64> {
    let (shell, holes) = p.into_inner();
    let mut shell = shell.0;
    normalize_ring(&mut shell, true);
    let mut holes: Vec<Ring> = holes
        .into_iter()
        .map(|h| {
            let mut h = h.0;
            normalize_ring(&mut h, false);
            h
        })
        .collect();
    holes.sort_by(|a, b| cmp_ring(b, a));
    Polygon::new(
        LineString(shell),
        holes.into_iter().map(LineString).collect(),
    )
}

/// `RepeatedPointRemover::removeRepeatedPoints`.
fn remove_repeated(r: &[Coord<f64>]) -> Ring {
    let mut out: Ring = Vec::with_capacity(r.len());
    for &c in r {
        if out.last() != Some(&c) {
            out.push(c);
        }
    }
    out
}

fn close(mut r: Ring) -> Ring {
    if let (Some(f), Some(l)) = (r.first().copied(), r.last().copied())
        && f != l
    {
        r.push(f);
    }
    r
}

/// Resolve an invalid polygon the way GEOS's buffer builder labels it: every ring's interior side
/// follows its own `isCCW`, and the regions of positive depth are kept.
fn resolve_invalid(shell: &Ring, holes: &[Ring]) -> Vec<Polygon<f64>> {
    let orient = |r: &Ring, ccw: bool| -> Vec<[f64; 2]> {
        let open = &r[..r.len() - 1];
        let mut v: Vec<[f64; 2]> = open.iter().map(|c| [c.x, c.y]).collect();
        if is_ccw(r) != ccw {
            v.reverse();
        }
        v
    };
    let mut contours = vec![orient(shell, true)];
    contours.extend(holes.iter().map(|h| orient(h, false)));
    contours
        .simplify_shape(FillRule::Positive)
        .into_iter()
        .filter_map(|shape| {
            let mut rings = shape
                .into_iter()
                .map(|c| LineString(close(c.into_iter().map(|[x, y]| Coord { x, y }).collect())));
            let outer = rings.next()?;
            Some(Polygon::new(outer, rings.collect()))
        })
        .collect()
}

/// geo's `Validation::is_valid`. Without holes it is the exterior ring checks, with geo's
/// all-pairs self-intersection test limited to segment pairs whose bounding boxes overlap (exact
/// segment intersection needs a common point, and the test is symmetric in the pair).
fn polygon_is_valid(poly: &Polygon<f64>) -> bool {
    if poly.interiors().iter().any(|r| !r.0.is_empty()) {
        return poly.is_valid();
    }
    let ring = poly.exterior();
    if ring.0.is_empty() {
        return true;
    }
    if ring.remove_repeated_points().0.len() < 4 {
        return false;
    }
    if ring.0.iter().any(|c| !c.x.is_finite() || !c.y.is_finite()) {
        return false;
    }
    !ring_self_intersects(ring)
}

fn ring_self_intersects(ring: &LineString<f64>) -> bool {
    let segs: Vec<Line<f64>> = ring.lines().collect();
    let bounds: Vec<[f64; 4]> = segs
        .iter()
        .map(|l| {
            [
                l.start.x.min(l.end.x),
                l.start.x.max(l.end.x),
                l.start.y.min(l.end.y),
                l.start.y.max(l.end.y),
            ]
        })
        .collect();
    let mut order: Vec<usize> = (0..segs.len()).collect();
    order.sort_by(|&a, &b| bounds[a][0].total_cmp(&bounds[b][0]));
    for (k, &i) in order.iter().enumerate() {
        let [_, ax1, ay0, ay1] = bounds[i];
        for &j in &order[k + 1..] {
            let [bx0, _, by0, by1] = bounds[j];
            if bx0 > ax1 {
                break;
            }
            if by1 < ay0 || by0 > ay1 {
                continue;
            }
            let (a, b) = (segs[i], segs[j]);
            if a.intersects(&b) && a.start != b.end && a.end != b.start {
                return true;
            }
        }
    }
    false
}

/// `GEOSBuffer(polygon, 0, 8)` + `GEOSNormalize`, returned as the normalized polygons.
fn buffer(shell: &Ring, holes: &[Ring]) -> Vec<Polygon<f64>> {
    let shell = remove_repeated(shell);
    if shell.len() < 4 {
        return vec![];
    }
    let holes: Vec<Ring> = holes
        .iter()
        .map(|h| remove_repeated(h))
        .filter(|h| h.len() >= 4)
        .collect();
    let poly = Polygon::new(
        LineString(shell.clone()),
        holes.iter().cloned().map(LineString).collect(),
    );
    let mut polys = if polygon_is_valid(&poly) {
        vec![poly]
    } else {
        resolve_invalid(&shell, &holes)
    };
    polys = polys.into_iter().map(normalize_polygon).collect();
    // GeometryCollection::normalize sorts descending
    polys.sort_by(|a, b| cmp_polygon(b, a));
    polys
}

/// `buffer_ring`: outer rings of the buffered polygon go to `rings`, holes to `inners`.
fn buffer_ring(ring: &Ring, rings: &mut Vec<Ring>, inners: &mut Vec<Ring>) {
    for p in buffer(ring, &[]) {
        let (shell, holes) = p.into_inner();
        rings.push(shell.0);
        inners.extend(holes.into_iter().map(|h| h.0));
    }
}

/// The `unordered_multimap<PointLL, size_t>` of line ends.
#[derive(Default)]
struct LineLookup {
    ends: HashMap<(u64, u64), Vec<usize>>,
    len: usize,
}

impl LineLookup {
    fn insert(&mut self, c: Coord<f64>, line: usize) {
        self.ends.entry(key(c)).or_default().push(line);
        self.len += 1;
    }

    fn find(&self, c: Coord<f64>) -> Option<usize> {
        self.ends.get(&key(c)).and_then(|v| v.last().copied())
    }

    fn erase(&mut self, c: Coord<f64>, line: usize) -> bool {
        let k = key(c);
        let Some(v) = self.ends.get_mut(&k) else {
            return false;
        };
        let Some(pos) = v.iter().rposition(|&l| l == line) else {
            return false;
        };
        v.remove(pos);
        if v.is_empty() {
            self.ends.remove(&k);
        }
        self.len -= 1;
        true
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// `to_segments`: the member ways of one role as lines plus a lookup of their ends.
fn to_segments(
    data: &OSMAdminData,
    admin: &OSMAdmin,
    name: &str,
    outer: bool,
    lines: &mut Vec<Ring>,
    lookup: &mut LineLookup,
) -> bool {
    for (&memberid, &role) in admin.ways.iter().zip(&admin.roles) {
        if role != outer {
            continue;
        }
        let Some(nodes) = data.way_map.get(&memberid) else {
            warn!("{name} ({}) is missing way member {memberid}", admin.id);
            return false;
        };
        let mut coords = Vec::with_capacity(nodes.len());
        for node_id in nodes {
            let Some(c) = data.shape_map.get(node_id) else {
                warn!(
                    "{name} ({}) with way member {memberid} is missing node {node_id}",
                    admin.id
                );
                return false;
            };
            coords.push(*c);
        }
        if let (Some(&f), Some(&b)) = (coords.first(), coords.last()) {
            lookup.insert(f, lines.len());
            lookup.insert(b, lines.len());
            lines.push(coords);
        }
    }
    true
}

/// `to_rings`: connect contiguous lines until rings form, then buffer each ring.
fn to_rings(
    info: &(String, u64),
    lines: &[Ring],
    lookup: &mut LineLookup,
    rings: &mut Vec<Ring>,
    inners: &mut Vec<Ring>,
) {
    let mut used = vec![false; lines.len()];
    let mut next_start = 0usize;
    while !lookup.is_empty() {
        // the first remaining line, entered at its front (both ends of a line leave together)
        while used[next_start] {
            next_start += 1;
        }
        let mut ring: Ring = Vec::new();
        let mut cur = Some((lines[next_start][0], next_start));
        while let Some((at, line_index)) = cur {
            used[line_index] = true;
            let line = &lines[line_index];
            let forward = if ring.is_empty() {
                at == line[0]
            } else {
                ring.last() == line.first()
            };
            let skip = usize::from(!ring.is_empty());
            if forward {
                ring.extend(line.iter().skip(skip));
            } else {
                ring.extend(line.iter().rev().skip(skip));
            }
            lookup.erase(at, line_index);
            let back = *ring.last().expect("non-empty ring");
            let erased = lookup.erase(back, line_index);
            debug_assert!(erased, "the other end of the line must be in the lookup");
            cur = lookup.find(back).map(|l| (back, l));
        }

        let back = *ring.last().expect("non-empty ring");
        if ring.len() < 4 || ring.first() != ring.last() {
            warn!(
                "Degenerate ring for {} ({})  near lat,lon {:.6},{:.6}",
                info.0, info.1, back.y, back.x
            );
            continue;
        }
        buffer_ring(&ring, rings, inners);
    }
}

/// boost::geometry::area on a clockwise-declared geographic ring: positive for clockwise rings.
fn boost_area(ring: &Ring) -> f64 {
    -Polygon::new(LineString(ring.clone()), vec![]).geodesic_area_signed()
}

/// `to_multipolygon`: assign each inner to the smallest outer covering it, then buffer each
/// polygon.
fn to_multipolygon(info: &(String, u64), outers: Vec<Ring>, inners: &[Ring]) -> Vec<Polygon<f64>> {
    struct PolygonData {
        outer: Ring,
        postponed_inners: Vec<Ring>,
        area: f64,
    }
    let mut polys: Vec<PolygonData> = outers
        .into_iter()
        .map(|outer| {
            let area = boost_area(&outer);
            PolygonData {
                outer,
                postponed_inners: vec![],
                area,
            }
        })
        .collect();
    polys.sort_by(|a, b| a.area.partial_cmp(&b.area).unwrap_or(Ordering::Equal));

    for inner in inners {
        let area = boost_area(inner);
        let inner_poly = Polygon::new(LineString(inner.clone()), vec![]);
        let found = polys.iter_mut().find(|poly| {
            poly.area > area
                && Polygon::new(LineString(poly.outer.clone()), vec![]).covers(&inner_poly)
        });
        match found {
            Some(poly) => poly.postponed_inners.push(inner.clone()),
            None => {
                if let Some(f) = inner.first() {
                    warn!(
                        "Inner with no outer {} ({})  near lat,lon {:.6},{:.6}",
                        info.0, info.1, f.y, f.x
                    );
                }
            }
        }
    }

    let mut multipolygon = Vec::with_capacity(polys.len());
    for poly in &polys {
        multipolygon.extend(buffer(&poly.outer, &poly.postponed_inners));
    }
    multipolygon
}

/// `std::setprecision(7)` on a double: 7 significant digits (`%.7g`).
fn round7(v: f64) -> f64 {
    format!("{v:.6e}").parse().unwrap_or(v)
}

fn round_polygon(p: Polygon<f64>) -> Polygon<f64> {
    let r = |ls: LineString<f64>| {
        LineString(
            ls.0.into_iter()
                .map(|c| Coord {
                    x: round7(c.x),
                    y: round7(c.y),
                })
                .collect(),
        )
    };
    let (shell, holes) = p.into_inner();
    Polygon::new(r(shell), holes.into_iter().map(r).collect())
}

/// The admin rows and `admin_access` rows built from parsed admin data, in SQLite rowid order.
pub fn build_admins(data: &OSMAdminData) -> (Vec<AdminFeature>, Vec<CountryAccessRecord>) {
    let names = &data.name_offset_map;
    let opt = |idx: u32| (idx != 0).then(|| names.name(idx).into_owned());

    let mut rows: Vec<AdminFeature> = Vec::new();
    for admin in &data.admins {
        let info = (names.name(admin.name_index).into_owned(), admin.id);
        debug!("Building admin: {}", info.0);

        let mut complete = true;
        let mut outers: Vec<Ring> = Vec::new();
        let mut inners: Vec<Ring> = Vec::new();
        for outer in [true, false] {
            let mut lines = Vec::new();
            let mut lookup = LineLookup::default();
            if !to_segments(data, admin, &info.0, outer, &mut lines, &mut lookup) {
                complete = false;
                break;
            }
            if outer {
                to_rings(&info, &lines, &mut lookup, &mut outers, &mut inners);
            } else {
                let mut inner_rings = Vec::new();
                let mut inner_holes = Vec::new();
                to_rings(
                    &info,
                    &lines,
                    &mut lookup,
                    &mut inner_rings,
                    &mut inner_holes,
                );
                inners.extend(inner_rings);
                inners.extend(inner_holes);
            }
        }

        if !complete || outers.is_empty() {
            warn!("{} ({}) is degenerate and will be skipped", info.0, info.1);
            continue;
        }

        let multipolygon: Vec<Polygon<f64>> = to_multipolygon(&info, outers, &inners)
            .into_iter()
            .map(round_polygon)
            .collect();
        if multipolygon.is_empty() {
            continue;
        }

        let level = u32::from(admin.admin_level);
        let country_or_state = level == 2 || level == 4;
        rows.push(AdminFeature {
            attributes: AdminAttributes {
                rowid: rows.len() as i64 + 1,
                admin_level: i64::from(admin.admin_level),
                iso_code: opt(admin.iso_code_index),
                parent_admin: None,
                name: Some(info.0),
                name_en: opt(admin.name_en_index),
                drive_on_right: country_or_state.then_some(i64::from(admin.drive_on_right)),
                allow_intersection_names: country_or_state
                    .then_some(i64::from(admin.allow_intersection_names)),
                default_language: opt(admin.default_language_index),
                supported_languages: None,
            },
            geometry: Arc::new(MultiPolygon(multipolygon)),
        });
    }
    info!("Inserted {} admin areas", rows.len());

    set_parents(&mut rows);
    info!("Done updating parent admin");

    // UPDATE ... SET drive_on_right = (parent's) WHERE parent_admin IS NOT NULL, row by row
    for i in 0..rows.len() {
        if let Some(p) = rows[i].attributes.parent_admin {
            let v = rows[(p - 1) as usize].attributes.drive_on_right;
            rows[i].attributes.drive_on_right = v;
        }
    }
    info!("Done updating drive on right column.");
    for i in 0..rows.len() {
        if let Some(p) = rows[i].attributes.parent_admin {
            let v = rows[(p - 1) as usize].attributes.allow_intersection_names;
            rows[i].attributes.allow_intersection_names = v;
        }
    }
    info!("Done updating allow intersection names column.");

    for (name, (level, languages)) in K_SUPPORTED_LANGUAGES {
        for row in &mut rows {
            let a = &mut row.attributes;
            if (a.name.as_deref() == Some(name) || a.name_en.as_deref() == Some(name))
                && a.admin_level == i64::from(*level)
            {
                a.supported_languages = Some((*languages).to_string());
            }
        }
    }
    info!("Done updating supported languages");

    let mut access = Vec::new();
    for (name, values) in K_COUNTRY_ACCESS {
        let Some(row) = rows.iter().find(|r| {
            r.attributes.name.as_deref() == Some(name)
                || r.attributes.name_en.as_deref() == Some(name)
        }) else {
            error!(
                "sqlite3_step() error: NOT NULL constraint failed: admin_access.admin_id.  Ignore \
                 if not using a planet extract or check if there was a name change for {name}"
            );
            continue;
        };
        access.push(CountryAccessRecord {
            admin_id: row.attributes.rowid,
            iso_code: row.attributes.iso_code.clone(),
            access: values.map(|v| (v != -1).then_some(i64::from(v))),
        });
    }
    (rows, access)
}

/// `UPDATE admins AS child SET parent_admin = (SELECT parent.rowid ... WHERE parent.admin_level <
/// child.admin_level AND ST_Covers(parent.geom, child.geom) ORDER BY parent.admin_level DESC
/// LIMIT 1)`.
fn set_parents(rows: &mut [AdminFeature]) {
    let bboxes: Vec<_> = rows
        .iter()
        .map(|r| multipolygon_bbox(&r.geometry))
        .collect();
    let mut parents = vec![None; rows.len()];
    for (ci, child) in rows.iter().enumerate() {
        let Some(cb) = bboxes[ci] else { continue };
        let mut best: Option<usize> = None;
        // IdxLevel walked backwards: highest level first, then highest rowid
        for (pi, parent) in rows.iter().enumerate().rev() {
            if parent.attributes.admin_level >= child.attributes.admin_level {
                continue;
            }
            if let Some(b) = best
                && rows[b].attributes.admin_level >= parent.attributes.admin_level
            {
                continue;
            }
            let Some(pb) = bboxes[pi] else { continue };
            if pb.minx > cb.minx || pb.miny > cb.miny || pb.maxx < cb.maxx || pb.maxy < cb.maxy {
                continue;
            }
            if parent.geometry.covers(child.geometry.as_ref()) {
                best = Some(pi);
            }
        }
        parents[ci] = best.map(|b| rows[b].attributes.rowid);
    }
    for (row, p) in rows.iter_mut().zip(parents) {
        row.attributes.parent_admin = p;
    }
}

/// `BuildAdminFromPBF`: `pt` is the `mjolnir` config section; the database is written as
/// FlatGeobuf to `pt.admin`. Returns `false` (after logging) where the C++ returns false.
pub fn build_admin_from_pbf(pt: &Config, input_files: &[String]) -> Result<bool> {
    let Some(database) = pt.get_optional::<String>("admin") else {
        error!("Admin config info not found. Admins will not be created.");
        return Ok(false);
    };
    let database = Path::new(&database);
    if let Some(parent) = database.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
        && std::fs::create_dir_all(parent).is_err()
    {
        error!("Can't create parent directory {}", parent.display());
        return Ok(false);
    }

    let data = pbfadminparser::parse(pt, input_files)?;
    let (admins, access) = build_admins(&data);

    info!("Writing database to disk.");
    if database.exists() {
        std::fs::remove_file(database)
            .map_err(|e| MjolnirError::io(database.display().to_string(), e))?;
    }
    crate::fgb::write_admins(database, &admins, &access)?;
    info!("Finished.");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(x: f64, y: f64) -> Coord<f64> {
        Coord { x, y }
    }

    #[test]
    fn normalize_matches_geos() {
        // CCW square starting at the top right becomes CW starting at the minimum coordinate
        let mut r = vec![c(1., 1.), c(0., 1.), c(0., 0.), c(1., 0.), c(1., 1.)];
        normalize_ring(&mut r, true);
        assert_eq!(
            r,
            vec![c(0., 0.), c(0., 1.), c(1., 1.), c(1., 0.), c(0., 0.)]
        );
        normalize_ring(&mut r, false);
        assert_eq!(
            r,
            vec![c(0., 0.), c(1., 0.), c(1., 1.), c(0., 1.), c(0., 0.)]
        );
    }

    #[test]
    fn polygon_validity_matches_geo() {
        let rings = [
            vec![c(0., 0.), c(2., 2.), c(0., 2.), c(2., 0.), c(0., 0.)],
            vec![c(0., 0.), c(3., 0.), c(3., 3.), c(0., 3.), c(0., 0.)],
            vec![c(0., 0.), c(0., 0.), c(3., 0.), c(3., 3.), c(0., 0.)],
            vec![
                c(0., 0.),
                c(4., 0.),
                c(4., 4.),
                c(2., 0.),
                c(0., 4.),
                c(0., 0.),
            ],
            vec![c(0., 0.), c(4., 0.), c(2., 0.), c(2., 3.), c(0., 0.)],
            vec![
                c(0., 0.),
                c(2., 0.),
                c(2., 2.),
                c(1., 0.),
                c(0., 2.),
                c(0., 0.),
            ],
            vec![
                c(0., 0.),
                c(3., 0.),
                c(3., 3.),
                c(1., 1.),
                c(1., 1.),
                c(0., 3.),
                c(0., 0.),
            ],
            vec![c(0., 0.), c(1., 0.), c(0., 0.), c(1., 0.), c(0., 0.)],
            vec![c(0., 0.), c(1., 0.), c(f64::NAN, 1.), c(0., 0.)],
            vec![c(0., 0.), c(1., 0.), c(0., 0.)],
            vec![],
        ];
        for r in rings {
            let poly = Polygon::new(LineString(r.clone()), vec![]);
            assert_eq!(polygon_is_valid(&poly), poly.is_valid(), "{r:?}");
        }
    }

    #[test]
    fn bowtie_keeps_the_lobe_of_the_ring_orientation() {
        // the highest point's lobe (top) is CCW, the bottom lobe is CW: GEOS keeps the top one
        let bowtie = vec![c(0., 0.), c(2., 2.), c(0., 2.), c(2., 0.), c(0., 0.)];
        let out = buffer(&bowtie, &[]);
        assert_eq!(out.len(), 1);
        let ext = &out[0].exterior().0;
        assert!(ext.iter().all(|p| p.y >= 1.0 - 1e-9), "{ext:?}");
    }

    #[test]
    fn valid_polygon_keeps_coordinates() {
        let r = vec![
            c(0., 0.),
            c(0., 0.),
            c(3., 0.),
            c(3., 3.),
            c(0., 3.),
            c(0., 0.),
        ];
        let out = buffer(&r, &[]);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0].exterior().0,
            vec![c(0., 0.), c(0., 3.), c(3., 3.), c(3., 0.), c(0., 0.)]
        );
    }

    #[test]
    fn precision_is_seven_significant_digits() {
        assert_eq!(round7(52.091234567), 52.09123);
        assert_eq!(round7(5.123456789), 5.123457);
        assert_eq!(round7(-0.000123456789), -0.0001234568);
    }
}
