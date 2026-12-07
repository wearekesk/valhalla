//! Port of test/obb2.cc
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
use midgard::{Coord, OBB2, Point2, PointLL};

fn obb<C: Coord>(pts: [(f64, f64); 4]) -> OBB2<C> {
    let c = |(x, y): (f64, f64)| {
        C::new(
            midgard::Precision::from_f64(x),
            midgard::Precision::from_f64(y),
        )
    };
    OBB2::new(&c(pts[0]), &c(pts[1]), &c(pts[2]), &c(pts[3]))
}

#[test]
fn obb2_test_overlap() {
    // Test cases in x,y
    let a: OBB2<Point2> = obb([(1.0, 1.0), (2.0, -1.0), (6.0, 1.0), (5.0, 3.0)]);
    let b: OBB2<Point2> = obb([(-1.0, 3.0), (-2.0, 2.0), (-1.0, 1.0), (0.0, 2.0)]);
    let c: OBB2<Point2> = obb([(1.0, 4.0), (0.0, 3.0), (4.0, -1.0), (5.0, 0.0)]);
    assert!(!a.overlap(&b));
    assert!(a.overlap(&c));
    assert!(!b.overlap(&c));

    // Same test cases with lat,lng
    let d: OBB2<PointLL> = obb([(1.0, 1.0), (2.0, -1.0), (6.0, 1.0), (5.0, 3.0)]);
    let e: OBB2<PointLL> = obb([(-1.0, 3.0), (-2.0, 2.0), (-1.0, 1.0), (0.0, 2.0)]);
    let f: OBB2<PointLL> = obb([(1.0, 4.0), (0.0, 3.0), (4.0, -1.0), (5.0, 0.0)]);
    assert!(!d.overlap(&e));
    assert!(d.overlap(&f));
    assert!(!e.overlap(&f));
}
