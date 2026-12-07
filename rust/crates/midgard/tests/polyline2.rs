//! Port of test/polyline2.cc
#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::needless_raw_string_hashes,
    clippy::manual_assert,
    clippy::manual_midpoint,
    clippy::doc_markdown,
    clippy::items_after_statements,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::explicit_counter_loop,
    clippy::uninlined_format_args,
    clippy::const_is_empty,
    clippy::bool_assert_comparison,
    clippy::assert_is_empty
)]
mod common;

use std::collections::HashSet;

use common::expect_near;
use midgard::{AABB2, Coord, GeoPoint, Point2, Point2d, PointLL, PointXY, Polyline2, Precision};

fn pts<C: Coord>(v: &[(f64, f64)]) -> Vec<C> {
    v.iter()
        .map(|&(x, y)| C::new(C::Value::from_f64(x), C::Value::from_f64(y)))
        .collect()
}

fn set(v: &[usize]) -> HashSet<usize> {
    v.iter().copied().collect()
}

fn try_generalize_and_length<T: Precision>(pl: &mut Polyline2<PointXY<T>>, gen_: T, res: T) {
    let p = |x: f64, y: f64| PointXY::new(T::from_f64(x), T::from_f64(y));
    pl.generalize(gen_, &HashSet::new(), false);
    let points = pl.pts().clone();
    assert_eq!(pl.pts().len(), 2);
    assert_eq!(points[0], p(25.0, 25.0));
    assert_eq!(points[1], p(50.0, 100.0));

    let pl2 = pl.generalized_polyline(gen_, &HashSet::new(), false);
    assert_eq!(pl2.pts().len(), 2);
    assert_eq!(pl2.pts()[0], p(25.0, 25.0));
    assert_eq!(pl2.pts()[1], p(50.0, 100.0));
    expect_near(pl2.length().to_f64(), res.to_f64(), 1e-4);
}

#[test]
fn polyline2_test_generalize_and_length() {
    let mut pl = Polyline2::new(pts::<Point2>(&[
        (25.0, 25.0),
        (50.0, 50.0),
        (25.0, 75.0),
        (50.0, 100.0),
    ]));
    try_generalize_and_length(&mut pl, 100.0f32, 79.0569f32);
}

#[test]
fn polyline2_test_generalize_and_length_with_doubles() {
    let mut pl = Polyline2::new(pts::<Point2d>(&[
        (25.0, 25.0),
        (50.0, 50.0),
        (25.0, 75.0),
        (50.0, 100.0),
    ]));
    // C++ passes these through `const float&`
    try_generalize_and_length(&mut pl, f64::from(100.0f32), f64::from(79.0569f32));
}

const ROUTE: &[(f64, f64)] = &[
    (-76.58489, 40.31402),
    (-76.58496, 40.31411),
    (-76.58506, 40.31416),
    (-76.58521, 40.31414),
    (-76.58586, 40.31383),
    (-76.58596, 40.31379),
    (-76.58658, 40.31349),
    (-76.58723, 40.31319),
    (-76.58787, 40.31286),
    (-76.58842, 40.31362),
    (-76.58865, 40.31427),
    (-76.58895, 40.31514),
    (-76.58921, 40.31579),
    (-76.58923, 40.31582),
    (-76.58924, 40.31586),
    (-76.58924, 40.31589),
    (-76.58994, 40.31779),
    (-76.59043, 40.31924),
    (-76.59077, 40.32019),
    (-76.5922, 40.32265),
    (-76.5927, 40.32239),
    (-76.59319, 40.32216),
    (-76.59346, 40.32202),
    (-76.59371, 40.32189),
    (-76.59594, 40.32079),
    (-76.59701, 40.32033),
    (-76.59809, 40.31994),
    (-76.59971, 40.31932),
    (-76.60005, 40.31922),
    (-76.60037, 40.31917),
    (-76.6011, 40.31905),
];

