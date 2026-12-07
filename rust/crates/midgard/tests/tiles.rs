//! Port of test/tiles.cc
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

use common::expect_double_eq;
use std::collections::{HashMap, HashSet};

use midgard::encoded::decode_default;
use midgard::random::{Mt19937, UniformRealDistributionF64};
use midgard::{AABB2, Coord, Point2, PointLL, Tiles};

fn ll(x: f64, y: f64) -> PointLL {
    PointLL::new(x, y)
}

fn p2(x: f64, y: f64) -> Point2 {
    Point2::new(x as f32, y as f32)
}

fn world() -> AABB2<PointLL> {
    AABB2::new(-180.0, -90.0, 180.0, 90.0)
}

#[test]
fn tiles_test_max_id() {
    let b = AABB2::from_points(&ll(-180.0, -90.0), &ll(180.0, 90.0));
    assert_eq!(Tiles::<PointLL>::max_tile_id(&b, 0.25), 1_036_799);
    assert_eq!(Tiles::<PointLL>::max_tile_id(&b, 1.0), 64799);
    assert_eq!(Tiles::<PointLL>::max_tile_id(&b, 4.0), 4049);
    assert_eq!(Tiles::<PointLL>::max_tile_id(&b, 0.33), 595_685);
}

#[test]
fn tiles_test_base() {
    let tiles = Tiles::new(
        &AABB2::from_points(&ll(-180.0, -90.0), &ll(180.0, 90.0)),
        1.0,
        1,
        true,
    );
    // left bottom
    let b = tiles.base(0);
    assert_eq!(b.lng(), -180.0);
    assert_eq!(b.lat(), -90.0);

    let b = tiles.base(1);
    assert_eq!(b.lng(), -179.0);
    assert_eq!(b.lat(), -90.0);

    // right bottom
    let b = tiles.base(359);
    assert_eq!(b.lng(), 179.0);
    assert_eq!(b.lat(), -90.0);

    let b = tiles.base(360);
    assert_eq!(b.lng(), -180.0);
    assert_eq!(b.lat(), -89.0);

    // right top
    let b = tiles.base(360 * 180 - 1);
    assert_eq!(b.lng(), 179.0);
    assert_eq!(b.lat(), 89.0);
}

#[test]
fn tiles_test_row_col() {
    let tiles = Tiles::new(&world(), 1.0, 1, true);

    let tileid1 = tiles.tile_id_yx(f64::from(-76.5f32), f64::from(40.5f32));
    let rc = tiles.get_row_column(tileid1);
    let tileid2 = tiles.tile_id_col_row(rc.1, rc.0);
    assert_eq!(tileid1, tileid2, "TileId does not match using row,col");

    // https://github.com/valhalla/valhalla/issues/5360
    for x in [179.9999986, 180., 180.001, -179.9999986, -180., -180.001] {
        assert!(tiles.col(x) < tiles.ncolumns());
    }
}

#[test]
fn tiles_test_tile_bounds() {
    let tiles = Tiles::new(&world(), 1.0, 1, true);
    let n_tiles = tiles.ncolumns() * tiles.nrows();
    assert_eq!(n_tiles, 360 * 180, "Number of tiles not correct");
    let ids = [
        0,
        1,
        tiles.ncolumns() - 1,
        tiles.ncolumns(),
        n_tiles / 2 - 1,
        n_tiles / 2,
        n_tiles / 2 + 1,
        n_tiles - tiles.ncolumns() - 1,
        n_tiles - tiles.ncolumns(),
        n_tiles - 2,
        n_tiles - 1,
    ];
    for id in ids {
        let bounds1 = tiles.tile_bounds_id(id);
        let (row, col) = tiles.get_row_column(id);
        let bounds2 = tiles.tile_bounds_col_row(col, row);
        expect_double_eq(bounds1.minx(), bounds2.minx());
        expect_double_eq(bounds1.maxx(), bounds2.maxx());
        expect_double_eq(bounds1.miny(), bounds2.miny());
        expect_double_eq(bounds1.miny(), bounds2.miny());
    }
}

