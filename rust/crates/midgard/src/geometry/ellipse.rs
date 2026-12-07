// Ellipse. Migrated from valhalla/midgard/ellipse.h.
//
/// Methods for constructing an ellipse from a bounding rectangle,
/// testing intersection with line segments and AABBs, and point containment.
use crate::geometry::aabb2::AABB2;
use crate::geometry::linesegment2::LineSegment2;
use crate::geometry::point2::{FloatCoord, PointXY};

/// Intersection case for ellipse/AABB tests.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum IntersectCase {
    /// Ellipse fully contains the AABB.
    Contains,
    /// Ellipse and AABB intersect (partial overlap).
    Intersects,
    /// Ellipse is fully within the AABB.
    Within,
    /// Ellipse is fully outside the AABB.
    Outside,
}

/// Ellipse defined by a center, semi-major/minor axes, and rotation.
///
/// Ported from `Ellipse<coord_t>`. The ellipse is defined by:
/// - `center`: center point
/// - `a`: half-length of the major axis
/// - `b`: half-length of the minor axis
/// - `s`, `c`: sine and cosine of the rotation angle
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Ellipse<P: FloatCoord> {
    center: PointXY<P>,
    a: f32, // Half-length of major axis
    b: f32, // Half-length of minor axis
    k1: f32,
    k2: f32,
    k3: f32,
    s: f32, // Sine of rotation angle
    c: f32, // Cosine of rotation angle
}

impl<P: FloatCoord> Ellipse<P> {
    /// Default constructor (zero center, unit axes, no rotation).
    pub fn new() -> Self {
        Self {
            center: PointXY::new(P::zero(), P::zero()),
            a: 1.0,
            b: 1.0,
            k1: 1.0,
            k2: 1.0,
            k3: 1.0,
            s: 0.0,
            c: 1.0,
        }
    }

    /// Construct from bounding rectangle and rotation angle (radians).
    ///
    /// `p1` and `p2` define opposite corners of the bounding rectangle.
    /// `angle` is the rotation of the ellipse in radians.
    pub fn from_rectangle(p1: PointXY<P>, p2: PointXY<P>, angle: f32) -> Self {
        let cx = (p1.x + p2.x) * P::from_f32(0.5).unwrap_or_else(P::zero);
        let cy = (p1.y + p2.y) * P::from_f32(0.5).unwrap_or_else(P::zero);

        let half_w = P::abs(p2.x - p1.x) * P::from_f32(0.5).unwrap_or_else(P::zero);
        let half_h = P::abs(p2.y - p1.y) * P::from_f32(0.5).unwrap_or_else(P::zero);

        let a_f32 = P::max_val(half_w, half_h).as_f64() as f32;
        let b_f32 = P::min_val(half_w, half_h).as_f64() as f32;

        let s = angle.sin();
        let c = angle.cos();

        // Precompute coefficients for point-in-ellipse test using f64 for precision
        // Rotated ellipse equation: ((x' cos + y' sin) / a)^2 + ((-x' sin + y' cos) / b)^2 <= 1
        let a64 = a_f32 as f64;
        let b64 = b_f32 as f64;
        let s64 = s as f64;
        let c64 = c as f64;
        let cs = c64 * s64;
        let k1 = ((c64 * c64) / (a64 * a64) + (s64 * s64) / (b64 * b64)) as f32;
        let k2 = ((s64 * s64) / (a64 * a64) + (c64 * c64) / (b64 * b64)) as f32;
        let k3 = (2.0 * cs * (1.0 / (a64 * a64) - 1.0 / (b64 * b64))) as f32;

        Self {
            center: PointXY::new(cx, cy),
            a: a_f32,
            b: b_f32,
            k1,
            k2,
            k3,
            s,
            c,
        }
    }

    /// Get the center.
    pub fn center(&self) -> PointXY<P> {
        self.center
    }

    /// Test if a point is inside or on the ellipse.
    pub fn contains(&self, pt: &PointXY<P>) -> bool {
        // Transform point to ellipse-local coordinates
        let dx = (pt.x - self.center.x).as_f64();
        let dy = (pt.y - self.center.y).as_f64();

        // Rotate by -angle
        let rx = dx * self.c as f64 + dy * self.s as f64;
        let ry = -dx * self.s as f64 + dy * self.c as f64;

        // Check against ellipse equation: (rx/a)^2 + (ry/b)^2 <= 1
        (rx / self.a as f64).powi(2) + (ry / self.b as f64).powi(2) <= 1.0
    }

