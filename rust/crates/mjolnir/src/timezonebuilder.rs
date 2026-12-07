//! The timezone database build of `scripts/valhalla_build_timezones`.
//!
//! The script downloads timezone-boundary-builder's `timezones-with-oceans-1970.shapefile.zip`
//! (release [`TIMEZONE_RELEASE`]), imports `combined-shapefile-with-oceans-1970` with
//! `spatialite_tool -i -shp ... -t tz_world -s 4326 -g geom` and dumps the SQLite database.
//! Here the shapefile is read straight from the zip and written as the FlatGeobuf `tz_world`
//! layer of [`crate::fgb`]: `rowid` is spatialite's `PK_UID` (record number from 1) and `TZID`
//! the `tzid` attribute.
//!
//! Rings are grouped into polygons as spatialite's shapefile reader does: clockwise rings are
//! exteriors, counter-clockwise ones interiors, each interior goes to the first exterior that
//! contains it, and an interior no exterior contains becomes an exterior of its own.

use std::io::{Cursor, Read, Seek};
use std::path::Path;
use std::sync::Arc;

use geo::Contains;
use geo_types::{Coord, LineString, MultiPolygon, Point, Polygon};
use shapefile::dbase::FieldValue;
use shapefile::{PolygonRing, Shape};
use tracing::info;

use crate::admin::TimezoneFeature;
use crate::error::{MjolnirError, Result};

/// The timezone-boundary-builder release the C++ fixtures use (matching the bundled tzdata).
pub const TIMEZONE_RELEASE: &str = "2026f";
/// The archive the script downloads.
pub const TIMEZONE_ZIP_NAME: &str = "timezones-with-oceans-1970.shapefile.zip";
/// The shapefile (without extension) inside the archive.
pub const TIMEZONE_SHAPEFILE: &str = "combined-shapefile-with-oceans-1970";

/// The download URL of [`TIMEZONE_ZIP_NAME`] for [`TIMEZONE_RELEASE`].
pub fn timezone_zip_url() -> String {
    format!(
        "https://github.com/evansiroky/timezone-boundary-builder/releases/download/{TIMEZONE_RELEASE}/{TIMEZONE_ZIP_NAME}"
    )
}

fn shp_err(e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(format!("timezone shapefile: {e}"))
}

fn ring_coords(points: &[shapefile::Point]) -> Vec<Coord<f64>> {
    points.iter().map(|p| Coord { x: p.x, y: p.y }).collect()
}

fn bbox_within(inner: &[Coord<f64>], outer: &[Coord<f64>]) -> bool {
    let bounds = |r: &[Coord<f64>]| {
        r.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(a, b, c, d), p| (a.min(p.x), b.min(p.y), c.max(p.x), d.max(p.y)),
        )
    };
    let (ix0, iy0, ix1, iy1) = bounds(inner);
    let (ox0, oy0, ox1, oy1) = bounds(outer);
    ix0 >= ox0 && iy0 >= oy0 && ix1 <= ox1 && iy1 <= oy1
}

/// Group a shapefile polygon's rings into a multipolygon.
fn to_multipolygon(rings: &[PolygonRing<shapefile::Point>]) -> MultiPolygon<f64> {
    let mut exteriors: Vec<(LineString<f64>, Vec<LineString<f64>>)> = Vec::new();
    let mut interiors: Vec<Vec<Coord<f64>>> = Vec::new();
    for ring in rings {
        match ring {
            PolygonRing::Outer(p) => exteriors.push((LineString(ring_coords(p)), vec![])),
            PolygonRing::Inner(p) => interiors.push(ring_coords(p)),
        }
    }
    let mut orphans = Vec::new();
    for inner in interiors {
        let probe = inner
            .first()
            .copied()
            .map(Point::from)
            .unwrap_or_else(|| Point::new(0.0, 0.0));
        let mother = exteriors.iter_mut().find(|(ext, _)| {
            bbox_within(&inner, &ext.0)
                && (Polygon::new(ext.clone(), vec![]).contains(&probe)
                    || inner.iter().any(|c| {
                        Polygon::new(ext.clone(), vec![]).contains(&Point::from(*c))
                    }))
        });
        match mother {
            Some((_, holes)) => holes.push(LineString(inner)),
            None => orphans.push(LineString(inner)),
        }
    }
    let mut polys: Vec<Polygon<f64>> = exteriors
        .into_iter()
        .map(|(ext, holes)| Polygon::new(ext, holes))
        .collect();
    polys.extend(orphans.into_iter().map(|r| Polygon::new(r, vec![])));
    MultiPolygon(polys)
}