#[test]
fn tiles_test_neighbors() {
    let tiles = Tiles::new(&world(), 1.0, 1, true);

    let tileid1 = tiles.tile_id_yx(f64::from(-76.5f32), f64::from(40.5f32));
    let rc1 = tiles.get_row_column(tileid1);

    // left neighbor
    let tileid2 = tiles.left_neighbor(tileid1);
    let rc2 = tiles.get_row_column(tileid2);
    assert!(
        tiles.are_neighbors(tileid1 as u32, tileid2 as u32),
        "Left neighbor not identified as a neighbor"
    );
    assert_eq!(rc1.0, rc2.0, "Left neighbor row,col not correct");
    assert_eq!(rc1.1 - 1, rc2.1, "Left neighbor row,col not correct");

    // right neighbor
    let tileid2 = tiles.right_neighbor(tileid1);
    let rc2 = tiles.get_row_column(tileid2);
    assert!(
        tiles.are_neighbors(tileid1 as u32, tileid2 as u32),
        "Right neighbor not identified as a neighbor"
    );
    assert_eq!(rc1.0, rc2.0, "Right neighbor row,col not correct");
    assert_eq!(rc1.1 + 1, rc2.1, "Right neighbor row,col not correct");

    // top neighbor
    let tileid2 = tiles.top_neighbor(tileid1);
    let rc2 = tiles.get_row_column(tileid2);
    assert!(
        tiles.are_neighbors(tileid1 as u32, tileid2 as u32),
        "Top neighbor not identified as a neighbor"
    );
    assert_eq!(rc1.0 + 1, rc2.0, "Top neighbor row,col not correct");
    assert_eq!(rc1.1, rc2.1, "Top neighbor row,col not correct");

    // bottom neighbor
    let tileid2 = tiles.bottom_neighbor(tileid1);
    let rc2 = tiles.get_row_column(tileid2);
    assert!(
        tiles.are_neighbors(tileid1 as u32, tileid2 as u32),
        "Bottom neighbor not identified as a neighbor"
    );
    assert_eq!(rc1.0 - 1, rc2.0, "Bottom neighbor row,col not correct");
    assert_eq!(rc1.1, rc2.1, "Bottom neighbor row,col not correct");
}

#[test]
fn tiles_tile_list() {
    let tiles = Tiles::new(&world(), 1.0, 1, true);
    let f = |v: f32| f64::from(v);

    let bbox = AABB2::from_points(&ll(f(-99.5), f(30.5)), &ll(f(-90.5), f(39.5)));
    assert_eq!(
        tiles.tile_list(&bbox).len(),
        100,
        "Wrong number of tiles in TileList"
    );

    // crossing -180
    let bbox2 = AABB2::from_points(&ll(f(-183.5), f(30.5)), &ll(f(-176.5), f(34.5)));
    assert_eq!(
        tiles.tile_list(&bbox2).len(),
        40,
        "Wrong number of tiles in TileList crossing -180"
    );

    // crossing 180
    let bbox3 = AABB2::from_points(&ll(f(176.5), f(30.5)), &ll(f(183.5), f(34.5)));
    assert_eq!(
        tiles.tile_list(&bbox3).len(),
        40,
        "Wrong number of tiles in TileList crossing 180"
    );

    let _tiles2 = Tiles::new(&world(), 0.25, 1, true);
    let bbox4 = AABB2::from_points(
        &ll(f(-76.489998), f(40.509998)),
        &ll(f(-76.480003), f(40.520000)),
    );
    assert_eq!(
        tiles.tile_list(&bbox4).len(),
        1,
        "Wrong number of tiles found in TileList"
    );
}

type IntersectT = HashMap<i32, HashSet<u16>>;

fn it(v: &[(i32, &[u16])]) -> IntersectT {
    v.iter()
        .map(|(k, s)| (*k, s.iter().copied().collect()))
        .collect()
}

