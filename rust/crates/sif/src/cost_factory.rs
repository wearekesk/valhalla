// CostFactory from valhalla/sif/costfactory.h
// Factory for creating costing instances based on type.

use crate::cost_constants::*;
use crate::dynamic_cost::{parse_costing, DynamicCost, K_COSTING_TYPE_MAPPING};
use std::collections::HashMap;

/// Type alias for factory function.
type FactoryFunction = Box<dyn Fn() -> Box<dyn CostModel> + Send + Sync>;

/// CostFactory — creates costing instances based on type name.
///
/// In C++, this uses a map of Costing::Type to factory functions.
/// In Rust, we use a HashMap with boxed closures.
pub struct CostFactory {
    factory_funcs: HashMap<CostingType, FactoryFunction>,
}

impl CostFactory {
    /// Create a new CostFactory with all default costing types registered.
    pub fn new() -> Self {
        let mut factory = Self {
            factory_funcs: HashMap::new(),
        };

        // Register all costing types with their factory functions
        factory.register(CostingType::Auto, Box::new(|| Box::new(create_auto_cost())));
        factory.register(
            CostingType::Bicycle,
            Box::new(|| Box::new(create_bicycle_cost())),
        );
        factory.register(CostingType::Bus, Box::new(|| Box::new(create_bus_cost())));
        factory.register(CostingType::Taxi, Box::new(|| Box::new(create_taxi_cost())));
        factory.register(
            CostingType::MotorScooter,
            Box::new(|| Box::new(create_motor_scooter_cost())),
        );
        factory.register(
            CostingType::Motorcycle,
            Box::new(|| Box::new(create_motorcycle_cost())),
        );
        factory.register(
            CostingType::Pedestrian,
            Box::new(|| Box::new(create_pedestrian_cost())),
        );
        factory.register(
            CostingType::Truck,
            Box::new(|| Box::new(create_truck_cost())),
        );
        factory.register(
            CostingType::Transit,
            Box::new(|| Box::new(create_transit_cost())),
        );
        factory.register(
            CostingType::Multimodal,
            Box::new(|| Box::new(create_no_cost())),
        );
        factory.register(CostingType::None_, Box::new(|| Box::new(create_no_cost())));
        factory.register(
            CostingType::Bikeshare,
            Box::new(|| Box::new(create_no_cost())),
        );
        factory.register(
            CostingType::AutoPedestrian,
            Box::new(|| Box::new(create_no_cost())),
        );

        factory
    }

    /// Register a factory function for a costing type.
    pub fn register(&mut self, costing: CostingType, func: FactoryFunction) {
        self.factory_funcs.insert(costing, func);
    }

    /// Create a costing instance from a type.
    pub fn create(&self, costing_type: CostingType) -> Box<dyn CostModel> {
        match self.factory_funcs.get(&costing_type) {
            Some(func) => func(),
            None => {
                panic!(
                    "No costing method found for '{}'",
                    format_costing_type(costing_type)
                );
            }
        }
    }

    /// Create a mode costing for multi-modal routing.
    /// Returns an array of costing instances indexed by TravelMode.
    pub fn create_mode_costing(&self, costing_type: CostingType) -> ModeCosting {
        let mut mode_costing: ModeCosting = Default::default();
        let mut mode = TravelMode::MaxTravelMode;

        // Get the costing type mapping for this type
        let default_mapping = [costing_type];
        let mappings: &[CostingType] = K_COSTING_TYPE_MAPPING
            .iter()
            .find(|(t, _)| *t == costing_type)
            .map(|(_, m)| *m)
            .unwrap_or(&default_mapping);

        for &sub_type in mappings {
            let cost = self.create(sub_type);
            mode = cost.travel_mode();
            mode_costing[mode as usize] = Some(cost);
        }

        // Set initial mode for multi-modal
        if matches!(
            costing_type,
            CostingType::Multimodal | CostingType::Transit | CostingType::Bikeshare
        ) {
            mode = TravelMode::Pedestrian;
            if let Some(cost) = &mut mode_costing[mode as usize] {
                cost.set_project_on_bss_connection(matches!(costing_type, CostingType::Bikeshare));
            }
        } else if costing_type == CostingType::AutoPedestrian {
            mode = TravelMode::Drive;
        }

        mode_costing
    }
}

impl Default for CostFactory {
    fn default() -> Self {
        Self::new()
    }
}

/// Format a costing type for error messages.
fn format_costing_type(t: CostingType) -> &'static str {
    match t {
        CostingType::Auto => "auto",
        CostingType::Bicycle => "bicycle",
        CostingType::Bus => "bus",
        CostingType::Taxi => "taxi",
        CostingType::MotorScooter => "motor_scooter",
        CostingType::Motorcycle => "motorcycle",
        CostingType::Pedestrian => "pedestrian",
        CostingType::Truck => "truck",
        CostingType::Transit => "transit",
        CostingType::Multimodal => "multimodal",
        CostingType::None_ => "none",
        CostingType::Bikeshare => "bikeshare",
        CostingType::AutoPedestrian => "auto_pedestrian",
    }
}

// --- Costing Type Constructors (Stubs) ---
// Each creates a DynamicCost with model-specific defaults.

pub(crate) fn create_auto_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost.access_mask = baldr::constants::K_ALL_ACCESS as u32;
    cost
}

pub(crate) fn create_bicycle_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Bicycle);
    cost.bicycle = true;
    cost
}

pub(crate) fn create_bus_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost
}

pub(crate) fn create_taxi_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost
}

pub(crate) fn create_motor_scooter_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost
}

pub(crate) fn create_motorcycle_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost
}

pub(crate) fn create_pedestrian_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Pedestrian);
    cost
}

pub(crate) fn create_truck_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::Drive);
    cost.is_hgv = true;
    cost.height = 4.0; // 4 meters default
    cost.width = 2.55; // 2.55 meters default
    cost.length = 12.0; // 12 meters default
    cost.weight = 40000.0; // 40 tons default
    cost
}

pub(crate) fn create_transit_cost() -> DynamicCost {
    let mut cost = DynamicCost::new();
    cost.set_travel_mode(TravelMode::PublicTransit);
    cost
}

pub(crate) fn create_no_cost() -> DynamicCost {
    DynamicCost::new()
}