const ROUTE_REMAINING: &[(f64, f64)] = &[
    (-76.58489, 40.31402),
    (-76.58521, 40.31414),
    (-76.58723, 40.31319),
    (-76.58895, 40.31514),
    (-76.58924, 40.31589),
    (-76.5922, 40.32265),
    (-76.59371, 40.32189),
    (-76.59971, 40.31932),
    (-76.6011, 40.31905),
];

const TORONTO: &[(f64, f64)] = &[
    (-79.3837, 43.6481),
    (-79.3839, 43.6485),
    (-79.3839, 43.6485),
    (-79.3839, 43.6486),
    (-79.3842, 43.6491),
    (-79.3842, 43.6492),
    (-79.3842, 43.6492),
    (-79.3841, 43.6493),
    (-79.3841, 43.6493),
    (-79.384, 43.6493),
    (-79.3841, 43.6496),
    (-79.384, 43.6496),
    (-79.384, 43.6496),
    (-79.3839, 43.6496),
    (-79.3839, 43.6496),
    (-79.3838, 43.6496),
];

#[test]
fn polyline2_test_generalize_simplification() {
    let mut line = Polyline2::new(pts::<Point2>(&[
        (17.0, 0.0),
        (17.0, 1.0),
        (17.0, 2.0),
        (17.0, 3.0),
        (17.0, 4.0),
        (17.0, 5.0),
    ]));
    line.generalize(1.0, &set(&[2, 4]), false);
    assert_eq!(
        line,
        Polyline2::new(pts::<Point2>(&[
            (17.0, 0.0),
            (17.0, 2.0),
            (17.0, 4.0),
            (17.0, 5.0)
        ])),
        "Should have removed all but the first, last and marked points"
    );
    line.generalize(1.0, &set(&[2]), false);
    assert_eq!(
        line,
        Polyline2::new(pts::<Point2>(&[(17.0, 0.0), (17.0, 4.0), (17.0, 5.0)])),
        "Should have removed all but the first, last and marked points"
    );

    {
        let mut line = Polyline2::new(pts::<PointLL>(ROUTE));
        line.generalize(10.0, &set(&[3, 7, 11, 15, 19, 23, 27]), false);
        for p in pts::<PointLL>(ROUTE_REMAINING) {
            assert!(
                line.pts().contains(&p),
                "Should still have at least the first, last and marked points"
            );
        }
    }
    {
        let mut line = Polyline2::new(pts::<GeoPoint<f64>>(ROUTE));
        line.generalize(10.0, &set(&[3, 7, 11, 15, 19, 23, 27]), false);
        for p in pts::<GeoPoint<f64>>(ROUTE_REMAINING) {
            assert!(
                line.pts().contains(&p),
                "Should still have at least the first, last and marked points"
            );
        }
    }
    {
        let mut line = Polyline2::new(pts::<Point2>(TORONTO));
        line.generalize(2.6, &set(&[15, 14, 13, 0, 10, 6, 9]), false);
        assert_eq!(
            line,
            Polyline2::new(pts::<Point2>(&[
                (-79.3837, 43.6481),
                (-79.3842, 43.6492),
                (-79.384, 43.6493),
                (-79.3841, 43.6496),
                (-79.3839, 43.6496),
                (-79.3839, 43.6496),
                (-79.3838, 43.6496),
            ])),
            "Wrong points removed."
        );
    }
    {
        let mut line = Polyline2::new(pts::<Point2>(TORONTO));
        line.generalize(0.0, &HashSet::new(), false);
        assert_eq!(line.pts().len(), 16, "No points should be removed.");
    }
}

