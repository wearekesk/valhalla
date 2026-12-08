//! Port of `test/viterbi_search.cc`: Viterbi vs naive search, and top-k against brute force.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::items_after_statements,
    clippy::default_trait_access,
    clippy::needless_pass_by_value,
    clippy::redundant_closure_for_method_calls,
    clippy::assert_is_empty,
    dead_code
)]

use std::collections::HashMap;
use std::sync::Arc;

use meili::stateid::StateId;
use meili::topk_search::TopKSearch;
use meili::viterbi_search::{
    IViterbiSearch, NaiveViterbiSearch, Predecessors, ViterbiSearch, search_path_vs,
};
use midgard::random::Mt19937;

#[derive(Debug, Clone)]
struct State {
    emission_cost: f32,
    transition_costs: HashMap<u32, f32>,
}

type Column = Vec<State>;

/// `std::uniform_int_distribution` over `std::mt19937` as libstdc++ implements it.
fn uniform_int(g: &mut Mt19937, a: i64, b: i64) -> i64 {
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
    a + (product >> 32) as i64
}

/// The C++ test seeds three generators with the clock.
struct Generators {
    transition: Mt19937,
    emission: Mt19937,
    count: Mt19937,
}

impl Generators {
    fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(5489, |d| d.as_nanos() as u32);
        Self {
            transition: Mt19937::new(seed),
            emission: Mt19937::new(seed),
            count: Mt19937::new(seed),
        }
    }
}

fn generate_column(
    g: &mut Generators,
    num_states: usize,
    transition: (i64, i64),
    emission: (i64, i64),
    next_column: &Column,
) -> Column {
    (0..num_states)
        .map(|_| {
            let emission_cost = uniform_int(&mut g.emission, emission.0, emission.1) as f32;
            let transition_costs = (0..next_column.len() as u32)
                .map(|idx| {
                    (
                        idx,
                        uniform_int(&mut g.transition, transition.0, transition.1) as f32,
                    )
                })
                .collect();
            State {
                emission_cost,
                transition_costs,
            }
        })
        .collect()
}

fn generate_column_counts(
    g: &mut Generators,
    column_length: usize,
    counts: (i64, i64),
) -> Vec<usize> {
    (0..column_length)
        .map(|_| uniform_int(&mut g.count, counts.0, counts.1) as usize)
        .collect()
}

fn generate_columns(
    g: &mut Generators,
    transition: (i64, i64),
    emission: (i64, i64),
    column_counts: &[usize],
) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    for &count in column_counts {
        let next = columns.last().cloned().unwrap_or_default();
        let column = generate_column(g, count, transition, emission, &next);
        columns.push(column);
    }
    columns.reverse();
    columns
}

fn add_columns(vs: &mut dyn IViterbiSearch, columns: &[Column]) {
    for (time, column) in columns.iter().enumerate() {
        for idx in 0..column.len() as u32 {
            let stateid = StateId::new(time as u32, idx);
            assert!(vs.add_state_id(stateid), "{time}/{idx} must be added");
            assert!(vs.has_state_id(stateid), "must contain it");
        }
    }
}

/// `test_viterbi_search`. The C++ `SimpleNaiveViterbiSearch`/`SimpleViterbiSearch` hide the
/// non-virtual `EmissionCost`/`TransitionCost`, so both searches actually run with the
/// default models (emission 0, transition 1); so do these.
fn test_viterbi_search(columns: &[Column]) {
    let mut na = NaiveViterbiSearch::<false>::default();
    add_columns(&mut na, columns);
    let mut vs = ViterbiSearch::default();
    add_columns(&mut vs, columns);

    for time in 0..columns.len() as u32 {
        let na_winner = na.search_winner(time);
        let vs_winner = vs.search_winner(time);
        if na_winner.is_valid() {
            assert!(vs_winner.is_valid(), "both winners should be valid");
            assert_eq!(na_winner.time(), time, "time should be matched");
            assert_eq!(vs_winner.time(), time, "time should be matched");
            assert_eq!(
                na.accumulated_cost(na_winner),
                vs.accumulated_cost(vs_winner),
                "costs should be both optimal"
            );
        } else {
            assert!(!vs_winner.is_valid(), "both winners should not be found");
        }
    }
}

