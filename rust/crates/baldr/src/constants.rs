// Constants and enums from valhalla/baldr/graphconstants.h
// Binary tile format is frozen — these values must match C++ exactly.

#![allow(dead_code)]

// OSM ID limits
pub const K_MAX_OSM_WAY_ID: u32 = 4294967295;

// Graph limits
pub const K_MAX_GRAPH_TILE_ID: u32 = 4194303; // 22 bits
pub const K_MAX_GRAPH_ID: u32 = 2097151; // 21 bits
pub const K_MAX_GRAPH_HIERARCHY: u32 = 7;

// Checksum
pub const K_TILE_HASH_BITS: u64 = 48;

// Invalid values
pub const K_INVALID_LABEL: u32 = u32::MAX;
pub const K_MAX_MULTI_PATH_ID: u8 = 127;
pub const K_INVALID_RESTRICTION: u8 = u8::MAX;

// Access bit constants (12 bits in DirectedEdge)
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

// Transit limits
pub const K_MAX_TRANSIT_DEPARTURES: u32 = 16777215;
pub const K_MAX_TRANSIT_STOPS: u32 = 65535;
pub const K_MAX_TRANSIT_ROUTES: u32 = 4095;
pub const K_MAX_TRANSIT_SCHEDULES: u32 = 4095;
pub const K_MAX_TRANSIT_BLOCK_ID: u32 = 1048575;
pub const K_MAX_TRANSIT_LINE_ID: u32 = 1048575;
pub const K_MAX_TRANSIT_DEPARTURE_TIME: u32 = 131071;
pub const K_MAX_TRANSIT_ELAPSED_TIME: u32 = 131071;
pub const K_MAX_START_TIME: u32 = 131071;
pub const K_MAX_END_TIME: u32 = 131071;
pub const K_MAX_END_DAY: u32 = 63;
pub const K_SCHEDULE_END_DAY: u32 = 60;
pub const K_MAX_FREQUENCY: u32 = 8191;
pub const K_MAX_TRANSFERS: u32 = 65535;
pub const K_MAX_TRANSFER_TIME: u32 = 65535;
pub const K_MAX_TRIP_ID: u32 = 536870912; // 29 bits

// Text/name list
pub const K_MAX_NAME_OFFSET: u32 = 16777215; // 24 bits

// Payment constants
pub const K_COINS: u8 = 1;
pub const K_NOTES: u8 = 2;
pub const K_ETC: u8 = 4;

// Density
pub const K_MAX_DENSITY: u32 = 15;

// Speed limits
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
pub const K_MAX_FERRY_SPEED_KPH: u32 = 40;
pub const K_PARKING_AISLE_SPEED: u32 = 15;
pub const K_DRIVE_THRU_SPEED: u32 = 10;
pub const K_DRIVETWAY_SPEED: u32 = 10;

// Road length
pub const K_MAX_INTERNAL_LENGTH: f32 = 32.0;
pub const K_MAX_TURN_CHANNEL_LENGTH: f32 = 200.0;

// Bicycle network
pub const K_NCN: u8 = 1;
pub const K_RCN: u8 = 2;
pub const K_LCN: u8 = 4;
pub const K_MCN: u8 = 8;
pub const K_MAX_BICYCLE_NETWORK: u8 = 15;

// Edge info
pub const K_MAX_EDGE_INFO_OFFSET: u32 = 33554431; // 25 bits
pub const K_MIN_EDGE_LENGTH: u32 = 1;
pub const K_MAX_EDGE_LENGTH: u32 = 16777215; // 24 bits

// Restrictions
pub const K_MAX_TURN_RESTRICTION_EDGES: u32 = 8;
pub const K_MAX_LANE_COUNT: u32 = 15;
pub const K_NUMBER_OF_EDGE_TRANSITIONS: u32 = 8;
pub const K_MAX_SHORTCUTS_FROM_NODE: u32 = 7;
pub const K_MAX_STOP_IMPACT: u32 = 7;
pub const K_MAX_GRADE_FACTOR: u32 = 15;
pub const K_MAX_CURVATURE_FACTOR: u32 = 15;
pub const K_MAX_ADDED_TIME: u32 = 255;

