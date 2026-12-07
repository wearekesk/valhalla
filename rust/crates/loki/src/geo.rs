//! Thin geometry shim over `midgard::PointLL`.
//!
//! The functions here are line-by-line ports of the `midgard` pieces loki uses (`pointll.cc`,
//! `distanceapproximator.h`, `util.cc`, `tiles.cc`, `aabb2.cc`, `linesegment2.cc`,
//! `polyline2.cc`). They only touch points through `PointLL::new`, `lng()` and `lat()`, so they
//! work with both the Wave 0 and the rewritten midgard. Each item names the midgard API it
//! stands in for; once the rewritten midgard is merged they can be replaced by those calls.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

pub use midgard::PointLL;

pub const K_PI_D: f64 = std::f64::consts::PI;
pub const K_RAD_PER_DEG: f32 = 3.141_592_65_f32 / 180.0;
pub const K_RAD_PER_DEG_D: f64 = K_PI_D / 180.0;
pub const K_DEG_PER_RAD_D: f64 = 180.0 / K_PI_D;
pub const K_RAD_EARTH_METERS_D: f64 = 6_378_160.187;
/// `kMetersPerDegreeLat` is a `constexpr float`.
pub const K_METERS_PER_DEGREE_LAT: f64 = 110_567.0_f32 as f64;
/// `RAD_PER_METER` of `pointll.h`.
pub const RAD_PER_METER: f64 = 1.0 / 6_378_160.187;

#[inline]
pub fn sqr(v: f64) -> f64 {
    v * v
}

#[inline]
pub fn ll(lng: f64, lat: f64) -> PointLL {
    PointLL::new(lng, lat)
}

#[inline]
fn same(a: &PointLL, b: &PointLL) -> bool {
    a.lng() == b.lng() && a.lat() == b.lat()
}

/// `PointLL::Distance`: haversine distance in meters (`midgard::PointLL::distance`).
pub fn distance(a: &PointLL, b: &PointLL) -> f64 {
    if same(a, b) {
        return 0.0;
    }
    let phi1 = a.lat() * K_RAD_PER_DEG_D;
    let phi2 = b.lat() * K_RAD_PER_DEG_D;
    let dphi = phi2 - phi1;
    let lambda1 = a.lng() * K_RAD_PER_DEG_D;
    let lambda2 = b.lng() * K_RAD_PER_DEG_D;
    let dlambda = lambda2 - lambda1;
    let c1 = phi1.cos();
    let c2 = phi2.cos();
    let sdphi2 = (dphi / 2.0).sin();
    let sdlmb2 = (dlambda / 2.0).sin();
    let mut h = sdphi2 * sdphi2 + c1 * c2 * sdlmb2 * sdlmb2;
    h = 1.0_f64.min(0.0_f64.max(h));
    let d = 2.0 * h.sqrt().asin();
    K_RAD_EARTH_METERS_D * d
}

/// `PointLL::DistanceSquared`: approximate squared meters (`midgard::PointLL::distance_squared`).
pub fn distance_squared(a: &PointLL, b: &PointLL) -> f64 {
    DistanceApproximator::new(a).distance_squared(b)
}

/// `PointLL::Heading`: initial bearing in `[0,360)` (`midgard::PointLL::heading`).
pub fn heading(a: &PointLL, b: &PointLL) -> f64 {
    if same(a, b) {
        return 0.0;
    }
    let lat1 = a.lat() * K_RAD_PER_DEG_D;
    let lat2 = b.lat() * K_RAD_PER_DEG_D;
    let dlng = (b.lng() - a.lng()) * K_RAD_PER_DEG_D;
    let y = dlng.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlng.cos();
    let bearing = y.atan2(x) * K_DEG_PER_RAD_D;
    if bearing < 0.0 {
        bearing + 360.0
    } else {
        bearing
    }
}

/// `PointLL::PointAlongSegment` (`midgard::PointLL::point_along_segment`).
pub fn point_along_segment(a: &PointLL, p: &PointLL, dist: f64) -> PointLL {
    if dist == 0.0 {
        return *a;
    }
    if dist == 1.0 {
        return *p;
    }
    let lon1 = a.lng() * -K_RAD_PER_DEG_D;
    let lat1 = a.lat() * K_RAD_PER_DEG_D;
    let lon2 = p.lng() * -K_RAD_PER_DEG_D;
    let lat2 = p.lat() * K_RAD_PER_DEG_D;
    let sl1 = lat1.sin();
    let sl2 = lat2.sin();
    let cl1 = lat1.cos();
    let cl2 = lat2.cos();
    let d = (sl1 * sl2 + cl1 * cl2 * (lon1 - lon2).cos()).acos();
    let sd = d.sin();
    // identical points, nothing to interpolate. Handles NaN as well
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(sd > 0.0) {
        return *a;
    }
    let a_ = (d * (1.0 - dist)).sin() / sd;
    let b_ = (d * dist).sin() / sd;
    let acs1 = a_ * cl1;
    let bcs2 = b_ * cl2;
    let x = acs1 * lon1.cos() + bcs2 * lon2.cos();
    let y = acs1 * lon1.sin() + bcs2 * lon2.sin();
    let z = a_ * sl1 + b_ * sl2;
    ll(
        y.atan2(x) * -K_DEG_PER_RAD_D,
        z.atan2((x * x + y * y).sqrt()) * K_DEG_PER_RAD_D,
    )
}

