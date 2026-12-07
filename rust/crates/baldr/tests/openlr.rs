//! Port of `test/openlr.cc`. `road_class_to_fow`, `openlr_edges` and `openlr_edges_duplicate`
//! exercise `tyr::route_references` over a TripLeg and are ported with the tyr serializers.

// literals and conversions are transcribed from the C++ test
#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::doc_markdown,
    clippy::format_collect,
    clippy::if_not_else,
    clippy::map_unwrap_or,
    clippy::trivially_copy_pass_by_ref
)]

use baldr::wave1::openlr::{FormOfWay, LocationReferencePoint, OpenLr, Orientation, SideOfTheRoad};
use midgard::PointLL;

fn to_hex(value: &[u8]) -> String {
    value.iter().map(|c| format!(" {c:02x}")).collect()
}

fn assert_near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b} (tolerance {tol})");
}

struct Fixture {
    descriptor: &'static str,
    first_lng: f64,
    first_lat: f64,
    first_bearing: f64,
    last_lng: f64,
    last_lat: f64,
    last_bearing: f64,
    distance: f64,
    poff: f64,
    noff: f64,
    orientation: Orientation,
    side: SideOfTheRoad,
}

#[allow(clippy::too_many_arguments)]
const fn fx(
    descriptor: &'static str,
    first_lng: f64,
    first_lat: f64,
    first_bearing: f64,
    last_lng: f64,
    last_lat: f64,
    last_bearing: f64,
    distance: f64,
    poff: f64,
    noff: f64,
    orientation: Orientation,
    side: SideOfTheRoad,
) -> Fixture {
    Fixture {
        descriptor,
        first_lng,
        first_lat,
        first_bearing,
        last_lng,
        last_lat,
        last_bearing,
        distance,
        poff,
        noff,
        orientation,
        side,
    }
}

use Orientation::{BothDirections, NoOrientation};
use SideOfTheRoad::{BothSidesOfRoad, DirectlyOnRoadOrNotApplicable as OnRoad};