// Elevation
pub const K_NO_ELEVATION_DATA: f32 = -500.0;
pub const K_DEFAULT_INDOOR_SEARCH_CUTOFF: u32 = 300;
pub const K_DEFAULT_SEARCH_CUTOFF: u32 = 35000;
pub const K_MAX_INDOOR_SEARCH_CUTOFF: u32 = 1000;

// Level constants
pub const K_LEVEL_RANGE_SEPARATOR: f32 = 1048575.0;
pub const K_MIN_LEVEL: f32 = f32::MIN;
pub const K_MAX_LEVEL: f32 = f32::MAX;

// Heading
pub const K_MIN_METERS_OFFSET_FOR_HEADING: f32 = 15.0;

// Transit
pub const K_ONE_STOP_ID_SIZE: u32 = 256;
pub const K_PIVOT_DATE: &str = "2014-01-01";

// Day of week mask
pub const K_DOW_NONE: u8 = 0;
pub const K_SUNDAY: u8 = 1;
pub const K_MONDAY: u8 = 2;
pub const K_TUESDAY: u8 = 4;
pub const K_WEDNESDAY: u8 = 8;
pub const K_THURSDAY: u8 = 16;
pub const K_FRIDAY: u8 = 32;
pub const K_SATURDAY: u8 = 64;
pub const K_ALL_DAYS_OF_WEEK: u8 = 127;

// Traffic flow masks
pub const K_NO_FLOW_MASK: u8 = 0;
pub const K_FREE_FLOW_MASK: u8 = 1;
pub const K_CONSTRAINED_FLOW_MASK: u8 = 2;
pub const K_PREDICTED_FLOW_MASK: u8 = 4;
pub const K_CURRENT_FLOW_MASK: u8 = 8;
pub const K_DEFAULT_FLOW_MASK: u8 =
    K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK | K_PREDICTED_FLOW_MASK | K_CURRENT_FLOW_MASK;

// Restriction access
pub const K_ALLOW_NONE: u32 = 0;
pub const K_ALLOW_ALL: u32 = u32::MAX;
pub const K_FREE_FLOW_SECOND_OF_DAY: u32 = 0;
pub const K_CONSTRAINED_FLOW_SECOND_OF_DAY: u32 = 60 * 60 * 12;
pub const K_INVALID_SECONDS_OF_WEEK: u64 = 1048575;

// Road class enum — 3 bits in DirectedEdge
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum RoadClass {
    #[default]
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

impl RoadClass {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Motorway,
            1 => Self::Trunk,
            2 => Self::Primary,
            3 => Self::Secondary,
            4 => Self::Tertiary,
            5 => Self::Unclassified,
            6 => Self::Residential,
            7 => Self::ServiceOther,
            _ => Self::Invalid,
        }
    }

    pub fn to_str(self) -> &'static str {
        match self {
            Self::Motorway => "motorway",
            Self::Trunk => "trunk",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Tertiary => "tertiary",
            Self::Unclassified => "unclassified",
            Self::Residential => "residential",
            Self::ServiceOther => "service_other",
            Self::Invalid => "null",
        }
    }
}

// Traversability — 2 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Traversability {
    #[default]
    None = 0,
    Forward = 1,
    Backward = 2,
    Both = 3,
}

// Node type — 4 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum NodeType {
    #[default]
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

impl NodeType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::StreetIntersection,
            1 => Self::Gate,
            2 => Self::Bollard,
            3 => Self::TollBooth,
            4 => Self::TransitEgress,
            5 => Self::TransitStation,
            6 => Self::MultiUseTransitPlatform,
            7 => Self::BikeShare,
            8 => Self::Parking,
            9 => Self::MotorWayJunction,
            10 => Self::BorderControl,
            11 => Self::TollGantry,
            12 => Self::SumpBuster,
            13 => Self::BuildingEntrance,
            14 => Self::Elevator,
            _ => Self::StreetIntersection,
        }
    }
}

