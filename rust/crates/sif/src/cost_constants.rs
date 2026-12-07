// Cost constants, enums, and Cost struct from valhalla/sif/costconstants.h
// Foundation types used by every costing model.

/// Transit travel types — also in baldr::TransitType, but sif has its own copy
/// per the TODO comment in the C++ header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TransitType {
    #[default]
    Tram = 0,
    Metro = 1,
    Rail = 2,
    Bus = 3,
    Ferry = 4,
    CableCar = 5,
    Gondola = 6,
    Funicular = 7,
}

/// Travel mode — which vehicle type is being used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TravelMode {
    #[default]
    Drive = 0,
    Pedestrian = 1,
    Bicycle = 2,
    PublicTransit = 3,
    MaxTravelMode = 4,
}

/// Vehicle travel type for HGV/truck costing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum VehicleType {
    #[default]
    Car = 0,
    Motorcycle = 1,
    Bus = 2,
    Truck = 3,
    MotorScooter = 4,
    FourWheelDrive = 5,
}

/// Pedestrian travel type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PedestrianType {
    #[default]
    Foot = 0,
    Wheelchair = 1,
    Blind = 2,
}

/// Bicycle travel type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BicycleType {
    #[default]
    Road = 0,
    Cross = 1,  // Cyclocross bike
    Hybrid = 2, // Hybrid or city bike
    Mountain = 3,
}

/// Did we make a turn on a short internal edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InternalTurn {
    #[default]
    NoTurn = 0,
    LeftTurn = 1,
    RightTurn = 2,
}

// Edge length in meters below which we consider an internal edge "short"
// for turn penalty purposes.
pub const K_SHORT_INTERNAL_LENGTH: f32 = 8.0;

// Transition factor when traffic data is available. Multiplies turn cost *
// stop impact rather than using the density factor.
pub const K_TRAFFIC_TRANSITION_FACTOR: f32 = 0.25;

// Cost limits
pub const K_MAX_PENALTY: f32 = 10000.0;
pub const K_MIN_FACTOR: f32 = 0.0001;
pub const K_MAX_FACTOR: f32 = 1000.0;
pub const K_MAX_FERRY_PENALTY: f32 = 30.0;
pub const K_MAX_HIGHWAY_BIAS_FACTOR: f32 = 1.5;

// Turn cost constants for U-turns
pub const K_TC_UNFAVORABLE_PENCIL_POINT_UTURN: f32 = 5.0;
pub const K_TC_UNFAVORABLE_UTURN: f32 = 4.0;
pub const K_TC_NAME_INCONSISTENT_UTURN: f32 = 2.0;

// Disallow masks
pub const K_DISALLOW_NONE: u16 = 0;
pub const K_DISALLOW_START_RESTRICTION: u16 = 1 << 0;
pub const K_DISALLOW_END_RESTRICTION: u16 = 1 << 1;
pub const K_DISALLOW_SIMPLE_RESTRICTION: u16 = 1 << 2;
pub const K_DISALLOW_CLOSURE: u16 = 1 << 3;
pub const K_DISALLOW_SHORTCUT: u16 = 1 << 4;

// Median speed inverse (used for speed penalty calculations)
pub const K_INV_MEDIAN_SPEED: f32 = 1.0 / 50.0;

/// Speed factor lookup table — maps speed in kph (0-252) to a cost factor.
/// Lower speeds get higher factors (more cost per distance).
/// Stub values — full constexpr array from C++ to be ported when timing allows.
pub const K_SPEED_FACTOR: [f32; 253] = [50.0; 253];

/// Density factor lookup table.
pub const K_DENSITY_FACTOR: [f32; 16] = [
    1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.1, 2.2, 2.3, 2.4, 2.5,
];

/// Transit density factor table — 16 entries.
pub const K_TRANS_DENSITY_FACTOR: [f32; 16] = [
    1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.1, 2.2, 2.3, 2.4, 2.5,
];

/// Cost struct — simple pair of cost and elapsed time in seconds.
/// This is the hottest struct in the routing pipeline — every edge
/// and transition carries one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Cost {
    /// Cost (units defined by the costing model)
    pub cost: f32,
    /// Time in seconds
    pub secs: f32,
}

impl Cost {
    /// Default constructor — zero cost and time.
    #[inline]
    pub const fn new() -> Self {
        Self {
            cost: 0.0,
            secs: 0.0,
        }
    }

