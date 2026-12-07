//! Port of `valhalla/midgard/boost_geom_types.h`: the geometry aliases used across
//! Valhalla. Rings and linestrings are plain point vectors; polygons keep boost's
//! outer ring plus inner rings layout. Boolean operations on them belong to the `geo`
//! crate in consumers.

use crate::point2::Point2d;
use crate::pointll::PointLL;

pub type Linestring2d = Vec<Point2d>;
pub type MultiLinestring2d = Vec<Linestring2d>;
pub type Ring2d = Vec<Point2d>;
pub type Multipolygon2d = Vec<Polygon2d>;

pub type LinestringLl = Vec<PointLL>;
pub type MultiLinestringLl = Vec<LinestringLl>;
pub type RingLl = Vec<PointLL>;
pub type MultipolygonLl = Vec<PolygonLl>;

/// `boost::geometry::model::polygon`: an outer ring and holes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Polygon<P> {
    pub outer: Vec<P>,
    pub inners: Vec<Vec<P>>,
}

pub type Polygon2d = Polygon<Point2d>;
pub type PolygonLl = Polygon<PointLL>;
