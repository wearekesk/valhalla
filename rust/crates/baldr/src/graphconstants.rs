//! Port of `valhalla/baldr/graphconstants.h`. Values are part of the frozen tile format.

use crate::c_enum;

pub const K_MAX_OSM_WAY_ID: u32 = 4_294_967_295;
pub const K_MAX_GRAPH_TILE_ID: u32 = 4_194_303;
pub const K_MAX_GRAPH_ID: u32 = 2_097_151;
pub const K_TILE_HASH_BITS: u64 = 48;
pub const K_INVALID_LABEL: u32 = u32::MAX;
pub const K_MAX_MULTI_PATH_ID: u8 = 127;
pub const K_INVALID_RESTRICTION: u8 = u8::MAX;

pub const K_AUTO_ACCESS: u16 = 1;
pub const K_PEDESTRIAN_ACCESS: u16 = 2;
pub const K_BICYCLE_ACCESS: u16 = 4;
pub const K_TRUCK_ACCESS: u16 = 8;
pub const K_EMERGENCY_ACCESS: u16 = 16;
pub const K_TAXI_ACCESS: u16 = 32;
pub const K_BUS_ACCESS: u16 = 64;
pub const K_HOV_ACCESS: u16 = 128;
pub const K_WHEELCHAIR_ACCESS: u16 = 256;
pub const K_MOPED_ACCESS: u16 = 512;
pub const K_MOTORCYCLE_ACCESS: u16 = 1024;
pub const K_ALL_ACCESS: u16 = 4095;
pub const K_VEHICULAR_ACCESS: u16 = K_AUTO_ACCESS
    | K_TRUCK_ACCESS
    | K_MOPED_ACCESS
    | K_MOTORCYCLE_ACCESS
    | K_TAXI_ACCESS
    | K_BUS_ACCESS
    | K_HOV_ACCESS;

pub const K_MAX_TRANSIT_DEPARTURES: u32 = 16_777_215;
pub const K_MAX_TRANSIT_STOPS: u32 = 65535;
pub const K_MAX_TRANSIT_ROUTES: u32 = 4095;
pub const K_MAX_TRANSIT_SCHEDULES: u32 = 4095;
pub const K_MAX_TRANSIT_BLOCK_ID: u32 = 1_048_575;
pub const K_MAX_TRANSIT_LINE_ID: u32 = 1_048_575;
pub const K_MAX_TRANSIT_DEPARTURE_TIME: u32 = 131_071;
pub const K_MAX_TRANSIT_ELAPSED_TIME: u32 = 131_071;
pub const K_MAX_START_TIME: u32 = 131_071;
pub const K_MAX_END_TIME: u32 = 131_071;
pub const K_MAX_END_DAY: u32 = 63;
pub const K_SCHEDULE_END_DAY: u32 = 60;
pub const K_MAX_FREQUENCY: u32 = 8191;
pub const K_MAX_TRANSFERS: u32 = 65535;
pub const K_MAX_TRANSFER_TIME: u32 = 65535;
pub const K_MAX_TRIP_ID: u32 = 536_870_912;
pub const K_MAX_NAME_OFFSET: u32 = 16_777_215;

pub const K_COINS: u8 = 1;
pub const K_NOTES: u8 = 2;
pub const K_ETC: u8 = 4;

c_enum! {
    pub struct Traversability(u8) {
        None = 0,
        Forward = 1,
        Backward = 2,
        Both = 3,
    }
}

pub const K_MAX_DENSITY: u32 = 15;

pub const K_UNLIMITED_SPEED_LIMIT: u8 = u8::MAX;
pub const K_MAX_ASSUMED_SPEED: u8 = 140;
pub const K_MAX_TRAFFIC_SPEED: u8 = 252;
pub const K_MAX_SPEED_KPH: u32 = if K_MAX_TRAFFIC_SPEED > K_MAX_ASSUMED_SPEED {
    K_MAX_TRAFFIC_SPEED as u32
} else {
    K_MAX_ASSUMED_SPEED as u32
};
pub const K_MAX_ASSUMED_TRUCK_SPEED: u32 = 120;
pub const K_MIN_SPEED_KPH: u32 = 5;
pub const K_MIN_VALID_SPEED_KPH: u32 = 1;
pub const K_DISABLE_FIXED_SPEED: u32 = 0;