#[test]
fn viterbi_search_test_viterbi_search() {
    let mut g = Generators::new();
    let cases: [((i64, i64), (i64, i64), usize, (i64, i64)); 6] = [
        ((-10, 30), (-10, 30), 5, (1, 3)),
        ((0, 50), (0, 100), 1000, (1, 100)),
        ((-50, 10), (-100, 10), 1000, (0, 100)),
        ((-30, -3), (3, 30), 1000, (0, 100)),
        ((3, 30), (-30, -3), 1000, (0, 100)),
        ((0, 1000), (0, 3000), 1000, (1, 100)),
    ];
    for (transition, emission, length, sizes) in cases {
        let counts = generate_column_counts(&mut g, length, sizes);
        let columns = generate_columns(&mut g, transition, emission, &counts);
        test_viterbi_search(&columns);
    }
}

fn get_state(columns: &[Column], stateid: StateId) -> &State {
    &columns[stateid.time() as usize][stateid.id() as usize]
}

#[derive(Debug, Clone, PartialEq)]
struct PathWithCost {
    path: Vec<StateId>,
    cost: f32,
}

fn sort_all_paths(columns: &[Column], since_time: usize) -> Vec<PathWithCost> {
    if columns.len() <= since_time {
        return vec![PathWithCost {
            path: Vec::new(),
            cost: 0.0,
        }];
    }
    let sub_pcs = sort_all_paths(columns, since_time + 1);
    let mut pcs = Vec::new();
    for id in 0..columns[since_time].len() as u32 {
        let stateid = StateId::new(since_time as u32, id);
        let state = get_state(columns, stateid);
        for sub_pc in &sub_pcs {
            if sub_pc.path.is_empty() {
                pcs.push(PathWithCost {
                    path: vec![stateid],
                    cost: state.emission_cost,
                });
            } else if let Some(&t) = state.transition_costs.get(&sub_pc.path[0].id()) {
                let cost = state.emission_cost + t + sub_pc.cost;
                let mut path = vec![stateid];
                path.extend_from_slice(&sub_pc.path);
                pcs.push(PathWithCost { path, cost });
            }
        }
    }
    // std::sort is not stable; ties are compared by cost only below
    pcs.sort_by(|a, b| a.cost.partial_cmp(&b.cost).unwrap());
    pcs
}

fn validate_path(columns: &[Column], path: &[StateId]) {
    assert_eq!(
        columns.len(),
        path.len(),
        "path size and columns size must be same"
    );
    for (time, s) in path.iter().enumerate() {
        assert!(s.is_valid(), "stateid in path must be valid at time {time}");
        assert_eq!(time as u32, s.time(), "path[time].time() != time");
        assert!((s.id() as usize) < columns[time].len());
        if time > 0 {
            let prev_state = get_state(columns, path[time - 1]);
            assert!(
                prev_state.transition_costs.contains_key(&s.id()),
                "must be connected"
            );
        }
    }
}

fn total_cost(columns: &[Column], path: &[StateId]) -> f32 {
    let mut cost = 0.0f32;
    for time in 0..path.len() {
        if time > 0 {
            let prev_state = get_state(columns, path[time - 1]);
            if let Some(&t) = prev_state.transition_costs.get(&path[time].id()) {
                cost += t;
            }
        }
        cost += get_state(columns, path[time]).emission_cost;
    }
    cost
}

