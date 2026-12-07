//! FlatGeobuf admin / timezone layers (the `.fgb` alternative to the SpatiaLite databases).
//!
//! Layout (Valhalla-specific, written by [`write_admins`] / [`write_timezones`]):
//! - admins layer, name `admins`, MultiPolygon, columns `rowid` (Long), `admin_level` (Long),
//!   `iso_code`, `parent_admin` (Long), `name`, `name_en`, `drive_on_right` (Long),
//!   `allow_intersection_names` (Long), `default_language`, `supported_languages` (String).
//!   NULL values are simply absent. The `admin_access` rows (no geometry) are stored as JSON in
//!   the header `metadata` field.
//! - timezone layer, name `tz_world`, MultiPolygon, columns `rowid` (Long), `TZID` (String).
//!
//! Both are written with the packed Hilbert R-tree, which reorders features; readers sort by
//! the `rowid` column to restore the SQLite row order.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flatgeobuf::{
    ColumnType, FallibleStreamingIterator, FgbCrs, FgbReader, FgbWriter, FgbWriterOptions,
    GeometryType,
};
use geo_types::{Geometry, MultiPolygon};
use geozero::{ColumnValue, PropertyProcessor, ToGeo};

use crate::admin::{
    Aabb, AdminAttributes, AdminFeature, AdminSource, CountryAccessRecord, TimezoneFeature,
    multipolygon_bbox,
};
use crate::error::{MjolnirError, Result};

pub const ADMINS_LAYER: &str = "admins";
pub const TIMEZONES_LAYER: &str = "tz_world";

fn fgb_err(path: &Path, e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(format!("flatgeobuf {}: {e}", path.display()))
}

#[derive(Debug, Clone, PartialEq)]
enum Prop {
    Int(i64),
    Real(f64),
    Text(String),
}

#[derive(Default)]
struct Props(HashMap<String, Prop>);

impl PropertyProcessor for Props {
    fn property(
        &mut self,
        _idx: usize,
        name: &str,
        v: &ColumnValue,
    ) -> geozero::error::Result<bool> {
        let p = match v {
            ColumnValue::Byte(x) => Prop::Int(i64::from(*x)),
            ColumnValue::UByte(x) => Prop::Int(i64::from(*x)),
            ColumnValue::Bool(x) => Prop::Int(i64::from(*x)),
            ColumnValue::Short(x) => Prop::Int(i64::from(*x)),
            ColumnValue::UShort(x) => Prop::Int(i64::from(*x)),
            ColumnValue::Int(x) => Prop::Int(i64::from(*x)),
            ColumnValue::UInt(x) => Prop::Int(i64::from(*x)),
            ColumnValue::Long(x) => Prop::Int(*x),
            ColumnValue::ULong(x) => Prop::Int(*x as i64),
            ColumnValue::Float(x) => Prop::Real(f64::from(*x)),
            ColumnValue::Double(x) => Prop::Real(*x),
            ColumnValue::String(s) | ColumnValue::Json(s) | ColumnValue::DateTime(s) => {
                Prop::Text((*s).to_string())
            }
            ColumnValue::Binary(_) => return Ok(false),
        };
        self.0.insert(name.to_string(), p);
        Ok(false)
    }
}

impl Props {
    fn int(&self, k: &str) -> Option<i64> {
        match self.0.get(k) {
            Some(Prop::Int(i)) => Some(*i),
            _ => None,
        }
    }
    fn text(&self, k: &str) -> Option<String> {
        match self.0.get(k) {
            Some(Prop::Text(s)) => Some(s.clone()),
            _ => None,
        }
    }
}

fn to_multipolygon(path: &Path, g: Geometry<f64>) -> Result<MultiPolygon<f64>> {
    match g {
        Geometry::MultiPolygon(mp) => Ok(mp),
        Geometry::Polygon(p) => Ok(MultiPolygon(vec![p])),
        _ => Err(fgb_err(path, "expected a (multi)polygon geometry")),
    }
}