/// `midgard::length(shape)` over `PointLL::Distance`.
pub fn length(pts: &[PointLL]) -> f64 {
    let mut length = 0.0;
    for w in pts.windows(2) {
        length += distance(&w[0], &w[1]);
    }
    length
}

/// `DistanceApproximator<PointLL>` (`midgard::DistanceApproximator`).
#[derive(Debug, Clone, Copy)]
pub struct DistanceApproximator {
    centerlat: f64,
    centerlng: f64,
    m_lng_scale: f64,
    m_per_lng_degree: f64,
}

impl DistanceApproximator {
    pub fn new(p: &PointLL) -> Self {
        let centerlat = p.lat();
        let m_lng_scale = Self::lng_scale_per_lat(centerlat);
        Self {
            centerlat,
            centerlng: p.lng(),
            m_lng_scale,
            m_per_lng_degree: m_lng_scale * K_METERS_PER_DEGREE_LAT,
        }
    }

    pub fn get_lng_scale(&self) -> f64 {
        self.m_lng_scale
    }

    pub fn get_meters_per_lng_degree(&self) -> f64 {
        self.m_per_lng_degree
    }

    #[inline]
    pub fn distance_squared(&self, p: &PointLL) -> f64 {
        sqr((p.lat() - self.centerlat) * K_METERS_PER_DEGREE_LAT)
            + sqr((p.lng() - self.centerlng) * self.m_per_lng_degree)
    }

    pub fn meters_per_lng_degree(lat: f64) -> f64 {
        Self::lng_scale_per_lat(lat) * K_METERS_PER_DEGREE_LAT
    }

    /// `cosf(lat * kRadPerDeg)`.
    #[inline]
    pub fn lng_scale_per_lat(lat: f64) -> f64 {
        f64::from(((lat * f64::from(K_RAD_PER_DEG)) as f32).cos())
    }
}

/// `projector_t` (`midgard::util::Projector`).
#[derive(Debug, Clone, Copy)]
pub struct Projector {
    pub lon_scale: f64,
    pub lat: f64,
    pub lng: f64,
    pub approx: DistanceApproximator,
}

impl Projector {
    pub fn new(p: &PointLL) -> Self {
        let approx = DistanceApproximator::new(p);
        Self {
            lon_scale: approx.get_lng_scale(),
            lat: p.lat(),
            lng: p.lng(),
            approx,
        }
    }

    /// `operator()(u, v)`.
    #[inline]
    pub fn project(&self, u: &PointLL, v: &PointLL) -> PointLL {
        if same(u, v) {
            return *u;
        }
        let bx = v.lng() - u.lng();
        let by = v.lat() - u.lat();
        let bx2 = bx * self.lon_scale;
        let sq = bx2 * bx2 + by * by;
        let mut scale = (self.lng - u.lng()) * self.lon_scale * bx2 + (self.lat - u.lat()) * by;
        if scale <= 0.0 {
            return *u;
        } else if scale >= sq {
            return *v;
        }
        scale /= sq;
        ll(u.lng() + bx * scale, u.lat() + by * scale)
    }
}

/// `midgard::tangent_angle` with the default segment range.
pub fn tangent_angle(
    index: usize,
    point: &PointLL,
    shape: &[PointLL],
    sample_distance: f32,
    forward: bool,
) -> f32 {
    let first_segment_index = 0usize.min(index);
    let last_segment_index = usize::MAX.max(index).min(shape.len() - 1);
    let increment: isize = if forward { -1 } else { 1 };
    let first_end = if forward {
        first_segment_index
    } else {
        last_segment_index
    } as isize;
    let second_end = if forward {
        last_segment_index
    } else {
        first_segment_index
    } as isize;

    let mut remaining = sample_distance;
    let mut u = *point;
    let mut i = index as isize + isize::from(forward);
    while remaining > 0.0 && i != first_end {
        i += increment;
        let d = distance(&u, &shape[i as usize]);
        if f64::from(remaining) <= d {
            let coef = f64::from(remaining) / d;
            u = point_along_segment(&u, &shape[i as usize], coef);
            return heading(&u, point) as f32;
        }
        u = shape[i as usize];
        remaining = (f64::from(remaining) - d) as f32;
    }

    let mut v = *point;
    i = index as isize + isize::from(!forward);
    while remaining > 0.0 && i != second_end {
        i -= increment;
        let d = distance(&v, &shape[i as usize]);
        if f64::from(remaining) <= d {
            let coef = f64::from(remaining) / d;
            v = point_along_segment(&v, &shape[i as usize], coef);
            return heading(&u, &v) as f32;
        }
        v = shape[i as usize];
        remaining = (f64::from(remaining) - d) as f32;
    }
    heading(&u, &v) as f32
}