#[inline]
#[must_use]
pub const fn valid_speed(speed: u32) -> bool {
    speed >= K_MIN_VALID_SPEED_KPH
}

pub const K_MAX_FERRY_SPEED_KPH: u32 = 40;
pub const K_PARKING_AISLE_SPEED: u32 = 15;
pub const K_DRIVE_THRU_SPEED: u32 = 10;
pub const K_DRIVEWAY_SPEED: u32 = 10;

c_enum! {
    pub struct RoadClass(u8) {
        Motorway = 0,
        Trunk = 1,
        Primary = 2,
        Secondary = 3,
        Tertiary = 4,
        Unclassified = 5,
        Residential = 6,
        ServiceOther = 7,
        Invalid = 8,
    }
}

impl RoadClass {
    /// Port of `stringToRoadClass` (keys are the capitalized enum names).
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "Motorway" => Self::Motorway,
            "Trunk" => Self::Trunk,
            "Primary" => Self::Primary,
            "Secondary" => Self::Secondary,
            "Tertiary" => Self::Tertiary,
            "Unclassified" => Self::Unclassified,
            "Residential" => Self::Residential,
            "ServiceOther" => Self::ServiceOther,
            _ => return None,
        })
    }

    /// Port of `to_string(RoadClass)`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "motorway",
            1 => "trunk",
            2 => "primary",
            3 => "secondary",
            4 => "tertiary",
            5 => "unclassified",
            6 => "residential",
            7 => "service_other",
            _ => "null",
        }
    }
}

pub const K_MAX_INTERNAL_LENGTH: f32 = 32.0;
pub const K_MAX_TURN_CHANNEL_LENGTH: f32 = 200.0;

pub const K_NCN: u8 = 1;
pub const K_RCN: u8 = 2;
pub const K_LCN: u8 = 4;
pub const K_MCN: u8 = 8;
pub const K_MAX_BICYCLE_NETWORK: u8 = 15;

pub const K_MAX_EDGE_INFO_OFFSET: u32 = 33_554_431;
pub const K_MIN_EDGE_LENGTH: u32 = 1;
pub const K_MAX_EDGE_LENGTH: u32 = 16_777_215;
pub const K_MAX_TURN_RESTRICTION_EDGES: u32 = 8;
pub const K_MAX_LANE_COUNT: u32 = 15;
pub const K_NUMBER_OF_EDGE_TRANSITIONS: u32 = 8;
pub const K_MAX_SHORTCUTS_FROM_NODE: u32 = 7;
pub const K_MAX_STOP_IMPACT: u32 = 7;
pub const K_MAX_GRADE_FACTOR: u32 = 15;
pub const K_MAX_CURVATURE_FACTOR: u32 = 15;
pub const K_MAX_ADDED_TIME: u32 = 255;

pub const K_NO_ELEVATION_DATA: f32 = -500.0;
pub const K_DEFAULT_INDOOR_SEARCH_CUTOFF: u32 = 300;
pub const K_DEFAULT_SEARCH_CUTOFF: u32 = 35000;
pub const K_MAX_INDOOR_SEARCH_CUTOFF: u32 = 1000;

pub const K_LEVEL_RANGE_SEPARATOR: f32 = 1_048_575.0;
/// `std::numeric_limits<float>::min()`: the smallest positive normal float, not the most negative.
pub const K_MIN_LEVEL: f32 = f32::MIN_POSITIVE;
pub const K_MAX_LEVEL: f32 = f32::MAX;

