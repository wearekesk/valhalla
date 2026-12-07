//! Port of `test/admin.cc` plus admin database reader tests (`SQLite`, `SpatiaLite`, `FlatGeobuf`).
#![allow(clippy::cast_precision_loss, clippy::similar_names)]

use std::path::PathBuf;
use std::sync::Arc;

use baldr::Admin;
use geo_types::{LineString, MultiPolygon, Polygon};
use mjolnir::admin::{
    Aabb, AdminBuilder, AdminList, AdminSource, SqliteAdminDb, TimezoneFeature, get_admin_info,
    get_country_access, get_multi_poly_id, get_multi_poly_id_with_admins, get_multi_poly_indexes,
    get_time_zones, open_admin_source,
};
use mjolnir::fgb::{self, FgbAdminDb};
use mjolnir::sqlite::{Database, Value};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data")
        .join(name)
}

// ---- test/admin.cc ----

const K_ADMIN_EXPECTED_SIZE: usize = 16;

#[test]
fn admin_size() {
    assert_eq!(std::mem::size_of::<Admin>(), K_ADMIN_EXPECTED_SIZE);
}

#[test]
fn admin_create() {
    let ai = Admin::new(5, 6, "US", "PA");
    assert_eq!(ai.country_offset(), 5);
    assert_eq!(ai.state_offset(), 6);
    assert_eq!(ai.country_iso(), "US");
    assert_eq!(ai.state_iso(), "PA");
}

#[test]
fn admin_create_3_char_state_iso() {
    let ai = Admin::new(5, 6, "GB", "WLS");
    assert_eq!(ai.state_iso(), "WLS");
}

#[test]
fn admin_empty_strings() {
    let ai = Admin::new(5, 6, "", "");
    assert_eq!(ai.country_iso(), "");
    assert_eq!(ai.state_iso(), "");
}

// ---- SQLite reader ----

#[test]
fn sqlite_reads_netherlands_admins() {
    let db = Database::open(data("netherlands_admin.sqlite")).unwrap();
    let schema = db.schema().unwrap();
    assert!(
        schema
            .iter()
            .any(|e| e.kind == "table" && e.name == "admins" && e.rootpage == 36)
    );
    let t = db.table("admins").unwrap();
    assert_eq!(
        t.columns,
        vec![
            "admin_level",
            "iso_code",
            "parent_admin",
            "name",
            "name_en",
            "drive_on_right",
            "allow_intersection_names",
            "default_language",
            "supported_languages",
            "geom"
        ]
    );
    let rows = db.rows(&t).unwrap();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.rowid, 1913);
    assert_eq!(r.values[0], Value::Integer(2));
    assert_eq!(r.values[1].as_text(), Some("NL"));
    assert!(r.values[2].is_null());
    assert_eq!(r.values[3].as_text(), Some("Nederland"));
    assert_eq!(r.values[4].as_text(), Some("Netherlands"));
    assert_eq!(r.values[5], Value::Integer(1));
    assert_eq!(r.values[6], Value::Integer(1));
    assert_eq!(r.values[7].as_text(), Some("nl"));
    assert!(r.values[8].is_null());
    // the geometry spans many overflow pages
    assert_eq!(r.values[9].as_blob().unwrap().len(), 606_017);
    assert_eq!(db.get_row(&t, 1913).unwrap().unwrap(), *r);
    assert!(db.get_row(&t, 1914).unwrap().is_none());
}

#[test]
fn sqlite_reads_language_admins() {
    let db = Database::open(data("language_admin.sqlite")).unwrap();
    let t = db.table("ADMINS").unwrap();
    let rows = db.rows(&t).unwrap();
    assert_eq!(rows.len(), 40);
    let ids: Vec<i64> = rows.iter().map(|r| r.rowid).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    let bru = rows.iter().find(|r| r.rowid == 91).unwrap();
    assert_eq!(
        bru.values[3].as_text(),
        Some("Région de Bruxelles-Capitale - Brussels Hoofdstedelijk Gewest")
    );
    assert_eq!(bru.values[7].as_text(), Some("fr - nl"));
    for r in &rows {
        let row = db.get_row(&t, r.rowid).unwrap().unwrap();
        assert_eq!(&row, r);
        let g = mjolnir::spatialite::parse(r.values[9].as_blob().unwrap()).unwrap();
        assert_eq!(g.srid, 4326);
        mjolnir::spatialite::to_multipolygon(g.geometry).unwrap();
    }
    // every table in the schema is readable
    for e in db.schema().unwrap() {
        if e.kind == "table" && e.rootpage != 0 {
            let t = db.table(&e.name).unwrap();
            db.rows(&t).unwrap();
        }
    }
}

