//! Tile URL helpers: `make_single_point_url` and skadi's `get_hgt_file_name`.

pub use baldr::graph_tile::K_TILE_PATH_PATTERN as TILE_PATH_PATTERN;

/// Port of `make_single_point_url`: substitutes the first `{tilePath}` with `remote_path + fname`.
#[must_use]
pub fn make_single_point_url(tile_url: &str, fname: &str, remote_path: &str) -> String {
    match tile_url.find(TILE_PATH_PATTERN) {
        Some(p) => format!(
            "{}{remote_path}{fname}{}",
            &tile_url[..p],
            &tile_url[p + TILE_PATH_PATTERN.len()..]
        ),
        None => format!("{tile_url}{remote_path}{fname}"),
    }
}

/// skadi tile index for a lat/lon cell (`sample::get_tile_index`).
#[must_use]
pub fn hgt_tile_index(lat: i16, lon: i16) -> u16 {
    // lat in [-90, 89], lon in [-180, 179] keep the result below 64800
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let v = ((i32::from(lat) + 90) * 360 + (i32::from(lon) + 180)) as u16;
    v
}

/// Port of `skadi::get_hgt_file_name` taking the cell's south-west corner, e.g. `/N40/N40W074.hgt`.
#[must_use]
pub fn hgt_file_name(lat: i16, lon: i16) -> String {
    let index = hgt_tile_index(lat, lon);
    let x = i32::from(index % 360) - 180;
    let y = i32::from(index / 360) - 90;
    let ns = if y < 0 { 'S' } else { 'N' };
    let ew = if x < 0 { 'W' } else { 'E' };
    let lat_part = format!("{ns}{:02}", y.abs());
    format!("/{lat_part}/{lat_part}{ew}{:03}.hgt", x.abs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_suffix;
    use baldr::{GraphId, TileHierarchy};

    fn from_tile_path(p: &str) -> baldr::Result<GraphId> {
        GraphId::from_tile_path(p)
    }

    #[test]
    fn file_suffix_matches_cpp() {
        assert_eq!(
            file_suffix(GraphId::new(756_425, 2, 0), ".gph").unwrap(),
            "2/000/756/425.gph"
        );
        assert_eq!(
            file_suffix(GraphId::new(2, 0, 0), ".gph").unwrap(),
            "0/000/002.gph"
        );
        assert_eq!(
            file_suffix(GraphId::new(64799, 1, 0), "").unwrap(),
            "1/064/799"
        );
        assert_eq!(
            file_suffix(GraphId::new(818_660, 3, 9), ".gph.gz").unwrap(),
            "3/000/818/660.gph.gz"
        );
        assert!(file_suffix(GraphId::new(4050, 0, 0), ".gph").is_err());
        assert!(file_suffix(GraphId::new(1, 4, 0), ".gph").is_err());
    }

    #[test]
    fn from_tile_path_matches_cpp() {
        assert_eq!(
            from_tile_path("2/000/756/425.gph").unwrap(),
            GraphId::new(756_425, 2, 0)
        );
        assert_eq!(
            from_tile_path("/a/b/tiles/1/051/305.gph").unwrap(),
            GraphId::new(51305, 1, 0)
        );
        assert_eq!(
            from_tile_path("0/003/196.gph.gz").unwrap(),
            GraphId::new(3196, 0, 0)
        );
        assert_eq!(
            from_tile_path("3/000/818/660").unwrap(),
            GraphId::new(818_660, 3, 0)
        );
        for bad in [
            "index.bin",
            "2/000/756/425x.gph",
            "12/000/756/425.gph",
            "2/00/756/425.gph",
            "2/756/425.gph",
            "4/000/756/425.gph",
            "0/004/050.gph",
            "000/756/425.gph",
            "/",
            "a/",
            "2/000/756/42a.gph",
        ] {
            assert!(from_tile_path(bad).is_err(), "{bad}");
        }
        // round trip on every level boundary
        for level in 0..=TileHierarchy::get_max_level() {
            let count = TileHierarchy::get_tiling(level).unwrap().max_tile_id() + 1;
            for tile in [0, 1, count / 2, count - 1] {
                let id = GraphId::new(tile, u32::from(level), 0);
                assert_eq!(
                    from_tile_path(&file_suffix(id, ".gph").unwrap()).unwrap(),
                    id
                );
            }
        }
    }

    // test/curl_tilegetter.cc
    #[test]
    fn single_point_url_hgt() {
        let url = "http://s3.amazonaws.com/mapzen.valhalla{tilePath}";
        let cases = [
            (
                -73.512_143_f64,
                40.646_556_f64,
                "http://s3.amazonaws.com/mapzen.valhalla/N40/N40W074.hgt",
            ),
            (
                -78.504_476,
                -0.212_297,
                "http://s3.amazonaws.com/mapzen.valhalla/S01/S01W079.hgt",
            ),
            (
                152.967_888,
                -27.533_658,
                "http://s3.amazonaws.com/mapzen.valhalla/S28/S28E152.hgt",
            ),
            (
                139.737_345,
                35.628_096,
                "http://s3.amazonaws.com/mapzen.valhalla/N35/N35E139.hgt",
            ),
            (
                4.898_484,
                52.380_697,
                "http://s3.amazonaws.com/mapzen.valhalla/N52/N52E004.hgt",
            ),
        ];
        for (lon, lat, want) in cases {
            #[allow(clippy::cast_possible_truncation)]
            let name = hgt_file_name(lat.floor() as i16, lon.floor() as i16);
            assert_eq!(make_single_point_url(url, &name, ""), want);
        }
        assert_eq!(
            make_single_point_url("h/{tilePath}?a=b", "2/000/000/001.gph", "x/"),
            "h/x/2/000/000/001.gph?a=b"
        );
    }
}
