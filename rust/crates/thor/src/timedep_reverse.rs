//! `thor::TimeDepReverse`: the reverse (arrive-by) time-dependent A*, an alias of
//! [`UnidirectionalAStar`] searching from the destination (upstream merged `timedep_reverse.cc`
//! into `unidirectional_astar.cc`).

use crate::unidirectional_astar::UnidirectionalAStar;

/// `using TimeDepReverse = UnidirectionalAStar<ExpansionType::reverse>`
pub type TimeDepReverse = UnidirectionalAStar<false>;