// Intersection type — 2 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum IntersectionType {
    #[default]
    Regular = 0,
    False = 1,
    DeadEnd = 2,
    Fork = 3,
}

impl IntersectionType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Regular,
            1 => Self::False,
            2 => Self::DeadEnd,
            3 => Self::Fork,
            _ => Self::Regular,
        }
    }
}

// Edge use — 6 bits (max 63)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Use {
    #[default]
    // Road specific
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
    // Bicycle
    Cycleway = 20,
    MountainBike = 21,
    Sidewalk = 24,
    // Pedestrian
    Footway = 25,
    Steps = 26,
    Path = 27,
    Pedestrian = 28,
    Bridleway = 29,
    RestArea = 30,
    ServiceArea = 31,
    PedestrianCrossing = 32,
    Elevator = 33,
    Escalator = 34,
    Platform = 35,
    // Other
    Other = 40,
    // Ferry
    Ferry = 41,
    RailFerry = 42,
    // Construction
    Construction = 43,
    // Transit
    Rail = 50,
    Bus = 51,
    EgressConnection = 52,
    PlatformConnection = 53,
    TransitConnection = 54,
    Size = 64,
}

impl Use {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Road,
            1 => Self::Ramp,
            2 => Self::TurnChannel,
            3 => Self::Track,
            4 => Self::Driveway,
            5 => Self::Alley,
            6 => Self::ParkingAisle,
            7 => Self::EmergencyAccess,
            8 => Self::DriveThru,
            9 => Self::Culdesac,
            10 => Self::LivingStreet,
            11 => Self::ServiceRoad,
            12 => Self::CycleStreet,
            20 => Self::Cycleway,
            21 => Self::MountainBike,
            24 => Self::Sidewalk,
            25 => Self::Footway,
            26 => Self::Steps,
            27 => Self::Path,
            28 => Self::Pedestrian,
            29 => Self::Bridleway,
            30 => Self::RestArea,
            31 => Self::ServiceArea,
            32 => Self::PedestrianCrossing,
            33 => Self::Elevator,
            34 => Self::Escalator,
            35 => Self::Platform,
            40 => Self::Other,
            41 => Self::Ferry,
            42 => Self::RailFerry,
            43 => Self::Construction,
            50 => Self::Rail,
            51 => Self::Bus,
            52 => Self::EgressConnection,
            53 => Self::PlatformConnection,
            54 => Self::TransitConnection,
            _ => Self::Road,
        }
    }

    pub fn to_str(self) -> &'static str {
        match self {
            Self::Road => "road",
            Self::Ramp => "ramp",
            Self::TurnChannel => "turn_channel",
            Self::Track => "track",
            Self::Driveway => "driveway",
            Self::Alley => "alley",
            Self::ParkingAisle => "parking_aisle",
            Self::EmergencyAccess => "emergency_access",
            Self::DriveThru => "drive_through",
            Self::Culdesac => "culdesac",
            Self::LivingStreet => "living_street",
            Self::ServiceRoad => "service_road",
            Self::CycleStreet => "cycle_street",
            Self::Cycleway => "cycleway",
            Self::MountainBike => "mountain_bike",
            Self::Sidewalk => "sidewalk",
            Self::Footway => "footway",
            Self::Steps => "steps",
            Self::Path => "path",
            Self::Pedestrian => "pedestrian",
            Self::Bridleway => "bridleway",
            Self::RestArea => "rest_area",
            Self::ServiceArea => "service_area",
            Self::PedestrianCrossing => "pedestrian_crossing",
            Self::Elevator => "elevator",
            Self::Escalator => "escalator",
            Self::Platform => "platform",
            Self::Other => "other",
            Self::Ferry => "ferry",
            Self::RailFerry => "rail-ferry",
            Self::Construction => "construction",
            Self::Rail => "rail",
            Self::Bus => "bus",
            Self::EgressConnection => "egress_connection",
            Self::PlatformConnection => "platform_connection",
            Self::TransitConnection => "transit_connection",
            _ => "null",
        }
    }
}