/// Visit every feature (all, or those in the R-tree box) with its properties and, when
/// `with_geometry`, its geometry.
fn scan(
    path: &Path,
    bbox: Option<&Aabb>,
    with_geometry: bool,
    mut f: impl FnMut(Props, Option<MultiPolygon<f64>>) -> Result<()>,
) -> Result<()> {
    let file = File::open(path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
    let reader = FgbReader::open(BufReader::new(file)).map_err(|e| fgb_err(path, e))?;
    if reader.header().features_count() == 0 {
        return Ok(());
    }
    let mut iter = match bbox {
        Some(b) => reader
            .select_bbox(b.minx, b.miny, b.maxx, b.maxy)
            .map_err(|e| fgb_err(path, e))?,
        None => reader.select_all().map_err(|e| fgb_err(path, e))?,
    };
    while let Some(feature) = iter.next().map_err(|e| fgb_err(path, e))? {
        let mut props = Props::default();
        geozero::FeatureProperties::process_properties(feature, &mut props)
            .map_err(|e| fgb_err(path, e))?;
        let geom = if with_geometry {
            Some(to_multipolygon(
                path,
                feature.to_geo().map_err(|e| fgb_err(path, e))?,
            )?)
        } else {
            None
        };
        f(props, geom)?;
    }
    Ok(())
}

fn admin_attributes(p: &Props) -> AdminAttributes {
    AdminAttributes {
        rowid: p.int("rowid").unwrap_or(0),
        admin_level: p.int("admin_level").unwrap_or(0),
        iso_code: p.text("iso_code"),
        parent_admin: p.int("parent_admin"),
        name: p.text("name"),
        name_en: p.text("name_en"),
        drive_on_right: p.int("drive_on_right"),
        allow_intersection_names: p.int("allow_intersection_names"),
        default_language: p.text("default_language"),
        supported_languages: p.text("supported_languages"),
    }
}

/// An admin or timezone FlatGeobuf file. Attributes are loaded at open; geometries are read per
/// query through the file's R-tree.
#[derive(Debug)]
pub struct FgbAdminDb {
    path: PathBuf,
    layer: String,
    admins: Vec<AdminAttributes>,
    admin_by_rowid: HashMap<i64, usize>,
    access: Vec<CountryAccessRecord>,
}

impl FgbAdminDb {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file =
            File::open(&path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
        let reader = FgbReader::open(BufReader::new(file)).map_err(|e| fgb_err(&path, e))?;
        let header = reader.header();
        let layer = header.name().unwrap_or("").to_string();
        let access = match (layer.as_str(), header.metadata()) {
            (ADMINS_LAYER, Some(m)) if !m.is_empty() => {
                serde_json::from_str(m).map_err(|e| fgb_err(&path, e))?
            }
            _ => Vec::new(),
        };
        if layer != ADMINS_LAYER && layer != TIMEZONES_LAYER {
            return Err(fgb_err(
                &path,
                format!("unknown layer {layer:?} (expected {ADMINS_LAYER} or {TIMEZONES_LAYER})"),
            ));
        }
        let mut admins = Vec::new();
        if layer == ADMINS_LAYER {
            scan(&path, None, false, |p, _| {
                admins.push(admin_attributes(&p));
                Ok(())
            })?;
            admins.sort_by_key(|a| a.rowid);
        }
        let admin_by_rowid = admins
            .iter()
            .enumerate()
            .map(|(i, a)| (a.rowid, i))
            .collect();
        Ok(FgbAdminDb {
            path,
            layer,
            admins,
            admin_by_rowid,
            access,
        })
    }

    /// The layer name (`admins` or `tz_world`).
    pub fn layer(&self) -> &str {
        &self.layer
    }
}

impl AdminSource for FgbAdminDb {
    fn admins_in_bbox(&self, bbox: &Aabb) -> Result<Vec<AdminFeature>> {
        if self.layer != ADMINS_LAYER {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        scan(&self.path, Some(bbox), true, |p, g| {
            out.push(AdminFeature {
                attributes: admin_attributes(&p),
                geometry: Arc::new(g.unwrap_or(MultiPolygon(vec![]))),
            });
            Ok(())
        })?;
        out.sort_by_key(|f| f.attributes.rowid);
        Ok(out)
    }

    fn admin_attributes(&self, rowid: i64) -> Option<&AdminAttributes> {
        self.admin_by_rowid.get(&rowid).map(|&i| &self.admins[i])
    }

    fn timezones_in_bbox(&self, bbox: &Aabb) -> Result<Vec<TimezoneFeature>> {
        if self.layer != TIMEZONES_LAYER {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        scan(&self.path, Some(bbox), true, |p, g| {
            out.push(TimezoneFeature {
                rowid: p.int("rowid").unwrap_or(0),
                tzid: p.text("TZID"),
                geometry: Arc::new(g.unwrap_or(MultiPolygon(vec![]))),
            });
            Ok(())
        })?;
        out.sort_by_key(|f| f.rowid);
        Ok(out)
    }

    fn country_access_records(&self) -> Result<Vec<CountryAccessRecord>> {
        Ok(self.access.clone())
    }
}

fn writer_options(metadata: Option<&str>) -> FgbWriterOptions<'_> {
    FgbWriterOptions {
        write_index: true,
        detect_type: false,
        promote_to_multi: true,
        crs: FgbCrs {
            code: 4326,
            ..Default::default()
        },
        metadata,
        ..Default::default()
    }
}

fn finish(path: &Path, fgb: FgbWriter<'_>) -> Result<()> {
    let file = File::create(path).map_err(|e| MjolnirError::io(path.display().to_string(), e))?;
    let mut out = BufWriter::new(file);
    fgb.write(&mut out).map_err(|e| fgb_err(path, e))?;
    std::io::Write::flush(&mut out).map_err(|e| MjolnirError::io(path.display().to_string(), e))
}

/// Write an admins layer (features with an empty geometry are skipped, since they can never be
/// matched and the R-tree cannot index them).
pub fn write_admins(
    path: impl AsRef<Path>,
    admins: &[AdminFeature],
    access: &[CountryAccessRecord],
) -> Result<()> {
    let path = path.as_ref();
    let meta = serde_json::to_string(access).map_err(|e| fgb_err(path, e))?;
    let mut fgb = FgbWriter::create_with_options(
        ADMINS_LAYER,
        GeometryType::MultiPolygon,
        writer_options(Some(&meta)),
    )
    .map_err(|e| fgb_err(path, e))?;
    let cols: [(&str, ColumnType); 10] = [
        ("rowid", ColumnType::Long),
        ("admin_level", ColumnType::Long),
        ("iso_code", ColumnType::String),
        ("parent_admin", ColumnType::Long),
        ("name", ColumnType::String),
        ("name_en", ColumnType::String),
        ("drive_on_right", ColumnType::Long),
        ("allow_intersection_names", ColumnType::Long),
        ("default_language", ColumnType::String),
        ("supported_languages", ColumnType::String),
    ];
    for (name, ty) in cols {
        fgb.add_column(name, ty, |_, c| c.nullable = name != "rowid");
    }
    for f in admins {
        if multipolygon_bbox(&f.geometry).is_none() {
            continue;
        }
        let a = &f.attributes;
        let mut err = None;
        fgb.add_feature_geom(Geometry::MultiPolygon((*f.geometry).clone()), |w| {
            let mut put = |i: usize, n: &str, v: ColumnValue| {
                if let Err(e) = w.property(i, n, &v) {
                    err = Some(e);
                }
            };
            put(0, "rowid", ColumnValue::Long(a.rowid));
            put(1, "admin_level", ColumnValue::Long(a.admin_level));
            if let Some(v) = &a.iso_code {
                put(2, "iso_code", ColumnValue::String(v));
            }
            if let Some(v) = a.parent_admin {
                put(3, "parent_admin", ColumnValue::Long(v));
            }
            if let Some(v) = &a.name {
                put(4, "name", ColumnValue::String(v));
            }
            if let Some(v) = &a.name_en {
                put(5, "name_en", ColumnValue::String(v));
            }
            if let Some(v) = a.drive_on_right {
                put(6, "drive_on_right", ColumnValue::Long(v));
            }
            if let Some(v) = a.allow_intersection_names {
                put(7, "allow_intersection_names", ColumnValue::Long(v));
            }
            if let Some(v) = &a.default_language {
                put(8, "default_language", ColumnValue::String(v));
            }
            if let Some(v) = &a.supported_languages {
                put(9, "supported_languages", ColumnValue::String(v));
            }
        })
        .map_err(|e| fgb_err(path, e))?;
        if let Some(e) = err {
            return Err(fgb_err(path, e));
        }
    }
    finish(path, fgb)
}

/// Write a timezone layer.
pub fn write_timezones(path: impl AsRef<Path>, tzs: &[TimezoneFeature]) -> Result<()> {
    let path = path.as_ref();
    let mut fgb = FgbWriter::create_with_options(
        TIMEZONES_LAYER,
        GeometryType::MultiPolygon,
        writer_options(None),
    )
    .map_err(|e| fgb_err(path, e))?;
    fgb.add_column("rowid", ColumnType::Long, |_, _| {});
    fgb.add_column("TZID", ColumnType::String, |_, c| c.nullable = true);
    for tz in tzs {
        if multipolygon_bbox(&tz.geometry).is_none() {
            continue;
        }
        let mut err = None;
        fgb.add_feature_geom(Geometry::MultiPolygon((*tz.geometry).clone()), |w| {
            if let Err(e) = w.property(0, "rowid", &ColumnValue::Long(tz.rowid)) {
                err = Some(e);
            }
            if let Some(id) = &tz.tzid
                && let Err(e) = w.property(1, "TZID", &ColumnValue::String(id))
            {
                err = Some(e);
            }
        })
        .map_err(|e| fgb_err(path, e))?;
        if let Some(e) = err {
            return Err(fgb_err(path, e));
        }
    }
    finish(path, fgb)
}
