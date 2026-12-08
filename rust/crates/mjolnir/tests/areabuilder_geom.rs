//! Checks of the GEOS-equivalent geometry used by the pedestrian area builder.

use mjolnir::areabuilder::geom;

fn square(x0: f64, y0: f64, s: f64) -> Vec<(f64, f64)> {
    vec![
        (x0, y0),
        (x0 + s, y0),
        (x0 + s, y0 + s),
        (x0, y0 + s),
        (x0, y0),
    ]
}

#[test]
fn polygonize_single_ring() {
    let polys = geom::polygonize_valid(&[square(0.0, 0.0, 10.0)]);
    assert_eq!(polys.len(), 1);
    assert!((polys[0].area() - 100.0).abs() < 1e-9);
}

#[test]
fn polygonize_ring_split_in_two_lines() {
    let a = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
    let b = vec![(10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];
    let polys = geom::polygonize_valid(&[a, b]);
    assert_eq!(polys.len(), 1);
    assert!((polys[0].area() - 100.0).abs() < 1e-9);
}

#[test]
fn polygonize_hole_is_not_filled() {
    let polys = geom::polygonize_valid(&[square(0.0, 0.0, 10.0), square(2.0, 2.0, 2.0)]);
    assert_eq!(
        polys.len(),
        1,
        "the inner ring is a hole, not an extra polygon"
    );
    assert_eq!(polys[0].holes.len(), 1);
    assert!((polys[0].area() - 96.0).abs() < 1e-9);
}

#[test]
fn polygonize_drops_dangles() {
    let dangle = vec![(10.0, 10.0), (20.0, 20.0)];
    let a = vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
    let b = vec![(10.0, 10.0), (0.0, 10.0), (0.0, 0.0)];
    let polys = geom::polygonize_valid(&[a, b, dangle]);
    assert_eq!(polys.len(), 1);
}

#[test]
fn predicates() {
    let p = &geom::polygonize_valid(&[square(0.0, 0.0, 10.0)])[0];
    assert!(p.contains_point((5.0, 5.0)));
    assert!(!p.contains_point((10.0, 5.0)));
    assert_eq!(p.distance_to_point((13.0, 14.0)), 5.0);
    assert_eq!(p.distance_to_point((10.0, 5.0)), 0.0);
    assert!(p.covers_segment((0.0, 0.0), (10.0, 0.0)));
    assert!(!p.contains_linestring(&[(0.0, 0.0), (10.0, 0.0)]));
    assert!(p.contains_linestring(&[(0.0, 0.0), (10.0, 10.0)]));
    assert!(!p.covers_segment((5.0, 5.0), (15.0, 5.0)));
}

#[test]
fn densify_like_geos() {
    let d = geom::densify(&[(0.0, 0.0), (10.0, 0.0)], 4.0);
    assert_eq!(d.len(), 4);
    assert!((d[1].0 - 10.0 / 3.0).abs() < 1e-12);
}

#[test]
fn voronoi_of_a_square_meets_in_the_middle() {
    let edges = geom::voronoi_edges(&geom::densify(&square(0.0, 0.0, 10.0), 4.0));
    assert!(edges.iter().any(
        |(a, b)| (a.0 - 5.0).abs() < 1e-9 && (a.1 - 5.0).abs() < 1e-9
            || (b.0 - 5.0).abs() < 1e-9 && (b.1 - 5.0).abs() < 1e-9
    ));
}
