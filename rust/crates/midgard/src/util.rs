//! Port of `valhalla/midgard/util.h` and `src/midgard/util.cc`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

use crate::aabb2::AABB2;
use crate::constants::{
    K_DEG_PER_RAD_D, K_HOUR_PER_SEC, K_KM_PER_MILE, K_METERS_PER_DEGREE_LAT, K_METERS_PER_KM,
    K_PI_OVER_2_D, K_RAD_EARTH_METERS_D, K_RAD_PER_DEG_D,
};
use crate::coord::Coord;
use crate::distanceapproximator::DistanceApproximator;
use crate::error::MidgardError;
use crate::point2::Point2d;
use crate::pointll::{PointLL, RAD_PER_METER};
use crate::polyline2::Polyline2;
use crate::precision::Precision;
use crate::random::{Mt19937, UniformRealDistributionF32};
use crate::tiles::Tiles;

/// ~0.00064m at kRadEarthMeters
const K_ANGULAR_DIST_EPSILON: f64 = 1e-10;

/// Time in seconds to travel `length` km at `speed` kph.
pub fn get_time(length: f32, speed: f32) -> i32 {
    if speed > 0.0 {
        (length / (speed * K_HOUR_PER_SEC) + 0.5) as i32
    } else {
        0
    }
}

/// Turn degree `[0,360)` from `from_heading` to `to_heading`.
pub fn get_turn_degree(from_heading: u32, to_heading: u32) -> u32 {
    (to_heading.wrapping_sub(from_heading).wrapping_add(360)) % 360
}

/// Absolute turn angle `[0,180]` between two headings in `[0,360)`.
pub fn get_turn_degree180(inbound: u16, outbound: u16) -> Result<u8, MidgardError> {
    if !(inbound < 360 && outbound < 360) {
        return Err(MidgardError::InvalidArgument(
            "expect angles to be within [0, 360)".into(),
        ));
    }
    let turn = (i32::from(inbound) - i32::from(outbound)).abs();
    Ok((if 180 < turn { 360 - turn } else { turn }) as u8)
}

/// Expand a bounding box by `meters` in every direction.
pub fn expand_meters(bbox: &AABB2<PointLL>, meters: f32) -> Result<AABB2<PointLL>, MidgardError> {
    if meters < 0.0 {
        return Err(MidgardError::InvalidArgument(
            "expect non-negative meters".into(),
        ));
    }
    let dlat = (f64::from(meters) / K_METERS_PER_DEGREE_LAT) as f32;
    let dlng1 = (f64::from(meters)
        / DistanceApproximator::<f64>::meters_per_lng_degree(bbox.miny())) as f32;
    let dlng2 = (f64::from(meters)
        / DistanceApproximator::<f64>::meters_per_lng_degree(bbox.maxy())) as f32;
    let dlng = if dlng1 < dlng2 { dlng2 } else { dlng1 };
    Ok(AABB2::new(
        bbox.minx() - f64::from(dlng),
        bbox.miny() - f64::from(dlat),
        bbox.maxx() + f64::from(dlng),
        bbox.maxy() + f64::from(dlat),
    ))
}

/// Bounding box `meters` around a point.
pub fn expand_meters_point(pt: &PointLL, meters: f32) -> Result<AABB2<PointLL>, MidgardError> {
    if meters < 0.0 {
        return Err(MidgardError::InvalidArgument(
            "expect non-negative meters".into(),
        ));
    }
    let dlat = (f64::from(meters) / K_METERS_PER_DEGREE_LAT) as f32;
    let dlng =
        (f64::from(meters) / DistanceApproximator::<f64>::meters_per_lng_degree(pt.lat())) as f32;
    let minpt = PointLL::new(pt.lng() - f64::from(dlng), pt.lat() - f64::from(dlat));
    let maxpt = PointLL::new(pt.lng() + f64::from(dlng), pt.lat() + f64::from(dlat));
    Ok(AABB2::from_points(&minpt, &maxpt))
}

#[inline]
pub fn sqr<T: std::ops::Mul<Output = T> + Copy>(a: T) -> T {
    a * a
}

/// `num / den` clamped to `[0,1]`, `0` when `den` is zero.
pub fn normalize(num: f32, den: f32) -> f32 {
    if 0.0 == den {
        0.0
    } else {
        let v = num / den;
        let v = if v < 0.0 { 0.0 } else { v };
        if 1.0 < v { 1.0 } else { v }
    }
}

/// Polyline length (`length(container)`).
pub fn length<C: Coord>(pts: &[C]) -> C::Value {
    if pts.len() < 2 {
        return C::Value::ZERO;
    }
    let mut length = C::Value::ZERO;
    for i in 1..pts.len() {
        length += pts[i].distance(&pts[i - 1]);
    }
    length
}

/// Polyline length over an iterator range (`length(begin, end)`).
pub fn length_range<C: Coord>(pts: &[C]) -> C::Value {
    if pts.is_empty() {
        return C::Value::ZERO;
    }
    let mut length = C::Value::ZERO;
    for i in 1..pts.len() {
        length += pts[i - 1].distance(&pts[i]);
    }
    length
}

/// The part of the polyline between the fractions `source` and `target` of its length.
pub fn trim_polyline<C: Coord>(pts: &[C], source: C::Value, target: C::Value) -> Vec<C> {
    let zero = C::Value::ZERO;
    let one = C::Value::ONE;
    if target < source || target < zero || one < source || pts.is_empty() {
        return Vec::new();
    }

    let source = clamp(source, zero, one);
    let target = clamp(target, zero, one);

    let total_length = length_range(pts);
    let mut prev_vertex_length = zero;
    let source_length = total_length * source;
    let target_length = total_length * target;

    let mut open = false;
    let mut clip = Vec::new();
    let mut prev_vertex = 0usize;
    for vertex in 1..pts.len() {
        let segment_length = pts[prev_vertex].distance(&pts[vertex]);
        let vertex_length = prev_vertex_length + segment_length;

        if !open && source_length < vertex_length {
            let offset = normalize(
                (source_length - prev_vertex_length).to_f32(),
                segment_length.to_f32(),
            );
            clip.push(
                pts[prev_vertex].point_along_segment(&pts[vertex], C::Value::from_f32(offset)),
            );
            open = true;
        }

        if open && target_length < vertex_length {
            let offset = normalize(
                (target_length - prev_vertex_length).to_f32(),
                segment_length.to_f32(),
            );
            clip.push(
                pts[prev_vertex].point_along_segment(&pts[vertex], C::Value::from_f32(offset)),
            );
            break;
        }

        if open {
            clip.push(pts[vertex]);
        }

        prev_vertex = vertex;
        prev_vertex_length = vertex_length;
    }

    if clip.is_empty() {
        clip.push(pts[prev_vertex]);
        clip.push(pts[prev_vertex]);
    }
    clip
}