#[test]
fn sqlite_rejects_non_databases() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("x.sqlite");
    std::fs::write(&p, vec![0u8; 4096]).unwrap();
    assert!(Database::open(&p).is_err());
    assert!(Database::open(dir.path().join("missing.sqlite")).is_err());
    assert!(open_admin_source(&dir.path().join("missing.sqlite")).is_none());
    let db = Database::open(data("netherlands_admin.sqlite")).unwrap();
    assert!(db.table("no_such_table").is_err());
}

#[test]
fn sqlite_rejects_uncheckpointed_wal() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("w.sqlite");
    let mut bytes = std::fs::read(data("netherlands_admin.sqlite")).unwrap();
    bytes[18] = 2;
    bytes[19] = 2;
    std::fs::write(&p, &bytes).unwrap();
    // no WAL file: the main file is complete
    Database::open(&p).unwrap();
    std::fs::write(dir.path().join("w.sqlite-wal"), b"pending").unwrap();
    let err = Database::open(&p).unwrap_err().to_string();
    assert!(err.contains("write-ahead log"), "{err}");
}

// ---- admin lookups ----

#[test]
fn country_access_netherlands() {
    let db = SqliteAdminDb::open(data("netherlands_admin.sqlite")).unwrap();
    let access = get_country_access(&db).unwrap();
    assert_eq!(access.len(), 1);
    assert_eq!(access["NL"], vec![1257, 1257, -1, -1, -1, -1, 262, 774, -1]);
}

#[test]
fn country_access_language_db() {
    let db = SqliteAdminDb::open(data("language_admin.sqlite")).unwrap();
    let access = get_country_access(&db).unwrap();
    assert_eq!(access.len(), 20);
    assert_eq!(access["US"], vec![-1, -1, -1, -1, 262, 262, 262, 774, -1]);
    assert_eq!(access["ES"], vec![-1, -1, -1, -1, -1, -1, -1, 774, 1261]);
    assert_eq!(
        access["BE"],
        vec![1257, 1257, -1, -1, 262, 258, 774, 774, -1]
    );
}

#[test]
fn admin_info_amsterdam() {
    let db = SqliteAdminDb::open(data("netherlands_admin.sqlite")).unwrap();
    let mut admins = AdminList::new();
    let info = get_admin_info(&db, &Aabb::new(4.75, 52.25, 5.0, 52.5), &mut admins).unwrap();
    assert_eq!(info.polys.len(), 1);
    assert_eq!(admins.admins.len(), 1);
    let a = admins.admins[0];
    assert_eq!(a.country_iso(), "NL");
    assert_eq!(a.state_iso(), "");
    assert_eq!(admins.name_at(a.country_offset()), Some("Nederland"));
    assert_eq!(a.state_offset(), 0);
    assert!(info.drive_on_right[&0]);
    assert!(info.allow_intersection_names[&0]);
    assert_eq!(info.language_polys.len(), 1);
    assert_eq!(info.language_polys[0].1, vec!["nl"]);
    assert!(info.language_polys[0].2);

    // Dam square, Amsterdam
    let (lng, lat) = (4.8936, 52.3731);
    assert_eq!(get_multi_poly_id(&info.polys, lng, lat), 0);
    assert_eq!(
        get_multi_poly_id_with_admins(&info.polys, lng, lat, &admins),
        0
    );
    assert!(info.polys.iter().next().unwrap().1.intersects(lng, lat));
    assert_eq!(
        get_multi_poly_indexes(&info.language_polys, lng, lat),
        vec![(String::new(), false), ("nl".to_string(), true)]
    );
    // outside the clipped tile box
    assert!(!info.polys.iter().next().unwrap().1.intersects(4.0, 52.0));
    // a tile in the North Sea far from the coast has no admins
    let mut none = AdminList::new();
    let sea = get_admin_info(&db, &Aabb::new(2.0, 53.5, 2.25, 53.75), &mut none).unwrap();
    assert!(sea.polys.is_empty());
    assert!(none.admins.is_empty(), "no admins expected");
}

