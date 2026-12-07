//! Port of `src/thor/optimizer.cc` / `valhalla/thor/optimizer.h`: simulated annealing over the
//! location order of an optimized route (the first and last location stay fixed).
//!
//! The random numbers reproduce libstdc++: `std::mt19937_64` feeding
//! `std::uniform_real_distribution<float>` (`generate_canonical<float, 24>`), and the initial
//! tour is shuffled by `std::shuffle` with a randomly seeded `std::mt19937`.

use midgard::random::Mt19937;

use crate::pathalgorithm::{InterruptFn, Result};

/// `kCoolingRate`
pub const K_COOLING_RATE: f32 = 0.93;
const K_INTERRUPT_ITERATIONS_INTERVAL: u32 = 10000;

/// `std::mt19937_64`.
#[derive(Clone)]
pub struct Mt19937_64 {
    state: [u64; 312],
    index: usize,
}

impl std::fmt::Debug for Mt19937_64 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mt19937_64")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

impl Default for Mt19937_64 {
    fn default() -> Self {
        Self::new(Self::DEFAULT_SEED)
    }
}

impl Mt19937_64 {
    pub const DEFAULT_SEED: u64 = 5489;
    const N: usize = 312;
    const M: usize = 156;
    const MATRIX_A: u64 = 0xB502_6F5A_A966_19E9;
    const UPPER: u64 = 0xFFFF_FFFF_8000_0000;
    const LOWER: u64 = 0x0000_0000_7FFF_FFFF;

    #[must_use]
    pub fn new(seed: u64) -> Self {
        let mut g = Self {
            state: [0; 312],
            index: Self::N,
        };
        g.seed(seed);
        g
    }

    /// `seed(value)`
    pub fn seed(&mut self, seed: u64) {
        self.state[0] = seed;
        for i in 1..Self::N {
            let prev = self.state[i - 1];
            self.state[i] = 6_364_136_223_846_793_005u64
                .wrapping_mul(prev ^ (prev >> 62))
                .wrapping_add(i as u64);
        }
        self.index = Self::N;
    }

    fn twist(&mut self) {
        for i in 0..Self::N {
            let y = (self.state[i] & Self::UPPER) | (self.state[(i + 1) % Self::N] & Self::LOWER);
            let mut v = self.state[(i + Self::M) % Self::N] ^ (y >> 1);
            if y & 1 != 0 {
                v ^= Self::MATRIX_A;
            }
            self.state[i] = v;
        }
        self.index = 0;
    }

    /// `operator()`
    pub fn next_u64(&mut self) -> u64 {
        if self.index >= Self::N {
            self.twist();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= (y >> 29) & 0x5555_5555_5555_5555;
        y ^= (y << 17) & 0x71D6_7FFF_EDA6_0000;
        y ^= (y << 37) & 0xFFF7_EEE0_0000_0000;
        y ^= y >> 43;
        y
    }
}

/// libstdc++ `std::generate_canonical<float, 24>(mt19937_64)`: one 64-bit draw divided by 2^64.
fn generate_canonical_f32_64(g: &mut Mt19937_64) -> f32 {
    let sum = g.next_u64() as f32;
    let tmp = 18_446_744_073_709_551_616.0f32;
    let ret = sum / tmp;
    if ret >= 1.0 { 1.0f32.next_down() } else { ret }
}

/// libstdc++ `uniform_int_distribution` over a 32-bit engine for `[0, b]`: Lemire's
/// nearly-divisionless reduction (`_S_nd<uint64_t>`).
fn uniform_int_32(g: &mut Mt19937, b: u64) -> u64 {
    let urngrange = u64::from(u32::MAX);
    if urngrange > b {
        let range = (b + 1) as u32;
        let mut product = u64::from(g.next_u32()) * u64::from(range);
        let mut low = product as u32;
        if low < range {
            let threshold = range.wrapping_neg() % range;
            while low < threshold {
                product = u64::from(g.next_u32()) * u64::from(range);
                low = product as u32;
            }
        }
        product >> 32
    } else if urngrange < b {
        // upscaling
        let uerngrange = urngrange + 1;
        loop {
            let tmp = uerngrange * uniform_int_32(g, b / uerngrange);
            let ret = tmp.wrapping_add(u64::from(g.next_u32()));
            if !(ret > b || ret < tmp) {
                return ret;
            }
        }
    } else {
        u64::from(g.next_u32())
    }
}

/// libstdc++ `std::shuffle` with a `std::mt19937`.
fn shuffle(v: &mut [u32], g: &mut Mt19937) {
    let n = v.len();
    if n == 0 {
        return;
    }
    let urngrange = u64::from(u32::MAX);
    let urange = n as u64;
    if urngrange / urange >= urange {
        let mut i = 1usize;
        if urange.is_multiple_of(2) {
            let j = uniform_int_32(g, 1) as usize;
            v.swap(i, j);
            i += 1;
        }
        while i != n {
            let swap_range = i as u64 + 1;
            // __gen_two_uniform_ints(swap_range, swap_range + 1)
            let x = uniform_int_32(g, swap_range * (swap_range + 1) - 1);
            let (first, second) = (x / (swap_range + 1), x % (swap_range + 1));
            v.swap(i, first as usize);
            i += 1;
            v.swap(i, second as usize);
            i += 1;
        }
        return;
    }
    for i in 1..n {
        let j = uniform_int_32(g, i as u64) as usize;
        v.swap(i, j);
    }
}

/// `std::random_device` stand-in for seeding the initial shuffle.
fn random_device() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    h.finish() as u32
}