/// Remove and return the first `dist` of the polyline; `pts` keeps the rest.
pub fn trim_front<C: Coord>(pts: &mut Vec<C>, dist: f32) -> Vec<C> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let mut result = vec![pts[0]];
    let mut d = 0.0f64;
    let dist_d = f64::from(dist);
    for p1 in 0..pts.len() - 1 {
        let p2 = p1 + 1;
        let segdist = pts[p1].distance(&pts[p2]).to_f64();
        if (d + segdist) > dist_d {
            let frac = (dist_d - d) / segdist;
            let midpoint = pts[p1].point_along_segment(&pts[p2], C::Value::from_f64(frac));
            result.push(midpoint);
            pts.drain(0..p1);
            pts[0] = midpoint;
            return result;
        }
        d += segdist;
        result.push(pts[p2]);
    }
    pts.clear();
    result
}

/// Trim the shape to the given distances along it, replacing the ends with the given
/// vertices when they are valid.
pub fn trim_shape(
    start: f32,
    start_vertex: PointLL,
    end: f32,
    end_vertex: PointLL,
    shape: &mut Vec<PointLL>,
) {
    let mut along = 0.0f32;
    if start_vertex.is_valid() && !shape.is_empty() {
        let mut current = 0usize;
        while current != shape.len() - 1 && along <= start {
            along = (f64::from(along) + shape[current + 1].distance(&shape[current])) as f32;
            current += 1;
        }
        current = current.saturating_sub(1);
        shape[current] = start_vertex;
        shape.drain(0..current);
        along = start;
    }

    if end_vertex.is_valid() && !shape.is_empty() {
        let mut current = 0usize;
        while current != shape.len() - 1 && along <= end {
            along = (f64::from(along) + shape[current + 1].distance(&shape[current])) as f32;
            current += 1;
        }
        shape[current] = end_vertex;
        shape.truncate(current + 1);
    }
}

/// Trim the shape to the fractions `[start_pct, end_pct]` of its length.
pub fn trim_shape_pct(start_pct: f32, end_pct: f32, shape: &mut Vec<PointLL>) {
    if shape.len() < 2 || (start_pct == 0.0 && end_pct == 1.0) {
        return;
    }
    let total = length(shape) as f32;
    let start_dist = start_pct * total;
    let end_dist = end_pct * total;

    let mut start_vertex = PointLL::default();
    let mut end_vertex = PointLL::default();
    let mut accumulated = 0.0f32;
    for i in 1..shape.len() {
        let seg_len = shape[i - 1].distance(&shape[i]) as f32;
        if !start_vertex.is_valid() && accumulated + seg_len >= start_dist {
            let pct = if seg_len > 0.0 {
                (start_dist - accumulated) / seg_len
            } else {
                0.0
            };
            start_vertex = shape[i - 1].point_along_segment(&shape[i], f64::from(pct));
        }
        if accumulated + seg_len >= end_dist {
            let pct = if seg_len > 0.0 {
                (end_dist - accumulated) / seg_len
            } else {
                0.0
            };
            end_vertex = shape[i - 1].point_along_segment(&shape[i], f64::from(pct));
            break;
        }
        accumulated += seg_len;
    }
    trim_shape(start_dist, start_vertex, end_dist, end_vertex, shape);
}

/// Tangent heading at `point` (on segment `index`) estimated over `sample_distance` meters.
/// Pass `usize::MAX` as `last_segment_index` for the C++ default.
pub fn tangent_angle(
    index: usize,
    point: &PointLL,
    shape: &[PointLL],
    sample_distance: f32,
    forward: bool,
    first_segment_index: usize,
    last_segment_index: usize,
) -> f32 {
    let first_segment_index = first_segment_index.min(index);
    let last_segment_index = last_segment_index.max(index).min(shape.len() - 1);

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
        let d = u.distance(&shape[i as usize]);
        if f64::from(remaining) <= d {
            let coef = f64::from(remaining) / d;
            u = u.point_along_segment(&shape[i as usize], coef);
            return u.heading(point) as f32;
        }
        u = shape[i as usize];
        remaining = (f64::from(remaining) - d) as f32;
    }

    let mut v = *point;
    i = index as isize + isize::from(!forward);
    while remaining > 0.0 && i != second_end {
        i -= increment;
        let d = v.distance(&shape[i as usize]);
        if f64::from(remaining) <= d {
            let coef = f64::from(remaining) / d;
            v = v.point_along_segment(&shape[i as usize], coef);
            return u.heading(&v) as f32;
        }
        v = shape[i as usize];
        remaining = (f64::from(remaining) - d) as f32;
    }

    u.heading(&v) as f32
}

/// Process memory statistics from `/proc/self/status`.
#[derive(Debug, Clone, Default)]
pub struct MemoryStatus {
    pub metrics: HashMap<String, (f64, String)>,
}

impl MemoryStatus {
    /// Collect the `Vm*` metrics, only those in `interest` when it is non-empty.
    pub fn new(interest: &HashSet<String>) -> Self {
        let mut metrics = HashMap::new();
        let Ok(content) = std::fs::read_to_string("/proc/self/status") else {
            return Self { metrics };
        };
        for line in content.lines() {
            if !(line.starts_with('V') || line.starts_with('m')) {
                continue;
            }
            let name = line.split(':').next().unwrap_or("").to_string();
            if !interest.is_empty() && !interest.contains(&name) {
                continue;
            }
            let digits: String = line.chars().filter(char::is_ascii_digit).collect();
            if digits.is_empty() {
                continue;
            }
            let Ok(kb) = digits.parse::<f64>() else {
                continue;
            };
            let mut metric = (kb * 1024.0, String::from("b"));
            for unit in ["B", "KB", "MB", "GB"] {
                metric.1 = unit.to_string();
                if metric.0 > 1024.0 {
                    metric.0 /= 1024.0;
                } else {
                    break;
                }
            }
            metrics.entry(name).or_insert(metric);
        }
        Self { metrics }
    }