// TaggedValue — 8 bits, starts at 1
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TaggedValue {
    Layer = 1,
    Linguistic = 2,
    BssInfo = 3,
    Level = 4,
    LevelRef = 5,
    Landmark = 6,
    ConditionalSpeedLimits = 7,
    Levels = 8,
    OsmNodeIds = 9,
    // ASCII codes for backward compat
    Tunnel = b'1',
    Bridge = b'2',
}

impl TaggedValue {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Layer),
            2 => Some(Self::Linguistic),
            3 => Some(Self::BssInfo),
            4 => Some(Self::Level),
            5 => Some(Self::LevelRef),
            6 => Some(Self::Landmark),
            7 => Some(Self::ConditionalSpeedLimits),
            8 => Some(Self::Levels),
            9 => Some(Self::OsmNodeIds),
            b'1' => Some(Self::Tunnel),
            b'2' => Some(Self::Bridge),
            _ => None,
        }
    }
}

// Pronunciation alphabet
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PronunciationAlphabet {
    Ipa = 1,
    Katakana = 2,
    Jeita = 3,
    NtSampa = 4,
    None_ = 5,
}

// Language — 8 bits, 1–255
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    Ab = 1,
    Am = 2,
    Ar = 3,
    Az = 4,
    Be = 5,
    Bg = 6,
    Bn = 7,
    Bs = 8,
    Ca = 9,
    Ckb = 10,
    Cs = 11,
    Da = 12,
    De = 13,
    Dv = 14,
    Dz = 15,
    El = 16,
    En = 17,
    Es = 18,
    Et = 19,
    Fa = 20,
    Fi = 21,
    Fr = 22,
    Fy = 23,
    Gl = 24,
    He = 25,
    Hr = 26,
    Hu = 27,
    Hy = 28,
    Id = 29,
    Is = 30,
    It = 31,
    Ja = 32,
    Ka = 33,
    Kl = 34,
    Km = 35,
    Ko = 36,
    Lo = 37,
    Lt = 38,
    Lv = 39,
    Mg = 40,
    Mk = 41,
    Mn = 42,
    Mo = 43,
    Mt = 44,
    My = 45,
    Ne = 46,
    Nl = 47,
    No = 48,
    Oc = 49,
    Pap = 50,
    Pl = 51,
    Ps = 52,
    Pt = 53,
    Rm = 54,
    Ro = 55,
    Ru = 56,
    Sk = 57,
    Sl = 58,
    Sq = 59,
    Sr = 60,
    SrLatn = 61,
    Sv = 62,
    Tg = 63,
    Th = 64,
    Tk = 65,
    Tr = 66,
    Uk = 67,
    Ur = 68,
    Uz = 69,
    Vi = 70,
    Zh = 71,
    Cy = 72,
    Ta = 73,
    Ms = 74,
    None_ = 255,
}