/// Read the timezone polygons from a shapefile's `.shp` and `.dbf` streams.
pub fn read_timezone_shapefile<S, D>(shp: S, dbf: D) -> Result<Vec<TimezoneFeature>>
where
    S: Read + Seek,
    D: Read + Seek,
{
    let shapes = shapefile::ShapeReader::new(shp).map_err(shp_err)?;
    let records = shapefile::dbase::Reader::new(dbf).map_err(shp_err)?;
    let mut reader = shapefile::Reader::new(shapes, records);
    let mut out = Vec::new();
    for (i, item) in reader.iter_shapes_and_records().enumerate() {
        let (shape, record) = item.map_err(shp_err)?;
        let tzid = ["tzid", "TZID"].iter().find_map(|k| match record.get(k) {
            Some(FieldValue::Character(v)) => Some(v.clone()),
            Some(FieldValue::Memo(v)) => Some(Some(v.clone())),
            _ => None,
        });
        let geometry = match shape {
            Shape::Polygon(p) => to_multipolygon(p.rings()),
            Shape::NullShape => MultiPolygon(vec![]),
            other => {
                return Err(shp_err(format!(
                    "record {} is a {}, not a polygon",
                    i + 1,
                    other.shapetype()
                )));
            }
        };
        out.push(TimezoneFeature {
            rowid: i as i64 + 1,
            tzid: tzid.flatten(),
            geometry: Arc::new(geometry),
        });
    }
    Ok(out)
}

/// Read the timezone polygons from the release zip ([`TIMEZONE_SHAPEFILE`]`.shp`/`.dbf`, or the
/// only `.shp` in the archive).
pub fn read_timezone_zip(zip: impl Read + Seek) -> Result<Vec<TimezoneFeature>> {
    let mut archive = zip::ZipArchive::new(zip).map_err(shp_err)?;
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok().map(std::borrow::Cow::into_owned))
        .collect();
    let base_of = |n: &str| n.strip_suffix(".shp").map(str::to_string);
    let bases: Vec<String> = names.iter().filter_map(|n| base_of(n)).collect();
    let base = bases
        .iter()
        .find(|b| b.ends_with(TIMEZONE_SHAPEFILE))
        .or_else(|| (bases.len() == 1).then(|| &bases[0]))
        .ok_or_else(|| shp_err(format!("no {TIMEZONE_SHAPEFILE}.shp in the archive")))?
        .clone();
    let mut read = |name: String| -> Result<Vec<u8>> {
        let mut f = archive.by_name(&name).map_err(shp_err)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)
            .map_err(|e| MjolnirError::io(name.clone(), e))?;
        Ok(buf)
    };
    let shp = read(format!("{base}.shp"))?;
    let dbf = read(format!("{base}.dbf"))?;
    read_timezone_shapefile(Cursor::new(shp), Cursor::new(dbf))
}

/// Build the timezone database at `out` (FlatGeobuf) from the release zip at `zip_path`.
/// Returns the number of timezone rows.
pub fn build_timezones(zip_path: impl AsRef<Path>, out: impl AsRef<Path>) -> Result<usize> {
    let zip_path = zip_path.as_ref();
    let file = std::fs::File::open(zip_path)
        .map_err(|e| MjolnirError::io(zip_path.display().to_string(), e))?;
    let tzs = read_timezone_zip(std::io::BufReader::new(file))?;
    info!("Read {} timezone polygons", tzs.len());
    crate::fgb::write_timezones(out, &tzs)?;
    Ok(tzs.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> shapefile::Point {
        shapefile::Point { x, y }
    }

    #[test]
    fn interior_goes_to_the_containing_exterior() {
        let rings = vec![
            PolygonRing::Outer(vec![p(0., 0.), p(0., 1.), p(1., 1.), p(1., 0.), p(0., 0.)]),
            PolygonRing::Outer(vec![
                p(10., 10.),
                p(10., 20.),
                p(20., 20.),
                p(20., 10.),
                p(10., 10.),
            ]),
            // belongs to the first exterior although it follows the second
            PolygonRing::Inner(vec![
                p(0.2, 0.2),
                p(0.8, 0.2),
                p(0.8, 0.8),
                p(0.2, 0.8),
                p(0.2, 0.2),
            ]),
            // orphan
            PolygonRing::Inner(vec![
                p(50., 50.),
                p(51., 50.),
                p(51., 51.),
                p(50., 51.),
                p(50., 50.),
            ]),
        ];
        let mp = to_multipolygon(&rings);
        assert_eq!(mp.0.len(), 3);
        assert_eq!(mp.0[0].interiors().len(), 1);
        assert_eq!(mp.0[1].interiors().len(), 0);
        assert_eq!(mp.0[2].exterior().0[0], Coord { x: 50., y: 50. });
    }
}
