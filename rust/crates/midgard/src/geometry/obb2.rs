// Oriented Bounding Box (2D). Migrated from valhalla/midgard/obb2.h.
//
/// Collision detection using the Separating Axis Theorem.
use crate::geometry::point2::{FloatCoord, PointXY, Vector2};

/// Oriented bounding box.
///
/// Ported from `OBB2<coord_t>`. Uses the separating axis theorem for
/// collision detection between two oriented boxes.
///
/// The OBB is defined by 4 corner vertices; the center and basis vectors
/// are computed from the first 3 corners.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct OBB2<P: FloatCoord> {
    center: PointXY<P>,
    extent0: f32, // Half-length along basis0
    extent1: f32, // Half-length along basis1
    basis0: Vector2<f32>,
    basis1: Vector2<f32>,
}

impl<P: FloatCoord> OBB2<P> {
    /// Default constructor (zero center, unit basis).
    pub fn new() -> Self {
        Self {
            center: PointXY::new(P::zero(), P::zero()),
            extent0: 0.0,
            extent1: 0.0,
            basis0: Vector2::new(1.0, 0.0),
            basis1: Vector2::new(0.0, 1.0),
        }
    }

    /// Construct from 4 corner vertices.
    ///
    /// Center is the average of all 4 vertices.
    /// basis0 is the direction from a0 to a1.
    /// basis1 is the direction from a1 to a2.
    pub fn from_corners(a0: PointXY<P>, a1: PointXY<P>, a2: PointXY<P>, a3: PointXY<P>) -> Self {
        let mut obb = Self::new();
        obb.set(a0, a1, a2, a3);
        obb
    }

    /// Set the OBB from 4 corner vertices.
    pub fn set(&mut self, a0: PointXY<P>, a1: PointXY<P>, a2: PointXY<P>, a3: PointXY<P>) {
        // Convert corners to f32 for basis/extents calculations
        let corners_f32 = [
            (a0.x.as_f64() as f32, a0.y.as_f64() as f32),
            (a1.x.as_f64() as f32, a1.y.as_f64() as f32),
            (a2.x.as_f64() as f32, a2.y.as_f64() as f32),
            (a3.x.as_f64() as f32, a3.y.as_f64() as f32),
        ];

        // Compute center as average of 4 corners
        let center_x_f32 =
            (corners_f32[0].0 + corners_f32[1].0 + corners_f32[2].0 + corners_f32[3].0) * 0.25;
        let center_y_f32 =
            (corners_f32[0].1 + corners_f32[1].1 + corners_f32[2].1 + corners_f32[3].1) * 0.25;
        self.center = PointXY::new(
            P::from_f64(center_x_f32 as f64).unwrap_or_else(P::zero),
            P::from_f64(center_y_f32 as f64).unwrap_or_else(P::zero),
        );

        // Basis vectors from corners (in f32)
        let v0x = corners_f32[1].0 - corners_f32[0].0;
        let v0y = corners_f32[1].1 - corners_f32[0].1;
        let v1x = corners_f32[2].0 - corners_f32[1].0;
        let v1y = corners_f32[2].1 - corners_f32[1].1;

        let len0 = (v0x * v0x + v0y * v0y).sqrt();
        let len1 = (v1x * v1x + v1y * v1y).sqrt();

        if len0 > crate::constants::K_EPSILON {
            self.basis0 = Vector2::new(v0x / len0, v0y / len0);
        }
        if len1 > crate::constants::K_EPSILON {
            self.basis1 = Vector2::new(v1x / len1, v1y / len1);
        }

        // Compute extents (half-lengths along each basis)
        let mut max0 = 0.0f32;
        let mut max1 = 0.0f32;

        for &(cx, cy) in &corners_f32 {
            let dx = cx - center_x_f32;
            let dy = cy - center_y_f32;
            let proj0 = (dx * self.basis0.x() + dy * self.basis0.y()).abs();
            let proj1 = (dx * self.basis1.x() + dy * self.basis1.y()).abs();
            if proj0 > max0 {
                max0 = proj0;
            }
            if proj1 > max1 {
                max1 = proj1;
            }
        }

        self.extent0 = max0;
        self.extent1 = max1;
    }

    /// Check if this OBB overlaps with another.
    ///
    /// Uses the Separating Axis Theorem: if there exists a separating axis
    /// (perpendicular to one of the box edges), the boxes do not overlap.
    pub fn overlaps(&self, other: &Self) -> bool {
        // Test 4 axes: basis0 and basis1 of both boxes
        let axes = [self.basis0, self.basis1, other.basis0, other.basis1];

        for axis in &axes {
            if !self.project_overlaps(other, axis) {
                return false; // Separating axis found
            }
        }
        true
    }

    /// Project both boxes onto an axis and check overlap.
    fn project_overlaps(&self, other: &Self, axis: &Vector2<f32>) -> bool {
        let self_min = self.min_projection(axis);
        let self_max = self.max_projection(axis);
        let other_min = other.min_projection(axis);
        let other_max = other.max_projection(axis);

        !(self_max < other_min || other_max < self_min)
    }

    fn min_projection(&self, axis: &Vector2<f32>) -> f32 {
        let corners = [
            (-self.extent0, -self.extent1),
            (self.extent0, -self.extent1),
            (self.extent0, self.extent1),
            (-self.extent0, self.extent1),
        ];
        corners
            .iter()
            .map(|&(ex, ey)| {
                let cx = self.center.x().as_f64() as f32;
                let cy = self.center.y().as_f64() as f32;
                let px = cx + ex * axis.x() + ey * axis.y();
                let py = cy + ex * axis.x() + ey * axis.y();
                px + py
            })
            .fold(f32::INFINITY, f32::min)
    }

    fn max_projection(&self, axis: &Vector2<f32>) -> f32 {
        let corners = [
            (-self.extent0, -self.extent1),
            (self.extent0, -self.extent1),
            (self.extent0, self.extent1),
            (-self.extent0, self.extent1),
        ];
        corners
            .iter()
            .map(|&(ex, ey)| {
                let cx = self.center.x().as_f64() as f32;
                let cy = self.center.y().as_f64() as f32;
                let px = cx + ex * axis.x() + ey * axis.y();
                let py = cy + ex * axis.x() + ey * axis.y();
                px + py
            })
            .fold(f32::NEG_INFINITY, f32::max)
    }
}

impl<P: FloatCoord> Default for OBB2<P> {
    fn default() -> Self {
        Self::new()
    }
}

// Helper trait to convert FloatCoord to f32 for OBB basis calculations
pub trait ToF32 {
    fn to_f32(self) -> f32;
}

impl ToF32 for f32 {
    fn to_f32(self) -> f32 {
        self
    }
}

impl ToF32 for f64 {
    fn to_f32(self) -> f32 {
        self as f32
    }
}
