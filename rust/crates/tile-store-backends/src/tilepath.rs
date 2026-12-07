//! Tile path helpers: `GraphTile::FileSuffix`, `GraphId::FromTilePath`, `make_single_point_url`
//! and skadi's `get_hgt_file_name`.

use crate::provisional::{GraphId, LEVEL_TILE_COUNTS, MAX_LEVEL, StoreError};

pub const TILE_PATH_PATTERN: &str = "{tilePath}";

fn digits_for_level(level: u32) -> usize {
    let max_id = LEVEL_TILE_COUNTS[level as usize] - 1;
    let mut len = max_id.max(1).ilog10() as usize + 1;
    if !len.is_multiple_of(3) {
        len += 3 - len % 3;
    }
    len
}

/// Port of `GraphTile::FileSuffix` (`src/baldr/graphtile.cc`).
///
/// # Errors
/// Invalid level or tile id.
pub fn file_suffix(id: GraphId, suffix: &str) -> Result<String, StoreError> {
    let level = id.level();
    if level > u32::from(MAX_LEVEL) {
        return Err(StoreError::Config(format!(
            "Could not compute FileSuffix for GraphId with invalid level: {id}"
        )));
    }
    let max_id = LEVEL_TILE_COUNTS[level as usize] - 1;
    if id.tileid() > max_id {
        return Err(StoreError::Config(format!(
            "Could not compute FileSuffix for GraphId with invalid tile id:{id}"
        )));
    }
    let width = digits_for_level(level);
    let digits = format!("{:0width$}", id.tileid());
    let mut out = level.to_string();
    for chunk in digits.as_bytes().chunks(3) {
        out.push('/');
        // chunks of ASCII digits are valid UTF-8
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
    }
    out.push_str(suffix);
    Ok(out)
}

fn invalid(path: &str) -> StoreError {
    StoreError::Config(format!("Invalid tile path: {path}"))
}

/// Port of `GraphId::FromTilePath` (`src/baldr/graphid.cc`), including its quirks: only the
/// trailing `level/ddd/ddd...` part is parsed and anything before the level is ignored.
///
/// # Errors
/// The path is not a tile path.
pub fn from_tile_path(path: &str) -> Result<GraphId, StoreError> {
    let fname = path.replace('\\', "/");
    let b = fname.as_bytes();
    let is_digit_or_slash = |c: u8| c == b'/' || c.is_ascii_digit();
    let Some(mut pos) = fname.rfind('/') else {
        return Err(invalid(&fname));
    };
    while pos < b.len() && is_digit_or_slash(b[pos]) {
        pos += 1;
    }
    if pos != b.len() && b[pos] != b'.' {
        return Err(invalid(&fname));
    }

    let mut groups: Vec<u32> = Vec::new();
    let mut last = pos;
    let mut found_level = false;
    while pos > 0 {
        pos -= 1;
        let c = b[pos];
        if !c.is_ascii_digit() {
            return Err(invalid(&fname));
        }
        if pos == 0 || b[pos - 1] == b'/' {
            let dist = last - pos;
            if dist != 3 && dist != 1 {
                return Err(invalid(&fname));
            }
            let value: u32 = fname[pos..last].parse().map_err(|_| invalid(&fname))?;
            groups.push(value);
            if dist == 1 {
                found_level = true;
                break;
            }
            if pos == 0 {
                break;
            }
            pos -= 1;
            last = pos;
        }
    }
    if !found_level {
        return Err(invalid(&fname));
    }
    let level = groups.pop().ok_or_else(|| invalid(&fname))?;
    if level > u32::from(MAX_LEVEL) {
        return Err(invalid(&fname));
    }
    if groups.len() != digits_for_level(level) / 3 {
        return Err(invalid(&fname));
    }
    let mut id: u64 = 0;
    let mut mult: u64 = 1;
    for g in &groups {
        id += u64::from(*g) * mult;
        mult *= 1000;
    }
    if id > u64::from(LEVEL_TILE_COUNTS[level as usize] - 1) {
        return Err(invalid(&fname));
    }
    // bounded by LEVEL_TILE_COUNTS above
    #[allow(clippy::cast_possible_truncation)]
    Ok(GraphId::new(id as u32, level, 0))
}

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
        for (level, &count) in LEVEL_TILE_COUNTS.iter().enumerate() {
            for tile in [0, 1, count / 2, count - 1] {
                let id = GraphId::new(tile, u32::try_from(level).unwrap(), 0);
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