/// `PointLL::ClosestPoint(pts)` with its default arguments: `(point, meters, segment index)`.
pub fn closest_point(p: &PointLL, pts: &[PointLL]) -> (PointLL, f64, i32) {
    let pivot_index = 0i32;
    if pts.is_empty() {
        return (ll(midgard_invalid(), midgard_invalid()), f64::MAX, -1);
    }
    let mut closest_segment = pivot_index;
    let mut closest = pts[0];
    let approx = DistanceApproximator::new(p);
    let mut mindistsqr = approx.distance_squared(&closest);
    let lng_scale = approx.get_lng_scale();
    for reverse in [true, false] {
        let dist_cutoff = if reverse { 0.0 } else { f64::INFINITY };
        let increment: i32 = if reverse { -1 } else { 1 };
        let mut indices: i32 = if reverse {
            pivot_index
        } else {
            (pts.len() as i32 - 1) - pivot_index
        };
        let mut index = pivot_index - i32::from(reverse);
        while indices > 0 && dist_cutoff > 0.0 {
            let u = &pts[index as usize];
            let v = &pts[index as usize + 1];
            let bx = v.lng() - u.lng();
            let by = v.lat() - u.lat();
            let bx2 = bx * lng_scale;
            let sq = bx2 * bx2 + by * by;
            let scale = if sq > 0.0 {
                ((p.lng() - u.lng()) * lng_scale * bx2 + (p.lat() - u.lat()) * by) / sq
            } else {
                0.0
            };
            let mut right_most = false;
            let point = if scale <= 0.0 {
                ll(u.lng(), u.lat())
            } else if scale >= 1.0 {
                right_most = true;
                ll(v.lng(), v.lat())
            } else {
                ll(u.lng() + bx * scale, u.lat() + by * scale)
            };
            let sq_distance = approx.distance_squared(&point);
            if sq_distance < mindistsqr {
                closest_segment = index + i32::from(right_most);
                mindistsqr = sq_distance;
                closest = point;
            }
            index += increment;
            indices -= 1;
        }
    }
    (closest, mindistsqr.sqrt(), closest_segment)
}

/// `(double)0xBADBADBAD`, the invalid coordinate.
pub fn midgard_invalid() -> f64 {
    0xB_ADBA_DBAD_u64 as f64
}

/// `LineSegment2::IsLeft`.
#[inline]
pub fn is_left(a: &PointLL, b: &PointLL, p: &PointLL) -> f64 {
    (b.lng() - a.lng()) * (p.lat() - a.lat()) - (p.lng() - a.lng()) * (b.lat() - a.lat())
}

/// `LineSegment2<PointLL>::Intersect(segment, intersect)`.
pub fn segments_intersect(a: &PointLL, b: &PointLL, c: &PointLL, d: &PointLL) -> Option<PointLL> {
    let bx = b.lng() - a.lng();
    let by = b.lat() - a.lat();
    let dx = d.lng() - c.lng();
    let dy = d.lat() - c.lat();
    // d.GetPerpendicular(false) = (-dy, dx)
    let (dpx, dpy) = (-dy, dx);
    let dtb = dpx * bx + dpy * by;
    if dtb == 0.0 {
        return None;
    }
    let cx = c.lng() - a.lng();
    let cy = c.lat() - a.lat();
    let t = (dpx * cx + dpy * cy) / dtb;
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let (bpx, bpy) = (-by, bx);
    let u = (bpx * cx + bpy * cy) / dtb;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    Some(ll(a.lng() + bx * t, a.lat() + by * t))
}

/// `midgard::polygon_area`: signed shoelace area, positive for counter clockwise.
pub fn polygon_area(polygon: &[PointLL]) -> f64 {
    let (Some(front), Some(back)) = (polygon.first(), polygon.last()) else {
        return 0.0;
    };
    let mut area = if same(back, front) {
        0.0
    } else {
        back.lng() * front.lat() - back.lat() * front.lng()
    };
    for w in polygon.windows(2) {
        area += w[0].lng() * w[1].lat() - w[0].lat() * w[1].lng();
    }
    area * 0.5
}

fn quadrant_type(pt1: &PointLL, pt2: &PointLL) -> i8 {
    if pt1.lng() > pt2.lng() {
        if pt1.lat() > pt2.lat() { 0 } else { 3 }
    } else if pt1.lat() > pt2.lat() {
        1
    } else {
        2
    }
}

fn x_intercept(pt1: &PointLL, pt2: &PointLL, y: f64) -> f64 {
    pt2.lng() - ((pt2.lat() - y) * ((pt1.lng() - pt2.lng()) / (pt1.lat() - pt2.lat())))
}

/// `midgard::point_in_poly`: quadrant counting.
pub fn point_in_poly(pt: &PointLL, poly: &[PointLL]) -> bool {
    if poly.is_empty() {
        return false;
    }
    let mut quad = quadrant_type(&poly[0], pt);
    let mut angle: i8 = 0;
    for i in 0..poly.len() {
        let vertex = poly[i];
        let next_vertex = &poly[(i + 1) % poly.len()];
        let next_quad = quadrant_type(next_vertex, pt);
        let mut delta = next_quad.wrapping_sub(quad);
        match delta {
            3 => delta = -1,
            -3 => delta = 1,
            2 | -2 if x_intercept(&vertex, next_vertex, pt.lat()) > pt.lng() => delta = -delta,
            _ => {}
        }
        angle = angle.wrapping_add(delta);
        quad = next_quad;
    }
    angle == 4 || angle == -4
}