#[test]
fn polyline2_peucker_self_intersection_test1() {
    // real isochrone polygon coordinates where plain Douglas-Peucker self intersects
    let points = pts::<PointLL>(&[
        (-117.20467966, 33.77518033),
        (-117.20394301, 33.77518757),
        (-117.20303785, 33.77482215),
        (-117.20251280, 33.77391699),
        (-117.20232287, 33.77353715),
        (-117.20194304, 33.77334723),
        (-117.20100573, 33.77297971),
        (-117.20086145, 33.77299859),
        (-117.20082284, 33.77279683),
        (-117.20026941, 33.77191702),
        (-117.20016060, 33.77169937),
        (-117.19994294, 33.77159056),
        (-117.19962097, 33.77159503),
        (-117.19822555, 33.77163442),
        (-117.19794297, 33.77163847),
        (-117.19749885, 33.77147289),
        (-117.19604794, 33.77181206),
        (-117.19596388, 33.76993787),
        (-117.19595160, 33.76991698),
        (-117.19594873, 33.76991125),
        (-117.19594299, 33.76990838),
        (-117.19593012, 33.76990411),
        (-117.19587159, 33.76991698),
        (-117.19593906, 33.76992091),
        (-117.19592176, 33.77189578),
        (-117.19593198, 33.77191702),
        (-117.19592806, 33.77193195),
        (-117.19594299, 33.77196341),
        (-117.19599274, 33.77196676),
        (-117.19768004, 33.77217994),
        (-117.19794297, 33.77219556),
        (-117.19859647, 33.77257053),
        (-117.19924840, 33.77261156),
        (-117.19916533, 33.77313940),
        (-117.19948144, 33.77391699),
        (-117.19963527, 33.77422466),
        (-117.19994294, 33.77437851),
        (-117.20090806, 33.77495196),
        (-117.20132555, 33.77591702),
        (-117.20153140, 33.77632866),
        (-117.20194304, 33.77653447),
        (-117.20258894, 33.77656294),
    ]);
    let gen_factor = 5.0;
    {
        let mut polyline = Polyline2::new(points.clone());
        polyline.generalize(gen_factor, &HashSet::new(), false);
        assert_eq!(polyline.get_self_intersections().len(), 1);
    }
    {
        let mut polyline = Polyline2::new(points);
        polyline.generalize(gen_factor, &HashSet::new(), true);
        assert_eq!(polyline.get_self_intersections().len(), 0);
    }
}

#[test]
fn polyline2_peucker_self_intersection_test2() {
    let points = pts::<PointLL>(&[
        (-118.17329133, 33.78885961),
        (-118.17410177, 33.78965699),
        (-118.17407460, 33.79007635),
        (-118.17379829, 33.79096132),
        (-118.17377209, 33.79165699),
        (-118.17404231, 33.79210863),
        (-118.17449396, 33.79235270),
        (-118.17518239, 33.79234540),
        (-118.17601166, 33.79213932),
        (-118.17649399, 33.79213106),
        (-118.17725704, 33.79242005),
        (-118.17841540, 33.79173556),
        (-118.17774024, 33.79290326),
        (-118.17803809, 33.79365699),
        (-118.17807143, 33.79407953),
        (-118.17849397, 33.79548576),
        (-118.17936408, 33.79452708),
        (-118.18010898, 33.79365699),
        (-118.17945666, 33.79269433),
        (-118.17891198, 33.79207499),
        (-118.17855126, 33.79165699),
        (-118.17852006, 33.79163090),
        (-118.17849397, 33.79161013),
        (-118.17825732, 33.79142034),
        (-118.17741529, 33.79073567),
        (-118.17649399, 33.79007552),
        (-118.17627859, 33.78987239),
        (-118.17597193, 33.78965699),
        (-118.17626466, 33.78942765),
        (-118.17649399, 33.78910775),
        (-118.17736539, 33.78852840),
        (-118.17778081, 33.78837014),
        (-118.17849397, 33.78803414),
        (-118.17871682, 33.78787982),
        (-118.17900272, 33.78765698),
        (-118.17996996, 33.78713294),
        (-118.18049400, 33.78653054),
        (-118.18094331, 33.78720766),
        (-118.18082302, 33.78765698),
        (-118.18159441, 33.78855655),
        (-118.18249397, 33.78881215),
        (-118.18324743, 33.78841046),
    ]);
    let gen_factor = 50.0;
    {
        let mut polyline = Polyline2::new(points.clone());
        polyline.generalize(gen_factor, &HashSet::new(), false);
        assert_eq!(polyline.get_self_intersections().len(), 2);
    }
    {
        let mut polyline = Polyline2::new(points);
        polyline.generalize(gen_factor, &HashSet::new(), true);
        assert_eq!(polyline.get_self_intersections().len(), 0);
    }
}

