#![allow(
    clippy::unreadable_literal,
    clippy::doc_markdown,
    clippy::cast_possible_wrap
)]
//! The database parts of `test/gurka/test_landmarks.cc` (TestBuildDatabase, the query half of
//! TestParseLandmarks) and the landmark tagged value round trip. The tile tests need the gurka
//! framework.

use baldr::landmark::{Landmark, LandmarkType};
use mjolnir::landmarks::{LandmarkDatabase, build_landmark_from_pbf};

#[test]
fn landmark_test_test_build_database() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("landmarks/landmarks.fgb");
    {
        let mut db = LandmarkDatabase::new(&db_path, false).unwrap();
        db.insert_landmark(
            "Statue of Liberty",
            LandmarkType::Theatre,
            -74.044548,
            40.689253,
        )
        .unwrap();
        db.insert_landmark("Eiffel Tower", LandmarkType::Cafe, 2.294481, 48.858370)
            .unwrap();
        db.insert_landmark("A", LandmarkType::Bank, 40., 40.)
            .unwrap();
        db.insert_landmark("B", LandmarkType::FireStation, 30., 30.)
            .unwrap();
    }
    let db = LandmarkDatabase::new(&db_path, true).unwrap();
    assert_eq!(db.get_landmarks_by_bbox(30., 30., 40., 40.).len(), 2);
    assert_eq!(db.get_landmarks_by_bbox(0., 0., 50., 50.).len(), 3);

    // ids are the insertion order, starting at 1
    let l = db.get_landmarks_by_ids(&[1, 2, 3, 4]);
    assert_eq!(l.len(), 4);
    assert_eq!(l[0].name, "Statue of Liberty");
    assert_eq!(l[3].type_, LandmarkType::FireStation);
    assert_eq!(
        db.get_landmarks_by_ids(&[0, 937, 45, 15, 200, 353, 2386])
            .len(),
        0
    );
    assert_eq!(db.get_landmarks_by_ids(&[2, 3, 5, 7, 11]).len(), 2);
    assert_eq!(db.get_landmarks_by_ids(&[3, 2, 1]).len(), 3);

    for mut expected in db.get_landmarks_by_ids(&[3, 2, 1]) {
        expected.id = 0;
        let actual = Landmark::from_bytes(&expected.to_bytes()).unwrap();
        assert_eq!(expected.name, actual.name);
        assert_eq!(expected.type_, actual.type_);
        assert!((expected.lng - actual.lng).abs() < 1e-7);
        assert!((expected.lat - actual.lat).abs() < 1e-7);
    }
}

#[test]
fn landmark_read_only_missing_db_errors() {
    let dir = tempfile::tempdir().unwrap();
    assert!(LandmarkDatabase::new(dir.path().join("nope.fgb"), true).is_err());
}

#[test]
fn landmark_test_parse_landmarks_from_pbf() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("landmarks.fgb");
    let pbf = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data/utrecht_netherlands.osm.pbf");
    let pt =
        config::Config::from_value(serde_json::json!({ "landmarks": db_path.to_str().unwrap() }))
            .unwrap();
    assert!(build_landmark_from_pbf(&pt, &[pbf.to_str().unwrap().to_string()]).unwrap());
    let db = LandmarkDatabase::new(&db_path, true).unwrap();
    let all = db.get_landmarks_by_bbox(-180., -90., 180., 90.);
    assert_ne!(all.len(), 0);
    for (i, l) in all.iter().enumerate() {
        assert_eq!(l.id, i as i64 + 1);
        assert!(l.lng > 4.0 && l.lng < 6.0 && l.lat > 51.5 && l.lat < 53.0);
    }
}