/// `midgard::resample_spherical_polyline(polyline, resolution, preserve)`.
pub fn resample_spherical_polyline(
    polyline: &[PointLL],
    resolution: f64,
    preserve: bool,
) -> Vec<PointLL> {
    if polyline.is_empty() {
        return Vec::new();
    }
    let mut resampled = vec![polyline[0]];
    let resolution = resolution * RAD_PER_METER;
    let mut remaining = resolution;
    let mut last = polyline[0];
    for p in &polyline[1..] {
        let lon2 = p.lng() * -K_RAD_PER_DEG_D;
        let lat2 = p.lat() * K_RAD_PER_DEG_D;
        let mut d = if same(&last, p) {
            0.0
        } else {
            ((last.lat() * K_RAD_PER_DEG_D).sin() * lat2.sin()
                + (last.lat() * K_RAD_PER_DEG_D).cos()
                    * lat2.cos()
                    * (last.lng() * -K_RAD_PER_DEG_D - lon2).cos())
            .acos()
        };
        if d.is_nan() {
            d = 0.0;
        }
        while d > remaining {
            let lon1 = last.lng() * -K_RAD_PER_DEG_D;
            let lat1 = last.lat() * K_RAD_PER_DEG_D;
            let sd = d.sin();
            let a = (d - remaining).sin() / sd;
            let acs1 = a * lat1.cos();
            let b = remaining.sin() / sd;
            let bcs2 = b * lat2.cos();
            let x = acs1 * lon1.cos() + bcs2 * lon2.cos();
            let y = acs1 * lon1.sin() + bcs2 * lon2.sin();
            let z = a * lat1.sin() + b * lat2.sin();
            last = ll(
                y.atan2(x) * -K_DEG_PER_RAD_D,
                z.atan2((x * x + y * y).sqrt()) * K_DEG_PER_RAD_D,
            );
            resampled.push(last);
            d -= remaining;
            remaining = resolution;
        }
        remaining -= d;
        last = *p;
        if preserve {
            resampled.push(last);
        }
    }
    resampled
}

/// `midgard::encode(points, precision)`: Google polyline encoding, `precision` being `1e5` or
/// `1e6`.
pub fn encode_polyline(points: &[PointLL], precision: i32) -> String {
    let mut output = String::with_capacity(points.len() * 8);
    let mut write_varint = |mut number: u32| {
        while number >= 0x20 {
            let next = (0x20 | (number & 0x1f)) + 63;
            output.push(char::from(next as u8));
            number >>= 5;
        }
        output.push(char::from((number + 63) as u8));
    };
    let zigzag = |n: i32| ((n << 1) ^ (n >> 31)) as u32;
    let (mut last_lon, mut last_lat) = (0i32, 0i32);
    for p in points {
        let lon = (p.lng() * f64::from(precision)).round() as i32;
        let lat = (p.lat() * f64::from(precision)).round() as i32;
        write_varint(zigzag(lat.wrapping_sub(last_lat)));
        write_varint(zigzag(lon.wrapping_sub(last_lon)));
        last_lon = lon;
        last_lat = lat;
    }
    output
}

/// `AABB2<PointLL>` (`midgard::AABB2<PointLL>`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BBox {
    pub minx: f64,
    pub miny: f64,
    pub maxx: f64,
    pub maxy: f64,
}

impl BBox {
    pub const fn new(minx: f64, miny: f64, maxx: f64, maxy: f64) -> Self {
        Self {
            minx,
            miny,
            maxx,
            maxy,
        }
    }

    pub fn from_points(min: &PointLL, max: &PointLL) -> Self {
        Self::new(min.lng(), min.lat(), max.lng(), max.lat())
    }

    /// `AABB2(const std::vector<coord_t>&)`.
    pub fn from_pts(pts: &[PointLL]) -> Self {
        let Some(first) = pts.first() else {
            return Self::default();
        };
        let mut b = Self::new(first.lng(), first.lat(), first.lng(), first.lat());
        for p in &pts[1..] {
            if p.lng() < b.minx {
                b.minx = p.lng();
            } else if p.lng() > b.maxx {
                b.maxx = p.lng();
            }
            if p.lat() < b.miny {
                b.miny = p.lat();
            } else if p.lat() > b.maxy {
                b.maxy = p.lat();
            }
        }
        b
    }

    pub fn minx(&self) -> f64 {
        self.minx
    }
    pub fn miny(&self) -> f64 {
        self.miny
    }
    pub fn maxx(&self) -> f64 {
        self.maxx
    }
    pub fn maxy(&self) -> f64 {
        self.maxy
    }
    pub fn minpt(&self) -> PointLL {
        ll(self.minx, self.miny)
    }
    pub fn maxpt(&self) -> PointLL {
        ll(self.maxx, self.maxy)
    }
    pub fn width(&self) -> f64 {
        self.maxx - self.minx
    }
    pub fn height(&self) -> f64 {
        self.maxy - self.miny
    }

