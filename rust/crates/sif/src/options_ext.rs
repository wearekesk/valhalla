//! C++-style accessors for the `oneof` fields of `Costing.Options`, so ported code reads like
//! the generated protobuf API: `maneuver_penalty()` (0 when unset), `set_maneuver_penalty(v)`,
//! `has_maneuver_penalty_case()` and `clear_maneuver_penalty()`.

use proto::Costing;
use proto::costing::{HasFilterClosures, HasName, HasOptions, Options, Type, options as opt};

macro_rules! oneof_accessors {
    ($( $name:ident, $set:ident, $has:ident, $clear:ident : $ty:ty => $field:ident, $Enum:ident :: $Var:ident; )*) => {
        /// Accessors for the `oneof has_*` fields of [`Options`].
        pub trait OptionsExt {
            $(
                fn $name(&self) -> $ty;
                fn $set(&mut self, v: $ty);
                fn $has(&self) -> bool;
                fn $clear(&mut self);
            )*
        }

        impl OptionsExt for Options {
            $(
                #[inline]
                fn $name(&self) -> $ty {
                    match &self.$field {
                        Some(opt::$Enum::$Var(v)) => v.clone(),
                        None => Default::default(),
                    }
                }
                #[inline]
                fn $set(&mut self, v: $ty) {
                    self.$field = Some(opt::$Enum::$Var(v));
                }
                #[inline]
                fn $has(&self) -> bool {
                    self.$field.is_some()
                }
                #[inline]
                fn $clear(&mut self) {
                    self.$field = None;
                }
            )*
        }
    };
}