#[test]
fn polyline2_test_closest_point() {
    let a = Point2::new(25.0, 25.0);
    let b = Point2::new(50.0, 50.0);
    let c = Point2::new(25.0, 75.0);
    let d = Point2::new(50.0, 100.0);

    let mut pl = Polyline2::default();
    pl.add(a);
    pl.add(b);
    pl.add(c);
    pl.add(d);

    assert_eq!(pl.closest_point(&Point2::new(0.0, 0.0)).0, a);
    assert_eq!(pl.closest_point(&Point2::new(60.0, 50.0)).0, b);
    assert_eq!(pl.closest_point(&Point2::new(50.0, 125.0)).0, d);
}

fn four() -> Vec<Point2> {
    pts::<Point2>(&[(25.0, 25.0), (50.0, 50.0), (25.0, 75.0), (50.0, 100.0)])
}

fn bbox(a: (f32, f32), b: (f32, f32)) -> AABB2<Point2> {
    AABB2::from_points(&Point2::new(a.0, a.1), &Point2::new(b.0, b.1))
}

#[track_caller]
fn try_clip(pl: &mut Polyline2<Point2>, a: &AABB2<Point2>, exp: u32) {
    let x = pl.clip(a);
    assert_eq!(x, exp, "Clip test failed: count not correct");
    assert_eq!(pl.pts()[0], Point2::new(25.0, 25.0));
    assert_eq!(pl.pts()[1], Point2::new(50.0, 50.0));
}

#[track_caller]
fn try_clip_outside(pl: &mut Polyline2<Point2>, a: &AABB2<Point2>) {
    assert_eq!(
        pl.clip(a),
        0,
        "Clip test failed: all vertices outside so count should be 0"
    );
}

#[test]
fn polyline2_test_clip() {
    try_clip(
        &mut Polyline2::new(four()),
        &bbox((0.0, 0.0), (75.0, 50.0)),
        2,
    );
    // vertices on edges
    try_clip(
        &mut Polyline2::new(four()),
        &bbox((25.0, 25.0), (50.0, 100.0)),
        4,
    );
    // all vertices above top of AABB
    try_clip_outside(&mut Polyline2::new(four()), &bbox((0.0, 0.0), (50.0, 20.0)));
    // all vertices left of AABB
    try_clip_outside(
        &mut Polyline2::new(four()),
        &bbox((50.0, 25.0), (100.0, 100.0)),
    );
    // all vertices right of AABB
    try_clip_outside(
        &mut Polyline2::new(four()),
        &bbox((0.0, 25.0), (10.0, 100.0)),
    );
    // all vertices below bottom of AABB
    try_clip_outside(
        &mut Polyline2::new(four()),
        &bbox((25.0, 100.0), (50.0, 200.0)),
    );
}

#[test]
fn polyline2_test_clipped_polyline() {
    let pl = Polyline2::new(four());
    let pl2 = pl.clipped_polyline(&bbox((0.0, 0.0), (75.0, 50.0)));
    assert_eq!(pl2.pts().len(), 2, "count not correct");
    assert_eq!(pl2.pts()[0], Point2::new(25.0, 25.0));
    assert_eq!(pl2.pts()[1], Point2::new(50.0, 50.0));
}
