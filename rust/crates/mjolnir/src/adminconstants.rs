//! Port of `valhalla/mjolnir/adminconstants.h`.

use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_HOV_ACCESS, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS,
};

/// `AccessTypes`: the column order of [`K_COUNTRY_ACCESS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum AccessTypes {
    Trunk = 0,
    TrunkLink = 1,
    Track = 2,
    Footway = 3,
    Pedestrian = 4,
    Bridleway = 5,
    Cycleway = 6,
    Path = 7,
    Motorroad = 8,
}

const MOTOR: i32 = (K_AUTO_ACCESS
    | K_TRUCK_ACCESS
    | K_BUS_ACCESS
    | K_HOV_ACCESS
    | K_TAXI_ACCESS
    | K_MOTORCYCLE_ACCESS) as i32;
const PWB: i32 = (K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS) as i32;
const PWBM: i32 =
    (K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS | K_MOPED_ACCESS) as i32;
const PW: i32 = (K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS) as i32;
const BM: i32 = (K_BICYCLE_ACCESS | K_MOPED_ACCESS) as i32;

/// `kCountryAccess`: per-country default access for trunk, trunk_link, track, footway,
/// pedestrian, bridleway, cycleway, path and motorroad. -1 is NULL (no change from the default),
/// 0 no access. The C++ is an `unordered_map`; here the entries keep their declaration order.
pub const K_COUNTRY_ACCESS: &[(&str, [i32; 9])] = &[
    ("Australia", [-1, -1, -1, PWB, -1, -1, -1, -1, -1]),
    ("Austria", [MOTOR, MOTOR, -1, -1, -1, -1, -1, PW, -1]),
    ("Belarus", [-1, -1, -1, PWB, PWB, -1, PWB, -1, -1]),
    ("Belgium", [MOTOR, MOTOR, PWBM, -1, PWB, PW, PWBM, PWBM, -1]),
    ("Brazil", [-1, -1, -1, -1, -1, PWB, -1, -1, -1]),
    ("China", [-1, -1, -1, -1, PWB, -1, -1, PWBM, -1]),
    ("Denmark", [MOTOR, MOTOR, PWB, -1, -1, -1, PWB, -1, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("England", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("France", [MOTOR, MOTOR, -1, -1, PWB, -1, -1, PWBM, -1]),
    ("Finland", [-1, -1, -1, -1, PWB, -1, PWB, -1, -1]),
    // Germany - no overrides
    ("Greece", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("Hungary", [MOTOR, MOTOR, -1, -1, -1, -1, PWB, -1, -1]),
    ("Iceland", [-1, -1, -1, PWB, PWB, -1, PWB, -1, -1]),
    ("Ireland", [-1, -1, -1, -1, -1, PWB, -1, -1, -1]),
    ("Italy", [-1, -1, -1, -1, PWB, -1, -1, -1, -1]),
    // Netherlands allows bicycle access on trunk and trunk link without motorroad = yes
    ("Netherlands", [-1, -1, -1, -1, -1, -1, PWB, PWBM, -1]),
    ("Norway", [-1, -1, PWBM, PWB, PWB, -1, PWB, -1, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("Northern Ireland", [-1, -1, -1, -1, -1, PWB, -1, -1, -1]),
    ("Oman", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("Philippines", [-1, -1, -1, -1, PWB, PWB, PWB, PWBM, -1]),
    ("Poland", [-1, -1, -1, -1, -1, PWB, PWB, PWBM, -1]),
    ("Romania", [-1, -1, -1, -1, -1, PWBM, BM, PWBM, -1]),
    ("Russia", [-1, -1, -1, -1, -1, -1, BM, -1, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("Alba / Scotland", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("Slovakia", [MOTOR, MOTOR, -1, -1, -1, -1, -1, -1, -1]),
    // Spain allows bicycle access on trunk and trunk link without motorroad = yes
    ("Spain", [-1, -1, -1, -1, PWB, -1, -1, PWBM, -1]),
    ("Sweden", [-1, -1, -1, -1, PWB, PW, PWBM, -1, -1]),
    ("Switzerland", [MOTOR, MOTOR, -1, -1, -1, -1, PWBM, -1, -1]),
    ("ประเทศไทย", [-1, -1, -1, -1, PWB, PWB, PWB, PWBM, -1]),
    ("Türkiye", [-1, -1, -1, -1, -1, PW, PWB, -1, -1]),
    // Ukraine - no overrides
    ("United Kingdom", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("United States", [-1, -1, -1, -1, PWB, PWB, PWB, PWBM, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("Cymru / Wales", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
];

/// `kSupportedLanguages`: name -> (admin level, `;`-separated languages). The C++
/// `unordered_map` initializer lists "Cymru / Wales" twice; only the first (level 2) is kept, as
/// an `unordered_map` ignores the duplicate key.
pub const K_SUPPORTED_LANGUAGES: &[(&str, (u8, &str))] = &[
    ("Cymru / Wales", (2, "cy;en")),
    ("United Kingdom", (2, "en")),
    ("Ireland", (4, "ga")),
    ("Northern Ireland / Tuaisceart Éireann", (4, "ga")),
    ("Japan", (2, "ja;en")),
    ("Canada", (2, "en;fr")),
    ("Belarus", (2, "ru;be")),
    ("Singapore", (2, "en;zh;ms;ta")),
    ("Saudi Arabia", (2, "ar;en")),
    ("Catalonia", (4, "ca")),
    ("Valencian Community", (4, "ca")),
    ("Spain", (2, "es")),
];
