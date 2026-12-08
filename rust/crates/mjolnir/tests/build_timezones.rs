//! The timezone database build (`scripts/valhalla_build_timezones`): a shapefile in a release-like
//! zip becomes a `tz_world` `FlatGeobuf` layer that the admin readers query.

use std::io::Write;

use mjolnir::admin::{Aabb, open_admin_source};
use mjolnir::timezonebuilder::{TIMEZONE_SHAPEFILE, build_timezones};
use shapefile::dbase::{FieldValue, Record, TableWriterBuilder};
use shapefile::{Point, Polygon, PolygonRing};

fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Polygon {
    Polygon::new(PolygonRing::Outer(vec![
        Point::new(x0, y0),
        Point::new(x0, y1),
        Point::new(x1, y1),
        Point::new(x1, y0),
        Point::new(x0, y0),
    ]))
}

#[test]
fn build_timezones_from_zip() {
    let dir = tempfile::tempdir().unwrap();
    let shp = dir.path().join(format!("{TIMEZONE_SHAPEFILE}.shp"));
    {
        let table = TableWriterBuilder::new().add_character_field("tzid".try_into().unwrap(), 50);
        let mut writer = shapefile::Writer::from_path(&shp, table).unwrap();
        for (tz, poly) in [
            ("Europe/Amsterdam", square(4.0, 51.0, 6.0, 53.0)),
            ("Europe/Berlin", square(6.0, 51.0, 8.0, 53.0)),
        ] {
            let mut record = Record::default();
            record.insert(
                "tzid".to_string(),
                FieldValue::Character(Some(tz.to_string())),
            );
            writer.write_shape_and_record(&poly, &record).unwrap();
        }
    }

    let zip_path = dir.path().join("tz.zip");
    {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for ext in ["shp", "shx", "dbf"] {
            zip.start_file(format!("{TIMEZONE_SHAPEFILE}.{ext}"), options)
                .unwrap();
            zip.write_all(&std::fs::read(shp.with_extension(ext)).unwrap())
                .unwrap();
        }
        zip.finish().unwrap();
    }

    let out = dir.path().join("tz.sqlite");
    assert_eq!(build_timezones(&zip_path, &out).unwrap(), 2);

    let db = open_admin_source(&out).expect("tz db opens");
    let tzs = db
        .timezones_in_bbox(&Aabb::new(5.0, 52.0, 5.1, 52.1))
        .unwrap();
    assert_eq!(tzs.len(), 1);
    assert_eq!(tzs[0].rowid, 1);
    assert_eq!(tzs[0].tzid.as_deref(), Some("Europe/Amsterdam"));
    let tzs = db
        .timezones_in_bbox(&Aabb::new(3.0, 50.0, 9.0, 54.0))
        .unwrap();
    let ids: Vec<_> = tzs
        .iter()
        .map(|t| (t.rowid, t.tzid.clone().unwrap()))
        .collect();
    assert_eq!(
        ids,
        vec![
            (1, "Europe/Amsterdam".to_string()),
            (2, "Europe/Berlin".to_string())
        ]
    );
}

/// Builds from the real release archive named by `VALHALLA_TZ_ZIP` (e.g. the download of
/// `valhalla_build_timezones`) and spot-checks a few lookups.
#[test]
#[ignore = "needs VALHALLA_TZ_ZIP pointing at timezones-with-oceans-1970.shapefile.zip"]
fn build_timezones_from_release_zip() {
    let zip = std::env::var("VALHALLA_TZ_ZIP").expect("VALHALLA_TZ_ZIP");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("tz.fgb");
    assert!(build_timezones(&zip, &out).unwrap() > 250);
    let db = open_admin_source(&out).expect("tz db opens");
    let at = |x: f64, y: f64| {
        let tzs = db.timezones_in_bbox(&Aabb::new(x, y, x, y)).unwrap();
        tzs.into_iter()
            .filter(|t| {
                mjolnir::admin::multipolygon_intersects_point(
                    &t.geometry,
                    geo_types::Coord { x, y },
                )
            })
            .filter_map(|t| t.tzid)
            .collect::<Vec<_>>()
    };
    let utrecht = at(5.1214, 52.0907);
    assert_eq!(utrecht.len(), 1, "{utrecht:?}");
    assert!(utrecht[0].starts_with("Europe/"), "{utrecht:?}");
    assert_eq!(at(-73.98, 40.75), vec!["America/New_York".to_string()]);
    assert_eq!(at(139.69, 35.68), vec!["Asia/Tokyo".to_string()]);
}