fn brussels_info(db: &dyn AdminSource) -> (mjolnir::admin::AdminInfo, AdminList) {
    let mut admins = AdminList::new();
    let info = get_admin_info(db, &Aabb::new(4.25, 50.75, 4.5, 51.0), &mut admins).unwrap();
    (info, admins)
}

#[test]
fn admin_info_brussels_languages() {
    let db = SqliteAdminDb::open(data("language_admin.sqlite")).unwrap();
    let (info, admins) = brussels_info(&db);

    // states come first (ordered by state name), then the country
    let states: Vec<String> = admins.admins.iter().map(Admin::state_iso).collect();
    assert_eq!(states.first().map(String::as_str), Some("BRU"));
    assert!(states.contains(&"VLG".to_string()));
    let last = admins.admins.last().unwrap();
    assert_eq!(last.country_iso(), "BE");
    assert_eq!(last.state_iso(), "");
    assert_eq!(
        admins.name_at(last.country_offset()),
        Some("België / Belgique / Belgien")
    );
    // language polygons: communities first (admin_level 15, by name), then states
    assert_eq!(info.language_polys[0].1, vec!["fr"]);
    assert!(info.language_polys[0].2);
    assert_eq!(info.language_polys[1].1, vec!["nl"]);
    assert!(info.language_polys[1].2);
    assert_eq!(info.language_polys[2].1, vec!["fr", "nl"]);

    // Grand-Place, Brussels
    let (lng, lat) = (4.3522, 50.8467);
    let idx = get_multi_poly_id_with_admins(&info.polys, lng, lat, &admins);
    assert_eq!(admins.admins[idx as usize].state_iso(), "BRU");
    assert!(admins.admin_has_state(idx));
    assert!(!info.drive_on_right[&idx]);
    assert_eq!(
        get_multi_poly_indexes(&info.language_polys, lng, lat),
        vec![
            (String::new(), false),
            ("fr".to_string(), false),
            ("nl".to_string(), false)
        ]
    );
    // Zaventem, Flanders: "nl" is a default language of both the Flemish Community and the
    // Flanders region, and a repeated default clears the flag
    let (lng, lat) = (4.4700, 50.8833);
    let idx = get_multi_poly_id_with_admins(&info.polys, lng, lat, &admins);
    assert_eq!(admins.admins[idx as usize].state_iso(), "VLG");
    assert_eq!(
        get_multi_poly_indexes(&info.language_polys, lng, lat),
        vec![(String::new(), false), ("nl".to_string(), false)]
    );
}

fn grid(b: &Aabb, n: usize) -> Vec<(f64, f64)> {
    let mut v = Vec::new();
    for i in 0..=n {
        for j in 0..=n {
            v.push((
                b.minx + (b.maxx - b.minx) * i as f64 / n as f64,
                b.miny + (b.maxy - b.miny) * j as f64 / n as f64,
            ));
        }
    }
    v
}

fn assert_same_lookups(a: &dyn AdminSource, b: &dyn AdminSource, tile: &Aabb) {
    let mut la = AdminList::new();
    let mut lb = AdminList::new();
    let ia = get_admin_info(a, tile, &mut la).unwrap();
    let ib = get_admin_info(b, tile, &mut lb).unwrap();
    assert_eq!(la.admins, lb.admins);
    assert_eq!(la.names, lb.names);
    assert_eq!(ia.drive_on_right, ib.drive_on_right);
    assert_eq!(ia.allow_intersection_names, ib.allow_intersection_names);
    let keys = |m: &mjolnir::admin::PolyMap| m.iter().map(|(k, _)| *k).collect::<Vec<_>>();
    assert_eq!(keys(&ia.polys), keys(&ib.polys));
    let langs = |l: &mjolnir::admin::LanguagePolyIndex| {
        l.iter()
            .map(|(_, t, d)| (t.clone(), *d))
            .collect::<Vec<_>>()
    };
    assert_eq!(langs(&ia.language_polys), langs(&ib.language_polys));
    for (lng, lat) in grid(tile, 20) {
        assert_eq!(
            get_multi_poly_id_with_admins(&ia.polys, lng, lat, &la),
            get_multi_poly_id_with_admins(&ib.polys, lng, lat, &lb)
        );
        assert_eq!(
            get_multi_poly_indexes(&ia.language_polys, lng, lat),
            get_multi_poly_indexes(&ib.language_polys, lng, lat)
        );
    }
    assert_eq!(
        get_country_access(a).unwrap(),
        get_country_access(b).unwrap()
    );
}

