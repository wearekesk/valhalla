//! Port of test/gridded_data.cc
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
use midgard::gridded_data::ContourInterval;
use midgard::{AABB2, GriddedData, PointLL, Tiles};

#[test]
fn gridded_data_basic() {
    // fill this as distance from center
    let bounds = AABB2::new(-7.0, -7.0, 7.0, 7.0);
    let mut g = GriddedData::<1>::new(&bounds, 1.0, [f32::MAX]);
    for i in 0..14 {
        for j in 0..14 {
            let t = Tiles::new(&bounds, 1.0, 1, true);
            // NOTE: not the center because the contour algorithm uses bottom left
            let b = t.base(t.tile_id_col_row(i, j));
            let d = PointLL::new(0.0, 0.0).distance(&b) as f32;
            g.set_if_less_than(t.tile_id_col_row(i, j), &[d]);
        }
    }

    let mut iso_markers: Vec<ContourInterval> = [
        100_000.0, 200_000.0, 300_000.0, 400_000.0, 500_000.0, 600_000.0,
    ]
    .iter()
    .map(|&v| (0usize, v, "dist".to_string(), String::new()))
    .collect();
    let contours = g.generate_contours(&mut iso_markers, true, 1.0, 200.0);

    assert_eq!(
        contours.len(),
        iso_markers.len(),
        "There should be 7 iso lines"
    );

    // concentric rings: every ring contains all the smaller ones
    let mut rings = 0;
    for (n, collection) in contours.iter().rev().enumerate() {
        let contour = &collection[0];
        assert!(!contour.is_empty());
        rings += 1;
        if n == 0 {
            continue;
        }
        let smaller = &contours[contours.len() - n];
        for p in &smaller[0][0] {
            assert!(
                p.within_polygon(&contour[0]),
                "Ring should contain smaller ring"
            );
        }
    }

    assert_eq!(rings, 6, "There should be at least a few rings here");
}
