//! `std::mt19937` and the libstdc++/libc++ `uniform_real_distribution<float>` algorithm,
//! so seeded simulations (`simulate_gps`) reproduce the C++ sequences.

/// `std::mt19937`.
#[derive(Clone)]
pub struct Mt19937 {
    state: [u32; 624],
    index: usize,
}

impl Mt19937 {
    pub const DEFAULT_SEED: u32 = 5489;

    pub fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            let prev = state[i - 1];
            state[i] = 1_812_433_253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, index: 624 }
    }

    pub const fn min() -> u32 {
        0
    }

    pub const fn max() -> u32 {
        u32::MAX
    }

    fn twist(&mut self) {
        const UPPER: u32 = 0x8000_0000;
        const LOWER: u32 = 0x7fff_ffff;
        for i in 0..624 {
            let y = (self.state[i] & UPPER) | (self.state[(i + 1) % 624] & LOWER);
            let mut v = self.state[(i + 397) % 624] ^ (y >> 1);
            if y & 1 != 0 {
                v ^= 0x9908_b0df;
            }
            self.state[i] = v;
        }
        self.index = 0;
    }

    /// `operator()`
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            self.twist();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
}

/// `std::generate_canonical<float, 24>(mt19937)`: one draw divided by 2^32.
pub fn generate_canonical_f32(g: &mut Mt19937) -> f32 {
    let r = 4_294_967_296.0f32;
    let sum = g.next_u32() as f32;
    let ret = sum / r;
    if ret >= 1.0 { 1.0f32.next_down() } else { ret }
}

/// `std::generate_canonical<double, 53>(mt19937)`: two draws (libstdc++).
pub fn generate_canonical_f64(g: &mut Mt19937) -> f64 {
    let r = 4_294_967_296.0f64;
    let mut sum = 0.0f64;
    let mut tmp = 1.0f64;
    for _ in 0..2 {
        sum += f64::from(g.next_u32()) * tmp;
        tmp *= r;
    }
    let ret = sum / tmp;
    if ret >= 1.0 { 1.0f64.next_down() } else { ret }
}

/// `std::uniform_real_distribution<double>`.
#[derive(Debug, Clone, Copy)]
pub struct UniformRealDistributionF64 {
    a: f64,
    b: f64,
}

impl UniformRealDistributionF64 {
    pub fn new(a: f64, b: f64) -> Self {
        Self { a, b }
    }

    pub fn sample(&self, g: &mut Mt19937) -> f64 {
        generate_canonical_f64(g) * (self.b - self.a) + self.a
    }
}

/// `std::uniform_real_distribution<float>`.
#[derive(Debug, Clone, Copy)]
pub struct UniformRealDistributionF32 {
    a: f32,
    b: f32,
}

impl UniformRealDistributionF32 {
    pub fn new(a: f32, b: f32) -> Self {
        Self { a, b }
    }

    pub fn sample(&self, g: &mut Mt19937) -> f32 {
        generate_canonical_f32(g) * (self.b - self.a) + self.a
    }
}
