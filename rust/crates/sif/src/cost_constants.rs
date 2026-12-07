//! Port of `valhalla/sif/costconstants.h`.

use baldr::{GraphId, c_enum};

pub const K_TRAFFIC_TRANSITION_FACTOR: f32 = 0.25;

c_enum! {
    pub struct TravelMode(u8) {
        Drive = 0,
        Pedestrian = 1,
        Bicycle = 2,
        PublicTransit = 3,
        MaxTravelMode = 4,
    }
}

c_enum! {
    pub struct VehicleType(u8) {
        Car = 0,
        Motorcycle = 1,
        Bus = 2,
        Truck = 3,
        MotorScooter = 4,
        FourWheelDrive = 5,
    }
}

c_enum! {
    pub struct PedestrianType(u8) {
        Foot = 0,
        Wheelchair = 1,
        Blind = 2,
    }
}

c_enum! {
    pub struct BicycleType(u8) {
        Road = 0,
        Cross = 1,
        Hybrid = 2,
        Mountain = 3,
    }
}

c_enum! {
    pub struct InternalTurn(u8) {
        NoTurn = 0,
        LeftTurn = 1,
        RightTurn = 2,
    }
}

pub const K_SHORT_INTERNAL_LENGTH: f32 = 8.0;

/// An edge the user wants to avoid, from `percent_along` on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AvoidEdge {
    pub id: GraphId,
    pub percent_along: f64,
}

/// Cost and elapsed seconds; comparisons use only `cost`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Cost {
    pub cost: f32,
    pub secs: f32,
}

impl Cost {
    #[inline]
    #[must_use]
    pub const fn new(cost: f32, secs: f32) -> Self {
        Self { cost, secs }
    }
}

impl std::ops::Add for Cost {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        Self::new(self.cost + o.cost, self.secs + o.secs)
    }
}

impl std::ops::Sub for Cost {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self::new(self.cost - o.cost, self.secs - o.secs)
    }
}

impl std::ops::AddAssign for Cost {
    #[inline]
    fn add_assign(&mut self, o: Self) {
        self.cost += o.cost;
        self.secs += o.secs;
    }
}

impl std::ops::SubAssign for Cost {
    #[inline]
    fn sub_assign(&mut self, o: Self) {
        self.cost -= o.cost;
        self.secs -= o.secs;
    }
}

impl std::ops::Mul<f32> for Cost {
    type Output = Self;
    #[inline]
    fn mul(self, f: f32) -> Self {
        Self::new(self.cost * f, self.secs * f)
    }
}

impl std::ops::MulAssign<f32> for Cost {
    #[inline]
    fn mul_assign(&mut self, f: f32) {
        self.cost *= f;
        self.secs *= f;
    }
}

impl Cost {
    /// `operator<`: compares `cost` only.
    #[inline]
    #[must_use]
    pub fn less_than(&self, other: &Self) -> bool {
        self.cost < other.cost
    }

    /// `operator>`: compares `cost` only.
    #[inline]
    #[must_use]
    pub fn greater_than(&self, other: &Self) -> bool {
        self.cost > other.cost
    }
}