const TESTFIXTURES: [Fixture; 13] = [
    fx(
        "CwOa9yUQACODBQEqAL4jEw==",
        5.069987,
        52.119130,
        39.375,
        5.072967,
        52.121030,
        219.375,
        293.0,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwOa9yUQACODqgEqAL4jEw==",
        5.069987,
        52.119130,
        39.375,
        5.072967,
        52.121030,
        219.375,
        9962.0,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwOiYCUMoBNWAv9P/+MSBg==",
        5.110692,
        52.100590,
        253.125,
        5.108922,
        52.100300,
        73.125,
        117.2,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CxWj2OogyxJBDhDSAvwSUL4=",
        30.431259,
        -30.757352,
        16.875,
        30.474319,
        -30.749712,
        185.625,
        820.4,
        190.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CxWj2OogyxJBDhDSAvwSMA0=",
        30.431259,
        -30.757352,
        16.875,
        30.474319,
        -30.749712,
        185.625,
        820.4,
        0.0,
        13.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CxWj2OogyxJBDhDSAvwScL4N",
        30.431259,
        -30.757352,
        16.875,
        30.474319,
        -30.749712,
        185.625,
        820.4,
        190.0,
        13.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "C6i8rRtM3BjgAAAAAAUYAA==",
        -122.713562,
        38.390942,
        5.625,
        -122.713562,
        38.390991,
        5.625,
        0.0,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwRbWyNG9RpsCQCb/jsbtAT/6/+jK1lE",
        6.1268198,
        49.6085178,
        140.625,
        6.1281598,
        49.6030578,
        286.875,
        527.4,
        68.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwB67CGukRxiCACyAbwaMXU=",
        0.6752192,
        47.3651611,
        28.125,
        0.6769992,
        47.3696011,
        196.875,
        468.8,
        0.0,
        117.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwcX6CItqAs6AQAAAAALGg==",
        9.9750602,
        48.0632865,
        298.125,
        9.9750602,
        48.0632865,
        298.125,
        58.6,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "CwRbWyNG9BpgAACa/jsboAD/6/+kKwA=",
        6.1268198,
        49.6084964,
        5.625,
        6.1281498,
        49.6030464,
        5.625,
        0.0,
        0.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    // PointAlongLine
    fx(
        "K6m3URtxwCOLAwDF/5MjW+g=",
        -121.33676,
        38.59359,
        129.375,
        -121.33478546,
        38.592496,
        309.375,
        175.8,
        232.0,
        0.0,
        NoOrientation,
        OnRoad,
    ),
    fx(
        "KwRbWyNG9dpsCQCb/jvbVEQ=",
        6.1268198,
        49.6085178,
        140.625,
        6.1283698,
        49.6039878,
        230.625,
        527.4,
        68.0,
        0.0,
        BothDirections,
        BothSidesOfRoad,
    ),
];

#[test]
fn open_lr_decode() {
    for fixture in &TESTFIXTURES {
        assert!(OpenLr::decode(fixture.descriptor, true).is_ok());
        let mut loc_ref = OpenLr::decode(fixture.descriptor, true).unwrap();
        assert_near(
            loc_ref.get_first_coordinate().lng(),
            fixture.first_lng,
            1e-5,
        );
        assert_near(
            loc_ref.get_first_coordinate().lat(),
            fixture.first_lat,
            1e-5,
        );
        assert_near(loc_ref.lrps[0].bearing, fixture.first_bearing, 1e-5);
        assert_near(loc_ref.get_last_coordinate().lng(), fixture.last_lng, 1e-5);
        assert_near(loc_ref.get_last_coordinate().lat(), fixture.last_lat, 1e-5);
        assert_near(
            loc_ref.lrps.last().unwrap().bearing,
            fixture.last_bearing,
            1e-5,
        );
        assert_near(loc_ref.lrps[0].distance, fixture.distance, 1e-3);
        assert_near(f64::from(loc_ref.poff), fixture.poff, 1e-3);
        assert_near(f64::from(loc_ref.noff), fixture.noff, 1e-3);
        assert_eq!(loc_ref.orientation, fixture.orientation);
        assert_eq!(loc_ref.side_of_the_road, fixture.side);

        // upstream runs this part only on 64 bit x86; Rust's f64 math is the same everywhere
        if loc_ref.to_base64() != fixture.descriptor {
            loc_ref.lrps[0].latitude = fixture.first_lat;
            loc_ref.lrps[0].longitude = fixture.first_lng;
            loc_ref.lrps[0].bearing = fixture.first_bearing;
            let last = loc_ref.lrps.last_mut().unwrap();
            last.latitude = fixture.last_lat;
            last.longitude = fixture.last_lng;
            last.bearing = fixture.last_bearing;
            loc_ref.lrps[0].distance = fixture.distance;
            loc_ref.poff = fixture.poff as u8;
            loc_ref.noff = fixture.noff as u8;
            loc_ref.orientation = fixture.orientation;
            loc_ref.side_of_the_road = fixture.side;
            assert_eq!(loc_ref.to_base64(), fixture.descriptor);
        }
    }
}

#[test]
fn open_lr_internal_reference_points() {
    let location = "CwG1ASK3PhD82sz0CIAQ89r83hRxEAM=";
    let mut loc_ref = OpenLr::decode(location, true).unwrap();
    assert_eq!(loc_ref.to_base64(), location);
    assert_eq!(
        loc_ref.lrps.len(),
        3,
        "Incorrectly number of intermediate LRP"
    );
    assert_near(loc_ref.get_first_coordinate().lng(), 2.400523, 1e-5);
    assert_near(loc_ref.get_first_coordinate().lat(), 48.819069, 1e-5);
    assert_near(loc_ref.lrps[0].bearing, 320.625, 1e-5);
    assert_near(loc_ref.lrps[0].distance, 12774.8, 1e-3);
    assert_near(loc_ref.lrps[1].longitude, 2.269843, 1e-5);
    assert_near(loc_ref.lrps[1].latitude, 48.840829, 1e-5);
    assert_near(loc_ref.lrps[1].bearing, 219.375, 1e-5);
    assert_near(loc_ref.lrps[1].distance, 12774.8, 1e-3);
    assert_near(loc_ref.get_last_coordinate().lng(), 2.261823, 1e-5);
    assert_near(loc_ref.get_last_coordinate().lat(), 48.893158, 1e-5);
    assert_near(loc_ref.lrps.last().unwrap().bearing, 39.375, 1e-5);
    assert_near(loc_ref.get_length(), 2.0 * 12774.8, 1e-3);
    assert_near(f64::from(loc_ref.poff), 0.0, 1e-3);
    assert_near(f64::from(loc_ref.noff), 0.0, 1e-3);

    let mut poff = 0.0;
    while poff < loc_ref.lrps[0].distance {
        let mut noff = 0.0;
        while noff < loc_ref.lrps[1].distance {
            loc_ref.poff = (256.0 * poff / loc_ref.lrps[0].distance) as u8;
            loc_ref.noff = (256.0 * noff / loc_ref.lrps[1].distance) as u8;
            let try_ref = OpenLr::from_binary(&loc_ref.to_binary()).unwrap();
            assert_near(try_ref.get_length(), 2.0 * 12774.8, 1e-3);
            assert_eq!(try_ref.poff, loc_ref.poff, "Positive offset incorrect.");
            assert_eq!(try_ref.noff, loc_ref.noff, "Negative offset incorrect.");
            noff += loc_ref.lrps[1].distance / 3.0;
        }
        poff += loc_ref.lrps[0].distance / 3.0;
    }

    for _ in 0..3 {
        let at = loc_ref.lrps.len() - 2;
        let copy = loc_ref.lrps[1];
        loc_ref.lrps.insert(at, copy);
    }
    assert_near(loc_ref.get_length(), 5.0 * 12774.8, 1e-3);
    let hex = " 0b 01 b5 01 22 b7 3e 10 fc da cc f4 08 80 10 f3 da 00 00 00 00 10 f3 da 00 00 00 00 10 f3 da 00 00 00 00 10 f3 da fc de 14 71 10 63 aa aa";
    assert_eq!(
        to_hex(&loc_ref.to_binary()),
        hex,
        "Incorrectly encoded reference"
    );
}

#[test]
fn open_lr_offsets_overrun() {
    let location = "CwG1ASK3PhD82sz0CIAQ89oAAAAAEPPa/N4UcRBj";
    let loc_ref = OpenLr::decode(location, true).unwrap();
    assert_eq!(loc_ref.poff, 0);
    assert_eq!(loc_ref.noff, 0);
}

#[test]
fn open_lr_too_small_reference() {
    // a substring of the OpenLR segment in InternalReferencePoints above
    let location = "83hRxEAM=";
    assert!(OpenLr::decode(location, true).is_err());
}

#[test]
fn open_lr_create_linear_reference() {
    let points = [
        PointLL::new(-76.550157, 40.482238),
        PointLL::new(-76.550602, 40.482758),
        PointLL::new(-76.551088, 40.489983),
        PointLL::new(-76.545762, 40.491959),
    ];
    let mut lrps: Vec<LocationReferencePoint> = Vec::new();
    let mut frc: u8 = 0;
    let mut fow = FormOfWay::Motorway;
    let mut lowest_frc_next_point: u8 = 7;
    let mut bearing: u16 = 0;
    for (i, p) in points.iter().enumerate() {
        if i + 1 != points.len() {
            let next = &points[i + 1];
            bearing = p.heading_to(next) as u16;
            let distance = p.distance_to(next);
            let lrp = LocationReferencePoint::new(
                p.lng(),
                p.lat(),
                f64::from(bearing),
                frc,
                fow,
                lrps.last(),
                distance,
                lowest_frc_next_point,
            );
            lrps.push(lrp);
        } else {
            bearing += 180;
            bearing %= 360;
            let lrp = LocationReferencePoint::new(
                p.lng(),
                p.lat(),
                f64::from(bearing),
                frc,
                fow,
                lrps.last(),
                0.0,
                0,
            );
            lrps.push(lrp);
        }
        assert_near(lrps.last().unwrap().longitude, p.lng(), 0.00002);
        assert_near(lrps.last().unwrap().latitude, p.lat(), 0.00002);
        // try different frcs and fows for kicks
        frc += 1;
        fow = FormOfWay::from_bits(fow as u8 + 1);
        lowest_frc_next_point -= 1;
    }

    let line_location = OpenLr::line(lrps.clone(), 12, 234).unwrap();
    // round trip
    let converted = OpenLr::from_binary(&line_location.to_binary()).unwrap();
    assert_eq!(line_location, converted);

    // If only one LRP, should error
    assert!(OpenLr::line(vec![lrps[0]], 0, 0).is_err());
    // only 2 LRPs whose pos/neg offsets would overlap
    let overlap = (0.6 * 255.0) as u8;
    assert!(OpenLr::line(vec![lrps[0], *lrps.last().unwrap()], overlap, overlap).is_err());

    // a short line location so that poff and noff must be 0
    lrps.clear();
    let first =
        LocationReferencePoint::new(0.0, 0.0, 90.0, frc, fow, None, 5.0, lowest_frc_next_point);
    let second = LocationReferencePoint::new(0.000005, 0.0, 270.0, frc, fow, Some(&first), 0.0, 0);
    lrps.push(first);
    lrps.push(second);
    let short_location = OpenLr::line(lrps, 0, 0).unwrap();
    assert_eq!(short_location.poff, 0);
    assert_eq!(short_location.noff, 0);
}

#[test]
fn open_lr_encode_decode_distance_precision() {
    let mut dist = 0.0;
    while dist < 15000.0 {
        let first = LocationReferencePoint::new(
            -76.550157,
            40.482238,
            0.0,
            0,
            FormOfWay::Motorway,
            None,
            dist,
            0,
        );
        let last = LocationReferencePoint::new(
            -76.550602,
            40.482758,
            0.0,
            0,
            FormOfWay::Motorway,
            None,
            0.0,
            0,
        );
        let record = OpenLr::line(vec![first, last], 0, 0).unwrap();
        let decoded = OpenLr::from_binary(&record.to_binary()).unwrap();
        assert_near(decoded.lrps[0].distance, first.distance, 1e-3);
        dist += 58.6;
    }
}

#[test]
fn open_lr_encode_decode_bearing_precision() {
    let mut bearing = 0.0;
    while bearing < 360.0 {
        let first = LocationReferencePoint::new(
            -76.550157,
            40.482238,
            bearing,
            0,
            FormOfWay::Motorway,
            None,
            0.0,
            0,
        );
        let last_bearing = if bearing < 180.0 {
            bearing + 180.0
        } else {
            bearing - 180.0
        };
        let last = LocationReferencePoint::new(
            -76.550602,
            40.482758,
            last_bearing,
            0,
            FormOfWay::Motorway,
            None,
            0.0,
            0,
        );
        let record = OpenLr::line(vec![first, last], 0, 0).unwrap();
        let decoded = OpenLr::from_binary(&record.to_binary()).unwrap();
        assert_near(decoded.lrps[0].bearing, first.bearing, 1e-3);
        assert_near(decoded.lrps.last().unwrap().bearing, last.bearing, 1e-3);
        bearing += 11.25;
    }
}