    /// Half open: the max edges are outside.
    pub fn contains(&self, pt: &PointLL) -> bool {
        pt.lng() >= self.minx
            && pt.lat() >= self.miny
            && pt.lng() < self.maxx
            && pt.lat() < self.maxy
    }

    pub fn intersects(&self, r2: &BBox) -> bool {
        !((r2.minx < self.minx && r2.maxx < self.minx)
            || (r2.miny < self.miny && r2.maxy < self.miny)
            || (r2.minx > self.maxx && r2.maxx > self.maxx)
            || (r2.miny > self.maxy && r2.maxy > self.maxy))
    }

    #[must_use]
    pub fn intersection(&self, b: &BBox) -> BBox {
        if !self.intersects(b) {
            return Self::default();
        }
        Self::new(
            self.minx.max(b.minx),
            self.miny.max(b.miny),
            self.maxx.min(b.maxx),
            self.maxy.min(b.maxy),
        )
    }

    /// `Intersects(a, b)`: does the segment touch the box.
    pub fn intersects_line(&self, a: &PointLL, b: &PointLL) -> bool {
        if self.contains(a) || self.contains(b) {
            return true;
        }
        if (a.lng() < self.minx && b.lng() < self.minx)
            || (a.lat() < self.miny && b.lat() < self.miny)
            || (a.lng() > self.maxx && b.lng() > self.maxx)
            || (a.lat() > self.maxy && b.lat() > self.maxy)
        {
            return false;
        }
        let s1 = is_left(a, b, &ll(self.minx, self.miny));
        (s1 * is_left(a, b, &ll(self.minx, self.maxy)) <= 0.0)
            || (s1 * is_left(a, b, &ll(self.maxx, self.maxy)) <= 0.0)
            || (s1 * is_left(a, b, &ll(self.maxx, self.miny)) <= 0.0)
    }
}

/// `Tiles<PointLL>` restricted to the world tilings of `TileHierarchy` (`midgard::Tiles`).
#[derive(Debug, Clone, Copy)]
pub struct Tiles {
    tilebounds: BBox,
    tilesize: f32,
    nrows: i32,
    ncolumns: i32,
    nsubdivisions: u16,
    subdivision_size: f32,
}

impl Tiles {
    pub fn new(bounds: BBox, tilesize: f32, subdivisions: u16) -> Self {
        let ts = f64::from(tilesize);
        Self {
            tilebounds: bounds,
            tilesize,
            nrows: (bounds.height() / ts).round() as i32,
            ncolumns: (bounds.width() / ts).round() as i32,
            nsubdivisions: subdivisions,
            subdivision_size: tilesize / f32::from(subdivisions),
        }
    }

    /// The tiling of the most local hierarchy level (`TileHierarchy::levels().back().tiles`).
    pub fn local() -> Self {
        let level = baldr::TileHierarchy::levels()
            .last()
            .expect("tile hierarchy has levels");
        Self::new(
            BBox::new(-180.0, -90.0, 180.0, 90.0),
            level.tiles.tile_size(),
            level.tiles.nsubdivisions(),
        )
    }

    /// The level id of the most local hierarchy level.
    pub fn local_level() -> u8 {
        baldr::TileHierarchy::levels()
            .last()
            .expect("tile hierarchy has levels")
            .level
    }

    pub fn tile_size(&self) -> f32 {
        self.tilesize
    }
    pub fn subdivision_size(&self) -> f32 {
        self.subdivision_size
    }
    pub fn nsubdivisions(&self) -> u16 {
        self.nsubdivisions
    }
    pub fn ncolumns(&self) -> i32 {
        self.ncolumns
    }
    pub fn nrows(&self) -> i32 {
        self.nrows
    }
    pub fn tile_bounds(&self) -> BBox {
        self.tilebounds
    }

    pub fn row(&self, y: f64) -> i32 {
        if y < self.tilebounds.miny || y > self.tilebounds.maxy {
            return -1;
        }
        if y == self.tilebounds.maxy {
            self.nrows - 1
        } else {
            ((y - self.tilebounds.miny) / f64::from(self.tilesize)) as i32
        }
    }

    pub fn col(&self, x: f64) -> i32 {
        if x < self.tilebounds.minx || x > self.tilebounds.maxx {
            return -1;
        }
        let col = (x - self.tilebounds.minx) / f64::from(self.tilesize);
        if col >= f64::from(self.ncolumns) {
            return self.ncolumns - 1;
        }
        if col >= 0.0 {
            col as i32
        } else {
            (col - 1.0) as i32
        }
    }

    pub fn tile_id(&self, p: &PointLL) -> i32 {
        let (y, x) = (p.lat(), p.lng());
        if y < self.tilebounds.miny
            || x < self.tilebounds.minx
            || y > self.tilebounds.maxy
            || x > self.tilebounds.maxx
        {
            return -1;
        }
        self.row(y) * self.ncolumns + self.col(x)
    }

    pub fn base(&self, tileid: i32) -> PointLL {
        let row = tileid / self.ncolumns;
        let col = tileid - (row * self.ncolumns);
        ll(
            self.tilebounds.minx + f64::from(col as f32 * self.tilesize),
            self.tilebounds.miny + f64::from(row as f32 * self.tilesize),
        )
    }