oneof_accessors! {
    maneuver_penalty, set_maneuver_penalty, has_maneuver_penalty_case, clear_maneuver_penalty: f32 => has_maneuver_penalty, HasManeuverPenalty::ManeuverPenalty;
    destination_only_penalty, set_destination_only_penalty, has_destination_only_penalty_case, clear_destination_only_penalty: f32 => has_destination_only_penalty, HasDestinationOnlyPenalty::DestinationOnlyPenalty;
    gate_cost, set_gate_cost, has_gate_cost_case, clear_gate_cost: f32 => has_gate_cost, HasGateCost::GateCost;
    gate_penalty, set_gate_penalty, has_gate_penalty_case, clear_gate_penalty: f32 => has_gate_penalty, HasGatePenalty::GatePenalty;
    toll_booth_cost, set_toll_booth_cost, has_toll_booth_cost_case, clear_toll_booth_cost: f32 => has_toll_booth_cost, HasTollBoothCost::TollBoothCost;
    toll_booth_penalty, set_toll_booth_penalty, has_toll_booth_penalty_case, clear_toll_booth_penalty: f32 => has_toll_booth_penalty, HasTollBoothPenalty::TollBoothPenalty;
    alley_penalty, set_alley_penalty, has_alley_penalty_case, clear_alley_penalty: f32 => has_alley_penalty, HasAlleyPenalty::AlleyPenalty;
    country_crossing_cost, set_country_crossing_cost, has_country_crossing_cost_case, clear_country_crossing_cost: f32 => has_country_crossing_cost, HasCountryCrossingCost::CountryCrossingCost;
    country_crossing_penalty, set_country_crossing_penalty, has_country_crossing_penalty_case, clear_country_crossing_penalty: f32 => has_country_crossing_penalty, HasCountryCrossingPenalty::CountryCrossingPenalty;
    ferry_cost, set_ferry_cost, has_ferry_cost_case, clear_ferry_cost: f32 => has_ferry_cost, HasFerryCost::FerryCost;
    avoid_bad_surfaces, set_avoid_bad_surfaces, has_avoid_bad_surfaces_case, clear_avoid_bad_surfaces: f32 => has_avoid_bad_surfaces, HasAvoidBadSurfaces::AvoidBadSurfaces;
    use_ferry, set_use_ferry, has_use_ferry_case, clear_use_ferry: f32 => has_use_ferry, HasUseFerry::UseFerry;
    use_highways, set_use_highways, has_use_highways_case, clear_use_highways: f32 => has_use_highways, HasUseHighways::UseHighways;
    use_tolls, set_use_tolls, has_use_tolls_case, clear_use_tolls: f32 => has_use_tolls, HasUseTolls::UseTolls;
    use_roads, set_use_roads, has_use_roads_case, clear_use_roads: f32 => has_use_roads, HasUseRoads::UseRoads;
    max_distance, set_max_distance, has_max_distance_case, clear_max_distance: u32 => has_max_distance, HasMaxDistance::MaxDistance;
    walking_speed, set_walking_speed, has_walking_speed_case, clear_walking_speed: f32 => has_walking_speed, HasWalkingSpeed::WalkingSpeed;
    step_penalty, set_step_penalty, has_step_penalty_case, clear_step_penalty: f32 => has_step_penalty, HasStepPenalty::StepPenalty;
    max_grade, set_max_grade, has_max_grade_case, clear_max_grade: u32 => has_max_grade, HasMaxGrade::MaxGrade;
    max_hiking_difficulty, set_max_hiking_difficulty, has_max_hiking_difficulty_case, clear_max_hiking_difficulty: u32 => has_max_hiking_difficulty, HasMaxHikingDifficulty::MaxHikingDifficulty;
    mode_factor, set_mode_factor, has_mode_factor_case, clear_mode_factor: f32 => has_mode_factor, HasModeFactor::ModeFactor;
    walkway_factor, set_walkway_factor, has_walkway_factor_case, clear_walkway_factor: f32 => has_walkway_factor, HasWalkwayFactor::WalkwayFactor;
    sidewalk_factor, set_sidewalk_factor, has_sidewalk_factor_case, clear_sidewalk_factor: f32 => has_sidewalk_factor, HasSidewalkFactor::SidewalkFactor;
    alley_factor, set_alley_factor, has_alley_factor_case, clear_alley_factor: f32 => has_alley_factor, HasAlleyFactor::AlleyFactor;
    driveway_factor, set_driveway_factor, has_driveway_factor_case, clear_driveway_factor: f32 => has_driveway_factor, HasDrivewayFactor::DrivewayFactor;
    driveway_penalty, set_driveway_penalty, has_driveway_penalty_case, clear_driveway_penalty: f32 => has_driveway_penalty, HasDrivewayPenalty::DrivewayPenalty;
    transit_start_end_max_distance, set_transit_start_end_max_distance, has_transit_start_end_max_distance_case, clear_transit_start_end_max_distance: u32 => has_transit_start_end_max_distance, HasTransitStartEndMaxDistance::TransitStartEndMaxDistance;
    transit_transfer_max_distance, set_transit_transfer_max_distance, has_transit_transfer_max_distance_case, clear_transit_transfer_max_distance: u32 => has_transit_transfer_max_distance, HasTransitTransferMaxDistance::TransitTransferMaxDistance;
    transport_type, set_transport_type, has_transport_type_case, clear_transport_type: String => has_transport_type, HasTransportType::TransportType;
    top_speed, set_top_speed, has_top_speed_case, clear_top_speed: f32 => has_top_speed, HasTopSpeed::TopSpeed;
    use_hills, set_use_hills, has_use_hills_case, clear_use_hills: f32 => has_use_hills, HasUseHills::UseHills;
    use_primary, set_use_primary, has_use_primary_case, clear_use_primary: f32 => has_use_primary, HasUsePrimary::UsePrimary;
    use_trails, set_use_trails, has_use_trails_case, clear_use_trails: f32 => has_use_trails, HasUseTrails::UseTrails;
    low_class_penalty, set_low_class_penalty, has_low_class_penalty_case, clear_low_class_penalty: f32 => has_low_class_penalty, HasLowClassPenalty::LowClassPenalty;
    weight, set_weight, has_weight_case, clear_weight: f32 => has_weight, HasWeight::Weight;
    axle_load, set_axle_load, has_axle_load_case, clear_axle_load: f32 => has_axle_load, HasAxleLoad::AxleLoad;
    height, set_height, has_height_case, clear_height: f32 => has_height, HasHeight::Height;
    width, set_width, has_width_case, clear_width: f32 => has_width, HasWidth::Width;
    length, set_length, has_length_case, clear_length: f32 => has_length, HasLength::Length;
    cycling_speed, set_cycling_speed, has_cycling_speed_case, clear_cycling_speed: f32 => has_cycling_speed, HasCyclingSpeed::CyclingSpeed;
    use_bus, set_use_bus, has_use_bus_case, clear_use_bus: f32 => has_use_bus, HasUseBus::UseBus;
    use_rail, set_use_rail, has_use_rail_case, clear_use_rail: f32 => has_use_rail, HasUseRail::UseRail;
    use_transfers, set_use_transfers, has_use_transfers_case, clear_use_transfers: f32 => has_use_transfers, HasUseTransfers::UseTransfers;
    transfer_cost, set_transfer_cost, has_transfer_cost_case, clear_transfer_cost: f32 => has_transfer_cost, HasTransferCost::TransferCost;
    transfer_penalty, set_transfer_penalty, has_transfer_penalty_case, clear_transfer_penalty: f32 => has_transfer_penalty, HasTransferPenalty::TransferPenalty;
    flow_mask, set_flow_mask, has_flow_mask_case, clear_flow_mask: u32 => has_flow_mask, HasFlowMask::FlowMask;
    bike_share_cost, set_bike_share_cost, has_bike_share_cost_case, clear_bike_share_cost: f32 => has_bike_share_cost, HasBikeShareCost::BikeShareCost;
    bike_share_penalty, set_bike_share_penalty, has_bike_share_penalty_case, clear_bike_share_penalty: f32 => has_bike_share_penalty, HasBikeSharePenalty::BikeSharePenalty;
    rail_ferry_cost, set_rail_ferry_cost, has_rail_ferry_cost_case, clear_rail_ferry_cost: f32 => has_rail_ferry_cost, HasRailFerryCost::RailFerryCost;
    use_rail_ferry, set_use_rail_ferry, has_use_rail_ferry_case, clear_use_rail_ferry: f32 => has_use_rail_ferry, HasUseRailFerry::UseRailFerry;
    ignore_closures, set_ignore_closures, has_ignore_closures_case, clear_ignore_closures: bool => has_ignore_closures, HasIgnoreClosures::IgnoreClosures;
    service_penalty, set_service_penalty, has_service_penalty_case, clear_service_penalty: f32 => has_service_penalty, HasServicePenalty::ServicePenalty;
    use_tracks, set_use_tracks, has_use_tracks_case, clear_use_tracks: f32 => has_use_tracks, HasUseTracks::UseTracks;
    use_distance, set_use_distance, has_use_distance_case, clear_use_distance: f32 => has_use_distance, HasUseDistance::UseDistance;
    use_living_streets, set_use_living_streets, has_use_living_streets_case, clear_use_living_streets: f32 => has_use_living_streets, HasUseLivingStreets::UseLivingStreets;
    service_factor, set_service_factor, has_service_factor_case, clear_service_factor: f32 => has_service_factor, HasServiceFactor::ServiceFactor;
    closure_factor, set_closure_factor, has_closure_factor_case, clear_closure_factor: f32 => has_closure_factor, HasClosureFactor::ClosureFactor;
    private_access_penalty, set_private_access_penalty, has_private_access_penalty_case, clear_private_access_penalty: f32 => has_private_access_penalty, HasPrivateAccessPenalty::PrivateAccessPenalty;
    restriction_probability, set_restriction_probability, has_restriction_probability_case, clear_restriction_probability: u32 => has_restriction_probability, HasRestrictionProbability::RestrictionProbability;
    elevator_penalty, set_elevator_penalty, has_elevator_penalty_case, clear_elevator_penalty: f32 => has_elevator_penalty, HasElevatorPenalty::ElevatorPenalty;
    hgv_no_access_penalty, set_hgv_no_access_penalty, has_hgv_no_access_penalty_case, clear_hgv_no_access_penalty: f32 => has_hgv_no_access_penalty, HasHgvNoAccessPenalty::HgvNoAccessPenalty;
    speed_penalty_factor, set_speed_penalty_factor, has_speed_penalty_factor_case, clear_speed_penalty_factor: f32 => has_speed_penalty_factor, HasSpeedPenaltyFactor::SpeedPenaltyFactor;
    multimodal_start_end_max_distance, set_multimodal_start_end_max_distance, has_multimodal_start_end_max_distance_case, clear_multimodal_start_end_max_distance: u32 => has_multimodal_start_end_max_distance, HasMultimodalStartEndMaxDistance::MultimodalStartEndMaxDistance;
    low_class_factor, set_low_class_factor, has_low_class_factor_case, clear_low_class_factor: f32 => has_low_class_factor, HasLowClassFactor::LowClassFactor;
    steps_factor, set_steps_factor, has_steps_factor_case, clear_steps_factor: f32 => has_steps_factor, HasStepsFactor::StepsFactor;
    use_curvature, set_use_curvature, has_use_curvature_case, clear_use_curvature: f32 => has_use_curvature, HasUseCurvature::UseCurvature;
}