    /// Intersect a line segment with the ellipse.
    ///
    /// Returns the number of intersection points (0, 1, or 2).
    /// `pt0` and `pt1` receive the intersection points.
    pub fn intersect_segment(
        &self,
        seg: &LineSegment2<P>,
        pt0: &mut Option<PointXY<P>>,
        pt1: &mut Option<PointXY<P>>,
    ) -> u32 {
        let a_pt = seg.a();
        let b_pt = seg.b();

        // Parametric line: P(t) = a + t * (b - a), t in [0, 1]
        let dx = b_pt.x - a_pt.x;
        let dy = b_pt.y - a_pt.y;

        // Transform to ellipse-local coordinates
        let origin_dx = (a_pt.x - self.center.x).as_f64();
        let origin_dy = (a_pt.y - self.center.y).as_f64();
        let dir_dx = dx.as_f64();
        let dir_dy = dy.as_f64();

        let rx = origin_dx * self.c as f64 + origin_dy * self.s as f64;
        let ry = -origin_dx * self.s as f64 + origin_dy * self.c as f64;
        let rdx = dir_dx * self.c as f64 + dir_dy * self.s as f64;
        let rdy = -dir_dx * self.s as f64 + dir_dy * self.c as f64;

        // Quadratic: A*t^2 + B*t + C = 0
        let a_coef = (rdx / self.a as f64).powi(2) + (rdy / self.b as f64).powi(2);
        let b_coef =
            2.0 * (rx * rdx / (self.a as f64).powi(2) + ry * rdy / (self.b as f64).powi(2));
        let c_coef = (rx / self.a as f64).powi(2) + (ry / self.b as f64).powi(2) - 1.0;

        let discriminant = b_coef * b_coef - 4.0 * a_coef * c_coef;

        if discriminant < 0.0 || a_coef == 0.0 {
            return 0;
        }

        let sqrt_d = discriminant.sqrt();
        let t1 = (-b_coef - sqrt_d) / (2.0 * a_coef);
        let t2 = (-b_coef + sqrt_d) / (2.0 * a_coef);

        let mut count = 0u32;

        if t1 >= 0.0 && t1 <= 1.0 {
            pt0.replace(PointXY::new(
                P::from_f64(a_pt.x.as_f64() + t1 * dir_dx).unwrap_or_else(P::zero),
                P::from_f64(a_pt.y.as_f64() + t1 * dir_dy).unwrap_or_else(P::zero),
            ));
            count += 1;
        }

        if t2 >= 0.0 && t2 <= 1.0 {
            pt1.replace(PointXY::new(
                P::from_f64(a_pt.x.as_f64() + t2 * dir_dx).unwrap_or_else(P::zero),
                P::from_f64(a_pt.y.as_f64() + t2 * dir_dy).unwrap_or_else(P::zero),
            ));
            if t1 != t2 {
                count += 1;
            }
        }

        count
    }

    /// Test intersection between this ellipse and an AABB.
    pub fn intersects_aabb(&self, bbox: &AABB2<P>) -> IntersectCase {
        // Check if all corners are inside
        let corners = [
            bbox.minpt(),
            PointXY::new(bbox.maxx(), bbox.miny()),
            bbox.maxpt(),
            PointXY::new(bbox.minx(), bbox.maxy()),
        ];

        let mut all_inside = true;
        let mut any_inside = false;

        for corner in &corners {
            let inside = self.contains(corner);
            if inside {
                any_inside = true;
            } else {
                all_inside = false;
            }
        }

        if all_inside {
            // Check if ellipse center is inside bbox (ellipse within)
            if bbox.contains(&self.center) {
                IntersectCase::Within
            } else {
                IntersectCase::Contains
            }
        } else if any_inside {
            IntersectCase::Intersects
        } else {
            // Check if ellipse center is inside bbox (ellipse outside)
            if bbox.contains(&self.center) {
                IntersectCase::Within
            } else {
                // Further check: closest point on bbox to ellipse center
                let closest_x = P::max_val(self.center.x, P::min_val(bbox.minx(), bbox.maxx()));
                let closest_y = P::max_val(self.center.y, P::min_val(bbox.miny(), bbox.maxy()));
                let closest = PointXY::new(closest_x, closest_y);
                if !self.contains(&closest) {
                    IntersectCase::Outside
                } else {
                    IntersectCase::Intersects
                }
            }
        }
    }
}

impl<P: FloatCoord> Default for Ellipse<P> {
    fn default() -> Self {
        Self::new()
    }
}