    /// Constructor given cost and seconds.
    #[inline]
    pub fn from_parts(cost: f32, secs: f32) -> Self {
        Self { cost, secs }
    }

    /// Add two costs.
    #[inline]
    pub fn add(&self, other: &Self) -> Self {
        Self {
            cost: self.cost + other.cost,
            secs: self.secs + other.secs,
        }
    }

    /// Subtract cost from another.
    #[inline]
    pub fn sub(&self, other: &Self) -> Self {
        Self {
            cost: self.cost - other.cost,
            secs: self.secs - other.secs,
        }
    }

    /// In-place add.
    #[inline]
    pub fn add_assign(&mut self, other: &Self) {
        self.cost += other.cost;
        self.secs += other.secs;
    }

    /// In-place subtract.
    #[inline]
    pub fn sub_assign(&mut self, other: &Self) {
        self.cost -= other.cost;
        self.secs -= other.secs;
    }

    /// Scale by a factor (for partial costs along edges).
    #[inline]
    pub fn scale(&self, f: f32) -> Self {
        Self {
            cost: self.cost * f,
            secs: self.secs * f,
        }
    }

    /// In-place scale.
    #[inline]
    pub fn scale_assign(&mut self, f: f32) {
        self.cost *= f;
        self.secs *= f;
    }

    /// Compare costs (for priority queue ordering).
    #[inline]
    pub fn lt(&self, other: &Self) -> bool {
        self.cost < other.cost
    }

    #[inline]
    pub fn gt(&self, other: &Self) -> bool {
        self.cost > other.cost
    }
}

impl std::ops::Add for Cost {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            cost: self.cost + other.cost,
            secs: self.secs + other.secs,
        }
    }
}

impl std::ops::Sub for Cost {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self {
            cost: self.cost - other.cost,
            secs: self.secs - other.secs,
        }
    }
}

impl std::ops::Mul<f32> for Cost {
    type Output = Self;
    fn mul(self, f: f32) -> Self {
        self.scale(f)
    }
}

/// Edge location to avoid.
#[derive(Clone, Debug)]
pub struct AvoidEdge {
    pub id: baldr::GraphId,
    pub percent_along: f64,
}

/// Costing type enumeration — matches valhalla/proto/options.proto Costing::Type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum CostingType {
    Auto = 0,
    Bicycle = 1,
    Bus = 2,
    Taxi = 3,
    MotorScooter = 4,
    Motorcycle = 5,
    Pedestrian = 6,
    Truck = 7,
    Transit = 8,
    Multimodal = 9,
    None_ = 10,
    Bikeshare = 11,
    AutoPedestrian = 12,
}

impl CostingType {
    #[inline]
    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Auto),
            1 => Some(Self::Bicycle),
            2 => Some(Self::Bus),
            3 => Some(Self::Taxi),
            4 => Some(Self::MotorScooter),
            5 => Some(Self::Motorcycle),
            6 => Some(Self::Pedestrian),
            7 => Some(Self::Truck),
            8 => Some(Self::Transit),
            9 => Some(Self::Multimodal),
            10 => Some(Self::None_),
            11 => Some(Self::Bikeshare),
            12 => Some(Self::AutoPedestrian),
            _ => None,
        }
    }

    #[inline]
    pub fn as_u32(self) -> u32 {
        self as u32
    }
}

/// Type alias for dynamic costing pointer (trait object in Rust).
pub type CostPtr = Box<dyn CostModel>;
pub type ModeCosting = [Option<CostPtr>; TravelMode::MaxTravelMode as usize];

/// Costing model trait — the core interface for all costing types.
/// This replaces the C++ virtual dispatch with a Rust trait.
pub trait CostModel: Send + Sync {
    /// Check if an edge is traversable in the forward direction.
    fn allowed(&self, _edge: &crate::edge_label::EdgeLabel) -> bool {
        true
    }

    /// Check if an edge is traversable in the reverse direction.
    fn allowed_reverse(&self, _edge: &crate::edge_label::EdgeLabel) -> bool {
        true
    }

    /// Compute the cost of traversing an edge.
    fn edge_cost(&self, _edge: &crate::edge_label::EdgeLabel) -> Cost {
        Cost::default()
    }

    /// Compute the transition cost from predecessor edge to current edge.
    fn transition_cost(
        &self,
        _predecessor: &crate::edge_label::EdgeLabel,
        _current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        Cost::default()
    }

