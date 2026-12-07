//! `baldr::connectivity_map_t` (`valhalla/baldr/connectivity_map.h`,
//! `src/baldr/connectivity_map.cc`): colours each level's tiles by which ones touch, so loki can
//! reject locations in regions that cannot reach each other.
//!
//! Region colours and the feature order of [`ConnectivityMap::to_geojson`] follow from hash map
//! iteration in C++ and are unspecified there; here regions are visited in tile id order.

use std::collections::{HashMap, HashSet};

use baldr::{GraphId, TileHierarchy, TileLevel};
use json::{Array, Fixed, Map, Value};
use midgard::distanceapproximator::DistanceApproximator;
use midgard::random::Mt19937;
use midgard::{AABB2, PointLL, Tiles};

use crate::error::ReaderError;
use crate::reader::GraphReader;

/// `std::uniform_int_distribution<int>(a, b)` over `std::mt19937` as libstdc++ implements it
/// (Lemire's nearly divisionless method for a 32-bit generator).
fn uniform_int(g: &mut Mt19937, a: i32, b: i32) -> i32 {
    let range = (b - a) as u32 + 1;
    let mut product = u64::from(g.next_u32()) * u64::from(range);
    let mut low = product as u32;
    if low < range {
        let threshold = range.wrapping_neg() % range;
        while low < threshold {
            product = u64::from(g.next_u32()) * u64::from(range);
            low = product as u32;
        }
    }
    a + (product >> 32) as i32
}

fn to_properties(id: u64, color: &str) -> Map {
    json::map([
        ("fill", Value::from(color)),
        ("stroke", Value::from("white")),
        ("stroke-width", Value::from(1u64)),
        (
            "fill-opacity",
            Value::Fixed(Fixed {
                value: 0.8,
                precision: 1,
            }),
        ),
        ("id", Value::from(id)),
    ])
}

fn to_geometry(polygon: &[Vec<PointLL>]) -> Map {
    let coords: Array = polygon
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|c| {
                    Value::Array(json::array([
                        Value::Fixed(Fixed {
                            value: c.lng(),
                            precision: 6,
                        }),
                        Value::Fixed(Fixed {
                            value: c.lat(),
                            precision: 6,
                        }),
                    ]))
                })
                .collect::<Array>()
        })
        .map(Value::Array)
        .collect();
    json::map([
        ("type", Value::from("Polygon")),
        ("coordinates", Value::Array(coords)),
    ])
}

/// `connectivity_map_t`.
#[derive(Debug, Clone, Default)]
pub struct ConnectivityMap {
    transit_level: u32,
    /// level -> tile id -> colour
    colors: HashMap<u32, HashMap<u32, usize>>,
}

impl ConnectivityMap {
    /// `connectivity_map_t(pt)`: builds a reader for the `mjolnir` config.
    ///
    /// # Errors
    /// The reader cannot be built.
    pub fn from_config(mjolnir: &config::Config) -> Result<Self, ReaderError> {
        Ok(Self::new(&GraphReader::new(mjolnir)?))
    }

    /// `connectivity_map_t(pt, graph_reader)`.
    #[must_use]
    pub fn new(reader: &GraphReader) -> Self {
        let transit_level = u32::from(TileHierarchy::get_transit_level().level);
        // the only land connection between north and south america (darien) has no passable
        // ways and no ferries
        let not_neighbors: HashMap<u32, u32> = [
            (563_449, 563_450),
            (563_450, 563_451),
            (563_451, 564_891),
            (564_891, 564_892),
            (566_331, 566_332),
        ]
        .into_iter()
        .collect();

        let mut colors: HashMap<u32, HashMap<u32, usize>> = HashMap::new();
        for t in reader.get_tile_set() {
            colors
                .entry(t.level())
                .or_default()
                .entry(t.tileid())
                .or_insert(0);
        }
        let none = HashMap::new();
        for (&level, level_colors) in &mut colors {
            if level == transit_level {
                TileHierarchy::get_transit_level()
                    .tiles
                    .color_map(level_colors, &not_neighbors);
            } else if let Some(l) = TileHierarchy::levels().get(level as usize) {
                l.tiles.color_map(
                    level_colors,
                    if level == 2 { &not_neighbors } else { &none },
                );
            }
        }
        Self {
            transit_level,
            colors,
        }
    }

    /// `level_color_exists`.
    #[must_use]
    pub fn level_color_exists(&self, level: u32) -> bool {
        self.colors.contains_key(&level)
    }

    /// `has_data`: the level has at least one tile.
    #[must_use]
    pub fn has_data(&self, level: u32) -> bool {
        self.colors.get(&level).is_some_and(|c| !c.is_empty())
    }

    /// `get_color`: 0 for unknown tiles.
    #[must_use]
    pub fn get_color(&self, id: GraphId) -> usize {
        self.colors
            .get(&id.level())
            .and_then(|l| l.get(&id.tileid()))
            .copied()
            .unwrap_or(0)
    }