    pub fn supported() -> bool {
        std::fs::metadata("/proc/self/status").is_ok()
    }
}

impl fmt::Display for MemoryStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, (value, unit)) in &self.metrics {
            writeln!(f, "{name}: {}{unit}", format_g(*value, 6))?;
        }
        Ok(())
    }
}

/// `printf("%.*g")` formatting, as used by default `std::ostream` double output.
pub fn format_g(v: f64, precision: usize) -> String {
    if v.is_nan() {
        return if v.is_sign_negative() {
            "-nan".into()
        } else {
            "nan".into()
        };
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let p = precision.max(1);
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let sci = format!("{:.*e}", p - 1, v);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if exp < -4 || exp >= p as i32 {
        let mantissa = strip_trailing_zeros(mantissa);
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exp.abs())
    } else {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        strip_trailing_zeros(&format!("{v:.decimals$}")).to_string()
    }
}

fn strip_trailing_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// Wrap `value` into `[lower, upper]`.
pub fn circular_range_clamp<T: Precision>(value: T, lower: T, upper: T) -> Result<T, MidgardError> {
    if lower >= upper {
        return Err(MidgardError::Runtime("invalid range for clamp".into()));
    }
    if lower <= value && value <= upper {
        return Ok(value);
    }
    let i = upper - lower;
    if value < lower {
        let mut d = lower - value;
        d -= T::from_i32((d / i).to_i32()) * i;
        return Ok(upper - d);
    }
    let mut d = value - upper;
    d -= T::from_i32((d / i).to_i32()) * i;
    Ok(lower + d)
}

/// `std::max(std::min(value, upper), lower)`
pub fn clamp<T: PartialOrd>(value: T, lower: T, upper: T) -> T {
    let v = if upper < value { upper } else { value };
    if v < lower { lower } else { v }
}

