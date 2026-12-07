//! Port of `valhalla/midgard/aabb2.h` and `src/midgard/aabb2.cc`.

use crate::coord::Coord;
use crate::linesegment2::LineSegment2;
use crate::precision::Precision;
use crate::util::clamp;

/// Axis aligned bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AABB2<C: Coord> {
    minx: C::Value,
    miny: C::Value,
    maxx: C::Value,
    maxy: C::Value,
}

impl<C: Coord> Default for AABB2<C> {
    fn default() -> Self {
        let z = C::Value::ZERO;
        Self {
            minx: z,
            miny: z,
            maxx: z,
            maxy: z,
        }
    }
}

#[derive(Clone, Copy)]
enum ClipEdge {
    Left,
    Right,
    Bottom,
    Top,
}

impl<C: Coord> AABB2<C> {
    pub fn new(minx: C::Value, miny: C::Value, maxx: C::Value, maxy: C::Value) -> Self {
        Self {
            minx,
            miny,
            maxx,
            maxy,
        }
    }

    pub fn from_points(minpt: &C, maxpt: &C) -> Self {
        Self::new(minpt.x(), minpt.y(), maxpt.x(), maxpt.y())
    }

    /// Bounding box of a non-empty list of points.
    pub fn from_pts(pts: &[C]) -> Self {
        let mut b = Self::default();
        b.create(pts);
        b
    }

    pub fn minx(&self) -> C::Value {
        self.minx
    }
    pub fn maxx(&self) -> C::Value {
        self.maxx
    }
    pub fn miny(&self) -> C::Value {
        self.miny
    }
    pub fn maxy(&self) -> C::Value {
        self.maxy
    }
    pub fn minpt(&self) -> C {
        C::new(self.minx, self.miny)
    }
    pub fn maxpt(&self) -> C {
        C::new(self.maxx, self.maxy)
    }

    /// Reset to the bounds of `pts` (must be non-empty).
    pub fn create(&mut self, pts: &[C]) {
        let first = &pts[0];
        self.minx = first.x();
        self.maxx = self.minx;
        self.miny = first.y();
        self.maxy = self.miny;
        for p in &pts[1..] {
            let x = p.x();
            if x < self.minx {
                self.minx = x;
            } else if x > self.maxx {
                self.maxx = x;
            }
            let y = p.y();
            if y < self.miny {
                self.miny = y;
            } else if y > self.maxy {
                self.maxy = y;
            }
        }
    }

    pub fn width(&self) -> C::Value {
        self.maxx - self.minx
    }

    pub fn height(&self) -> C::Value {
        self.maxy - self.miny
    }

    pub fn center(&self) -> C {
        let half = C::Value::from_f32(0.5);
        C::new(
            (self.minx + self.maxx) * half,
            (self.miny + self.maxy) * half,
        )
    }

    /// Half-open containment: the max edges are outside.
    pub fn contains(&self, pt: &C) -> bool {
        pt.x() >= self.minx && pt.y() >= self.miny && pt.x() < self.maxx && pt.y() < self.maxy
    }

    pub fn contains_box(&self, r2: &AABB2<C>) -> bool {
        self.contains(&r2.minpt()) && self.contains(&r2.maxpt())
    }

    pub fn intersection(&self, bbox: &AABB2<C>) -> AABB2<C> {
        if !self.intersects(bbox) {
            return Self::default();
        }
        Self::new(
            max(self.minx, bbox.minx),
            max(self.miny, bbox.miny),
            min(self.maxx, bbox.maxx),
            min(self.maxy, bbox.maxy),
        )
    }

    pub fn intersects(&self, r2: &AABB2<C>) -> bool {
        !((r2.minx < self.minx && r2.maxx < self.minx)
            || (r2.miny < self.miny && r2.maxy < self.miny)
            || (r2.minx > self.maxx && r2.maxx > self.maxx)
            || (r2.miny > self.maxy && r2.maxy > self.maxy))
    }

    pub fn intersects_segment(&self, seg: &LineSegment2<C>) -> bool {
        self.intersects_line(&seg.a(), &seg.b())
    }

    /// Whether the segment `a`-`b` intersects the box.
    pub fn intersects_line(&self, a: &C, b: &C) -> bool {
        if self.contains(a) || self.contains(b) {
            return true;
        }
        if (a.x() < self.minx && b.x() < self.minx)
            || (a.y() < self.miny && b.y() < self.miny)
            || (a.x() > self.maxx && b.x() > self.maxx)
            || (a.y() > self.maxy && b.y() > self.maxy)
        {
            return false;
        }
        let zero = C::Value::ZERO;
        let s = LineSegment2::new(*a, *b);
        let s1 = s.is_left(&C::new(self.minx, self.miny));
        (s1 * s.is_left(&C::new(self.minx, self.maxy)) <= zero)
            || (s1 * s.is_left(&C::new(self.maxx, self.maxy)) <= zero)
            || (s1 * s.is_left(&C::new(self.maxx, self.miny)) <= zero)
    }

