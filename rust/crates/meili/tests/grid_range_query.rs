//! Port of `test/grid_range_query.cc`.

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

use meili::grid_range_query::GridRangeQuery;
use midgard::{AABB2, LineSegment2, PointLL};

type BoundingBox = AABB2<PointLL>;

fn seg(a: (f64, f64), b: (f64, f64)) -> LineSegment2<PointLL> {
    LineSegment2::new(PointLL::new(a.0, a.1), PointLL::new(b.0, b.1))
}

fn count(grid: &GridRangeQuery<i32, PointLL>, col: i32, row: i32) -> usize {
    grid.get_items_in_square(col, row).unwrap().len()
}

#[test]
fn grid_range_query_test_add_line_segment() {
    let bbox = BoundingBox::new(0.0, 0.0, 100.0, 100.0);
    let mut grid: GridRangeQuery<i32, PointLL> = GridRangeQuery::new(bbox, 1.0, 1.0);

    grid.add_line_segment(&0, &seg((2.5, 3.5), (10.0, 3.5)));
    assert_eq!(count(&grid, 2, 3), 1, "should be added to Cell(2, 3)");
    assert_eq!(count(&grid, 5, 3), 1, "should be added to Cell(5, 3)");
    assert_eq!(
        count(&grid, 8, 8),
        0,
        "nothing should be added to Cell(8, 8)"
    );

    grid.add_line_segment(&1, &seg((10.0, 3.5), (2.5, 3.5)));
    assert_eq!(
        count(&grid, 2, 3),
        2,
        "2 items should be added to Cell(2, 3)"
    );

    grid.add_line_segment(&0, &seg((-10.0, -10.0), (110.0, 110.0)));
    assert_eq!(count(&grid, 50, 50), 1, "should be added to Cell(50, 50)");

    let old_item00_size = count(&grid, 0, 0);
    grid.add_line_segment(&0, &seg((0.5, 0.5), (0.5, 0.5)));
    assert_eq!(
        count(&grid, 0, 0),
        old_item00_size + 1,
        "empty segment should be added"
    );

    // a special case that failed
    {
        let bbox = BoundingBox::new(-78.5, 0.0, -78.25, 0.25);
        // 0.005 == 0.25 / 500: the tile size divided into 500x500 cells
        let mut grid: GridRangeQuery<i32, PointLL> = GridRangeQuery::new(bbox, 0.005, 0.005);
        grid.add_line_segment(&1, &seg((-78.4831, 0.002_865), (-78.4839, -0.001_577)));
    }

    // C++ throws for squares outside the grid
    assert!(grid.get_items_in_square(100, 0).is_err());
}

#[test]
fn grid_range_query_test_query() {
    let bbox = BoundingBox::new(0.0, 0.0, 100.0, 100.0);
    let mut grid: GridRangeQuery<i32, PointLL> = GridRangeQuery::new(bbox, 1.0, 1.0);

    grid.add_line_segment(&0, &seg((2.5, 3.5), (10.0, 3.5)));

    let items = grid.query(&BoundingBox::new(2.0, 2.0, 5.0, 5.0));
    assert_eq!(items.len(), 1);
    assert!(items.contains(&0), "query should get item 0");

    let items = grid.query(&BoundingBox::new(10.0, 10.0, 20.0, 20.0));
    assert!(items.is_empty(), "query should get nothing");

    let items = grid.query(&BoundingBox::new(2.0, 3.0, 2.5, 3.5));
    assert_eq!(items.len(), 1);
    assert!(items.contains(&0), "query should get item 0");
}
