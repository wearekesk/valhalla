//! Port of `test/grid_traversal.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::items_after_statements,
    clippy::default_trait_access,
    clippy::needless_pass_by_value,
    clippy::redundant_closure_for_method_calls,
    clippy::assert_is_empty,
    dead_code
)]

use meili::grid_traversal::GridTraversal;
use midgard::Point2;

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

#[test]
fn grid_traversal_test_grid_traversal() {
    let grid = GridTraversal::new(0.1, 0.1, 0.3, 0.3, 3, 3);
    assert_eq!(
        grid.traverse(&p(0.0, 0.0), &p(0.9, 0.9)),
        vec![(0, 0), (1, 1), (2, 2)],
        "It should intersect squares in diagonal"
    );
    assert_eq!(
        grid.traverse(&p(0.0, 0.0), &p(0.5, 0.5)),
        vec![(0, 0), (1, 1)]
    );
    assert_eq!(
        grid.traverse(&p(0.2, 0.25), &p(0.89, 0.32)),
        vec![(0, 0), (1, 0), (2, 0)],
        "It should intersect bottom squares"
    );
    assert_eq!(
        grid.traverse(&p(0.2, 0.25), &p(0.34, 0.83)),
        vec![(0, 0), (0, 1), (0, 2)],
        "It should intersect leftmost squares"
    );
    assert_eq!(
        grid.traverse(&p(0.3, 0.25), &p(0.98, 0.83)),
        vec![(0, 0), (1, 0), (1, 1), (2, 1), (2, 2)]
    );
    assert_eq!(
        grid.traverse(&p(-1.0, 0.1), &p(2.0, 0.1)),
        vec![(0, 0), (1, 0), (2, 0)],
        "It should intersect bottom grid line"
    );
    assert_eq!(
        grid.traverse(&p(0.1, -1.0), &p(0.1, 2.0)),
        vec![(0, 0), (0, 1), (0, 2)],
        "It should intersect leftmost grid line"
    );
    assert_eq!(grid.traverse(&p(0.1, 0.1), &p(0.1, 0.1)), vec![(0, 0)]);
    assert_eq!(grid.traverse(&p(0.5, 0.5), &p(0.5, 0.5)), vec![(1, 1)]);
    assert_eq!(grid.traverse(&p(0.0, 0.0), &p(0.0, 0.0)), vec![]);
    assert_eq!(grid.traverse(&p(0.0, 0.0), &p(0.1, 0.2)), vec![(0, 0)]);
    assert_eq!(grid.traverse(&p(0.0, 0.0), &p(0.2, 0.1)), vec![(0, 0)]);
    assert_eq!(
        grid.traverse(&p(2.0, 1.0), &p(0.5, 0.5)),
        vec![(2, 1), (1, 1)],
        "It should partially intersect from right side"
    );
    assert_eq!(grid.traverse(&p(0.0, 0.0), &p(0.07, 0.08)), vec![]);

    // a grid that floating point expresses exactly
    let perfect_grid = GridTraversal::new(0.5, 0.5, 0.25, 0.25, 3, 3);
    assert_eq!(
        perfect_grid.traverse(&p(1.25, 1.25), &p(1.25, 1.25)),
        vec![]
    );
    assert_eq!(
        perfect_grid.traverse(&p(1.0, 1.0), &p(1.0, 1.0)),
        vec![(2, 2)]
    );
    assert_eq!(
        perfect_grid.traverse(&p(1.0, 0.0), &p(1.0, 2.0)),
        vec![(2, 0), (2, 1), (2, 2)]
    );
    assert_eq!(
        perfect_grid.traverse(&p(1.05, 0.0), &p(1.05, 2.0)),
        vec![(2, 0), (2, 1), (2, 2)]
    );
    assert_eq!(perfect_grid.traverse(&p(1.25, 0.0), &p(1.25, 2.0)), vec![]);
    assert_eq!(
        perfect_grid.traverse(&p(0.0, 1.0), &p(2.0, 1.0)),
        vec![(0, 2), (1, 2), (2, 2)]
    );
    assert_eq!(
        perfect_grid.traverse(&p(0.0, 1.05), &p(2.0, 1.05)),
        vec![(0, 2), (1, 2), (2, 2)]
    );
    assert_eq!(perfect_grid.traverse(&p(0.0, 1.25), &p(2.0, 1.25)), vec![]);
    assert_eq!(perfect_grid.traverse(&p(1.25, 1.0), &p(1.25, 1.0)), vec![]);

    // a real world example
    let real_grid = GridTraversal::new(127.0, 36.75, 0.0005, 0.0005, 500, 500);
    assert_eq!(
        real_grid.traverse(&p(127.176_254, 36.962_307), &p(127.177_925, 36.960_243_2)),
        vec![
            (352, 424),
            (353, 424),
            (353, 423),
            (353, 422),
            (354, 422),
            (354, 421),
            (355, 421),
            (355, 420)
        ],
        "Real world example of segment intersecting grid"
    );
}
