// Valhalla meili — Route path iteration and label set for shortest path search.
//
// Ported from `valhalla/meili/routing.h`.
//
/// Label for map matching shortest path search.
///
/// Extends EdgeLabel with additional fields needed for the one-to-many routing algorithm used
/// in map matching: destination index, source/target fractions, and turn cost.
#[derive(Clone, Debug)]
pub struct Label {
    /// Node ID (valid for node-to-node routes).
    pub nodeid: Option<baldr::GraphId>,
    /// Destination index (valid for edge-to-edge routes).
    pub dest: Option<u16>,
    /// Source distance fraction along edge (0.0 to 1.0).
    pub source: f32,
    /// Target distance fraction along edge (0.0 to 1.0).
    pub target: f32,
    /// Edge ID.
    pub edgeid: Option<baldr::GraphId>,
    /// Accumulated cost.
    pub cost: sif::Cost,
    /// Sort cost for priority queue ordering.
    pub sortcost: f32,
    /// Predecessor label index (kInvalidLabel if none).
    pub predecessor: Option<u32>,
    /// Travel mode.
    pub mode: u32,
    /// Turn cost since origin.
    pub turn_cost: f32,
    /// Restriction index.
    pub restriction_idx: i32,
}

impl Label {
    pub fn new() -> Self {
        Self {
            nodeid: None,
            dest: None,
            source: 0.0,
            target: 0.0,
            edgeid: None,
            cost: sif::Cost::new(0.0, 0.0),
            sortcost: 0.0,
            predecessor: None,
            mode: 0,
            turn_cost: 0.0,
            restriction_idx: -1,
        }
    }

    /// Create a new label with all fields.
    pub fn with_params(
        nodeid: Option<baldr::GraphId>,
        dest: Option<u16>,
        edgeid: Option<baldr::GraphId>,
        source: f32,
        target: f32,
        cost: sif::Cost,
        sortcost: f32,
        predecessor: Option<u32>,
        mode: u32,
        turn_cost: f32,
        restriction_idx: i32,
    ) -> Self {
        if !(0.0 <= source && source <= target && target <= 1.0) {
            panic!("invalid source ({}) or target ({})", source, target);
        }
        if cost.cost < 0.0 {
            panic!("invalid cost = {}", cost.cost);
        }
        if turn_cost < 0.0 {
            panic!("invalid turn_cost = {}", turn_cost);
        }
        Self {
            nodeid,
            dest,
            source,
            target,
            edgeid,
            cost,
            sortcost,
            predecessor,
            mode,
            turn_cost,
            restriction_idx,
        }
    }

    /// Initialize as an origin label (all costs set to 0).
    pub fn init_as_origin(&mut self, mode: u32, dest: u16, nodeid: baldr::GraphId) {
        self.source = 0.0;
        self.target = 0.0;
        self.turn_cost = 0.0;
        self.sortcost = 0.0;
        self.cost = sif::Cost::new(0.0, 0.0);
        self.predecessor = None;
        self.mode = mode;
        self.dest = Some(dest);
        self.nodeid = Some(nodeid);
    }

    pub fn nodeid(&self) -> Option<baldr::GraphId> {
        self.nodeid
    }

    pub fn dest(&self) -> Option<u16> {
        self.dest
    }

    pub fn source(&self) -> f32 {
        self.source
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn turn_cost(&self) -> f32 {
        self.turn_cost
    }

    pub fn edgeid(&self) -> Option<baldr::GraphId> {
        self.edgeid
    }

    pub fn predecessor(&self) -> Option<u32> {
        self.predecessor
    }
}

/// Label set for shortest path search with priority queue.
#[derive(Debug)]
pub struct LabelSet {
    /// Labels list.
    labels: Vec<Label>,
    /// Status: whether a node has been permanently labeled.
    node_status: std::collections::HashMap<baldr::GraphId, bool>,
    /// Status: whether a destination has been permanently labeled.
    dest_status: std::collections::HashMap<u16, bool>,
    /// Priority queue for Dijkstra expansion.
    queue: SPQueue<Label>,
}

impl LabelSet {
    pub fn new() -> Self {
        Self {
            labels: Vec::new(),
            node_status: HashMap::new(),
            dest_status: HashMap::new(),
            queue: SPQueue::new(),
        }
    }

    /// Add a label by destination index.
    pub fn put_dest(&mut self, dest: u16, mode: u32, edgeid: Option<baldr::GraphId>) {
        if !self.dest_status.contains_key(&dest) {
            let idx = self.labels.len() as u32;
            self.dest_status.insert(dest, false);
            let mut label = Label::new();
            label.init_as_origin(mode, dest, edgeid.unwrap_or_default());
            self.labels.push(label);
            // Note: we don't use the queue in the simplified version
        }
    }

    /// Add a label by node ID.
    pub fn put_node(&mut self, nodeid: baldr::GraphId, mode: u32, edgeid: Option<baldr::GraphId>) {
        if !self.node_status.contains_key(&nodeid) {
            let idx = self.labels.len() as u32;
            self.node_status.insert(nodeid, false);
            let mut label = Label::new();
            label.init_as_origin(mode, 0xFFFF, nodeid);
            self.labels.push(label);
        }
    }

    /// Get a label by index.
    pub fn label(&self, idx: u32) -> Option<&Label> {
        self.labels.get(idx as usize)
    }

    /// Get mutable reference to a label by index.
    pub fn label_mut(&mut self, idx: u32) -> Option<&mut Label> {
        self.labels.get_mut(idx as usize)
    }

    /// Clear the status maps.
    pub fn clear_status(&mut self) {
        self.node_status.clear();
        self.dest_status.clear();
    }

    /// Number of labels.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// Whether there are no labels.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// Get an iterator over all labels.
    pub fn iter(&self) -> impl Iterator<Item = &Label> {
        self.labels.iter()
    }
}

impl Default for LabelSet {
    fn default() -> Self {
        Self::new()
    }
}