impl Language {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ab,
            2 => Self::Am,
            3 => Self::Ar,
            4 => Self::Az,
            5 => Self::Be,
            6 => Self::Bg,
            7 => Self::Bn,
            8 => Self::Bs,
            9 => Self::Ca,
            10 => Self::Ckb,
            11 => Self::Cs,
            12 => Self::Da,
            13 => Self::De,
            14 => Self::Dv,
            15 => Self::Dz,
            16 => Self::El,
            17 => Self::En,
            18 => Self::Es,
            19 => Self::Et,
            20 => Self::Fa,
            21 => Self::Fi,
            22 => Self::Fr,
            23 => Self::Fy,
            24 => Self::Gl,
            25 => Self::He,
            26 => Self::Hr,
            27 => Self::Hu,
            28 => Self::Hy,
            29 => Self::Id,
            30 => Self::Is,
            31 => Self::It,
            32 => Self::Ja,
            33 => Self::Ka,
            34 => Self::Kl,
            35 => Self::Km,
            36 => Self::Ko,
            37 => Self::Lo,
            38 => Self::Lt,
            39 => Self::Lv,
            40 => Self::Mg,
            41 => Self::Mk,
            42 => Self::Mn,
            43 => Self::Mo,
            44 => Self::Mt,
            45 => Self::My,
            46 => Self::Ne,
            47 => Self::Nl,
            48 => Self::No,
            49 => Self::Oc,
            50 => Self::Pap,
            51 => Self::Pl,
            52 => Self::Ps,
            53 => Self::Pt,
            54 => Self::Rm,
            55 => Self::Ro,
            56 => Self::Ru,
            57 => Self::Sk,
            58 => Self::Sl,
            59 => Self::Sq,
            60 => Self::Sr,
            61 => Self::SrLatn,
            62 => Self::Sv,
            63 => Self::Tg,
            64 => Self::Th,
            65 => Self::Tk,
            66 => Self::Tr,
            67 => Self::Uk,
            68 => Self::Ur,
            69 => Self::Uz,
            70 => Self::Vi,
            71 => Self::Zh,
            72 => Self::Cy,
            73 => Self::Ta,
            74 => Self::Ms,
            255 => Self::None_,
            _ => Self::None_,
        }
    }

    pub fn to_str(self) -> &'static str {
        match self {
            Self::Ab => "ab",
            Self::Am => "am",
            Self::Ar => "ar",
            Self::Az => "az",
            Self::Be => "be",
            Self::Bg => "bg",
            Self::Bn => "bn",
            Self::Bs => "bs",
            Self::Ca => "ca",
            Self::Ckb => "ckb",
            Self::Cs => "cs",
            Self::Da => "da",
            Self::De => "de",
            Self::Dv => "dv",
            Self::Dz => "dz",
            Self::El => "el",
            Self::En => "en",
            Self::Es => "es",
            Self::Et => "et",
            Self::Fa => "fa",
            Self::Fi => "fi",
            Self::Fr => "fr",
            Self::Fy => "fy",
            Self::Gl => "gl",
            Self::He => "he",
            Self::Hr => "hr",
            Self::Hu => "hu",
            Self::Hy => "hy",
            Self::Id => "id",
            Self::Is => "is",
            Self::It => "it",
            Self::Ja => "ja",
            Self::Ka => "ka",
            Self::Kl => "kl",
            Self::Km => "km",
            Self::Ko => "ko",
            Self::Lo => "lo",
            Self::Lt => "lt",
            Self::Lv => "lv",
            Self::Mg => "mg",
            Self::Mk => "mk",
            Self::Mn => "mn",
            Self::Mo => "mo",
            Self::Mt => "mt",
            Self::My => "my",
            Self::Ne => "ne",
            Self::Nl => "nl",
            Self::No => "no",
            Self::Oc => "oc",
            Self::Pap => "pap",
            Self::Pl => "pl",
            Self::Ps => "ps",
            Self::Pt => "pt",
            Self::Rm => "rm",
            Self::Ro => "ro",
            Self::Ru => "ru",
            Self::Sk => "sk",
            Self::Sl => "sl",
            Self::Sq => "sq",
            Self::Sr => "sr",
            Self::SrLatn => "sr-Latn",
            Self::Sv => "sv",
            Self::Tg => "tg",
            Self::Th => "th",
            Self::Tk => "tk",
            Self::Tr => "tr",
            Self::Uk => "uk",
            Self::Ur => "ur",
            Self::Uz => "uz",
            Self::Vi => "vi",
            Self::Zh => "zh",
            Self::Cy => "cy",
            Self::Ta => "ta",
            Self::Ms => "ms",
            Self::None_ => "none",
        }
    }
}

// Speed type — 1 bit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SpeedType {
    #[default]
    Tagged = 0,
    Classified = 1,
}

// Cycle lane — 2 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum CycleLane {
    #[default]
    None = 0,
    Shared = 1,
    Dedicated = 2,
    Separated = 3,
}

// SAC scale — 3 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SacScale {
    #[default]
    None = 0,
    Hiking = 1,
    MountainHiking = 2,
    DemandingMountainHiking = 3,
    AlpineHiking = 4,
    DemandingAlpineHiking = 5,
    DifficultAlpineHiking = 6,
}

// MTB scale
pub const K_MAX_MTBS_SCALE: u32 = 6;
pub const K_MAX_MTBS_UPHILL_SCALE: u32 = 5;

