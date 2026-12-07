//! Port of `valhalla/sif/osrm_car_duration.h`: OSRM's car profile turn duration.

use std::sync::OnceLock;

use baldr::{DirectedEdge, NodeInfo, TurnType};

const K_TURN_PENALTY: f64 = 7.5;
const K_U_TURN_PENALTY: f64 = 20.0;
const K_TURN_BIAS: f64 = 1.075;
const K_TURN_BIAS_INV: f64 = 1.0 / K_TURN_BIAS;
const K_TRAFFIC_LIGHT_PENALTY: f64 = 2.0;

/// `midgard::GetTurnDegree` (unsigned wrap-around as in C++).
#[inline]
fn get_turn_degree(from_heading: u32, to_heading: u32) -> u32 {
    (to_heading.wrapping_sub(from_heading).wrapping_add(360)) % 360
}

/// `CalculateTurnDegree`.
#[inline]
fn calculate_turn_degree(edge: &DirectedEdge, node: &NodeInfo, idx_pred_opp: u32) -> u32 {
    let in_heading = (node.heading(idx_pred_opp) + 180) % 360;
    let out_heading = node.heading(edge.localedgeidx());
    get_turn_degree(in_heading, out_heading)
}

/// `lookup_table(right)`.
fn lookup_table(right: bool) -> [f64; 360] {
    let mut turn_durations = [0.0f64; 360];
    for (angle, d) in turn_durations.iter_mut().enumerate() {
        let angle = angle as i32;
        let symmetric = if angle > 180 { angle - 360 } else { angle };
        *d = if symmetric >= 0 {
            K_TURN_PENALTY
                / (1.0
                    + (-((13.0 * if right { K_TURN_BIAS_INV } else { K_TURN_BIAS })
                        * f64::from(symmetric)
                        / 180.0
                        - 6.5 * if right { K_TURN_BIAS } else { K_TURN_BIAS_INV }))
                    .exp())
        } else {
            K_TURN_PENALTY
                / (1.0
                    + (-((13.0 * if right { K_TURN_BIAS } else { K_TURN_BIAS_INV })
                        * f64::from(-symmetric)
                        / 180.0
                        - 6.5 * if right { K_TURN_BIAS_INV } else { K_TURN_BIAS }))
                    .exp())
        };
    }
    turn_durations
}

fn left_hand_lookup() -> &'static [f64; 360] {
    static T: OnceLock<[f64; 360]> = OnceLock::new();
    T.get_or_init(|| lookup_table(false))
}

fn right_hand_lookup() -> &'static [f64; 360] {
    static T: OnceLock<[f64; 360]> = OnceLock::new();
    T.get_or_init(|| lookup_table(true))
}

/// `OSRMCarTurnDuration`: port of OSRM's car.lua turn function.
#[inline]
#[must_use]
pub fn osrm_car_turn_duration(edge: &DirectedEdge, node: &NodeInfo, idx_pred_opp: u32) -> f32 {
    // start with the traffic light
    let mut turn_duration = if node.traffic_signal() {
        K_TRAFFIC_LIGHT_PENALTY
    } else {
        0.0
    };

    // for OSRM a uturn is a 0 angle only, not a range
    let turn_degree = calculate_turn_degree(edge, node, idx_pred_opp);
    let is_u_turn = TurnType::from_degree(turn_degree) == TurnType::Reverse;

    // if its not a "false node" or its a uturn
    let number_of_roads = node.local_edge_count();
    if number_of_roads > 2 || is_u_turn {
        let lookup = if node.drive_on_right() {
            right_hand_lookup()
        } else {
            left_hand_lookup()
        };
        turn_duration += lookup[turn_degree as usize];
        turn_duration += if is_u_turn { K_U_TURN_PENALTY } else { 0.0 };
    }

    turn_duration as f32
}
