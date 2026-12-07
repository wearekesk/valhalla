//! `src/tyr/route_summary_cache.{h,cc}`: per route/leg summaries made of the longest named
//! segments, computed on demand and cached.

use proto::DirectionsRoute;

#[derive(Debug, Clone)]
struct NamedSegment {
    name: String,
    index: u32,
    distance: f32,
}

/// `route_summary_cache`
#[derive(Debug, Clone)]
pub struct RouteSummaryCache {
    // routes -> legs -> named segments by descending distance
    route_leg_segs_by_dist: Vec<Vec<Vec<NamedSegment>>>,
    // routes -> legs -> summary of n + 1 named segments; empty means not computed yet
    cache: Vec<Vec<Vec<String>>>,
    hits: u32,
    misses: u32,
}

impl RouteSummaryCache {
    #[must_use]
    pub fn new(routes: &[DirectionsRoute]) -> Self {
        let mut route_leg_segs_by_dist = Vec::with_capacity(routes.len());
        for route in routes {
            let mut leg_segs_by_dist = Vec::with_capacity(route.legs.len());
            for leg in &route.legs {
                // the same road can be entered many times: sum its lengths
                let mut segs: Vec<NamedSegment> = Vec::with_capacity(leg.maneuver.len());
                for (maneuver_index, maneuver) in (0u32..).zip(&leg.maneuver) {
                    if let Some(street) = maneuver.street_name.first() {
                        if let Some(seg) = segs.iter_mut().find(|s| s.name == street.value) {
                            seg.distance += maneuver.length;
                        } else {
                            segs.push(NamedSegment {
                                name: street.value.clone(),
                                index: maneuver_index,
                                distance: maneuver.length,
                            });
                        }
                    }
                }
                segs.sort_by(|a, b| b.distance.total_cmp(&a.distance));
                leg_segs_by_dist.push(segs);
            }
            route_leg_segs_by_dist.push(leg_segs_by_dist);
        }

        let cache = route_leg_segs_by_dist
            .iter()
            .map(|legs| {
                legs.iter()
                    .map(|segs| vec![String::new(); segs.len()])
                    .collect()
            })
            .collect();

        Self {
            route_leg_segs_by_dist,
            cache,
            hits: 0,
            misses: 0,
        }
    }

    #[must_use]
    pub fn num_named_segments_for_route_leg(&self, route_idx: usize, leg_idx: usize) -> usize {
        self.route_leg_segs_by_dist
            .get(route_idx)
            .and_then(|legs| legs.get(leg_idx))
            .map_or(0, Vec::len)
    }

    /// The summary of the `num_named_segs` longest named segments in maneuver order.
    pub fn get_n_segment_summary(
        &mut self,
        route_idx: usize,
        leg_idx: usize,
        num_named_segs: usize,
    ) -> String {
        if route_idx >= self.cache.len()
            || leg_idx >= self.cache[route_idx].len()
            || num_named_segs == 0
        {
            return String::new();
        }
        let n = num_named_segs - 1;
        if n >= self.cache[route_idx][leg_idx].len() {
            return String::new();
        }

        if self.cache[route_idx][leg_idx][n].is_empty() {
            let mut segs: Vec<&NamedSegment> = self.route_leg_segs_by_dist[route_idx][leg_idx]
                [..num_named_segs]
                .iter()
                .collect();
            segs.sort_by_key(|s| s.index);
            let summary = segs
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            self.misses += 1;
            self.cache[route_idx][leg_idx][n] = summary;
        } else {
            self.hits += 1;
        }
        self.cache[route_idx][leg_idx][n].clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::directions_leg::Maneuver;
    use proto::{DirectionsLeg, StreetName};

    fn maneuver(name: &str, length: f32) -> Maneuver {
        Maneuver {
            street_name: vec![StreetName {
                value: name.into(),
                ..Default::default()
            }],
            length,
            ..Default::default()
        }
    }

    #[test]
    fn summaries_by_longest_segments_in_maneuver_order() {
        let leg = DirectionsLeg {
            maneuver: vec![
                maneuver("R0", 8.8),
                maneuver("R1", 5.5),
                maneuver("R2", 10.0),
                maneuver("R3", 9.0),
            ],
            ..Default::default()
        };
        let routes = vec![DirectionsRoute { legs: vec![leg] }];
        let mut cache = RouteSummaryCache::new(&routes);
        assert_eq!(cache.num_named_segments_for_route_leg(0, 0), 4);
        assert_eq!(cache.get_n_segment_summary(0, 0, 1), "R2");
        assert_eq!(cache.get_n_segment_summary(0, 0, 2), "R2, R3");
        assert_eq!(cache.get_n_segment_summary(0, 0, 3), "R0, R2, R3");
        assert_eq!(cache.get_n_segment_summary(0, 0, 4), "R0, R1, R2, R3");
        assert_eq!(cache.get_n_segment_summary(0, 0, 5), "");
        assert_eq!(cache.get_n_segment_summary(0, 0, 2), "R2, R3");
        assert_eq!((cache.hits, cache.misses), (1, 4));
    }
}
