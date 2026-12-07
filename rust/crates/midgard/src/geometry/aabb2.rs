// Axis-Aligned Bounding Box (2D). Migrated from valhalla/midgard/aabb2.h.
//
/// A rectangular bounding box with sides aligned to the coordinate axes.
/// Works with both Euclidean (Point2) and geographic (PointLL) coordinates.
use crate::geometry::point2::{FloatCoord, PointXY};

/// Axis-aligned bounding box.
///
/// Ported from `AABB2<coord_t>`. The box is [minx, maxx) × [miny, maxy),
/// i.e., the minimum edge is inclusive and the maximum edge is exclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct AABB2<P: FloatCoord> {
    minx: P,
    miny: P,
    maxx: P,
    maxy: P,
}

impl<P: FloatCoord> AABB2<P> {
    /// Default constructor — all zeros.
    pub fn new() -> Self {
        Self {
            minx: P::zero(),
            miny: P::zero(),
            maxx: P::zero(),
            maxy: P::zero(),
        }
    }

    /// Construct from two bounds (min and max corners).
    ///
    /// Convenience constructor mirroring the C++ `AABB2(coord_t, coord_t)`.
    /// Prefer `from_bounds` for explicit x/y naming, but this is available
    /// for incremental porting.
    pub fn new_from_bounds(min: PointXY<P>, max: PointXY<P>) -> Self {
        Self::from_points(min, max)
    }

    /// Construct from min and max points.
    pub fn from_points(min: PointXY<P>, max: PointXY<P>) -> Self {
        Self {
            minx: min.x,
            miny: min.y,
            maxx: max.x,
            maxy: max.y,
        }
    }

    /// Construct from four bounds.
    pub fn from_bounds(minx: P, miny: P, maxx: P, maxy: P) -> Self {
        Self {
            minx,
            miny,
            maxx,
            maxy,
        }
    }

    /// Create from a list of points (compute the bounding box).
    pub fn from_point_set(points: &[PointXY<P>]) -> Self {
        let mut bbox = Self::new();
        bbox.create(points);
        bbox
    }

    /// Minimum x.
    pub fn minx(&self) -> P {
        self.minx
    }

    /// Maximum x.
    pub fn maxx(&self) -> P {
        self.maxx
    }

    /// Minimum y.
    pub fn miny(&self) -> P {
        self.miny
    }

    /// Maximum y.
    pub fn maxy(&self) -> P {
        self.maxy
    }

    /// Minimum corner point.
    pub fn minpt(&self) -> PointXY<P> {
        PointXY::new(self.minx, self.miny)
    }

    /// Maximum corner point.
    pub fn maxpt(&self) -> PointXY<P> {
        PointXY::new(self.maxx, self.maxy)
    }

    /// Width of the box.
    pub fn width(&self) -> P {
        self.maxx - self.minx
    }

    /// Height of the box.
    pub fn height(&self) -> P {
        self.maxy - self.miny
    }

    /// Center of the box.
    pub fn center(&self) -> PointXY<P> {
        let half = P::from_f32(0.5).unwrap_or_else(P::zero);
        PointXY::new(
            (self.minx + self.maxx) * half,
            (self.miny + self.maxy) * half,
        )
    }

    /// Create the bounding box from a set of points.
    pub fn create(&mut self, points: &[PointXY<P>]) {
        if points.is_empty() {
            self.minx = P::zero();
            self.miny = P::zero();
            self.maxx = P::zero();
            self.maxy = P::zero();
            return;
        }
        self.minx = points[0].x;
        self.miny = points[0].y;
        self.maxx = points[0].x;
        self.maxy = points[0].y;

        for pt in &points[1..] {
            if pt.x < self.minx {
                self.minx = pt.x;
            }
            if pt.y < self.miny {
                self.miny = pt.y;
            }
            if pt.x > self.maxx {
                self.maxx = pt.x;
            }
            if pt.y > self.maxy {
                self.maxy = pt.y;
            }
        }
    }

    /// Test if a point is inside the box.
    ///
    /// Minimum edges are inclusive, maximum edges are exclusive.
    pub fn contains(&self, pt: &PointXY<P>) -> bool {
        pt.x >= self.minx && pt.y >= self.miny && pt.x < self.maxx && pt.y < self.maxy
    }

    /// Test if another box is entirely inside this box.
    pub fn contains_box(&self, other: &Self) -> bool {
        self.contains(&other.minpt()) && self.contains(&other.maxpt())
    }

    /// Intersection of two boxes.
    pub fn intersection(&self, other: &Self) -> Self {
        let min_x = if self.minx > other.minx {
            self.minx
        } else {
            other.minx
        };
        let min_y = if self.miny > other.miny {
            self.miny
        } else {
            other.miny
        };
        let max_x = if self.maxx < other.maxx {
            self.maxx
        } else {
            other.maxx
        };
        let max_y = if self.maxy < other.maxy {
            self.maxy
        } else {
            other.maxy
        };

        if min_x < max_x && min_y < max_y {
            Self {
                minx: min_x,
                miny: min_y,
                maxx: max_x,
                maxy: max_y,
            }
        } else {
            Self::new()
        }
    }