/// Resample at `resolution` meters along great arcs; `preserve` keeps the input vertices.
pub fn resample_spherical_polyline<C: Coord>(
    polyline: &[C],
    resolution: f64,
    preserve: bool,
) -> Vec<C> {
    if polyline.is_empty() {
        return Vec::new();
    }
    let mut resampled = vec![polyline[0]];
    let resolution = resolution * RAD_PER_METER;
    let mut remaining = resolution;
    let mut last = polyline[0];
    for p in &polyline[1..] {
        let lon2 = p.x().to_f64() * -K_RAD_PER_DEG_D;
        let lat2 = p.y().to_f64() * K_RAD_PER_DEG_D;
        let mut d = if last == *p {
            0.0
        } else {
            ((last.y().to_f64() * K_RAD_PER_DEG_D).sin() * lat2.sin()
                + (last.y().to_f64() * K_RAD_PER_DEG_D).cos()
                    * lat2.cos()
                    * (last.x().to_f64() * -K_RAD_PER_DEG_D - lon2).cos())
            .acos()
        };
        if d.is_nan() {
            d = 0.0;
        }

        while d > remaining {
            let lon1 = last.x().to_f64() * -K_RAD_PER_DEG_D;
            let lat1 = last.y().to_f64() * K_RAD_PER_DEG_D;
            let sd = d.sin();
            let a = (d - remaining).sin() / sd;
            let acs1 = a * lat1.cos();
            let b = remaining.sin() / sd;
            let bcs2 = b * lat2.cos();
            let x = acs1 * lon1.cos() + bcs2 * lon2.cos();
            let y = acs1 * lon1.sin() + bcs2 * lon2.sin();
            let z = a * lat1.sin() + b * lat2.sin();
            last = C::new(
                C::Value::from_f64(y.atan2(x) * -K_DEG_PER_RAD_D),
                C::Value::from_f64(z.atan2((x * x + y * y).sqrt()) * K_DEG_PER_RAD_D),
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

/// Resample into exactly `n` vertices spaced `length / (n - 1)` meters apart.
pub fn uniform_resample_spherical_polyline(
    polyline: &[PointLL],
    length: f64,
    n: u32,
) -> Vec<PointLL> {
    if polyline.is_empty() {
        return Vec::new();
    }
    let back = polyline[polyline.len() - 1];
    if n == 2 {
        return vec![polyline[0], back];
    }

    let mut sample_distance = length / f64::from(n.wrapping_sub(1));
    let mut resampled = vec![polyline[0]];
    sample_distance *= RAD_PER_METER;
    let mut remaining = sample_distance;
    let mut last = polyline[0];
    for p in &polyline[1..] {
        let lon2 = p.first * -K_RAD_PER_DEG_D;
        let lat2 = p.second * K_RAD_PER_DEG_D;
        let mut d = if last == *p {
            0.0
        } else {
            ((last.second * K_RAD_PER_DEG_D).sin() * lat2.sin()
                + (last.second * K_RAD_PER_DEG_D).cos()
                    * lat2.cos()
                    * (last.first * -K_RAD_PER_DEG_D - lon2).cos())
            .acos()
        };
        if d.is_nan() {
            continue;
        }

        while remaining < d {
            let lon1 = last.first * -K_RAD_PER_DEG_D;
            let lat1 = last.second * K_RAD_PER_DEG_D;
            let sd = d.sin();
            let a = (d - remaining).sin() / sd;
            let acs1 = a * lat1.cos();
            let b = remaining.sin() / sd;
            let bcs2 = b * lat2.cos();
            let x = acs1 * lon1.cos() + bcs2 * lon2.cos();
            let y = acs1 * lon1.sin() + bcs2 * lon2.sin();
            let z = a * lat1.sin() + b * lat2.sin();
            last.first = y.atan2(x) * -K_DEG_PER_RAD_D;
            last.second = z.atan2((x * x + y * y).sqrt()) * K_DEG_PER_RAD_D;
            resampled.push(last);
            d -= remaining;
            remaining = sample_distance;
        }

        remaining -= d;
        last = *p;
    }

    let n_us = n as usize;
    match resampled.len().cmp(&n_us) {
        std::cmp::Ordering::Less => resampled.push(back),
        std::cmp::Ordering::Equal => *resampled.last_mut().expect("non-empty") = back,
        std::cmp::Ordering::Greater => {
            resampled.truncate(n_us);
            if let Some(l) = resampled.last_mut() {
                *l = back;
            }
        }
    }

    if resampled.len() != n_us {
        crate::log_error!(
            "resampled polyline not expected size! n: {} actual: {} length: {} d: {}",
            n,
            resampled.len(),
            length,
            sample_distance
        );
    }
    resampled
}

/// Faster, less precise resampling near `resolution` that splits the line equally.
pub fn resample_polyline(polyline: &[PointLL], length: f32, resolution: f32) -> Vec<PointLL> {
    if polyline.is_empty() {
        return Vec::new();
    }
    let mut resampled = vec![polyline[0]];

    let n = (length / resolution).round() as usize;
    let sample_distance = length / n as f32;

    let mut accumulated_d = 0.0f32;
    for w in polyline.windows(2) {
        let (p0, p1) = (&w[0], &w[1]);
        if resampled.len() == n {
            break;
        }
        let d = p0.distance(p1) as f32;
        if d + accumulated_d > sample_distance {
            let dlon = (p1.first - p0.first) as f32;
            let dlat = (p1.second - p0.second) as f32;
            let mut p = (sample_distance - accumulated_d) / d;
            resampled.push(PointLL::new(
                p0.first + f64::from(p * dlon),
                p0.second + f64::from(p * dlat),
            ));
            let dp = sample_distance / d;
            while p + dp < 1.0 && resampled.len() < n {
                p += dp;
                resampled.push(PointLL::new(
                    p0.first + f64::from(p * dlon),
                    p0.second + f64::from(p * dlat),
                ));
            }
            accumulated_d = d * (1.0 - p);
        } else {
            accumulated_d += d;
        }
    }

    resampled.push(polyline[polyline.len() - 1]);
    resampled
}

/// Barycentric point in triangle test in the plane; points on edges/vertices are outside.
pub fn triangle_contains<C: Coord>(a: &C, b: &C, c: &C, p: &C) -> bool {
    let v0x = (c.x() - a.x()).to_f64();
    let v0y = (c.y() - a.y()).to_f64();
    let v1x = (b.x() - a.x()).to_f64();
    let v1y = (b.y() - a.y()).to_f64();
    let v2x = (p.x() - a.x()).to_f64();
    let v2y = (p.y() - a.y()).to_f64();

    let dot00 = v0x * v0x + v0y * v0y;
    let dot01 = v0x * v1x + v0y * v1y;
    let dot02 = v0x * v2x + v0y * v2y;
    let dot11 = v1x * v1x + v1y * v1y;
    let dot12 = v1x * v2x + v1y * v2y;

    let denom = dot00 * dot11 - dot01 * dot01;
    // derived empirically for the non-intersecting douglas-peucker
    if denom.abs() < 1e-20 {
        return false;
    }

    let u = (dot11 * dot02 - dot01 * dot12) / denom;
    let v = (dot00 * dot12 - dot01 * dot02) / denom;
    (u >= 1e-16) && (v >= 1e-16) && (u + v < 1.0)
}

/// Intersection of the infinite lines `u`-`v` and `a`-`b`, if not (nearly) parallel.
pub fn intersect<C: Coord>(u: &C, v: &C, a: &C, b: &C) -> Option<C> {
    let uv_xd = u.x() - v.x();
    let uv_yd = u.y() - v.y();
    let ab_xd = a.x() - b.x();
    let ab_yd = a.y() - b.y();
    let d_cross = uv_xd * ab_yd - ab_xd * uv_yd;

    if d_cross.abs().to_f64() < 1e-5 {
        return None;
    }

    let uv_cross = u.x() * v.y() - u.y() * v.x();
    let ab_cross = a.x() * b.y() - a.y() * b.x();
    Some(C::new(
        (uv_cross * ab_xd - uv_xd * ab_cross) / d_cross,
        (uv_cross * ab_yd - uv_yd * ab_cross) / d_cross,
    ))
}

fn quadrant_type(pt1: &PointLL, pt2: &PointLL) -> i8 {
    if pt1.first > pt2.first {
        if pt1.second > pt2.second { 0 } else { 3 }
    } else if pt1.second > pt2.second {
        1
    } else {
        2
    }
}

fn x_intercept(pt1: &PointLL, pt2: &PointLL, y: f64) -> f64 {
    pt2.first - ((pt2.second - y) * ((pt1.first - pt2.first) / (pt1.second - pt2.second)))
}

fn adjust_delta(delta: &mut i8, vertex: &PointLL, next_vertex: &PointLL, p: &PointLL) {
    match *delta {
        3 => *delta = -1,
        -3 => *delta = 1,
        2 | -2 if x_intercept(vertex, next_vertex, p.second) > p.first => *delta = -*delta,
        _ => {}
    }
}

/// Quadrant-counting point in polygon test.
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
        adjust_delta(&mut delta, &vertex, next_vertex, pt);
        angle = angle.wrapping_add(delta);
        quad = next_quad;
    }
    angle == 4 || angle == -4
}

/// Signed shoelace area; positive for counter clockwise rings.
pub fn polygon_area<C: Coord>(polygon: &[C]) -> C::Value {
    if polygon.is_empty() {
        return C::Value::ZERO;
    }
    let front = polygon[0];
    let back = polygon[polygon.len() - 1];
    let mut area = if back == front {
        C::Value::ZERO
    } else {
        back.x() * front.y() - back.y() * front.x()
    };
    for w in polygon.windows(2) {
        area += w[0].x() * w[1].y() - w[0].y() * w[1].x();
    }
    C::Value::from_f64(area.to_f64() * 0.5)
}

/// Fixed capacity ring buffer (`ring_queue_t`).
#[derive(Debug, Clone)]
pub struct RingQueue<T> {
    pub limit: usize,
    pub i: usize,
    pub v: Vec<T>,
}

impl<T> RingQueue<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            i: 0,
            v: Vec::with_capacity(limit),
        }
    }

    pub fn emplace_back(&mut self, t: T) {
        if self.v.len() < self.limit {
            self.v.push(t);
        } else {
            self.v[self.i] = t;
        }
        self.i = (self.i + 1) % self.limit;
    }

    pub fn front(&self) -> &T {
        if self.i < self.v.len() {
            &self.v[self.i]
        } else {
            &self.v[0]
        }
    }

    pub fn back(&self) -> &T {
        &self.v[self.i.wrapping_sub(1)]
    }

    pub fn size(&self) -> usize {
        self.v.len()
    }

    pub fn full(&self) -> bool {
        self.v.len() == self.limit
    }

    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.v.iter()
    }
}