    /// `TileBounds(tileid)`.
    pub fn tile_bounds_of(&self, tileid: i32) -> BBox {
        let base = self.base(tileid);
        let ts = f64::from(self.tilesize);
        BBox::new(base.lng(), base.lat(), base.lng() + ts, base.lat() + ts)
    }

    /// `TileList(bbox)` (x wraps).
    pub fn tile_list(&self, bbox: &BBox) -> Vec<i32> {
        let tb = &self.tilebounds;
        let mut bboxes = Vec::new();
        if bbox.minx < tb.minx && bbox.maxx > tb.minx {
            bboxes.push(BBox::new(tb.minx, bbox.miny, bbox.maxx, bbox.maxy));
            bboxes.push(BBox::new(
                bbox.minx + tb.width(),
                bbox.miny,
                tb.maxx,
                bbox.maxy,
            ));
        } else if bbox.minx < tb.maxx && bbox.maxx > tb.maxx {
            bboxes.push(BBox::new(bbox.minx, bbox.miny, tb.maxx, bbox.maxy));
            bboxes.push(BBox::new(
                tb.minx,
                bbox.miny,
                bbox.maxx - tb.width(),
                bbox.maxy,
            ));
        } else {
            bboxes.push(bbox.intersection(tb));
        }
        let mut tilelist = Vec::new();
        for bb in &bboxes {
            let minrow = self.row(bb.miny).max(0);
            let maxrow = self.row(bb.maxy).max(0);
            let mincol = self.col(bb.minx).max(0);
            let maxcol = self.col(bb.maxx).max(0);
            for row in minrow..=maxrow {
                let first = row * self.ncolumns + mincol;
                tilelist.extend((0..=maxcol - mincol).map(|k| first + k));
            }
        }
        tilelist
    }

    /// `Intersect(linestring)`: tiles and bins a linestring passes through.
    pub fn intersect(&self, linestring: &[PointLL]) -> HashMap<i32, HashSet<u16>> {
        let mut intersection: HashMap<i32, HashSet<u16>> = HashMap::new();
        if linestring.is_empty() {
            return intersection;
        }
        let nsub = i32::from(self.nsubdivisions);
        let (ncolumns, nrows) = (self.ncolumns, self.nrows);
        let mut set_pixel = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= nsub * ncolumns || y >= nsub * nrows {
                return true;
            }
            let tile = (y / nsub) * ncolumns + x / nsub;
            let subdivision = ((y % nsub) * nsub + (x % nsub)) as u16;
            intersection.entry(tile).or_default().insert(subdivision);
            false
        };