    /// Test if two boxes intersect (non-empty overlap).
    pub fn intersects(&self, other: &Self) -> bool {
        !(other.maxx <= self.minx
            || other.maxy <= self.miny
            || other.minx >= self.maxx
            || other.miny >= self.maxy)
    }

    /// Expand this box to include another box.
    pub fn expand(&mut self, other: &Self) {
        if other.minx < self.minx {
            self.minx = other.minx;
        }
        if other.miny < self.miny {
            self.miny = other.miny;
        }
        if other.maxx > self.maxx {
            self.maxx = other.maxx;
        }
        if other.maxy > self.maxy {
            self.maxy = other.maxy;
        }
    }

    /// Expand this box to include a point. Returns true if expanded.
    pub fn expand_point(&mut self, pt: &PointXY<P>) -> bool {
        let mut expanded = false;
        if pt.x < self.minx {
            self.minx = pt.x;
            expanded = true;
        }
        if pt.y < self.miny {
            self.miny = pt.y;
            expanded = true;
        }
        if pt.x > self.maxx {
            self.maxx = pt.x;
            expanded = true;
        }
        if pt.y > self.maxy {
            self.maxy = pt.y;
            expanded = true;
        }
        expanded
    }

    /// Clip a polyline to this bounding box.
    ///
    /// Returns the number of vertices in the clipped result.
    /// For a closed polygon, vertices are added at clip boundaries.
    pub fn clip_polyline(&self, pts: &mut Vec<PointXY<P>>, closed: bool) -> usize {
        if pts.is_empty() {
            return 0;
        }

        let mut output = Vec::new();
        let n = pts.len();

        for i in 0..n {
            let current = &pts[i];
            let prev = &pts[(i + n - 1) % n]; // wrap for closed polygons

            let curr_in = self.contains(current);
            let prev_in = self.contains(prev);

            if curr_in {
                if !prev_in {
                    // Entering the box — add intersection point
                    if let Some(intersection) = self.clip_edge_intersection(prev, current, true) {
                        output.push(intersection);
                    }
                }
                output.push(*current);
            } else if prev_in {
                // Leaving the box — add intersection point
                if let Some(intersection) = self.clip_edge_intersection(prev, current, false) {
                    output.push(intersection);
                }
            }
        }

        // Remove duplicate consecutive points
        let mut unique = Vec::with_capacity(output.len());
        for pt in output {
            if unique.is_empty() || unique.last().unwrap() != &pt {
                unique.push(pt);
            }
        }

        *pts = unique;
        pts.len()
    }

    /// Clip a single edge against one boundary.
    fn clip_edge_intersection(
        &self,
        prev: &PointXY<P>,
        curr: &PointXY<P>,
        entering: bool,
    ) -> Option<PointXY<P>> {
        let dx = curr.x - prev.x;
        let dy = curr.y - prev.y;
        let len_sq = dx * dx + dy * dy;

        if len_sq == P::zero() {
            return Some(*prev);
        }

        let t = if entering {
            // Find entry point (first boundary hit)
            let mut t_min: P = P::from_f32(-1.0).unwrap_or_else(P::zero);

            if dx != P::zero() {
                let t_left = (self.minx - prev.x) / dx;
                let t_right = (self.maxx - prev.x) / dx;
                t_min = if t_min > t_left { t_min } else { t_left };
                t_min = if t_min > t_right { t_min } else { t_right };
            }
            if dy != P::zero() {
                let t_bottom = (self.miny - prev.y) / dy;
                let t_top = (self.maxy - prev.y) / dy;
                t_min = if t_min > t_bottom { t_min } else { t_bottom };
                t_min = if t_min > t_top { t_min } else { t_top };
            }

            if t_min >= P::zero() {
                if t_min < P::one() {
                    t_min
                } else {
                    P::one()
                }
            } else {
                P::zero()
            }
        } else {
            // Find exit point (last boundary hit)
            let mut t_max: P = P::from_f32(1.0).unwrap_or_else(P::one);

            if dx != P::zero() {
                let t_left = (self.minx - prev.x) / dx;
                let t_right = (self.maxx - prev.x) / dx;
                t_max = if t_max < t_left { t_max } else { t_left };
                t_max = if t_max < t_right { t_max } else { t_right };
            }
            if dy != P::zero() {
                let t_bottom = (self.miny - prev.y) / dy;
                let t_top = (self.maxy - prev.y) / dy;
                t_max = if t_max < t_bottom { t_max } else { t_bottom };
                t_max = if t_max < t_top { t_max } else { t_top };
            }

            if t_max > P::zero() {
                t_max
            } else {
                P::zero()
            }
        };

        Some(PointXY::new(prev.x + t * dx, prev.y + t * dy))
    }
}

impl<P: FloatCoord> Default for AABB2<P> {
    fn default() -> Self {
        Self::new()
    }
}