c_enum! {
    pub struct NodeType(u8) {
        StreetIntersection = 0,
        Gate = 1,
        Bollard = 2,
        TollBooth = 3,
        TransitEgress = 4,
        TransitStation = 5,
        MultiUseTransitPlatform = 6,
        BikeShare = 7,
        Parking = 8,
        MotorWayJunction = 9,
        BorderControl = 10,
        TollGantry = 11,
        SumpBuster = 12,
        BuildingEntrance = 13,
        Elevator = 14,
    }
}

impl NodeType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "street_intersection",
            1 => "gate",
            2 => "bollard",
            3 => "toll_booth",
            4 => "transit_egress",
            5 => "transit_station",
            6 => "multi_use_transit_platform",
            7 => "bike_share",
            8 => "parking",
            9 => "motor_way_junction",
            10 => "border_control",
            11 => "toll_gantry",
            12 => "sump_buster",
            13 => "building_entrance",
            14 => "elevator",
            _ => "null",
        }
    }
}

c_enum! {
    pub struct IntersectionType(u8) {
        Regular = 0,
        False = 1,
        DeadEnd = 2,
        Fork = 3,
    }
}

impl IntersectionType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "regular",
            1 => "false",
            2 => "dead-end",
            3 => "fork",
            _ => "null",
        }
    }
}

c_enum! {
    pub struct Use(u8) {
        Road = 0,
        Ramp = 1,
        TurnChannel = 2,
        Track = 3,
        Driveway = 4,
        Alley = 5,
        ParkingAisle = 6,
        EmergencyAccess = 7,
        DriveThru = 8,
        Culdesac = 9,
        LivingStreet = 10,
        ServiceRoad = 11,
        CycleStreet = 12,
        Cycleway = 20,
        MountainBike = 21,
        Sidewalk = 24,
        Footway = 25,
        Steps = 26,
        Path = 27,
        Pedestrian = 28,
        Bridleway = 29,
        PedestrianCrossing = 32,
        Elevator = 33,
        Escalator = 34,
        Platform = 35,
        Ladder = 36,
        RestArea = 30,
        ServiceArea = 31,
        Other = 40,
        Ferry = 41,
        RailFerry = 42,
        Construction = 43,
        Rail = 50,
        Bus = 51,
        EgressConnection = 52,
        PlatformConnection = 53,
        TransitConnection = 54,
        Size = 64,
    }
}

impl Use {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "road",
            1 => "ramp",
            2 => "turn_channel",
            3 => "track",
            4 => "driveway",
            5 => "alley",
            6 => "parking_aisle",
            7 => "emergency_access",
            8 => "drive_through",
            9 => "culdesac",
            10 => "living_street",
            11 => "service_road",
            12 => "cycle_street",
            20 => "cycleway",
            21 => "mountain_bike",
            24 => "sidewalk",
            25 => "footway",
            33 => "elevator",
            26 => "steps",
            36 => "ladder",
            34 => "escalator",
            27 => "path",
            28 => "pedestrian",
            35 => "platform",
            29 => "bridleway",
            32 => "pedestrian_crossing",
            30 => "rest_area",
            31 => "service_area",
            40 => "other",
            42 => "rail-ferry",
            41 => "ferry",
            50 => "rail",
            51 => "bus",
            52 => "egress_connection",
            53 => "platform_connection",
            54 => "transit_connection",
            43 => "construction",
            _ => "null",
        }
    }
}

c_enum! {
    /// Type byte that prefixes a tagged value in the `EdgeInfo` name list. Must start at 1.
    pub struct TaggedValue(u8) {
        Layer = 1,
        Linguistic = 2,
        BssInfo = 3,
        /// Deprecated in favour of `Levels`.
        Level = 4,
        LevelRef = 5,
        Landmark = 6,
        ConditionalSpeedLimits = 7,
        Levels = 8,
        OSMNodeIds = 9,
        Tunnel = b'1',
        Bridge = b'2',
    }
}