        // long spherical segments are resampled so the linear approximation follows the geodesic
        let max_meters = f64::max(
            1.,
            f64::from(self.subdivision_size)
                * 0.25
                * DistanceApproximator::meters_per_lng_degree(linestring[0].lat()),
        );
        let resampled = if length(linestring) > max_meters {
            resample_spherical_polyline(linestring, max_meters, true)
        } else {
            Vec::new()
        };
        let line: &[PointLL] = if resampled.is_empty() {
            linestring
        } else {
            &resampled
        };
        let tb = self.tilebounds;
        let to_px = |v: f64, min: f64, extent: f64, n: i32| {
            (v - min) / extent * f64::from(n) * f64::from(nsub)
        };
        let mut vi = 0usize;
        let mut ui = 0usize;
        while vi != line.len() {
            let u = line[ui];
            let mut v = u;
            vi += 1;
            if vi != line.len() {
                v = line[vi];
            } else if line.len() > 1 {
                return intersection;
            }
            ui = vi;
            let x0 = to_px(u.lng(), tb.minx, tb.width(), ncolumns);
            let y0 = to_px(u.lat(), tb.miny, tb.height(), nrows);
            let x1 = to_px(v.lng(), tb.minx, tb.width(), ncolumns);
            let y1 = to_px(v.lat(), tb.miny, tb.height(), nrows);
            let ix0 = x0.floor() as i32;
            let ix1 = x1.floor() as i32;
            let iy0 = y0.floor() as i32;
            let iy1 = y1.floor() as i32;
            let dx = ix0.wrapping_sub(ix1);
            let dy = iy0.wrapping_sub(iy1);
            let ds = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy));
            if ds == 0 {
                set_pixel(ix0, iy0);
            } else if ds == 1 {
                set_pixel(ix0, iy0);
                set_pixel(ix1, iy1);
            } else {
                bresenham_line(x0, y0, x1, y1, &mut set_pixel);
            }
        }
        intersection
    }

    /// `Intersect(bbox)`: tiles and bins covered by a box.
    pub fn intersect_box(&self, bbox: &BBox) -> HashMap<i32, HashSet<u16>> {
        let mut intersection: HashMap<i32, HashSet<u16>> = HashMap::new();
        let nsub = i32::from(self.nsubdivisions);
        let x_pixels = self.ncolumns * nsub;
        let y_pixels = self.nrows * nsub;
        let tb = &self.tilebounds;
        let px = |v: f64, min: f64, n: i32, extent: f64| {
            (((v - min) * f64::from(n)) / extent).floor() as i32
        };
        let x0 = px(bbox.minx, tb.minx, x_pixels, tb.width()).max(0);
        let y0 = px(bbox.miny, tb.miny, y_pixels, tb.height()).max(0);
        let x1 = px(bbox.maxx, tb.minx, x_pixels, tb.width()).min(x_pixels - 1);
        let y1 = px(bbox.maxy, tb.miny, y_pixels, tb.height()).min(y_pixels - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let tile_id = (y / nsub) * self.ncolumns + (x / nsub);
                let bin = (y % nsub) * nsub + (x % nsub);
                intersection.entry(tile_id).or_default().insert(bin as u16);
            }
        }
        intersection
    }

    /// `ClosestFirst(seed)`.
    pub fn closest_first(&self, seed: &PointLL) -> ClosestFirst {
        ClosestFirst::new(*self, *seed)
    }

    /// `BinBBox(tile, bin)`.
    pub fn bin_bbox(&self, tile: i32, bin: u16) -> BBox {
        let bin_row = bin / self.nsubdivisions;
        let bin_col = bin % self.nsubdivisions;
        let tile_bounds = self.tile_bounds_of(tile);
        let ss = f64::from(self.subdivision_size);
        let llx = tile_bounds.minx + f64::from(bin_col) * ss;
        let lly = tile_bounds.miny + f64::from(bin_row) * ss;
        BBox::new(llx, lly, llx + ss, lly + ss)
    }

    fn get_neighboring_bin(&self, global_x: i32, global_y: i32, which: usize) -> (u32, u16) {
        const DX: [i32; 8] = [-1, -1, -1, 0, 1, 1, 1, 0];
        const DY: [i32; 8] = [-1, 0, 1, 1, 1, 0, -1, -1];
        let nsub = i32::from(self.nsubdivisions);
        let nx = if (global_x == self.ncolumns * nsub) || global_x == 0 {
            global_x
        } else {
            global_x + DX[which]
        };
        let ny = global_y + DY[which];
        let new_tileid = (nx / nsub) + (ny / nsub) * self.ncolumns;
        let new_binid = (nx % nsub) + (ny % nsub) * nsub;
        (new_tileid as u32, new_binid as u16)
    }

    /// `GetNeighboringBins<four_way>(tileid, binid)`.
    pub fn get_neighboring_bins(&self, tileid: u32, binid: u16, four_way: bool) -> Vec<(u32, u16)> {
        let ncol = self.ncolumns as u32;
        let nsub = i32::from(self.nsubdivisions);
        let tx = (tileid % ncol) as i32;
        let ty = (tileid / ncol) as i32;
        let bx = i32::from(binid as i16) % nsub;
        let by = i32::from(binid as i16) / nsub;
        let global_x = tx * nsub + bx;
        let global_y = ty * nsub + by;
        let (start, step) = if four_way { (1, 2) } else { (0, 1) };
        (start..8)
            .step_by(step)
            .map(|n| self.get_neighboring_bin(global_x, global_y, n))
            .collect()
    }
}