impl<'a, T> IntoIterator for &'a RingQueue<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.v.iter()
    }
}

/// A piece of shape driven at a constant speed (meters/second).
#[derive(Debug, Clone, Default)]
pub struct GpsSegment {
    pub shape: Vec<PointLL>,
    pub speed: f32,
}

fn cpp_modf(x: f64) -> f64 {
    if x.is_infinite() {
        0.0f64.copysign(x)
    } else {
        x - x.trunc()
    }
}

fn resample_at_1hz(segments: &[GpsSegment]) -> Vec<PointLL> {
    let mut resampled = Vec::new();
    let mut time_remainder = 0.0f32;
    for segment in segments {
        let meters = Polyline2::<PointLL>::length_of(&segment.shape);
        let to_trim = segment.speed * time_remainder;
        let trimmed = trim_polyline(&segment.shape, f64::from(to_trim) / meters, 1.0);
        let second_interval =
            resample_spherical_polyline(&trimmed, f64::from(segment.speed), false);
        resampled.extend_from_slice(&second_interval);
        time_remainder = cpp_modf((meters - f64::from(to_trim)) / f64::from(segment.speed)) as f32;
    }
    resampled
}

/// Simulate a noisy 1Hz GPS trace along the segments. `accuracies` receives the
/// offset in meters of each simulated point. C++ defaults: smoothing 30, accuracy 10,
/// sample_rate 1, seed 0.
pub fn simulate_gps(
    segments: &[GpsSegment],
    accuracies: &mut Vec<f32>,
    smoothing: f32,
    accuracy: f32,
    sample_rate: usize,
    seed: u32,
) -> Vec<PointLL> {
    let resampled = resample_at_1hz(segments);

    let mut generator = Mt19937::new(seed);
    let distribution = UniformRealDistributionF32::new(-1.0, 1.0);
    let mut noises: RingQueue<(f32, f32)> = RingQueue::new(smoothing as usize);
    let get_noise = |generator: &mut Mt19937, noises: &mut RingQueue<(f32, f32)>| {
        let mut lon_adj = distribution.sample(generator);
        let mut lat_adj = distribution.sample(generator);
        let len = ((lon_adj * lon_adj) + (lat_adj * lat_adj)).sqrt();
        lon_adj /= len;
        lat_adj /= len;
        let scale = (distribution.sample(generator) + 1.0) / 2.0;
        lon_adj *= scale * accuracy;
        lat_adj *= scale * accuracy;
        noises.emplace_back((lon_adj, lat_adj));
        let mut noise = (0.0f32, 0.0f32);
        for n in noises.iter() {
            noise.0 += n.0;
            noise.1 += n.1;
        }
        noise.0 /= noises.size() as f32;
        noise.1 /= noises.size() as f32;
        noise
    };

    while !noises.full() {
        get_noise(&mut generator, &mut noises);
    }

    let mut simulated = Vec::new();
    for (i, p) in resampled.iter().enumerate() {
        if i % sample_rate == 0 {
            let noise = get_noise(&mut generator, &mut noises);
            let meters_per_degree_lon =
                DistanceApproximator::<f64>::meters_per_lng_degree(p.second);
            let s = PointLL::new(
                p.first + f64::from(noise.0) / meters_per_degree_lon,
                p.second + f64::from(noise.1) / K_METERS_PER_DEGREE_LAT,
            );
            simulated.push(s);
            accuracies.push(s.distance(p) as f32);
        }
    }
    simulated
}

/// `ring_t` (a `std::list<PointLL>` in C++).
pub type Ring = Vec<PointLL>;
/// `polygon_t`: outer ring followed by inner rings.
pub type Polygon = Vec<Ring>;

struct BoundaryTracer<'a> {
    region: &'a HashSet<u32>,
    tiles: &'a Tiles<PointLL>,
    polygon: Vec<VecDeque<PointLL>>,
    used: [HashSet<u32>; 4],
}

impl BoundaryTracer<'_> {
    fn member(&self, tile: i32) -> bool {
        tile >= 0 && self.region.contains(&(tile as u32))
    }

    fn neighbor(&self, tile: i32, side: i32) -> i32 {
        if tile == -1 {
            return -1;
        }
        let ncolumns = self.tiles.ncolumns();
        let rc = self.tiles.get_row_column(tile);
        match side {
            1 => {
                if rc.0 == 0 {
                    -1
                } else {
                    tile - ncolumns
                }
            }
            2 => {
                if rc.1 == ncolumns - 1 {
                    -1
                } else {
                    tile + 1
                }
            }
            3 => {
                if rc.0 == self.tiles.nrows() - 1 {
                    -1
                } else {
                    tile + ncolumns
                }
            }
            _ => {
                if rc.1 == 0 {
                    -1
                } else {
                    tile - 1
                }
            }
        }
    }

    fn coord(&self, tile: u32, side: i32) -> PointLL {
        let bbox = self.tiles.tile_bounds_id(tile as i32);
        match side {
            1 => bbox.minpt(),
            2 => PointLL::new(bbox.maxx(), bbox.miny()),
            3 => bbox.maxpt(),
            _ => PointLL::new(bbox.minx(), bbox.maxy()),
        }
    }

    fn trace(&mut self, start_tile: u32, start_side: i32, ccw: bool) -> Result<(), MidgardError> {
        let mut tile = start_tile;
        let mut side = start_side;
        let mut ring = VecDeque::new();
        loop {
            if ccw {
                ring.push_back(self.coord(tile, side));
            } else {
                ring.push_front(self.coord(tile, side));
            }
            if !self.used[side as usize].insert(tile) {
                return Err(MidgardError::Logic(
                    "Any tile edge can only be used once as part of the geometry".into(),
                ));
            }
            let adjc = self.neighbor(tile as i32, (side + 1) % 4);
            let diag = self.neighbor(adjc, side);
            if self.member(diag) {
                tile = diag as u32;
                side = (side + 3) % 4;
            } else if self.member(adjc) {
                tile = adjc as u32;
            } else {
                side = (side + 1) % 4;
            }
            if tile == start_tile && side == start_side {
                break;
            }
        }
        self.polygon.push(ring);
        Ok(())
    }
}