c_enum! {
    pub struct PronunciationAlphabet(u8) {
        Ipa = 1,
        Katakana = 2,
        Jeita = 3,
        NtSampa = 4,
        None = 5,
    }
}

macro_rules! languages {
    ($($var:ident = $val:literal, $s:literal;)*) => {
        c_enum! {
            pub struct Language(u8) {
                $($var = $val,)*
                None = 255,
            }
        }

        impl Language {
            /// Port of `stringLanguage`: unknown strings map to `None`.
            #[must_use]
            pub fn from_code(s: &str) -> Self {
                match s {
                    $($s => Self::$var,)*
                    _ => Self::None,
                }
            }

            /// Port of `to_string(Language)`: unknown values map to `"none"`.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self.0 {
                    $($val => $s,)*
                    _ => "none",
                }
            }
        }
    };
}

languages! {
    Ab = 1, "ab"; Am = 2, "am"; Ar = 3, "ar"; Az = 4, "az"; Be = 5, "be"; Bg = 6, "bg";
    Bn = 7, "bn"; Bs = 8, "bs"; Ca = 9, "ca"; Ckb = 10, "ckb"; Cs = 11, "cs"; Da = 12, "da";
    De = 13, "de"; Dv = 14, "dv"; Dz = 15, "dz"; El = 16, "el"; En = 17, "en"; Es = 18, "es";
    Et = 19, "et"; Fa = 20, "fa"; Fi = 21, "fi"; Fr = 22, "fr"; Fy = 23, "fy"; Gl = 24, "gl";
    He = 25, "he"; Hr = 26, "hr"; Hu = 27, "hu"; Hy = 28, "hy"; Id = 29, "id"; Is = 30, "is";
    It = 31, "it"; Ja = 32, "ja"; Ka = 33, "ka"; Kl = 34, "kl"; Km = 35, "km"; Ko = 36, "ko";
    Lo = 37, "lo"; Lt = 38, "lt"; Lv = 39, "lv"; Mg = 40, "mg"; Mk = 41, "mk"; Mn = 42, "mn";
    Mo = 43, "mo"; Mt = 44, "mt"; My = 45, "my"; Ne = 46, "ne"; Nl = 47, "nl"; No = 48, "no";
    Oc = 49, "oc"; Pap = 50, "pap"; Pl = 51, "pl"; Ps = 52, "ps"; Pt = 53, "pt"; Rm = 54, "rm";
    Ro = 55, "ro"; Ru = 56, "ru"; Sk = 57, "sk"; Sl = 58, "sl"; Sq = 59, "sq"; Sr = 60, "sr";
    SrLatn = 61, "sr-Latn"; Sv = 62, "sv"; Tg = 63, "tg"; Th = 64, "th"; Tk = 65, "tk";
    Tr = 66, "tr"; Uk = 67, "uk"; Ur = 68, "ur"; Uz = 69, "uz"; Vi = 70, "vi"; Zh = 71, "zh";
    Cy = 72, "cy"; Ta = 73, "ta"; Ms = 74, "ms";
}

c_enum! {
    pub struct SpeedType(u8) {
        Tagged = 0,
        Classified = 1,
    }
}

impl SpeedType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "tagged",
            1 => "classified",
            _ => "null",
        }
    }
}

c_enum! {
    pub struct CycleLane(u8) {
        None = 0,
        Shared = 1,
        Dedicated = 2,
        Separated = 3,
    }
}

impl CycleLane {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "none",
            1 => "shared",
            2 => "dedicated",
            3 => "separated",
            _ => "null",
        }
    }
}

c_enum! {
    pub struct SacScale(u8) {
        None = 0,
        Hiking = 1,
        MountainHiking = 2,
        DemandingMountainHiking = 3,
        AlpineHiking = 4,
        DemandingAlpineHiking = 5,
        DifficultAlpineHiking = 6,
    }
}

impl SacScale {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "none",
            1 => "hiking",
            2 => "mountain hiking",
            3 => "demanding mountain hiking",
            4 => "alpine hiking",
            5 => "demanding alpine hiking",
            6 => "difficult alpine hiking",
            _ => "null",
        }
    }
}