/// `AlterationType`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlterationType {
    Rotate,
    Reverse,
}

/// `TourAlteration`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TourAlteration {
    pub start: u32,
    pub mid: u32,
    pub end: u32,
    pub alt: AlterationType,
}

/// `thor::Optimizer`.
#[derive(Default)]
pub struct Optimizer {
    random_generator: Mt19937_64,
    ntry: u32,
    count: u32,
    attempts: u32,
    successes: u32,
    best_cost: f32,
    tour: Vec<u32>,
    best_tour: Vec<u32>,
    interrupt: Option<InterruptFn>,
    /// the `std::random_device` seed of the initial shuffle; random when `None`
    shuffle_seed: Option<u32>,
}

impl std::fmt::Debug for Optimizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Optimizer")
            .field("count", &self.count)
            .field("best_cost", &self.best_cost)
            .field("best_tour", &self.best_tour)
            .finish_non_exhaustive()
    }
}

impl Optimizer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `Seed`: seeds the annealing random numbers.
    pub fn seed(&mut self, seed: u32) {
        self.random_generator.seed(u64::from(seed));
    }

    /// Fixes the seed of the initial shuffle, which the C++ takes from `std::random_device`.
    pub fn set_shuffle_seed(&mut self, seed: Option<u32>) {
        self.shuffle_seed = seed;
    }

    /// `set_interrupt`
    pub fn set_interrupt(&mut self, interrupt: Option<InterruptFn>) {
        self.interrupt = interrupt;
    }

    /// `Solve`: the best order of `count` locations given the `count * count` cost matrix.
    pub fn solve(&mut self, count: u32, costs: &[f32]) -> Result<Vec<u32>> {
        self.count = count;
        if count < 2 {
            return Ok((0..count).collect());
        }
        if count == 2 {
            return Ok(vec![0, 1]);
        } else if count == 3 {
            return Ok(vec![0, 1, 2]);
        } else if count == 4 {
            let tour1 = vec![0, 1, 2, 3];
            let tour2 = vec![0, 2, 1, 3];
            return Ok(
                if self.tour_cost(costs, &tour1) < self.tour_cost(costs, &tour2) {
                    tour1
                } else {
                    tour2
                },
            );
        }

        self.create_random_tour();

        self.best_tour.clone_from(&self.tour);
        self.best_cost = self.tour_cost(costs, &self.tour);
        let mut temperature = self.best_cost / self.count as f32;

        self.ntry = 0;
        self.attempts = 400 * self.count;
        self.successes = 40 * self.count;
        for _ in 0..100 {
            if self.anneal(costs, temperature)? == 0 {
                break;
            }
            temperature *= K_COOLING_RATE;
        }

        tracing::debug!("Best tour cost = {} ntries = {}", self.best_cost, self.ntry);
        Ok(self.best_tour.clone())
    }

    /// `Anneal`
    fn anneal(&mut self, costs: &[f32], temperature: f32) -> Result<u32> {
        let mut success_count = 0u32;
        for i in 0..self.attempts {
            let alteration = self.get_tour_alteration();
            let diff = self.temperature_difference(costs, &alteration);
            self.ntry += 1;

            if diff < 0.0 || self.r01() < (-diff / temperature).exp() {
                let start = alteration.start as usize;
                let end = alteration.end as usize;
                if alteration.alt == AlterationType::Reverse {
                    self.tour[start..=end].reverse();
                } else {
                    let mid = alteration.mid as usize;
                    self.tour[start..=end].rotate_left(mid - start);
                }
                success_count += 1;

                let cost = self.tour_cost(costs, &self.tour);
                if cost < self.best_cost {
                    self.best_cost = cost;
                    self.best_tour.clone_from(&self.tour);
                }
            }
            if success_count >= self.successes {
                break;
            }
            if let Some(interrupt) = &self.interrupt
                && i % K_INTERRUPT_ITERATIONS_INTERVAL == 0
            {
                interrupt()?;
            }
        }
        Ok(success_count)
    }

    /// `CreateRandomTour`
    fn create_random_tour(&mut self) {
        self.tour.clear();
        for i in 1..self.count - 1 {
            self.tour.push(i);
        }
        let seed = self.shuffle_seed.unwrap_or_else(random_device);
        let mut g = Mt19937::new(seed);
        shuffle(&mut self.tour, &mut g);
        self.tour.insert(0, 0);
        self.tour.push(self.count - 1);
    }

    /// `GetTourAlteration`
    fn get_tour_alteration(&mut self) -> TourAlteration {
        let mut loc = [0u32; 3];
        loop {
            loc[0] = self.get_random_location();
            loc[1] = self.get_random_location();
            loc[2] = self.get_random_location();
            if loc[0] != loc[1] && loc[0] != loc[2] && loc[1] != loc[2] {
                break;
            }
        }
        loc.sort_unstable();
        let t = if self.r01() < 0.5 {
            AlterationType::Reverse
        } else {
            AlterationType::Rotate
        };
        TourAlteration {
            start: loc[0],
            mid: loc[1],
            end: loc[2],
            alt: t,
        }
    }

    /// `TemperatureDifference`
    fn temperature_difference(&self, costs: &[f32], alteration: &TourAlteration) -> f32 {
        let tour = &self.tour;
        let mut c = 0.0f32;
        let start = alteration.start as usize;
        let end = alteration.end as usize;
        if alteration.alt == AlterationType::Rotate {
            let mid = alteration.mid as usize;
            c -= self.cost(costs, tour[start - 1], tour[start]);
            c -= self.cost(costs, tour[end], tour[end + 1]);
            c -= self.cost(costs, tour[mid - 1], tour[mid]);

            c += self.cost(costs, tour[start - 1], tour[mid]);
            c += self.cost(costs, tour[end], tour[start]);
            c += self.cost(costs, tour[mid - 1], tour[end + 1]);
        } else {
            let mut i = start - 1;
            while i <= end {
                c -= self.cost(costs, tour[i], tour[i + 1]);
                i += 1;
            }

            c += self.cost(costs, tour[start - 1], tour[end]);
            c += self.cost(costs, tour[start], tour[end + 1]);
            let mut i = end;
            while i > start {
                c += self.cost(costs, tour[i], tour[i - 1]);
                i -= 1;
            }
        }
        c / self.count as f32
    }

    /// `TourCost`
    fn tour_cost(&self, costs: &[f32], tour: &[u32]) -> f32 {
        let mut c = 0.0f32;
        for i in 0..(self.count - 1) as usize {
            c += costs[(tour[i] * self.count + tour[i + 1]) as usize];
        }
        c
    }

    #[inline]
    fn cost(&self, costs: &[f32], loc1: u32, loc2: u32) -> f32 {
        costs[(loc1 * self.count + loc2) as usize]
    }

    /// `get_random_location`: in `[1, count - 2]`.
    fn get_random_location(&mut self) -> u32 {
        (self.r01() * (self.count - 2) as f32 + 1.0) as u32
    }

    /// `r01`: `uniform_real_distribution<float>{0, 1}`.
    fn r01(&mut self) -> f32 {
        generate_canonical_f32_64(&mut self.random_generator) * (1.0 - 0.0) + 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mt19937_64_reference() {
        // the C++ standard requires the 10000th draw of a default mt19937_64
        let mut g = Mt19937_64::default();
        let mut v = 0;
        for _ in 0..10000 {
            v = g.next_u64();
        }
        assert_eq!(v, 9_981_545_732_273_789_042);
    }

    #[test]
    fn shuffle_is_a_permutation() {
        for n in 0..20u32 {
            let mut v: Vec<u32> = (0..n).collect();
            let mut g = Mt19937::new(42);
            shuffle(&mut v, &mut g);
            let mut s = v.clone();
            s.sort_unstable();
            assert_eq!(s, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn uniform_int_in_range() {
        let mut g = Mt19937::new(7);
        for b in [0u64, 1, 2, 5, 100, 1 << 20] {
            for _ in 0..100 {
                assert!(uniform_int_32(&mut g, b) <= b);
            }
        }
    }
}