#[test]
fn fgb_round_trip_matches_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    for (db_name, tiles) in [
        (
            "netherlands_admin.sqlite",
            vec![
                Aabb::new(4.75, 52.25, 5.0, 52.5),
                Aabb::new(3.25, 51.25, 3.5, 51.5),
            ],
        ),
        (
            "language_admin.sqlite",
            vec![
                Aabb::new(4.25, 50.75, 4.5, 51.0),
                Aabb::new(6.0, 50.5, 6.25, 50.75),
                Aabb::new(9.5, 46.25, 9.75, 46.5),
                Aabb::new(139.5, 35.5, 139.75, 35.75),
            ],
        ),
    ] {
        let sqlite = SqliteAdminDb::open(data(db_name)).unwrap();
        let out = dir.path().join(db_name.replace(".sqlite", ".fgb"));
        fgb::write_admins(
            &out,
            &sqlite.all_admins().unwrap(),
            &sqlite.country_access_records().unwrap(),
        )
        .unwrap();
        let f = FgbAdminDb::open(&out).unwrap();
        assert_eq!(f.layer(), "admins");
        let via_ext = open_admin_source(&out).unwrap();
        for tile in &tiles {
            assert_same_lookups(&sqlite, &f, tile);
            assert_same_lookups(&sqlite, via_ext.as_ref(), tile);
        }
    }
}

fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Arc<MultiPolygon<f64>> {
    Arc::new(MultiPolygon(vec![Polygon::new(
        LineString::from(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)]),
        vec![],
    )]))
}

#[test]
fn time_zones_from_fgb() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("tz.fgb");
    fgb::write_timezones(
        &p,
        &[
            TimezoneFeature {
                rowid: 1,
                tzid: Some("Europe/Amsterdam".into()),
                geometry: square(0.0, 50.0, 7.0, 54.0),
            },
            TimezoneFeature {
                rowid: 2,
                tzid: Some("Europe/Berlin".into()),
                geometry: square(7.0, 47.0, 15.0, 55.0),
            },
            TimezoneFeature {
                rowid: 3,
                tzid: Some("America/New_York".into()),
                geometry: square(-80.0, 35.0, -70.0, 45.0),
            },
        ],
    )
    .unwrap();
    let db = FgbAdminDb::open(&p).unwrap();
    assert_eq!(db.layer(), "tz_world");
    let index = |s: &str| match s {
        "Europe/Amsterdam" => 10,
        "Europe/Berlin" => 20,
        _ => 0,
    };
    let polys = get_time_zones(&db, &Aabb::new(6.75, 52.0, 7.0, 52.25), &index).unwrap();
    let keys: Vec<u32> = polys.iter().map(|(k, _)| *k).collect();
    assert_eq!(keys, vec![10, 20]);
    assert_eq!(get_multi_poly_id(&polys, 6.8, 52.1), 10);
    assert_eq!(get_multi_poly_id(&polys, 7.0, 52.1), 10);
    // the buffered tile box ends at 7.001
    assert_eq!(get_multi_poly_id(&polys, 7.0005, 52.1), 20);
    assert_eq!(get_multi_poly_id(&polys, 7.01, 52.1), 0);
    let err = get_time_zones(&db, &Aabb::new(-75.0, 40.0, -74.75, 40.25), &index)
        .unwrap_err()
        .to_string();
    assert_eq!(err, "Can't find timezone ID America/New_York");
    assert!(
        get_admin_info(
            &db,
            &Aabb::new(6.75, 52.0, 7.0, 52.25),
            &mut AdminList::new()
        )
        .unwrap()
        .polys
        .is_empty()
    );
}