#[track_caller]
fn assert_answer(g: &Tiles<Point2>, l: &[Point2], expected: &IntersectT) {
    let answer = g.intersect(l);
    assert!(
        answer.len() <= expected.len(),
        "Incorrect number of inserted tiles"
    );
    for (tile, subs) in &answer {
        let i = expected
            .get(tile)
            .unwrap_or_else(|| panic!("Unexpected intersected tile {tile}"));
        assert!(
            subs.len() <= i.len(),
            "in tile {tile} expected no more than {} intersected subdivisions but got {}",
            i.len(),
            subs.len()
        );
        for s in subs {
            assert!(
                i.contains(s),
                "In tile {tile} unexpected intersected subdivision {s}"
            );
        }
    }
}

fn line(v: &[(f64, f64)]) -> Vec<Point2> {
    v.iter().map(|&(x, y)| p2(x, y)).collect()
}

#[test]
fn tiles_test_intersect_linestring() {
    let t = Tiles::new(&AABB2::new(-5.0f32, -5.0, 5.0, 5.0), 2.5, 5, true);

    // nothing
    assert_answer(&t, &[], &IntersectT::new());
    assert_answer(&t, &line(&[(-10.0, -10.0)]), &IntersectT::new());
    assert_answer(
        &t,
        &line(&[(-10.0, -10.0), (-10.0, -10.0)]),
        &IntersectT::new(),
    );

    // single
    assert_answer(&t, &line(&[(-1.0, -1.0)]), &it(&[(5, &[18])]));
    assert_answer(&t, &line(&[(-1.0, -1.0), (-1.0, -1.0)]), &it(&[(5, &[18])]));

    // horizontal
    let bottom = it(&[
        (0, &[0, 1, 2, 3, 4]),
        (1, &[0, 1, 2, 3, 4]),
        (2, &[0, 1, 2, 3, 4]),
        (3, &[0, 1, 2, 3, 4]),
    ]);
    assert_answer(&t, &line(&[(-4.9, -4.9), (4.9, -4.9)]), &bottom);
    assert_answer(&t, &line(&[(-5.9, -4.9), (5.9, -4.9)]), &bottom);
    let top = it(&[
        (12, &[20, 21, 22, 23, 24]),
        (13, &[20, 21, 22, 23, 24]),
        (14, &[20, 21, 22, 23, 24]),
        (15, &[20, 21, 22, 23, 24]),
    ]);
    assert_answer(&t, &line(&[(-4.9, 4.9), (4.9, 4.9)]), &top);
    assert_answer(&t, &line(&[(-5.9, 4.9), (5.9, 4.9)]), &top);

    // vertical
    let left = it(&[
        (0, &[0, 5, 10, 15, 20]),
        (4, &[0, 5, 10, 15, 20]),
        (8, &[0, 5, 10, 15, 20]),
        (12, &[0, 5, 10, 15, 20]),
    ]);
    assert_answer(&t, &line(&[(-4.9, 4.9), (-4.9, -4.9)]), &left);
    assert_answer(&t, &line(&[(-4.9, 5.9), (-4.9, -5.9)]), &left);
    let right = it(&[
        (3, &[4, 9, 14, 19, 24]),
        (7, &[4, 9, 14, 19, 24]),
        (11, &[4, 9, 14, 19, 24]),
        (15, &[4, 9, 14, 19, 24]),
    ]);
    assert_answer(&t, &line(&[(4.9, 4.9), (4.9, -4.9)]), &right);
    assert_answer(&t, &line(&[(4.9, 5.9), (4.9, -5.9)]), &right);

    // diagonal
    let d1: &[u16] = &[0, 1, 5, 6, 7, 11, 12, 13, 17, 18, 19, 23, 24];
    let diag = it(&[
        (0, d1),
        (1, &[20]),
        (4, &[4]),
        (5, d1),
        (6, &[20]),
        (9, &[4]),
        (10, d1),
        (11, &[20]),
        (14, &[4]),
        (15, d1),
    ]);
    assert_answer(&t, &line(&[(-4.9, -4.9), (4.9, 4.9)]), &diag);
    assert_answer(&t, &line(&[(-5.9, -5.9), (5.9, 5.9)]), &diag);
    let d2: &[u16] = &[3, 4, 9, 7, 8, 13, 11, 12, 17, 15, 16, 21, 20];
    let anti = it(&[
        (2, &[24]),
        (3, d2),
        (7, &[0]),
        (5, &[24]),
        (6, d2),
        (10, &[0]),
        (8, &[24]),
        (9, d2),
        (15, &[0]),
        (12, d2),
    ]);
    assert_answer(&t, &line(&[(-4.9, 4.9), (4.9, -4.9)]), &anti);
    assert_answer(&t, &line(&[(-5.9, 5.9), (5.9, -5.9)]), &anti);

    // random slopes
    let t = Tiles::new(&AABB2::new(0.0f32, 0.0, 6.0, 6.0), 6.0, 6, true);
    assert_answer(
        &t,
        &line(&[(0.5, 0.5), (5.5, 4.5)]),
        &it(&[(0, &[0, 1, 7, 8, 14, 15, 21, 22, 28, 29])]),
    );
    assert_answer(
        &t,
        &line(&[(5.5, 4.5), (0.5, 0.5)]),
        &it(&[(0, &[0, 1, 7, 8, 14, 15, 21, 22, 28, 29])]),
    );
    assert_answer(
        &t,
        &line(&[(5.5, 0.5), (0.5, 2.5)]),
        &it(&[(0, &[4, 5, 7, 8, 9, 10, 12, 13])]),
    );
    assert_answer(
        &t,
        &line(&[(0.5, 2.5), (5.5, 0.5)]),
        &it(&[(0, &[4, 5, 7, 8, 9, 10, 12, 13])]),
    );
    assert_answer(
        &t,
        &line(&[(-1.0, -2.0), (4.0, 8.0)]),
        &it(&[(0, &[0, 6, 7, 12, 13, 19, 20, 25, 26, 32, 33])]),
    );
    assert_answer(
        &t,
        &line(&[(4.0, 8.0), (-1.0, -2.0)]),
        &it(&[(0, &[0, 6, 7, 12, 13, 19, 20, 25, 26, 32, 33])]),
    );
    assert_answer(
        &t,
        &line(&[(1.0, 2.0), (2.0, 4.0)]),
        &it(&[(0, &[6, 7, 12, 13, 19, 20, 25, 26])]),
    );
    assert_answer(
        &t,
        &line(&[(2.0, 4.0), (1.0, 2.0)]),
        &it(&[(0, &[6, 7, 12, 13, 19, 20, 25, 26])]),
    );

    // some real locations on earth
    let lltiles = Tiles::new(&world(), 0.25, 5, true);
    let shape = vec![ll(9.5499754, 47.250248), ll(9.55031681, 47.2501144)];
    for (tile, _) in lltiles.intersect(&shape) {
        assert_eq!(tile, 791_318, "This tile shouldn't be intersected");
    }

    let shape = vec![ll(130.399643, 33.6005592), ll(130.399994, 33.5999985)];
    let count: usize = lltiles.intersect(&shape).values().map(HashSet::len).sum();
    assert!(
        count <= 2,
        "Unexpected number of intersections for this shape"
    );

    // short shapes on subdivision boundaries that once hit a single precision tie breaker
    let shapes = [
        r#"{wvueB{knms@GdU"#,
        r#"}~etdBcnwfk@dE}YnS_oA|OwaAjAwIGudBEuD_Ey^wHwk@]mVxFss@eTu}G_Iuk@}@mZt@mW\sNcLueAN{PvXseBrFq\"#,
        r#"{d{gbBwdpsZ]s~AG}bAFqhAd@goA\_pAUq`B"#,
        r#"eibz`Bc_ysVFse@"#,
        r#"uhbz`BziwcnEUgyl@"#,
        r#"m{~s`B_qbfOu@rDiBxDqCbK]tH?dOd@v\t@x`@l@tZe@dU?bc@Lxh@NrTt@h[\nWN`WmAbTiB`V]vOyClTuDzT"#,
        r#"_qwg`Bkf}qQgN}g@kAkLiCs`@gCm_@_@wHEcHr@qKbBwK`CqM"#,
        r#"cqsa~Aym}kSbBqH|c@ikBd@oH?aEm@eDaC}FwCiG}D}FkGeIyWeVwCgCcAqB}@uD{@gMe@wT_@_UN{I"#,
        r#"swk{yAm{vp\fIiKtJ}[bU}_AbW{{AdEyXl@cNGagAqBut@wD_t@{F}{@wCmy@aCca@mEyYcFyQ"#,
        r#"o_}tyAfwu_iC{FqaDkQgaBiCgaBlEed@rLiWhu@cp@pHk`@t@ce@kLumAav@skDkQ?{P|_@eTlgAaShXuThBipA_s@ag@mJw\aRyRia@uEoSOkqDcKi_Bz_@y_AeE}Tst@qq@kFaSm@mJnNia@L}i@{Jsd@{Vyk@cj@_J_JwNk[wfEyV{k@afAijAcL_^iC_Tf@ce@dYaaEqB}_@"#,
        r#"wqkdxA_cbeeAG|E"#,
        r#"q_lgxAkorvq@ud@|}@}@lEEfCLpCd@`CdKnNrPhW|~@|tAv\zg@"#,
        r#"qbjvpAjpjlcDwDcG{AuEUuEFwMGya@O{~@e@orA]mT"#,
        r#"ehtwkAznrdgELxhB^|@z@z@~eBkAnDm@`CM"#,
        r#"uvwijArilewCiCaHmEqGsLl@yLz@}IiBiMOaSfDsPbFkFjBmEtEkB~HFxzE"#,
        r#"c}kweA~|lpNNnAu@`GgDfG{AdEe@fC{@dAkAZsAA}@cAqBeEwHkQuEmHyBsDe@mD"#,
        r#"u`sidA`nzecF]m@W{AMkBF_S"#,
        r#"{{at_Ajmkj`F]o|@O{_@?O?aRNekCz@eFbBiBbFkAly@}@jL??g`BlJen@r@m@d~@cz@"#,
        r#"syhxt@kqlv~CyByCkD}IyBkBkD]uD]aA{ANkAdB]nDz@dE\~CMjD{AtBiCt@uDfAuEdAwDTsFlBqG~FuE|GeE`KeEpEeF~C_IzCoHfGaHtGeFbGaGlGsGzCqGrAoI\_IbBaHFqHpBsPt@sQWiL]mJQsF`BuEhCgDfCkBdFqGfFcFnLyMxDmJ~DuErE{K`FaHnC]jEm@jCiBfBwCr@aHl@eFrAgDxB]tCNhDLxCkA`EcGdCgDrCwC"#,
        r#"kchiYyi`x~DPkk@"#,
        r#"r`egLc~vakEf@]d@m@n@gCf@iCFiBIgDQwD?{A@?FM~@_@xA]|A]p@O~CgCnDcG^]h@m@hC}@`A{@^m@DkAUkBkAqGOiCHwCpEmUhCiL\m@^m@^]nDkB`CgCjDeEhCyCpAkAn@{ATyBCyBK{AE{@B]Hm@fAiCD{@A}@aBwNo@oHGmJ"#,
        r#"tcyyTunevjAbc@dhAJpg@zB`GKdd@dIzz@q@vH}IvIaBnXrEv]yE`l@oGpv@"#,
        r#"_n_gnAlrqwuDFyLl@_}@VuwA?sf@Wk}At@qzAe@enALk_@t@afAm@emBl@ocDGg~Cd@e~D]wsDUsxATieOkAojGFse@r@snA?_i@"#,
    ];
    for shape in shapes {
        let decoded: Vec<PointLL> = decode_default(shape).expect("decode");
        let intersected = lltiles.intersect(&decoded);
        assert!(
            intersected.len() <= 3,
            "Too many level 2 tiles intersected by {shape}"
        );
    }

    // horizontal over 3 bins in the plane so bresenham rasterization is used without resampling
    let planar = Tiles::new(&AABB2::new(-180.0f32, -90.0, 180.0, 90.0), 0.25, 5, true);
    let rasterized = planar.intersect(&line(&[(0.04, 0.0), (0.11, 0.0)]));
    assert_eq!(rasterized.len(), 1, "One tile should be intersected");
    assert_eq!(
        rasterized.values().next().expect("one tile").len(),
        3,
        "Three subtiles (bins) should be intersected"
    );
}

