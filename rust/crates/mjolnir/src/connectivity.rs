//! Logic of `src/mjolnir/valhalla_build_connectivity.cc`: per level, a GeoJSON of the connected
//! regions and a PPM image colouring each tile by region.

use std::collections::HashMap;
use std::path::Path;

use baldr::TileHierarchy;
use graph_reader::ConnectivityMap;

use crate::error::{MjolnirError, Result};

/// glibc `rand()` with the default seed (1): the `TYPE_3` additive feedback generator.
#[derive(Debug, Clone)]
pub struct GlibcRand {
    r: Vec<i32>,
    i: usize,
}

impl Default for GlibcRand {
    fn default() -> Self {
        Self::new(1)
    }
}

impl GlibcRand {
    /// `srand(seed)`.
    pub fn new(seed: u32) -> Self {
        let mut r = vec![0i32; 34];
        r[0] = if seed == 0 { 1 } else { seed as i32 };
        for i in 1..31 {
            let hi = i64::from(r[i - 1]) / 127_773;
            let lo = i64::from(r[i - 1]) % 127_773;
            let mut word = 16_807 * lo - 2_836 * hi;
            if word < 0 {
                word += 2_147_483_647;
            }
            r[i] = word as i32;
        }
        for i in 31..34 {
            r[i] = r[i - 31];
        }
        let mut g = Self { r, i: 34 };
        for _ in 0..310 {
            g.next_raw();
        }
        g
    }

    fn next_raw(&mut self) -> u32 {
        let v = self.r[self.i - 31].wrapping_add(self.r[self.i - 3]);
        self.r.push(v);
        self.i += 1;
        // keep the window bounded
        if self.r.len() > 4096 {
            let drop = self.r.len() - 34;
            self.r.drain(..drop);
            self.i = self.r.len();
        }
        (v as u32) >> 1
    }

    /// `rand()`: a value in `0..=RAND_MAX`.
    pub fn rand(&mut self) -> i32 {
        self.next_raw() as i32
    }
}

/// Writes `connectivity<level>.geojson` and `connectivity<level>.ppm` into `out_dir` for every
/// level with data.
///
/// New region colours come from glibc `rand() % 200` (unseeded); the three calls per colour are
/// taken blue, green, red, which is the right-to-left argument evaluation GCC uses for
/// `RGB(rand() % 200, rand() % 200, rand() % 200)`.
pub fn build_connectivity(config: &config::Config, out_dir: &Path) -> Result<()> {
    let map = ConnectivityMap::from_config(&config.get_child("mjolnir")?)
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let levels = TileHierarchy::levels();
    let transit_level = u32::from(levels.last().expect("levels").level) + 1;
    let mut rng = GlibcRand::default();
    for level in 0..=transit_level {
        if !map.has_data(level) {
            continue;
        }
        let geojson = map
            .to_geojson(level)
            .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
        let gpath = out_dir.join(format!("connectivity{level}.geojson"));
        std::fs::write(&gpath, geojson)
            .map_err(|e| MjolnirError::io(gpath.display().to_string(), e))?;

        let image = map
            .to_image(level)
            .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
        let tiles = if level == transit_level {
            &levels.last().expect("levels").tiles
        } else {
            &levels[level as usize].tiles
        };
        let (width, height) = (tiles.ncolumns(), tiles.nrows());
        let mut colormap: HashMap<usize, [u8; 3]> = HashMap::new();
        colormap.insert(0, [255, 255, 255]);
        let mut ppm = Vec::with_capacity(image.len() * 3);
        for c in image {
            let color = *colormap.entry(c).or_insert_with(|| {
                let b = (rng.rand() % 200) as u8;
                let g = (rng.rand() % 200) as u8;
                let r = (rng.rand() % 200) as u8;
                [r, g, b]
            });
            ppm.extend_from_slice(&color);
        }
        let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
        out.extend_from_slice(&ppm);
        let ppath = out_dir.join(format!("connectivity{level}.ppm"));
        std::fs::write(&ppath, out)
            .map_err(|e| MjolnirError::io(ppath.display().to_string(), e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::GlibcRand;

    #[test]
    fn glibc_rand_default_sequence() {
        // first values of glibc rand() without srand
        let mut g = GlibcRand::default();
        let v: Vec<i32> = (0..5).map(|_| g.rand()).collect();
        assert_eq!(
            v,
            vec![
                1_804_289_383,
                846_930_886,
                1_681_692_777,
                1_714_636_915,
                1_957_747_793
            ]
        );
    }
}