    /// `get_colors`: the colours of the tiles within `radius` meters of each correlated edge of
    /// `location`.
    #[must_use]
    pub fn get_colors(
        &self,
        hierarchy_level: &TileLevel,
        location: &proto::Location,
        radius: f32,
    ) -> HashSet<usize> {
        let mut result = HashSet::new();
        let Some(level) = self.colors.get(&u32::from(hierarchy_level.level)) else {
            return result;
        };
        let Some(corr) = location.correlation.as_ref() else {
            return result;
        };
        for edge in corr.edges.iter().chain(corr.filtered_edges.iter()) {
            let (lat, lng) = edge.ll.as_ref().map_or((0.0, 0.0), |ll| {
                let lat = match ll.has_lat {
                    Some(proto::lat_lng::HasLat::Lat(v)) => v,
                    None => 0.0,
                };
                let lng = match ll.has_lng {
                    Some(proto::lat_lng::HasLng::Lng(v)) => v,
                    None => 0.0,
                };
                (lat, lng)
            });
            let ll = PointLL::new(lng, lat);
            let latdeg = f64::from(radius / midgard::constants::K_METERS_PER_DEGREE_LAT as f32);
            let lngdeg =
                f64::from(radius) / DistanceApproximator::<f64>::meters_per_lng_degree(ll.lat());
            let bbox = AABB2::new(
                ll.lng() - lngdeg,
                ll.lat() - latdeg,
                ll.lng() + lngdeg,
                ll.lat() + latdeg,
            );
            for id in hierarchy_level.tiles.tile_list(&bbox) {
                if let Some(&c) = u32::try_from(id).ok().and_then(|id| level.get(&id)) {
                    result.insert(c);
                }
            }
        }
        result
    }

    fn level_tiles(&self, hierarchy_level: u32) -> Result<&'static Tiles<PointLL>, ReaderError> {
        if hierarchy_level > self.transit_level {
            return Err(ReaderError::runtime("hierarchy level not found"));
        }
        if hierarchy_level == self.transit_level {
            return Ok(&TileHierarchy::get_transit_level().tiles);
        }
        TileHierarchy::levels()
            .get(hierarchy_level as usize)
            .map(|l| &l.tiles)
            .ok_or_else(|| ReaderError::runtime("hierarchy level not found"))
    }

    /// `to_geojson`: one polygon per connected region of the level, largest regions first.
    ///
    /// # Errors
    /// "hierarchy level not found" past the transit level, or a region whose boundary cannot be
    /// traced.
    pub fn to_geojson(&self, hierarchy_level: u32) -> Result<String, ReaderError> {
        let tiles = self.level_tiles(hierarchy_level)?;

        // colour -> tiles of that region
        let mut regions: HashMap<usize, HashSet<u32>> = HashMap::new();
        if let Some(level) = self.colors.get(&hierarchy_level) {
            let mut ids: Vec<(&u32, &usize)> = level.iter().collect();
            ids.sort_unstable();
            for (&tile, &color) in ids {
                regions.entry(color).or_default().insert(tile);
            }
        }

        // biggest regions first; equal sizes by colour
        let mut arities: Vec<(usize, usize)> = regions.iter().map(|(&c, r)| (r.len(), c)).collect();
        arities.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

        let mut boundaries: HashMap<usize, Vec<Vec<PointLL>>> = HashMap::new();
        for &(_, color) in &arities {
            let boundary = midgard::util::to_boundary(&regions[&color], tiles)
                .map_err(|e| ReaderError::runtime(e.to_string()))?;
            boundaries.insert(color, boundary);
        }

        let mut generator = Mt19937::new(17);
        let mut features = Array::new();
        for &(_, color) in &arities {
            let hex = format!(
                "#{:x}{:x}{:x}",
                uniform_int(&mut generator, 64, 192),
                uniform_int(&mut generator, 64, 192),
                uniform_int(&mut generator, 64, 192)
            );
            features.push(Value::Map(json::map([
                ("type", Value::from("Feature")),
                ("geometry", Value::Map(to_geometry(&boundaries[&color]))),
                ("properties", Value::Map(to_properties(color as u64, &hex))),
            ])));
        }
        let fc = json::map([
            ("type", Value::from("FeatureCollection")),
            ("features", Value::Array(features)),
        ]);
        Ok(Value::Map(fc).to_string())
    }

    /// `to_image`: the colour of every tile of the level, row by row.
    ///
    /// # Errors
    /// "hierarchy level not found" past the transit level.
    pub fn to_image(&self, hierarchy_level: u32) -> Result<Vec<usize>, ReaderError> {
        let level_tiles = self.level_tiles(hierarchy_level)?;
        let n = (level_tiles.nrows() as usize) * (level_tiles.ncolumns() as usize);
        let mut tiles = vec![0usize; n];
        if let Some(level) = self.colors.get(&hierarchy_level) {
            for (i, t) in tiles.iter_mut().enumerate() {
                if let Some(&c) = u32::try_from(i).ok().and_then(|i| level.get(&i)) {
                    *t = c;
                }
            }
        }
        Ok(tiles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_int_stays_in_range_and_is_deterministic() {
        let mut g = Mt19937::new(17);
        let a: Vec<i32> = (0..300).map(|_| uniform_int(&mut g, 64, 192)).collect();
        assert!(a.iter().all(|v| (64..=192).contains(v)));
        let mut g = Mt19937::new(17);
        let b: Vec<i32> = (0..300).map(|_| uniform_int(&mut g, 64, 192)).collect();
        assert_eq!(a, b);
        // std::mt19937(17)() == 1265576559; 1265576559 * 129 >> 32 == 38
        let mut g = Mt19937::new(17);
        assert_eq!(g.clone().next_u32(), 1_265_576_559);
        assert_eq!(uniform_int(&mut g, 64, 192), 64 + 38);
    }
}