    /// Compute reverse transition cost.
    fn transition_cost_reverse(
        &self,
        _predecessor: &crate::edge_label::EdgeLabel,
        _current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        Cost::default()
    }

    /// Check for turn restrictions.
    fn restricted(&self, _current: &crate::edge_label::EdgeLabel) -> bool {
        false
    }

    /// Evaluate restrictions (time-dependent, conditional).
    fn evaluate_restrictions(&self, _edge: &crate::edge_label::EdgeLabel) -> bool {
        true
    }

    /// Get the travel mode.
    fn travel_mode(&self) -> TravelMode {
        TravelMode::default()
    }

    /// Get the maneuver penalty.
    fn maneuver_penalty(&self) -> f32 {
        5.0
    }

    /// Get the alley penalty.
    fn alley_penalty(&self) -> f32 {
        30.0
    }

    /// Get the destination-only penalty.
    fn destination_only_penalty(&self) -> f32 {
        20.0
    }

    /// Set whether to project on BSS (bikeshare) connection edge.
    fn set_project_on_bss_connection(&mut self, _project: bool) {
        // Default: no-op. Individual costing models can override.
        let _ = _project;
    }

    /// Get the travel type (vehicle/pedestrian/bicycle specific subtype).
    fn travel_type(&self) -> u8 {
        0
    }

    /// Get whether this is an HGV.
    fn is_hgv(&self) -> bool {
        false
    }

    /// Get whether this is a wheelchair model.
    fn wheelchair(&self) -> bool {
        false
    }

    /// Get whether this is a bicycle model.
    fn bicycle(&self) -> bool {
        false
    }

    /// Get the access mask.
    fn access_mask(&self) -> u32 {
        0
    }

    /// Get vehicle height in meters.
    fn height(&self) -> f32 {
        0.0
    }

    /// Get vehicle width in meters.
    fn width(&self) -> f32 {
        0.0
    }

    /// Get vehicle length in meters.
    fn length(&self) -> f32 {
        0.0
    }

    /// Get vehicle weight in kg.
    fn weight(&self) -> f32 {
        0.0
    }

    /// Get distance factor.
    fn distance_factor(&self) -> f32 {
        1.0
    }
}

/// Blanket impl: any type that implements CostModel automatically satisfies the trait.
/// This is the standard Rust pattern for trait objects.
impl<T: CostModel> CostModel for Box<T> {
    fn allowed(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        (**self).allowed(edge)
    }

    fn allowed_reverse(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        (**self).allowed_reverse(edge)
    }

    fn edge_cost(&self, edge: &crate::edge_label::EdgeLabel) -> Cost {
        (**self).edge_cost(edge)
    }

    fn transition_cost(
        &self,
        predecessor: &crate::edge_label::EdgeLabel,
        current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        (**self).transition_cost(predecessor, current)
    }

    fn transition_cost_reverse(
        &self,
        predecessor: &crate::edge_label::EdgeLabel,
        current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        (**self).transition_cost_reverse(predecessor, current)
    }

    fn restricted(&self, current: &crate::edge_label::EdgeLabel) -> bool {
        (**self).restricted(current)
    }

    fn evaluate_restrictions(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        (**self).evaluate_restrictions(edge)
    }

    fn travel_mode(&self) -> TravelMode {
        (**self).travel_mode()
    }

    fn maneuver_penalty(&self) -> f32 {
        (**self).maneuver_penalty()
    }

    fn alley_penalty(&self) -> f32 {
        (**self).alley_penalty()
    }

    fn destination_only_penalty(&self) -> f32 {
        (**self).destination_only_penalty()
    }

    fn set_project_on_bss_connection(&mut self, project: bool) {
        (**self).set_project_on_bss_connection(project)
    }

    fn travel_type(&self) -> u8 {
        (**self).travel_type()
    }

    fn is_hgv(&self) -> bool {
        (**self).is_hgv()
    }

    fn wheelchair(&self) -> bool {
        (**self).wheelchair()
    }

    fn bicycle(&self) -> bool {
        (**self).bicycle()
    }

    fn access_mask(&self) -> u32 {
        (**self).access_mask()
    }

    fn height(&self) -> f32 {
        (**self).height()
    }

    fn width(&self) -> f32 {
        (**self).width()
    }

    fn length(&self) -> f32 {
        (**self).length()
    }

    fn weight(&self) -> f32 {
        (**self).weight()
    }

    fn distance_factor(&self) -> f32 {
        (**self).distance_factor()
    }
}
