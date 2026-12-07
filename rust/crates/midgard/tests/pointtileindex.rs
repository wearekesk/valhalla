//! Port of test/pointtileindex.cc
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
use std::collections::HashSet;

use midgard::{LineSegment2, PointLL, PointTileIndex};

const K_PI: f64 = 3.141_592_653_589_793_238_46;

#[test]
fn point_tile_index_basic() {
    let points = vec![PointLL::new(50.0, 50.0), PointLL::new(50.5, 50.0)];
    {
        let index = PointTileIndex::new(0.1, &points);
        let near_pts = index.get_points_near(&points[0]);
        assert_eq!(near_pts.len(), 1);
        assert_eq!(*near_pts.iter().next().expect("one"), 0);
        let near_pts = index.get_points_near(&points[1]);
        assert_eq!(near_pts.len(), 1);
        assert_eq!(*near_pts.iter().next().expect("one"), 1);
    }
    {
        let index = PointTileIndex::new(0.5, &points);
        let exp_pts: HashSet<usize> = HashSet::from([0, 1]);
        let near_pts = index.get_points_near(&points[0]);
        assert_eq!(near_pts.len(), 2);
        assert_eq!(near_pts, exp_pts);
        let near_pts = index.get_points_near(&points[1]);
        assert_eq!(near_pts.len(), 2);
        assert_eq!(near_pts, exp_pts);
    }
}

#[test]
fn point_tile_index_intermediate() {
    let min_lon = -0.001;
    let max_lon = 0.001;
    let min_lat = min_lon;
    let max_lat = max_lon;
    let grid_dim: usize = 19; // any odd number will do
    let width = (max_lat - min_lat) / (grid_dim as f64 - 1.0);
    let origin_pt = PointLL::new(0.0, 0.0);
    let origin_idx = (grid_dim * grid_dim) / 2;

    let mut points = Vec::new();
    for x in 0..grid_dim {
        let lon = min_lon + x as f64 * width;
        for y in 0..grid_dim {
            let lat = min_lat + y as f64 * width;
            points.push(PointLL::new(lon, lat));
        }
    }

    // tile with 'width', then reduce the near points to those exactly within 'width'
    {
        let index = PointTileIndex::new(width, &points);
        let near_pts = index.get_points_near(&origin_pt);
        let eps = 1e-10;
        let mut exact_near_pts = HashSet::new();
        for idx in near_pts {
            let near_pt = index.points[idx];
            let dx = origin_pt.x() - near_pt.x();
            let dy = origin_pt.y() - near_pt.y();
            let pure_pythagorean_dist = (dx * dx + dy * dy).sqrt();
            if pure_pythagorean_dist < width + eps {
                exact_near_pts.insert(idx);
            }
        }
        // a "plus" sign at the origin
        assert_eq!(exact_near_pts.len(), 5);
        let tidx = origin_idx + 1;
        let bidx = origin_idx - 1;
        let lidx = origin_idx - grid_dim;
        let ridx = origin_idx + grid_dim;
        let exp_pts: HashSet<usize> = HashSet::from([lidx, bidx, origin_idx, tidx, ridx]);
        assert_eq!(exact_near_pts, exp_pts);
    }

    // tile with width/10 plus a tight cluster around the origin
    {
        let mut points_enhanced = points.clone();
        let mut circle_pt_idx = points_enhanced.len();
        let mut circle_pt_indices = HashSet::new();
        let num_circle_pts = 100;
        for i in 0..num_circle_pts {
            let radians = 2.0 * K_PI * (f64::from(i) / f64::from(num_circle_pts));
            let x = radians.cos();
            let y = radians.sin();
            let len = 1e-7;
            points_enhanced.push(PointLL::new(len * x, len * y));
            circle_pt_indices.insert(circle_pt_idx);
            circle_pt_idx += 1;
        }
        let index = PointTileIndex::new(width / 10.0, &points_enhanced);
        let near_pts = index.get_points_near(&origin_pt);
        assert_eq!(near_pts.len(), num_circle_pts as usize + 1);
        circle_pt_indices.insert(origin_idx);
        assert_eq!(near_pts, circle_pt_indices);
    }

    // tile with width/3 and query along each side
    {
        let index = PointTileIndex::new(width / 3.0, &points);
        let sw = PointLL::new(min_lon, min_lat);
        let se = PointLL::new(max_lon, min_lat);
        let nw = PointLL::new(min_lon, max_lat);
        let ne = PointLL::new(max_lon, max_lat);

        let exp_left: HashSet<usize> = (0..grid_dim).collect();
        let near_pts = index.get_points_near_segment(&LineSegment2::new(sw, nw));
        assert_eq!(near_pts.len(), exp_left.len());
        assert_eq!(near_pts, exp_left);

        let exp_bottom: HashSet<usize> = (0..grid_dim).map(|i| grid_dim * i).collect();
        let near_pts = index.get_points_near_segment(&LineSegment2::new(sw, se));
        assert_eq!(near_pts.len(), exp_bottom.len());
        assert_eq!(near_pts, exp_bottom);

        let exp_right: HashSet<usize> = (0..grid_dim)
            .map(|i| grid_dim * (grid_dim - 1) + i)
            .collect();
        let near_pts = index.get_points_near_segment(&LineSegment2::new(se, ne));
        assert_eq!(near_pts.len(), exp_right.len());
        assert_eq!(near_pts, exp_right);

        let exp_top: HashSet<usize> = (0..grid_dim).map(|i| grid_dim * (i + 1) - 1).collect();
        let near_pts = index.get_points_near_segment(&LineSegment2::new(nw, ne));
        assert_eq!(near_pts.len(), exp_top.len());
        assert_eq!(near_pts, exp_top);
    }
}