    /// Whether a circle intersects the box; `r` is in `C`'s distance units.
    pub fn intersects_circle(&self, c: &C, r: f32) -> bool {
        if self.contains(c) {
            return true;
        }
        let rt = C::Value::from_f32(r);
        if c.x() < self.minx - rt
            || c.y() < self.miny - rt
            || c.x() > self.maxx + rt
            || c.y() > self.maxy + rt
        {
            return false;
        }
        let r2 = C::Value::from_f32(r * r);
        let horizontal = clamp(c.y(), self.miny, self.maxy);
        let vertical = clamp(c.x(), self.minx, self.maxx);
        c.distance_squared(&C::new(self.minx, horizontal)) <= r2
            || c.distance_squared(&C::new(self.maxx, horizontal)) <= r2
            || c.distance_squared(&C::new(vertical, self.miny)) <= r2
            || c.distance_squared(&C::new(vertical, self.maxy)) <= r2
    }

    /// Sutherland-Hodgman clip of a polyline/polygon against the box. Returns the
    /// number of vertices left in `pts`.
    pub fn clip(&self, pts: &mut Vec<C>, closed: bool) -> u32 {
        let mut tmp_pts = Vec::new();
        if self.clip_against_edge(ClipEdge::Left, closed, pts, &mut tmp_pts) == 0 {
            return 0;
        }
        if self.clip_against_edge(ClipEdge::Right, closed, &tmp_pts, pts) == 0 {
            return 0;
        }
        if self.clip_against_edge(ClipEdge::Bottom, closed, pts, &mut tmp_pts) == 0 {
            return 0;
        }
        if self.clip_against_edge(ClipEdge::Top, closed, &tmp_pts, pts) == 0 {
            return 0;
        }
        pts.len() as u32
    }

    pub fn expand(&mut self, r2: &AABB2<C>) {
        if r2.minx < self.minx {
            self.minx = r2.minx;
        }
        if r2.miny < self.miny {
            self.miny = r2.miny;
        }
        if r2.maxx > self.maxx {
            self.maxx = r2.maxx;
        }
        if r2.maxy > self.maxy {
            self.maxy = r2.maxy;
        }
    }

    pub fn expand_point(&mut self, point: &C) -> bool {
        let mut expanded = false;
        if point.x() < self.minx {
            self.minx = point.x();
            expanded = true;
        }
        if point.y() < self.miny {
            self.miny = point.y();
            expanded = true;
        }
        if point.x() > self.maxx {
            self.maxx = point.x();
            expanded = true;
        }
        if point.y() > self.maxy {
            self.maxy = point.y();
            expanded = true;
        }
        expanded
    }

    fn clip_against_edge(&self, bdry: ClipEdge, closed: bool, vin: &[C], vout: &mut Vec<C>) -> u32 {
        vout.clear();
        let n = vin.len() as u32;
        let mut v1 = if closed { n.wrapping_sub(1) } else { 0 };
        let mut v2 = 0u32;
        while v2 < n {
            let p1 = &vin[v1 as usize];
            let p2 = &vin[v2 as usize];
            let v1in = self.inside(bdry, p1);
            let v2in = self.inside(bdry, p2);
            if v1in && v2in {
                Self::add(*p2, vout);
            } else if !v1in && v2in {
                Self::add(self.clip_intersection(bdry, p2, p1), vout);
                Self::add(*p2, vout);
            } else if v1in && !v2in {
                Self::add(self.clip_intersection(bdry, p1, p2), vout);
            }
            v1 = v2;
            v2 += 1;
        }
        vout.len() as u32
    }

    fn clip_intersection(&self, bdry: ClipEdge, insidept: &C, outsidept: &C) -> C {
        let inx = insidept.x();
        let iny = insidept.y();
        let dx = outsidept.x() - inx;
        let dy = outsidept.y() - iny;
        let t = match bdry {
            ClipEdge::Left => (self.minx - inx) / dx,
            ClipEdge::Right => (self.maxx - inx) / dx,
            ClipEdge::Bottom => (self.miny - iny) / dy,
            ClipEdge::Top => (self.maxy - iny) / dy,
        };
        C::new(inx + t * dx, iny + t * dy)
    }

    fn inside(&self, edge: ClipEdge, v: &C) -> bool {
        match edge {
            ClipEdge::Left => v.x() > self.minx,
            ClipEdge::Right => v.x() < self.maxx,
            ClipEdge::Bottom => v.y() > self.miny,
            ClipEdge::Top => v.y() < self.maxy,
        }
    }

    fn add(pt: C, vout: &mut Vec<C>) {
        if vout.last() != Some(&pt) {
            vout.push(pt);
        }
    }
}

// std::max / std::min semantics (first argument wins ties and NaN comparisons)
#[inline]
fn max<T: Precision>(a: T, b: T) -> T {
    if a < b { b } else { a }
}
#[inline]
fn min<T: Precision>(a: T, b: T) -> T {
    if b < a { b } else { a }
}
