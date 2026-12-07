//! Port of `test/optimizer.cc`.

use thor::optimizer::Optimizer;

fn try_optimizer(nlocs: u32, costs: &[f32], expected_order: &[u32]) {
    let mut optimizer = Optimizer::new();
    optimizer.seed(111_111);
    let order = optimizer.solve(nlocs, costs).unwrap();
    assert_eq!(order, expected_order);
}

const COSTS: [f32; 121] = [
    0.0, 3036.0, 707.0, 956.0, 318.0, 1934.0, 355.0, 1170.0, 1286.0, 3171.0, 2133.0, 2978.0, 0.0,
    2664.0, 3613.0, 3102.0, 2011.0, 3139.0, 3846.0, 1764.0, 2050.0, 1143.0, 638.0, 2638.0, 0.0,
    1295.0, 763.0, 1536.0, 800.0, 1528.0, 888.0, 2773.0, 1735.0, 940.0, 3457.0, 1281.0, 0.0, 582.0,
    2450.0, 630.0, 655.0, 1796.0, 3681.0, 2643.0, 357.0, 3037.0, 708.0, 637.0, 0.0, 1935.0, 47.0,
    851.0, 1286.0, 3171.0, 2133.0, 1839.0, 2004.0, 1525.0, 2480.0, 1963.0, 0.0, 2000.0, 2713.0,
    690.0, 2578.0, 1100.0, 387.0, 3066.0, 737.0, 715.0, 77.0, 1964.0, 0.0, 928.0, 1316.0, 3201.0,
    2163.0, 1129.0, 3803.0, 1537.0, 682.0, 769.0, 2707.0, 819.0, 0.0, 2052.0, 3230.0, 2899.0,
    1214.0, 1750.0, 900.0, 1849.0, 1338.0, 634.0, 1375.0, 2082.0, 0.0, 1907.0, 846.0, 3128.0,
    2036.0, 2814.0, 3763.0, 3252.0, 2549.0, 3290.0, 3228.0, 1914.0, 0.0, 2010.0, 2068.0, 1133.0,
    1754.0, 2704.0, 2193.0, 1102.0, 2230.0, 2937.0, 854.0, 2000.0, 0.0,
];

const EXPECTED: [u32; 11] = [0, 3, 7, 4, 6, 2, 8, 5, 9, 1, 10];

#[test]
fn optimizer_basic() {
    try_optimizer(11, &COSTS, &EXPECTED);
}

/// The annealing is seeded; only the initial shuffle is random in C++ (`std::random_device`).
/// With a fixed shuffle seed two runs are identical, and every start converges here.
#[test]
fn optimizer_deterministic_with_fixed_shuffle() {
    let run = |shuffle_seed| {
        let mut optimizer = Optimizer::new();
        optimizer.seed(111_111);
        optimizer.set_shuffle_seed(Some(shuffle_seed));
        optimizer.solve(11, &COSTS).unwrap()
    };
    for seed in [1, 2, 3, 12345] {
        assert_eq!(run(seed), run(seed));
        assert_eq!(run(seed), EXPECTED);
    }
}

#[test]
fn optimizer_trivial_counts() {
    let mut optimizer = Optimizer::new();
    assert_eq!(optimizer.solve(2, &[0.0; 4]).unwrap(), [0, 1]);
    assert_eq!(optimizer.solve(3, &[0.0; 9]).unwrap(), [0, 1, 2]);
    // 0 -> 2 -> 1 -> 3 is cheaper
    let mut costs = [10.0f32; 16];
    costs[2] = 1.0;
    costs[2 * 4 + 1] = 1.0;
    costs[4 + 3] = 1.0;
    assert_eq!(optimizer.solve(4, &costs).unwrap(), [0, 2, 1, 3]);
    // ties keep the second tour (`<` is strict)
    assert_eq!(optimizer.solve(4, &[1.0; 16]).unwrap(), [0, 2, 1, 3]);
}