/// Trace the boundary of a set of tiles as closed rings (outer first, then holes).
pub fn to_boundary(region: &HashSet<u32>, tiles: &Tiles<PointLL>) -> Result<Polygon, MidgardError> {
    let mut tracer = BoundaryTracer {
        region,
        tiles,
        polygon: Vec::new(),
        used: Default::default(),
    };

    // the smallest numbered tile has a left edge on the outer ring of the polygon
    let Some(&start_tile) = region.iter().min() else {
        return Ok(Vec::new());
    };
    tracer.trace(start_tile, 0, true)?;

    // C++ walks an unordered_set here; sorted order keeps the ring order deterministic
    let mut ordered: Vec<u32> = region.iter().copied().collect();
    ordered.sort_unstable();
    for start_tile in ordered {
        for start_side in 0..4 {
            if !tracer.member(tracer.neighbor(start_tile as i32, start_side))
                && !tracer.used[start_side as usize].contains(&start_tile)
            {
                tracer.trace(start_tile, start_side, false)?;
            }
        }
    }

    Ok(tracer
        .polygon
        .into_iter()
        .map(|ring| {
            let mut r: Vec<PointLL> = ring.into_iter().collect();
            if let Some(&f) = r.first() {
                r.push(f);
            }
            r
        })
        .collect())
}

/// `projector_t`: projects its point onto segments with a cached longitude scale.
#[derive(Debug, Clone, Copy)]
pub struct Projector {
    pub lon_scale: f64,
    pub lat: f64,
    pub lng: f64,
    pub approx: DistanceApproximator<f64>,
}

impl Projector {
    pub fn new(ll: &PointLL) -> Self {
        let approx = DistanceApproximator::new(ll);
        Self {
            lon_scale: approx.get_lng_scale(),
            lat: ll.lat(),
            lng: ll.lng(),
            approx,
        }
    }

    /// `operator()(u, v)`: the projection of the point onto segment `u`-`v`.
    #[inline]
    pub fn project(&self, u: &PointLL, v: &PointLL) -> PointLL {
        if u == v {
            return *u;
        }
        let bx = v.first - u.first;
        let by = v.second - u.second;
        let bx2 = bx * self.lon_scale;
        let sq = bx2 * bx2 + by * by;
        let mut scale = (self.lng - u.lng()) * self.lon_scale * bx2 + (self.lat - u.lat()) * by;
        if scale <= 0.0 {
            return *u;
        } else if scale >= sq {
            return *v;
        }
        scale /= sq;
        PointLL::new(u.first + bx * scale, u.second + by * scale)
    }
}

pub fn units_to_meters(units_km_or_mi: f32, is_metric: bool) -> f32 {
    K_METERS_PER_KM
        * (if is_metric {
            units_km_or_mi
        } else {
            units_km_or_mi * K_KM_PER_MILE
        })
}

const BASE64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const PADDING_ENCODED: u8 = b'=';
const ZERO_ENCODED: u8 = b'A';

/// RFC 4648 base64 with padding.
pub fn encode64(text: &[u8]) -> String {
    let mut encoded = String::with_capacity(text.len().div_ceil(3) * 4);
    let mut bits: u32 = 0;
    let mut nbits = 0u32;
    for &byte in text {
        bits = (bits << 8) | u32::from(byte);
        nbits += 8;
        while nbits >= 6 {
            nbits -= 6;
            encoded.push(BASE64_CHARS[((bits >> nbits) & 0x3f) as usize] as char);
        }
    }
    if nbits > 0 {
        encoded.push(BASE64_CHARS[((bits << (6 - nbits)) & 0x3f) as usize] as char);
    }
    let num_pad_chars = (3 - text.len() % 3) % 3;
    for _ in 0..num_pad_chars {
        encoded.push(PADDING_ENCODED as char);
    }
    encoded
}

fn base64_value(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some(u32::from(c - b'A')),
        b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Inverse of [`encode64`]; whitespace is ignored and missing padding tolerated.
pub fn decode64(encoded: &str) -> Result<Vec<u8>, MidgardError> {
    let bytes = encoded.as_bytes();
    let num_pad_chars = (4 - bytes.len() % 4) % 4;
    let mut padded = bytes.to_vec();
    padded.extend(std::iter::repeat_n(PADDING_ENCODED, num_pad_chars));
    let pad_chars = padded.iter().filter(|&&c| c == PADDING_ENCODED).count();

    let mut decoded = Vec::with_capacity(padded.len() / 4 * 3);
    let mut bits: u32 = 0;
    let mut nbits = 0u32;
    for &c in &padded {
        let c = if c == PADDING_ENCODED {
            ZERO_ENCODED
        } else {
            c
        };
        if c.is_ascii_whitespace() || c == 0x0b {
            continue;
        }
        let v = base64_value(c).ok_or_else(|| {
            MidgardError::Runtime(format!(
                "attempt to decode a value not in base64 char set: {}",
                c as char
            ))
        })?;
        bits = (bits << 6) | v;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            decoded.push(((bits >> nbits) & 0xff) as u8);
        }
    }
    decoded.truncate(decoded.len().saturating_sub(pad_chars));
    Ok(decoded)
}

/// Byte swap returned as `int16_t` (C++ name kept).
pub fn to_little_endian(val: u16) -> i16 {
    ((u32::from(val) << 8) | ((u32::from(val) >> 8) & 0x00ff)) as u16 as i16
}

pub fn to_big_endian(val: u16) -> u16 {
    ((u32::from(val) << 8) | (u32::from(val) >> 8)) as u16
}

/// Overwrite the `len`-bit field number `pos` of `dst` with `src`.
pub fn overwrite_bits(dst: u32, src: u32, pos: u32, len: u32) -> u32 {
    let shift = pos.wrapping_mul(len);
    let mask = 1u32
        .checked_shl(len)
        .unwrap_or(0)
        .wrapping_sub(1)
        .checked_shl(shift)
        .unwrap_or(0);
    (dst & !mask) | src.checked_shl(shift).unwrap_or(0)
}

/// Overwrite bit `pos` of `dst` with `src`.
pub fn overwrite_bit(dst: u32, src: u32, pos: u32) -> u32 {
    let mask = 1u32.checked_shl(pos).unwrap_or(0);
    (dst & !mask) | src.checked_shl(pos).unwrap_or(0)
}