pub const K_MAX_MTB_SCALE: u32 = 6;
pub const K_MAX_MTB_UPHILL_SCALE: u32 = 5;

c_enum! {
    pub struct Surface(u8) {
        PavedSmooth = 0,
        Paved = 1,
        PavedRough = 2,
        Compacted = 3,
        Dirt = 4,
        Gravel = 5,
        Path = 6,
        Impassable = 7,
    }
}

impl Surface {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "paved_smooth",
            1 => "paved",
            2 => "paved_rough",
            3 => "compacted",
            4 => "dirt",
            5 => "gravel",
            6 => "path",
            7 => "impassable",
            _ => "null",
        }
    }
}

c_enum! {
    pub struct Dow(u8) {
        None = 0,
        Sunday = 1,
        Monday = 2,
        Tuesday = 3,
        Wednesday = 4,
        Thursday = 5,
        Friday = 6,
        Saturday = 7,
    }
}

c_enum! {
    pub struct Month(u8) {
        None = 0,
        Jan = 1,
        Feb = 2,
        Mar = 3,
        Apr = 4,
        May = 5,
        Jun = 6,
        Jul = 7,
        Aug = 8,
        Sep = 9,
        Oct = 10,
        Nov = 11,
        Dec = 12,
    }
}

c_enum! {
    pub struct TransitType(u8) {
        Tram = 0,
        Metro = 1,
        Rail = 2,
        Bus = 3,
        Ferry = 4,
        CableCar = 5,
        Gondola = 6,
        Funicular = 7,
    }
}

pub const K_PIVOT_DATE: &str = "2014-01-01";

pub const K_DOW_NONE: u8 = 0;
pub const K_SUNDAY: u8 = 1;
pub const K_MONDAY: u8 = 2;
pub const K_TUESDAY: u8 = 4;
pub const K_WEDNESDAY: u8 = 8;
pub const K_THURSDAY: u8 = 16;
pub const K_FRIDAY: u8 = 32;
pub const K_SATURDAY: u8 = 64;
pub const K_ALL_DAYS_OF_WEEK: u8 = 127;

c_enum! {
    pub struct RestrictionType(u8) {
        NoLeftTurn = 0,
        NoRightTurn = 1,
        NoStraightOn = 2,
        NoUTurn = 3,
        OnlyRightTurn = 4,
        OnlyLeftTurn = 5,
        OnlyStraightOn = 6,
        NoEntry = 7,
        NoExit = 8,
        NoTurn = 9,
        OnlyProbable = 10,
        NoProbable = 11,
    }
}

c_enum! {
    pub struct AccessType(u8) {
        Hazmat = 0,
        MaxHeight = 1,
        MaxWidth = 2,
        MaxLength = 3,
        MaxWeight = 4,
        MaxAxleLoad = 5,
        TimedAllowed = 6,
        TimedDenied = 7,
        DestinationAllowed = 8,
        MaxAxles = 9,
    }
}

pub const K_HAZMAT_MASK: u32 = 1;
pub const K_MAX_HEIGHT_MASK: u32 = 2;
pub const K_MAX_WIDTH_MASK: u32 = 4;
pub const K_MAX_LENGTH_MASK: u32 = 8;
pub const K_MAX_WEIGHT_MASK: u32 = 16;
pub const K_MAX_AXLE_LOAD_MASK: u32 = 32;
pub const K_MAX_AXLES_MASK: u32 = 64;

pub const K_ACCESS_RESTRICTION_MASKS: [u8; 32] = {
    let mut masks = [0u8; 32];
    masks[0] = K_HAZMAT_MASK as u8;
    masks[1] = K_MAX_HEIGHT_MASK as u8;
    masks[2] = K_MAX_WIDTH_MASK as u8;
    masks[3] = K_MAX_LENGTH_MASK as u8;
    masks[4] = K_MAX_WEIGHT_MASK as u8;
    masks[5] = K_MAX_AXLE_LOAD_MASK as u8;
    masks[9] = K_MAX_AXLES_MASK as u8;
    masks
};
pub const K_INVALID_ACCESS_RESTRICTION_MASK: u8 = u8::MAX;