#[test]
fn tiles_test_random_linestring() {
    let t = Tiles::new(&AABB2::new(-10.0f32, -10.0, 10.0, 10.0), 1.0, 5, true);
    let mut generator = Mt19937::new(Mt19937::DEFAULT_SEED);
    let distribution = UniformRealDistributionF64::new(-10.0, 10.0);
    for _ in 0..500 {
        let mut linestring = Vec::with_capacity(100);
        for _ in 0..100 {
            let x = distribution.sample(&mut generator);
            let y = distribution.sample(&mut generator);
            let p = ll(x, y);
            linestring.push(Point2::new(p.first as f32, p.second as f32));
        }
        let answer = t.intersect(&linestring);
        for subs in answer.values() {
            for &sub in subs {
                assert!(sub <= 24, "Non-existent bin!");
            }
        }
    }
}

fn to_xy<C: Coord>(tile: (i32, u16, f64), t: &Tiles<C>) -> (i32, i32) {
    let nsub = i32::from(t.nsubdivisions());
    let ax = (tile.0 % t.ncolumns()) * nsub + (i32::from(tile.1) % nsub);
    let ay = (tile.0 / t.ncolumns()) * nsub + (i32::from(tile.1) / nsub);
    (ax, ay)
}

fn to_global_sub<C: Coord>(tile: (i32, u16, f64), t: &Tiles<C>) -> i32 {
    let xy = to_xy(tile, t);
    xy.1 * (t.ncolumns() * i32::from(t.nsubdivisions())) + xy.0
}