fn bresenham_line(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    set_pixel: &mut impl FnMut(i32, i32) -> bool,
) {
    let mut outside = set_pixel(x0.floor() as i32, y0.floor() as i32);
    let sx = if x0 < x1 { 1.0 } else { -1.0 };
    let dx = x1 - x0;
    let mut x = x0.floor() + f64::from(0.5f32);
    let sy = if y0 < y1 { 1.0 } else { -1.0 };
    let dy = y1 - y0;
    let mut y = y0.floor() + f64::from(0.5f32);
    while x.floor() != x1.floor() || y.floor() != y1.floor() {
        let tx = (dx * (y - y0) - dy * ((x + sx) - x0)).abs();
        let ty = (dx * ((y + sy) - y0) - dy * (x - x0)).abs();
        if tx < ty || (tx == ty && y0 == y1) {
            x += sx;
        } else {
            y += sy;
        }
        let o = set_pixel(x.floor() as i32, y.floor() as i32);
        if !outside && o {
            return;
        }
        outside = o;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Best(f64, i32);

impl Eq for Best {}

impl PartialOrd for Best {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Best {
    // reversed so BinaryHeap pops the smallest distance, then the smallest index
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .partial_cmp(&self.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.1.cmp(&self.1))
    }
}

/// `closest_first_generator_t`: yields `(tile, bin, distance)` closest first.
#[derive(Debug, Clone)]
pub struct ClosestFirst {
    tiles: Tiles,
    seed: PointLL,
    queued: HashSet<i32>,
    subcols: i32,
    subrows: i32,
    queue: BinaryHeap<Best>,
}

impl ClosestFirst {
    fn new(tiles: Tiles, seed: PointLL) -> Self {
        let nsub = i32::from(tiles.nsubdivisions());
        let subcols = tiles.ncolumns() * nsub;
        let subrows = tiles.nrows() * nsub;
        let tb = tiles.tile_bounds();
        let x = (seed.lng() - tb.minx) / tb.width() * f64::from(subcols);
        let y = (seed.lat() - tb.miny) / tb.height() * f64::from(subrows);
        let subdivision = (y as i32) * subcols + x as i32;
        let mut g = Self {
            tiles,
            seed,
            queued: HashSet::with_capacity(100),
            subcols,
            subrows,
            queue: BinaryHeap::new(),
        };
        g.queued.insert(subdivision);
        g.queue.push(Best(0.0, subdivision));
        g.neighbors(subdivision);
        g
    }

    fn dist(&self, sub: i32) -> f64 {
        let tb = self.tiles.tile_bounds();
        let ss = self.tiles.subdivision_size();
        let x = sub % self.subcols;
        let x0 = tb.minx + f64::from(x as f32 * ss);
        let x1 = tb.minx + f64::from((x + 1) as f32 * ss);
        let y = sub / self.subcols;
        let y0 = tb.miny + f64::from(y as f32 * ss);
        let y1 = tb.miny + f64::from((y + 1) as f32 * ss);
        let (sx, sy) = (self.seed.lng(), self.seed.lat());
        let mut corners = vec![ll(x0, y0), ll(x1, y0), ll(x0, y1), ll(x1, y1)];
        if x0 < sx && x1 > sx {
            corners.push(ll(sx, y0));
            corners.push(ll(sx, y1));
        }
        if y0 < sy && y1 > sy {
            corners.push(ll(x0, sy));
            corners.push(ll(x1, sy));
        }
        let mut d = f64::MAX;
        for c in &corners {
            let cd = distance(&self.seed, c);
            if cd < d {
                d = cd;
            }
        }
        d
    }

    fn neighbors(&mut self, s: i32) {
        const OFFSETS: [(i32, i32); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
        let x = s % self.subcols;
        let y = s / self.subcols;
        for off in OFFSETS {
            let ny = y + off.1;
            if ny == -1 || ny == self.subrows {
                continue;
            }
            let mut nx = x + off.0;
            if nx == -1 || nx == self.subcols {
                nx = (nx + self.subcols) % self.subcols;
            }
            let neighbor = ny * self.subcols + nx;
            if self.queued.insert(neighbor) {
                let d = self.dist(neighbor);
                self.queue.push(Best(d, neighbor));
            }
        }
    }

    /// Next closest `(tile, bin, distance)`; `None` (C++ throws) once every bin was returned.
    pub fn next_bin(&mut self) -> Option<(i32, u16, f64)> {
        let best = self.queue.pop()?;
        self.neighbors(best.1);
        let nsub = i32::from(self.tiles.nsubdivisions());
        let sx = best.1 % self.subcols;
        let sy = best.1 / self.subcols;
        let tile_column = sx / nsub;
        let tile_row = sy / nsub;
        let tile = tile_row * self.tiles.ncolumns() + tile_column;
        let subdivision = ((sy - tile_row * nsub) * nsub + (sx - tile_column * nsub)) as u16;
        Some((tile, subdivision, best.0))
    }
}

/// `Point2d` (`midgard::Point2d`): planar double precision point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point2d {
    pub x: f64,
    pub y: f64,
}

/// `Polyline2<Point2d>::Generalize(polyline, epsilon)` without exclusions or self intersection
/// avoidance: Douglas-Peucker on planar points.
pub fn generalize_planar(polyline: &mut Vec<Point2d>, epsilon: f64) {
    if epsilon <= 0.0 || polyline.len() < 3 {
        return;
    }
    let epsilon = epsilon * epsilon;
    let mut keep = vec![true; polyline.len()];
    let mut stack = vec![(0usize, polyline.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        if e <= s + 1 {
            continue;
        }
        // the point furthest from the line between the ends
        let a = polyline[s];
        let b = polyline[e];
        let mut dmax = f64::MIN;
        let mut idx = s;
        // right to left like the C++, so ties keep the rightmost point
        for i in (s + 1..e).rev() {
            let d = segment_distance_squared(&a, &b, &polyline[i]);
            if d > dmax {
                dmax = d;
                idx = i;
            }
        }
        if dmax >= epsilon {
            stack.push((idx, e));
            stack.push((s, idx));
        } else {
            for k in keep.iter_mut().take(e).skip(s + 1) {
                *k = false;
            }
        }
    }
    let mut i = 0;
    polyline.retain(|_| {
        let k = keep[i];
        i += 1;
        k
    });
}

/// Squared distance from `p` to the closest point of segment `a`-`b` (`LineSegment2::Distance`
/// squared, as used by Douglas-Peucker in `polyline2.cc`).
fn segment_distance_squared(a: &Point2d, b: &Point2d, p: &Point2d) -> f64 {
    let vx = b.x - a.x;
    let vy = b.y - a.y;
    let wx = p.x - a.x;
    let wy = p.y - a.y;
    let c1 = vx * wx + vy * wy;
    let (cx, cy) = if c1 <= 0.0 {
        (a.x, a.y)
    } else {
        let c2 = vx * vx + vy * vy;
        if c2 <= c1 {
            (b.x, b.y)
        } else {
            let t = c1 / c2;
            (a.x + vx * t, a.y + vy * t)
        }
    };
    (p.x - cx) * (p.x - cx) + (p.y - cy) * (p.y - cy)
}