fn test_viterbisearch_brute_force(columns: &[Column], vs: &mut dyn IViterbiSearch) {
    let pcs = sort_all_paths(columns, 0);
    if columns.is_empty() {
        assert_eq!(
            pcs,
            vec![PathWithCost {
                path: Vec::new(),
                cost: 0.0
            }],
            "expect empty set from empty columns"
        );
        return;
    }

    let mut ts = TopKSearch::new();
    add_columns(vs, columns);
    let time = (columns.len() - 1) as u32;

    for pc in &pcs {
        let c = total_cost(columns, &pc.path);
        validate_path(columns, &pc.path);

        let vs_path: Vec<StateId> = search_path_vs(vs, time, true).collect();
        let original_state_ids: Vec<StateId> =
            vs_path.iter().rev().map(|&s| ts.get_origin(s, s)).collect();
        validate_path(columns, &original_state_ids);

        assert_eq!(c, pc.cost, "total cost by brute force mush be correct");
        assert_eq!(
            c,
            total_cost(columns, &original_state_ids),
            "Wrong total cost by viterbisearch"
        );

        ts.remove_path(vs, &vs_path).unwrap();
        vs.clear_search();
    }
}

fn set_models(vs: &mut ViterbiSearch, columns: &[Column]) {
    let emission_columns = columns.to_vec();
    vs.set_emission_cost_model(Arc::new(move |stateid| {
        get_state(&emission_columns, stateid).emission_cost
    }));
    let transition_columns = columns.to_vec();
    vs.set_transition_cost_model(Arc::new(move |_, lhs, rhs| {
        get_state(&transition_columns, lhs)
            .transition_costs
            .get(&rhs.id())
            .copied()
            .unwrap_or(-1.0)
    }));
}

#[test]
fn viterbi_search_test_top_k_search() {
    let mut g = Generators::new();
    let cases: [(usize, (i64, i64)); 4] = [(3, (4, 5)), (1, (1, 10)), (1, (0, 0)), (0, (10, 10))];
    for (length, sizes) in cases {
        let mut vs = ViterbiSearch::default();
        let counts = generate_column_counts(&mut g, length, sizes);
        let columns = generate_columns(&mut g, (1, 10), (1, 10), &counts);
        set_models(&mut vs, &columns);
        test_viterbisearch_brute_force(&columns, &mut vs);
    }
}

/// With deterministic costs the Viterbi search finds the cheapest path and its predecessors.
#[test]
fn viterbi_search_path_and_breaks() {
    // time 0: a(1) b(5); time 1: c(1); a->c 1, b->c 1; time 2: d(1), unreachable from c
    let columns: Vec<Column> = vec![
        vec![
            State {
                emission_cost: 1.0,
                transition_costs: HashMap::from([(0, 1.0)]),
            },
            State {
                emission_cost: 5.0,
                transition_costs: HashMap::from([(0, 1.0)]),
            },
        ],
        vec![State {
            emission_cost: 1.0,
            transition_costs: HashMap::new(),
        }],
        vec![State {
            emission_cost: 1.0,
            transition_costs: HashMap::new(),
        }],
    ];
    let mut vs = ViterbiSearch::default();
    set_models(&mut vs, &columns);
    add_columns(&mut vs, &columns);

    assert_eq!(vs.search_winner(1), StateId::new(1, 0));
    assert_eq!(vs.accumulated_cost(StateId::new(1, 0)), 3.0);
    assert_eq!(vs.predecessor(StateId::new(1, 0)), StateId::new(0, 0));

    // time 2 restarts the search: no predecessor
    assert_eq!(vs.search_winner(2), StateId::new(2, 0));
    assert_eq!(vs.accumulated_cost(StateId::new(2, 0)), 1.0);
    let no_breaks: Vec<StateId> = search_path_vs(&mut vs, 2, false).collect();
    assert_eq!(no_breaks, vec![StateId::new(2, 0)]);
    let with_breaks: Vec<StateId> = search_path_vs(&mut vs, 2, true).collect();
    assert_eq!(
        with_breaks,
        vec![StateId::new(2, 0), StateId::new(1, 0), StateId::new(0, 0)]
    );

    // the naive search agrees
    let mut na = NaiveViterbiSearch::<false>::default();
    na.set_emission_cost_model(vs.emission_cost_model());
    na.set_transition_cost_model(vs.transition_cost_model());
    add_columns(&mut na, &columns);
    assert_eq!(na.search_winner(1), StateId::new(1, 0));
    assert_eq!(na.accumulated_cost(StateId::new(1, 0)), 3.0);
}