fn test_point<C: Coord>(t: &Tiles<C>, p: &C) {
    let mut a = t.closest_first(p);
    let mut size = 0usize;
    let mut zeros = 0usize;
    let mut last: (i32, u16, f64) = (-1, u16::MAX, 0.0);
    loop {
        match a.next() {
            Ok(r) => {
                let d = r.2;
                if d == 0.0 {
                    zeros += 1;
                }
                assert!(
                    d >= last.2,
                    "Distances should be smallest first {d} {}",
                    last.2
                );
                last = r;
                size += 1;
            }
            Err(e) => {
                assert_eq!(
                    e.message(),
                    "Subdivisions were exhausted",
                    "Should have thrown only for running out of subdivisions"
                );
                break;
            }
        }
    }

    let nsub = t.nsubdivisions() as usize;
    assert_eq!(
        size,
        t.ncolumns() as usize * nsub * t.nrows() as usize * nsub,
        "Number of subdivisions didnt match"
    );
    assert!(
        zeros == 1 || zeros == 2 || zeros == 4,
        "Got: {zeros} but only 1, 2 and 4 subdivisions can be 0 distance from the input point"
    );
}

#[test]
fn tiles_test_closest_first() {
    // a simple 8x4 grid for polar and meridian wrapping
    let t = Tiles::new(&world(), 90.0, 2, true);
    let mut y = t.closest_first(&ll(179.99, -16.825));
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        15,
        "Should have been 15"
    );
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        8,
        "Should have been wrapped to 8"
    );
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        23,
        "Should have been above to 23"
    );
    let mut y = t.closest_first(&ll(-179.99, -16.825));
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        8,
        "Should have been 8"
    );
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        15,
        "Should have been wrapped to 15"
    );
    assert_eq!(
        to_global_sub(y.next().expect("next"), &t),
        16,
        "Should have been above to 16"
    );

    // realistic antimeridian wrapping
    let t = Tiles::new(&world(), 0.25, 5, true);
    let p = ll(179.99, -16.825);
    let tb = t.tile_bounds();
    let nsub = f64::from(t.nsubdivisions());
    let px = ((p.first - tb.minx()) / tb.width() * f64::from(t.ncolumns()) * nsub) as i32;
    let py = ((p.second - tb.miny()) / tb.height() * f64::from(t.nrows()) * nsub) as i32;
    let mut c = t.closest_first(&p);
    let first = c.next().expect("next");
    let nsub_i = i32::from(t.nsubdivisions());
    assert_eq!(
        to_global_sub(first, &t),
        py * t.ncolumns() * nsub_i + px,
        "Unexpected global subdivision"
    );
    assert_eq!(first.2, 0.0, "Unexpected distance");

    let second = c.next().expect("next");
    assert_eq!(
        to_global_sub(second, &t),
        py * t.ncolumns() * nsub_i,
        "Unexpected global subdivision"
    );
    assert_eq!(
        second.2,
        p.distance(&ll(-180.0, -16.825)),
        "Unexpected distance"
    );

    // planar coordinate system
    let tp = Tiles::new(&AABB2::new(-10.0f32, -10.0, 10.0, 10.0), 1.0, 5, true);
    for p in [
        p2(0.0, 0.0),
        p2(-1.99, -1.99),
        p2(-0.03, 1.21),
        p2(7.23, -3.332),
        p2(0.04, 8.76),
        p2(9.99, 9.99),
    ] {
        test_point(&tp, &p);
    }

    // spherical coordinate system
    let t = Tiles::new(&world(), 4.0, 5, true);
    for p in [
        ll(0.0, 0.0),
        ll(-76.5, 40.5),
        ll(47.31707, 9.2827),
        ll(11.92515, 78.92409),
        ll(-67.61196, -54.93575),
        ll(179.99155, -16.80257),
        ll(179.99, 89.99),
    ] {
        test_point(&t, &p);
    }

    // some randos
    let mut generator = Mt19937::new(Mt19937::DEFAULT_SEED);
    let distribution = UniformRealDistributionF64::new(0.0, 360.0);
    for _ in 0..25 {
        let x = distribution.sample(&mut generator) - 180.0;
        let y = distribution.sample(&mut generator) / 2.0 - 90.0;
        test_point(&t, &ll(x, y));
    }
}

