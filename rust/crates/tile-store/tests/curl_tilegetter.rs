//! Port of `test/curl_tilegetter.cc`.

use midgard::PointLL;
use skadi::{get_hgt_file_name, get_tile_index};
use tile_store::tilepath::make_single_point_url;

#[test]
fn sample_test_make_single_point_url() {
    let url = "http://s3.amazonaws.com/mapzen.valhalla{tilePath}";
    let tests = [
        (
            PointLL::new(-73.512_143, 40.646_556),
            "http://s3.amazonaws.com/mapzen.valhalla/N40/N40W074.hgt",
        ),
        (
            PointLL::new(-78.504_476, -0.212_297),
            "http://s3.amazonaws.com/mapzen.valhalla/S01/S01W079.hgt",
        ),
        (
            PointLL::new(152.967_888, -27.533_658),
            "http://s3.amazonaws.com/mapzen.valhalla/S28/S28E152.hgt",
        ),
        (
            PointLL::new(139.737_345, 35.628_096),
            "http://s3.amazonaws.com/mapzen.valhalla/N35/N35E139.hgt",
        ),
        (
            PointLL::new(4.898_484, 52.380_697),
            "http://s3.amazonaws.com/mapzen.valhalla/N52/N52E004.hgt",
        ),
    ];
    for (point, result) in tests {
        assert_eq!(
            result,
            make_single_point_url(url, &get_hgt_file_name(get_tile_index(&point)), "")
        );
    }
}
