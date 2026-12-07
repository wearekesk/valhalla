//! SpatiaLite geometry BLOB parser → `geo_types`.
//!
//! Layout: `0x00` start, endian byte (`0x01` little, `0x00` big), SRID (i32), MBR (4 × f64:
//! min x, min y, max x, max y), `0x7C`, class type (i32), class body, `0xFE` end. Collections
//! prefix each entity with `0x69` and its own class type. Class types are the WKB codes plus
//! 1000 (Z), 2000 (M), 3000 (ZM); compressed classes add 1_000_000, and store the first and last
//! vertex of every linestring/ring at full precision and the others as f32 deltas from the
//! previous vertex (M stays an f64). Only X/Y are kept in the output; Z and M are dropped.

use geo_types::{
    Coord, Geometry, GeometryCollection, LineString, MultiLineString, MultiPoint, MultiPolygon,
    Point, Polygon, Rect,
};

use crate::error::{MjolnirError, Result};

fn bad(msg: impl Into<String>) -> MjolnirError {
    MjolnirError::Runtime(format!("spatialite blob: {}", msg.into()))
}

/// A decoded SpatiaLite geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialiteGeometry {
    pub srid: i32,
    /// The MBR stored in the blob header.
    pub mbr: Rect<f64>,
    pub geometry: Geometry<f64>,
}

#[derive(Clone, Copy)]
struct Dims {
    z: bool,
    m: bool,
    compressed: bool,
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
    little: bool,
}

impl Cursor<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8]> {
        let s = self
            .buf
            .get(self.pos..self.pos + n)
            .ok_or_else(|| bad("truncated"))?;
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    fn i32(&mut self) -> Result<i32> {
        let little = self.little;
        let b: [u8; 4] = self.bytes(4)?.try_into().map_err(|_| bad("truncated"))?;
        Ok(if little {
            i32::from_le_bytes(b)
        } else {
            i32::from_be_bytes(b)
        })
    }
    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        let n = usize::try_from(n).map_err(|_| bad(format!("negative count {n}")))?;
        // every element needs at least 4 bytes; reject absurd counts before allocating
        if n > self.buf.len() {
            return Err(bad(format!("count {n} exceeds blob size")));
        }
        Ok(n)
    }
    fn f64(&mut self) -> Result<f64> {
        let little = self.little;
        let b: [u8; 8] = self.bytes(8)?.try_into().map_err(|_| bad("truncated"))?;
        Ok(if little {
            f64::from_le_bytes(b)
        } else {
            f64::from_be_bytes(b)
        })
    }
    fn f32(&mut self) -> Result<f32> {
        let little = self.little;
        let b: [u8; 4] = self.bytes(4)?.try_into().map_err(|_| bad("truncated"))?;
        Ok(if little {
            f32::from_le_bytes(b)
        } else {
            f32::from_be_bytes(b)
        })
    }

    fn full_point(&mut self, d: Dims) -> Result<Coord<f64>> {
        let x = self.f64()?;
        let y = self.f64()?;
        if d.z {
            self.f64()?;
        }
        if d.m {
            self.f64()?;
        }
        Ok(Coord { x, y })
    }

    fn line(&mut self, d: Dims) -> Result<LineString<f64>> {
        let n = self.count()?;
        let mut pts = Vec::with_capacity(n);
        for i in 0..n {
            if !d.compressed || i == 0 || i + 1 == n {
                pts.push(self.full_point(d)?);
            } else {
                let prev: Coord<f64> = *pts.last().ok_or_else(|| bad("empty line"))?;
                let fx = self.f32()?;
                let fy = self.f32()?;
                if d.z {
                    self.f32()?;
                }
                if d.m {
                    self.f64()?;
                }
                pts.push(Coord {
                    x: prev.x + f64::from(fx),
                    y: prev.y + f64::from(fy),
                });
            }
        }
        Ok(LineString(pts))
    }

    fn polygon(&mut self, d: Dims) -> Result<Polygon<f64>> {
        let rings = self.count()?;
        if rings == 0 {
            return Ok(Polygon::new(LineString(vec![]), vec![]));
        }
        let exterior = self.line(d)?;
        let mut interiors = Vec::with_capacity(rings - 1);
        for _ in 1..rings {
            interiors.push(self.line(d)?);
        }
        Ok(Polygon::new(exterior, interiors))
    }

    fn class(&mut self) -> Result<(i32, Dims)> {
        let class = self.i32()?;
        let compressed = class >= 1_000_000;
        let base = class % 1_000_000;
        let (z, m) = match base / 1000 {
            0 => (false, false),
            1 => (true, false),
            2 => (false, true),
            3 => (true, true),
            _ => return Err(bad(format!("unknown class type {class}"))),
        };
        Ok((base % 1000, Dims { z, m, compressed }))
    }

    fn geometry(&mut self, kind: i32, d: Dims) -> Result<Geometry<f64>> {
        Ok(match kind {
            1 => Geometry::Point(Point(self.full_point(d)?)),
            2 => Geometry::LineString(self.line(d)?),
            3 => Geometry::Polygon(self.polygon(d)?),
            4..=7 => {
                let n = self.count()?;
                let mut items = Vec::with_capacity(n);
                for _ in 0..n {
                    if self.u8()? != 0x69 {
                        return Err(bad("missing entity marker 0x69"));
                    }
                    let (k, dims) = self.class()?;
                    if kind != 7 && k != kind - 3 {
                        return Err(bad(format!(
                            "entity class {k} not allowed in collection {kind}"
                        )));
                    }
                    items.push(self.geometry(k, dims)?);
                }
                match kind {
                    4 => Geometry::MultiPoint(MultiPoint(
                        items
                            .into_iter()
                            .filter_map(|g| match g {
                                Geometry::Point(p) => Some(p),
                                _ => None,
                            })
                            .collect(),
                    )),
                    5 => Geometry::MultiLineString(MultiLineString(
                        items
                            .into_iter()
                            .filter_map(|g| match g {
                                Geometry::LineString(l) => Some(l),
                                _ => None,
                            })
                            .collect(),
                    )),
                    6 => Geometry::MultiPolygon(MultiPolygon(
                        items
                            .into_iter()
                            .filter_map(|g| match g {
                                Geometry::Polygon(p) => Some(p),
                                _ => None,
                            })
                            .collect(),
                    )),
                    _ => Geometry::GeometryCollection(GeometryCollection(items)),
                }
            }
            k => return Err(bad(format!("unknown geometry class {k}"))),
        })
    }
}