#[test]
fn tiles_test_intersect_bbox_world() {
    let world_box = world();
    let t = Tiles::new(&world_box, 90.0, 2, true);
    let intersection = t.intersect_box(&world_box);
    assert_eq!(
        intersection.len(),
        t.tile_count() as usize,
        "Expected {} tiles returned from world-spanning intersection",
        t.tile_count()
    );

    let nbins = usize::from(t.nsubdivisions()) * usize::from(t.nsubdivisions());
    for (tile, bins) in &intersection {
        assert_eq!(bins.len(), nbins, "For tile {tile}");
    }
}

#[test]
fn tiles_test_intersect_bbox_single() {
    let t = Tiles::new(&world(), 90.0, 2, true);
    let single_box = AABB2::new(1.0, 1.0, 2.0, 2.0);
    let intersection = t.intersect_box(&single_box);
    assert_eq!(
        intersection.len(),
        1,
        "Expected one tile returned from world-spanning intersection"
    );

    let (tile_id, bins) = intersection.iter().next().expect("one tile");
    // 3rd column, 2nd row: (ncols(=4) * row(=1)) + col(=2)
    assert_eq!(*tile_id, 6);
    // a single bin in the lower left
    assert_eq!(bins.len(), 1);
    assert_eq!(*bins.iter().next().expect("one bin"), 0);
}

#[test]
fn tiles_test_intersect_bbox_rounding() {
    let t = Tiles::new(&world(), 0.25, 5, true);
    let single_box = AABB2::new(0.5, 0.5, 0.501, 0.501);
    let intersection = t.intersect_box(&single_box);
    assert_eq!(
        intersection.len(),
        1,
        "Expected one tile returned from intersection"
    );

    let bins = intersection.values().next().expect("one tile");
    // only the lower left bin, 0
    assert_eq!(bins.len(), 1);
    assert_eq!(*bins.iter().next().expect("one bin"), 0);
}

#[test]
fn tiles_float_roundoff_issue() {
    let t = Tiles::new(&world(), 0.25, 5, true);
    let p = ll(179.999978, -16.805363);
    let tile_id = t.tile_id(&p);
    assert_eq!(tile_id, 421_919);
    let base_ll = t.base(tile_id);
    assert_eq!(base_ll.lat(), -17.0);
    assert_eq!(base_ll.lng(), 179.75);
}