/// C++-style accessors for [`Costing`].
pub trait CostingExt {
    /// `options()`: the options, or a shared empty default when unset.
    fn options(&self) -> &Options;
    /// `mutable_options()`: creates the options when unset.
    fn mutable_options(&mut self) -> &mut Options;
    fn costing_type(&self) -> Type;
    fn set_costing_type(&mut self, t: Type);
    fn name(&self) -> &str;
    fn set_name(&mut self, name: String);
    fn filter_closures(&self) -> bool;
    fn set_filter_closures(&mut self, v: bool);
}

fn default_options() -> &'static Options {
    static DEFAULT: std::sync::OnceLock<Options> = std::sync::OnceLock::new();
    DEFAULT.get_or_init(Options::default)
}

impl CostingExt for Costing {
    fn options(&self) -> &Options {
        match &self.has_options {
            Some(HasOptions::Options(o)) => o,
            None => default_options(),
        }
    }
    fn mutable_options(&mut self) -> &mut Options {
        let o = self
            .has_options
            .get_or_insert_with(|| HasOptions::Options(Options::default()));
        match o {
            HasOptions::Options(o) => o,
        }
    }
    fn costing_type(&self) -> Type {
        Type::try_from(self.r#type).unwrap_or(Type::None)
    }
    fn set_costing_type(&mut self, t: Type) {
        self.r#type = t as i32;
    }
    fn name(&self) -> &str {
        match &self.has_name {
            Some(HasName::Name(n)) => n,
            None => "",
        }
    }
    fn set_name(&mut self, name: String) {
        self.has_name = Some(HasName::Name(name));
    }
    fn filter_closures(&self) -> bool {
        // proto default of the oneof is false
        matches!(
            self.has_filter_closures,
            Some(HasFilterClosures::FilterClosures(true))
        )
    }
    fn set_filter_closures(&mut self, v: bool) {
        self.has_filter_closures = Some(HasFilterClosures::FilterClosures(v));
    }
}