pub const K_MIN_METERS_OFFSET_FOR_HEADING: f32 = 15.0;

/// Port of `GetOffsetForHeading`.
#[must_use]
pub fn get_offset_for_heading(road_class: RoadClass, use_: Use) -> f32 {
    let rc = road_class.0;
    let mut offset = K_MIN_METERS_OFFSET_FOR_HEADING;
    if rc < 2 {
        offset *= 1.6;
    } else if rc < 5 {
        offset *= 1.4;
    }
    if matches!(
        use_,
        Use::Cycleway
            | Use::MountainBike
            | Use::Footway
            | Use::Steps
            | Use::Ladder
            | Use::Path
            | Use::Pedestrian
            | Use::Bridleway
    ) {
        offset *= 0.5;
    }
    offset
}

pub const K_ONE_STOP_ID_SIZE: u32 = 256;

c_enum! {
    pub struct TransferType(u8) {
        Recommended = 0,
        Timed = 1,
        MinTime = 2,
        NotPossible = 3,
    }
}

c_enum! {
    pub struct CalendarExceptionType(u8) {
        Added = 1,
        Removed = 2,
    }
}

pub const K_NO_FLOW_MASK: u8 = 0;
pub const K_FREE_FLOW_MASK: u8 = 1;
pub const K_CONSTRAINED_FLOW_MASK: u8 = 2;
pub const K_PREDICTED_FLOW_MASK: u8 = 4;
pub const K_CURRENT_FLOW_MASK: u8 = 8;
pub const K_DEFAULT_FLOW_MASK: u8 =
    K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK | K_PREDICTED_FLOW_MASK | K_CURRENT_FLOW_MASK;

pub const K_ALLOW_NONE: u32 = 0;
pub const K_ALLOW_ALL: u32 = u32::MAX;
pub const K_FREE_FLOW_SECOND_OF_DAY: u32 = 0;
pub const K_CONSTRAINED_FLOW_SECOND_OF_DAY: u32 = 60 * 60 * 12;
pub const K_INVALID_SECONDS_OF_WEEK: u64 = 1_048_575;

c_enum! {
    pub struct HOVEdgeType(u8) {
        HOV2 = 0,
        HOV3 = 1,
    }
}

impl HOVEdgeType {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self.0 {
            0 => "HOV-2",
            1 => "HOV-3",
            _ => "null",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_strings() {
        assert_eq!(Use::Ferry.as_str(), "ferry");
        assert_eq!(Use(13).as_str(), "null");
        assert_eq!(RoadClass::ServiceOther.as_str(), "service_other");
        assert_eq!(Language::from_code("sr-Latn"), Language::SrLatn);
        assert_eq!(Language::from_code("xx"), Language::None);
        assert_eq!(Language(200).as_str(), "none");
        assert_eq!(TaggedValue::Tunnel.0, b'1');
        assert_eq!(format!("{:?}", Use(13)), "Use(13)");
        assert_eq!(format!("{:?}", Use::Ferry), "Use::Ferry");
        assert_eq!(K_VEHICULAR_ACCESS, 1 | 8 | 512 | 1024 | 32 | 64 | 128);
        assert_eq!(K_MAX_SPEED_KPH, 252);
    }

    #[test]
    fn heading_offsets() {
        assert!((get_offset_for_heading(RoadClass::Motorway, Use::Road) - 24.0).abs() < 1e-5);
        assert!((get_offset_for_heading(RoadClass::Tertiary, Use::Footway) - 10.5).abs() < 1e-5);
        assert!((get_offset_for_heading(RoadClass::Residential, Use::Road) - 15.0).abs() < 1e-5);
    }
}