// Surface — 3 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Surface {
    #[default]
    PavedSmooth = 0,
    Paved = 1,
    PavedRough = 2,
    Compacted = 3,
    Dirt = 4,
    Gravel = 5,
    Path = 6,
    Impassable = 7,
}

// Day of week
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DOW {
    None_ = 0,
    Sunday = 1,
    Monday = 2,
    Tuesday = 3,
    Wednesday = 4,
    Thursday = 5,
    Friday = 6,
    Saturday = 7,
}

// Month
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Month {
    None_ = 0,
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

// Transit type — 3 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TransitType {
    Tram = 0,
    Metro = 1,
    Rail = 2,
    Bus = 3,
    Ferry = 4,
    CableCar = 5,
    Gondola = 6,
    Funicular = 7,
}

// Restriction type — 4 bits
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RestrictionType {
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

// Access restriction types — 5 bits (max 31)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AccessType {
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

// Access restriction masks
pub const K_HAZMAT_MASK: u32 = 1;
pub const K_MAX_HEIGHT_MASK: u32 = 2;
pub const K_MAX_WIDTH_MASK: u32 = 4;
pub const K_MAX_LENGTH_MASK: u32 = 8;
pub const K_MAX_WEIGHT_MASK: u32 = 16;
pub const K_MAX_AXLE_LOAD_MASK: u32 = 32;
pub const K_MAX_AXLES_MASK: u32 = 64;

pub const K_INVALID_ACCESS_RESTRICTION_MASK: u8 = u8::MAX;

// Transfer type
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TransferType {
    Recommended = 0,
    Timed = 1,
    MinTime = 2,
    NotPossible = 3,
}

// Calendar exception type
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CalendarExceptionType {
    Added = 1,
    Removed = 2,
}

// HOV edge type — 1 bit
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum HovEdgeType {
    #[default]
    Hov2 = 0,
    Hov3 = 1,
}

// Elevation bins
pub const K_ELEVATION_BIN_SIZE: f32 = 2.0;
pub const K_MIN_ELEVATION: f32 = -500.0;
pub const K_MAX_ELEVATION: f32 = K_MIN_ELEVATION + (K_ELEVATION_BIN_SIZE * 4095.0);

// Turn type constants
pub const K_TURN_NONE: u32 = 0;
pub const K_TURN_SHARP_LEFT: u32 = 1;
pub const K_TURN_LEFT: u32 = 2;
pub const K_TURN_SLIGHT_LEFT: u32 = 3;
pub const K_TURN_CONTINUE: u32 = 4;
pub const K_TURN_SHARP_RIGHT: u32 = 5;
pub const K_TURN_RIGHT: u32 = 6;
pub const K_TURN_SLIGHT_RIGHT: u32 = 7;
pub const K_TURN_UTURN_LEFT: u32 = 9;
pub const K_TURN_UTURN_RIGHT: u32 = 10;
pub const K_ROUNDABOUT_CLOCKWISE: u32 = 11;
pub const K_ROUNDABOUT_COUNTERCLOCKWISE: u32 = 12;
pub const K_ROUNDABOUT_LEFT: u32 = 13;
pub const K_ROUNDABOUT_RIGHT: u32 = 14;
pub const K_ROUNDABOUT_SHARP_LEFT: u32 = 15;
pub const K_ROUNDABOUT_SHARP_RIGHT: u32 = 16;
pub const K_UTURN: u32 = 17;
pub const K_EXIT_RIGHT: u32 = 18;
pub const K_EXIT_LEFT: u32 = 19;
pub const K_START_RIGHT: u32 = 20;
pub const K_START_LEFT: u32 = 21;
pub const K_END_RIGHT: u32 = 22;
pub const K_END_LEFT: u32 = 23;
pub const K_ROUNDABOUT_EXIT_RIGHT: u32 = 24;
pub const K_ROUNDABOUT_EXIT_LEFT: u32 = 25;
pub const K_ROUNDABOUT_EXIT_SHARP_RIGHT: u32 = 26;
pub const K_ROUNDABOUT_EXIT_SHARP_LEFT: u32 = 27;