/// `boost::hash_combine` style mixing of an already computed hash into `seed`.
#[inline]
pub fn hash_combine(seed: &mut u64, hash: u64) {
    *seed ^= hash
        .wrapping_add(0x9e37_79b9)
        .wrapping_add(*seed << 6)
        .wrapping_add(*seed >> 2);
}

/// Runs the closure when dropped (`Finally` / `make_finally`).
pub struct Finally<F: FnMut()> {
    t: F,
}

impl<F: FnMut()> Finally<F> {
    pub fn new(t: F) -> Self {
        Self { t }
    }
}

impl<F: FnMut()> Drop for Finally<F> {
    fn drop(&mut self) {
        (self.t)();
    }
}

pub fn make_finally<F: FnMut()>(t: F) -> Finally<F> {
    Finally::new(t)
}

/// Read a `T` from possibly unaligned bytes.
///
/// # Panics
/// When `bytes` is shorter than `size_of::<T>()`.
pub fn unaligned_read<T: bytemuck::Pod>(bytes: &[u8]) -> T {
    bytemuck::pod_read_unaligned(&bytes[..std::mem::size_of::<T>()])
}

/// Types with an "invalid" sentinel equal to `std::numeric_limits<T>::max()`.
pub trait NumericMax: Copy + PartialEq {
    fn numeric_max() -> Self;
}

macro_rules! numeric_max {
    ($($t:ty),*) => {$(
        impl NumericMax for $t {
            fn numeric_max() -> Self { <$t>::MAX }
        }
    )*};
}
numeric_max!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize, f32, f64);

pub fn invalid<T: NumericMax>() -> T {
    T::numeric_max()
}

pub fn is_invalid<T: NumericMax>(value: T) -> bool {
    value == invalid::<T>()
}

pub fn is_valid<T: NumericMax>(value: T) -> bool {
    value != invalid::<T>()
}

/// Enumerate over a range, yielding `(index, value)`.
pub fn enumerate<I: IntoIterator>(range: I) -> std::iter::Enumerate<I::IntoIter> {
    range.into_iter().enumerate()
}

/// Length of the longest prefix of `s` matching the `std::from_chars` float grammar
/// (`chars_format::general`, no leading `+` or whitespace).
fn float_prefix_len(s: &[u8]) -> usize {
    let mut i = 0;
    if s.first() == Some(&b'-') {
        i += 1;
    }
    let rest = &s[i..];
    let lower: Vec<u8> = rest.iter().take(8).map(u8::to_ascii_lowercase).collect();
    if lower.starts_with(b"infinity") {
        return i + 8;
    }
    if lower.starts_with(b"inf") {
        return i + 3;
    }
    if lower.starts_with(b"nan") {
        let mut j = i + 3;
        if s.get(j) == Some(&b'(') {
            let mut k = j + 1;
            while k < s.len() && (s[k].is_ascii_alphanumeric() || s[k] == b'_') {
                k += 1;
            }
            if s.get(k) == Some(&b')') {
                j = k + 1;
            }
        }
        return j;
    }
    let start = i;
    let mut digits = 0;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            i = j;
        }
    }
    let _ = start;
    i
}

/// Floating point types parseable by [`to_float`].
pub trait FromChars: Sized + Copy + PartialOrd + Default {
    fn parse_prefix(s: &str) -> Option<Self>;
    fn is_negative(self) -> bool;
}

macro_rules! from_chars_float {
    ($($t:ty),*) => {$(
        impl FromChars for $t {
            fn parse_prefix(s: &str) -> Option<Self> {
                let n = float_prefix_len(s.as_bytes());
                if n == 0 {
                    return None;
                }
                let text = &s[..n];
                let lower = text.to_ascii_lowercase();
                let body = lower.trim_start_matches('-');
                if body.starts_with("nan") {
                    return Some(if lower.starts_with('-') { -<$t>::NAN } else { <$t>::NAN });
                }
                let v: $t = text.parse().ok()?;
                // from_chars reports out of range instead of returning inf/0
                if v.is_infinite() && !body.starts_with("inf") {
                    return None;
                }
                if v == 0.0 && body.bytes().take_while(|c| *c != b'e').any(|c| (b'1'..=b'9').contains(&c)) {
                    return None;
                }
                Some(v)
            }
            fn is_negative(self) -> bool {
                self < 0.0
            }
        }
    )*};
}
from_chars_float!(f32, f64);

/// `std::from_chars`-based float parse: an optional leading `+` is allowed, trailing
/// garbage is ignored.
pub fn to_float<T: FromChars>(value: &str) -> Result<T, MidgardError> {
    let (had_plus, v) = match value.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let err = || MidgardError::InvalidArgument(format!("Invalid float value: {v}"));
    let result = T::parse_prefix(v).ok_or_else(err)?;
    if had_plus && result.is_negative() {
        return Err(err());
    }
    Ok(result)
}

/// Integer types parseable by [`try_to_int`].
pub trait FromCharsInt: Sized + Copy + PartialOrd + Default {
    fn parse_prefix(s: &str) -> Option<Self>;
    fn is_negative(self) -> bool;
}

macro_rules! from_chars_int {
    ($signed:expr, $($t:ty),*) => {$(
        impl FromCharsInt for $t {
            #[allow(unused_comparisons)]
            fn parse_prefix(s: &str) -> Option<Self> {
                let b = s.as_bytes();
                let mut n = 0;
                if $signed && b.first() == Some(&b'-') {
                    n = 1;
                }
                let digits_start = n;
                while n < b.len() && b[n].is_ascii_digit() {
                    n += 1;
                }
                if n == digits_start {
                    return None;
                }
                s[..n].parse::<$t>().ok()
            }
            #[allow(unused_comparisons)]
            fn is_negative(self) -> bool {
                self < 0
            }
        }
    )*};
}
from_chars_int!(true, i8, i16, i32, i64, isize);
from_chars_int!(false, u8, u16, u32, u64, usize);

/// `std::from_chars`-based integer parse; `None` on failure.
pub fn try_to_int<T: FromCharsInt>(value: &str) -> Option<T> {
    let (had_plus, v) = match value.strip_prefix('+') {
        Some(rest) => (true, rest),
        None => (false, value),
    };
    let result = T::parse_prefix(v)?;
    if had_plus && result.is_negative() {
        return None;
    }
    Some(result)
}

