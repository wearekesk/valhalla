//! `thor::TimeDepForward`: the forward (depart-at) time-dependent A*, an alias of
//! [`UnidirectionalAStar`] searching from the origin (upstream merged `timedep_forward.cc` into
//! `unidirectional_astar.cc`).

use crate::unidirectional_astar::UnidirectionalAStar;

/// `using TimeDepForward = UnidirectionalAStar<ExpansionType::forward>`
pub type TimeDepForward = UnidirectionalAStar<true>;
