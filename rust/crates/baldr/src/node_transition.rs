//! Port of `valhalla/baldr/nodetransition.h` (8 bytes on disk).

use crate::bitfield;
use crate::graph_id::{GraphId, K_INVALID_GRAPH_ID};

/// A link from a node to the same node on another hierarchy level.
#[derive(Clone, Copy, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct NodeTransition {
    w0: u64,
}

const _: () = assert!(std::mem::size_of::<NodeTransition>() == 8);

bitfield! { NodeTransition {
    w0: u64 {
        endnode_bits -> u64, set_endnode_bits: 46,
        pub up -> bool, pub set_up: 1,
        spare -> u64, set_spare: 17,
    }
}}

impl Default for NodeTransition {
    fn default() -> Self {
        Self {
            w0: K_INVALID_GRAPH_ID,
        }
    }
}

impl NodeTransition {
    #[must_use]
    pub fn new(node: GraphId, up: bool) -> Self {
        let mut t = Self { w0: 0 };
        t.set_endnode_bits(node.value);
        t.set_up(up);
        t
    }

    #[must_use]
    pub fn endnode(&self) -> GraphId {
        GraphId::from_value(self.endnode_bits())
    }
}