pub fn to_int<T: FromCharsInt>(value: &str) -> Result<T, MidgardError> {
    try_to_int(value)
        .ok_or_else(|| MidgardError::InvalidArgument(format!("Invalid int value: {value}")))
}

/// Azimuthal equidistant projection (meters) centred on a point.
#[derive(Debug, Clone, Copy)]
pub struct AzimuthalEquidistant {
    center: PointLL,
    center_rad: (f64, f64),
    sin_lat_center: f64,
    cos_lat_center: f64,
}

impl AzimuthalEquidistant {
    pub fn new(center: &PointLL) -> Self {
        let center_rad = (
            center.lng() * K_RAD_PER_DEG_D,
            center.lat() * K_RAD_PER_DEG_D,
        );
        Self {
            center: *center,
            center_rad,
            sin_lat_center: center_rad.1.sin(),
            cos_lat_center: center_rad.1.cos(),
        }
    }

    pub fn project(&self, ll: &PointLL) -> Point2d {
        let lon = ll.lng() * K_RAD_PER_DEG_D;
        let lat = ll.lat() * K_RAD_PER_DEG_D;
        let sin_lat = lat.sin();
        let cos_lat = lat.cos();
        let dlon = lon - self.center_rad.0;
        let cos_dlon = dlon.cos();

        let cos_c = self.sin_lat_center * sin_lat + self.cos_lat_center * cos_lat * cos_dlon;
        let c = cos_c.clamp(-1.0, 1.0).acos();
        let k = if c < K_ANGULAR_DIST_EPSILON {
            1.0
        } else {
            c / c.sin()
        };
        let x = k * cos_lat * dlon.sin();
        let y = k * (self.cos_lat_center * sin_lat - self.sin_lat_center * cos_lat * cos_dlon);
        Point2d::new(x * K_RAD_EARTH_METERS_D, y * K_RAD_EARTH_METERS_D)
    }

    pub fn project_inverse(&self, pt: &Point2d) -> PointLL {
        let x = pt.x() / K_RAD_EARTH_METERS_D;
        let y = pt.y() / K_RAD_EARTH_METERS_D;
        let c = (x * x + y * y).sqrt();
        if c < 1e-10 {
            return self.center;
        }
        let sin_c = c.sin();
        let cos_c = c.cos();
        let lat = (cos_c * self.sin_lat_center + y * sin_c * self.cos_lat_center / c)
            .clamp(-1.0, 1.0)
            .asin();
        let lon = if (self.center_rad.1 - K_PI_OVER_2_D).abs() < 1e-10 {
            self.center_rad.0 + x.atan2(-y)
        } else if (self.center_rad.1 + K_PI_OVER_2_D).abs() < 1e-10 {
            self.center_rad.0 + x.atan2(y)
        } else {
            self.center_rad.0
                + (x * sin_c)
                    .atan2(c * self.cos_lat_center * cos_c - y * self.sin_lat_center * sin_c)
        };
        PointLL::new(lon * K_DEG_PER_RAD_D, lat * K_DEG_PER_RAD_D)
    }

    pub fn center(&self) -> PointLL {
        self.center
    }
}

/// `circle_t`: centre and radius in meters.
pub type Circle = (PointLL, f64);

type ProjectedCircle = (Point2d, f64);

fn circumcircle1(a: &Point2d) -> ProjectedCircle {
    (*a, 0.)
}

fn circumcircle2(a: &Point2d, b: &Point2d) -> ProjectedCircle {
    (a.midpoint(b), a.distance(b) / 2.)
}

fn circumcircle3(a: &Point2d, b: &Point2d, c: &Point2d) -> ProjectedCircle {
    let mid_ab = a.midpoint(b);
    let mid_bc = b.midpoint(c);
    let dx0 = -(b.y() - a.y());
    let dy0 = b.x() - a.x();
    let dx1 = -(c.y() - b.y());
    let dy1 = c.x() - b.x();
    let denom = dx0 * dy1 - dy0 * dx1;
    let t = ((mid_bc.x() - mid_ab.x()) * dy1 - (mid_bc.y() - mid_ab.y()) * dx1) / denom;
    let center = Point2d::new(mid_ab.x() + t * dx0, mid_ab.y() + t * dy0);
    (center, center.distance(a))
}

fn welzl_impl(points: &[Point2d], boundary: &mut Vec<Point2d>) -> ProjectedCircle {
    if points.is_empty() || boundary.len() == 3 {
        return match boundary.len() {
            0 => (Point2d::new(0., 0.), 0.),
            1 => circumcircle1(&boundary[0]),
            2 => circumcircle2(&boundary[0], &boundary[1]),
            _ => circumcircle3(&boundary[0], &boundary[1], &boundary[2]),
        };
    }
    let pt = points[0];
    let d = welzl_impl(&points[1..], boundary);
    if d.1 + 1e-10 >= d.0.distance(&pt) {
        return d;
    }
    boundary.push(pt);
    let d = welzl_impl(&points[1..], boundary);
    boundary.pop();
    d
}

fn random_seed() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    h.finish() as u32
}

/// Smallest circle containing the points, or `None` when empty or when the bounding box
/// diagonal exceeds `distance_threshold` meters.
pub fn minimum_bounding_circle(points: &[PointLL], distance_threshold: f64) -> Option<Circle> {
    if points.is_empty() {
        return None;
    }
    let bbox = AABB2::<PointLL>::from_pts(points);
    if bbox.minpt().distance(&bbox.maxpt()) > distance_threshold {
        return None;
    }
    let center_ll = bbox.center();
    let azimuthal_equidistant = AzimuthalEquidistant::new(&center_ll);
    let mut pts: Vec<Point2d> = points
        .iter()
        .map(|p| azimuthal_equidistant.project(p))
        .collect();

    // welzl's expects shuffled input; seeding an mt19937 costs more than the whole search on
    // short shapes, so each thread seeds one once
    thread_local! {
        static RNG: std::cell::RefCell<Mt19937> = std::cell::RefCell::new(Mt19937::new(random_seed()));
    }
    RNG.with_borrow_mut(|rng| {
        for i in (1..pts.len()).rev() {
            let j = (rng.next_u32() as usize) % (i + 1);
            pts.swap(i, j);
        }
    });

    let mut boundary = Vec::new();
    let result = welzl_impl(&pts, &mut boundary);
    Some((azimuthal_equidistant.project_inverse(&result.0), result.1))
}