/// Parse a SpatiaLite geometry BLOB.
pub fn parse(blob: &[u8]) -> Result<SpatialiteGeometry> {
    if blob.len() < 44 {
        return Err(bad("too short"));
    }
    if blob[0] != 0x00 {
        return Err(bad("missing start marker 0x00"));
    }
    if *blob.last().unwrap_or(&0) != 0xFE {
        return Err(bad("missing end marker 0xFE"));
    }
    let little = match blob[1] {
        0x01 => true,
        0x00 => false,
        e => return Err(bad(format!("invalid endian byte {e:#x}"))),
    };
    let mut c = Cursor {
        buf: &blob[..blob.len() - 1],
        pos: 2,
        little,
    };
    let srid = c.i32()?;
    let minx = c.f64()?;
    let miny = c.f64()?;
    let maxx = c.f64()?;
    let maxy = c.f64()?;
    if c.u8()? != 0x7C {
        return Err(bad("missing MBR end marker 0x7C"));
    }
    let (kind, dims) = c.class()?;
    let geometry = c.geometry(kind, dims)?;
    if c.pos != c.buf.len() {
        return Err(bad("trailing bytes before end marker"));
    }
    Ok(SpatialiteGeometry {
        srid,
        mbr: Rect::new(Coord { x: minx, y: miny }, Coord { x: maxx, y: maxy }),
        geometry,
    })
}

/// The geometry as a multipolygon (a polygon is wrapped; other kinds are an error), which is
/// what the admin and timezone tables store.
pub fn to_multipolygon(g: Geometry<f64>) -> Result<MultiPolygon<f64>> {
    match g {
        Geometry::MultiPolygon(mp) => Ok(mp),
        Geometry::Polygon(p) => Ok(MultiPolygon(vec![p])),
        other => Err(bad(format!(
            "expected a (multi)polygon, got {}",
            geometry_name(&other)
        ))),
    }
}

fn geometry_name(g: &Geometry<f64>) -> &'static str {
    match g {
        Geometry::Point(_) => "POINT",
        Geometry::Line(_) | Geometry::LineString(_) => "LINESTRING",
        Geometry::Polygon(_) => "POLYGON",
        Geometry::MultiPoint(_) => "MULTIPOINT",
        Geometry::MultiLineString(_) => "MULTILINESTRING",
        Geometry::MultiPolygon(_) => "MULTIPOLYGON",
        Geometry::GeometryCollection(_) => "GEOMETRYCOLLECTION",
        Geometry::Rect(_) => "RECT",
        Geometry::Triangle(_) => "TRIANGLE",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(class: i32) -> Vec<u8> {
        let mut b = vec![0x00, 0x01];
        b.extend_from_slice(&4326i32.to_le_bytes());
        for v in [0.0f64, 0.0, 2.0, 2.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(0x7C);
        b.extend_from_slice(&class.to_le_bytes());
        b
    }

    fn push_pt(b: &mut Vec<u8>, x: f64, y: f64) {
        b.extend_from_slice(&x.to_le_bytes());
        b.extend_from_slice(&y.to_le_bytes());
    }

    #[test]
    fn polygon_xy() {
        let mut b = header(3);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&4i32.to_le_bytes());
        for (x, y) in [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 0.0)] {
            push_pt(&mut b, x, y);
        }
        b.push(0xFE);
        let g = parse(&b).unwrap();
        assert_eq!(g.srid, 4326);
        let mp = to_multipolygon(g.geometry).unwrap();
        assert_eq!(mp.0[0].exterior().0.len(), 4);
        assert_eq!(mp.0[0].exterior().0[2], Coord { x: 2.0, y: 2.0 });
    }

    #[test]
    fn compressed_multipolygon_xyz() {
        // MULTIPOLYGON Z compressed: 1_001_006, entity class 1_001_003
        let mut b = header(1_001_006);
        b.extend_from_slice(&1i32.to_le_bytes());
        b.push(0x69);
        b.extend_from_slice(&1_001_003i32.to_le_bytes());
        b.extend_from_slice(&1i32.to_le_bytes());
        b.extend_from_slice(&4i32.to_le_bytes());
        for v in [0.0f64, 0.0, 5.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [2.0f32, 0.0, 0.0, 0.0, 2.0, 0.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [0.0f64, 0.0, 5.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(0xFE);
        let mp = to_multipolygon(parse(&b).unwrap().geometry).unwrap();
        let ring = &mp.0[0].exterior().0;
        assert_eq!(ring[1], Coord { x: 2.0, y: 0.0 });
        assert_eq!(ring[2], Coord { x: 2.0, y: 2.0 });
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(&[0u8; 10]).is_err());
        let mut b = header(3);
        b.extend_from_slice(&0i32.to_le_bytes());
        b.push(0xAA);
        assert!(parse(&b).is_err());
    }
}
