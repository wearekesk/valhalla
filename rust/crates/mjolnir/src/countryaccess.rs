//! Port of `valhalla/mjolnir/countryaccess.h` / `src/mjolnir/countryaccess.cc`, plus the
//! `AccessTypes` / `kCountryAccess` tables of `valhalla/mjolnir/adminconstants.h` they use.

use baldr::DirectedEdge;
use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS,
    K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS,
    K_WHEELCHAIR_ACCESS, RoadClass, Use,
};

use crate::osmaccess::OSMAccess;

/// `AccessTypes`: index into a country access vector.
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

const AUTO: u16 = K_AUTO_ACCESS;
const PED: u16 = K_PEDESTRIAN_ACCESS;
const WHEEL: u16 = K_WHEELCHAIR_ACCESS;
const BIKE: u16 = K_BICYCLE_ACCESS;
const MOPED: u16 = K_MOPED_ACCESS;
const VEHICLES: i32 =
    (AUTO | K_TRUCK_ACCESS | K_BUS_ACCESS | K_HOV_ACCESS | K_TAXI_ACCESS | K_MOTORCYCLE_ACCESS)
        as i32;
const PWB: i32 = (PED | WHEEL | BIKE) as i32;
const PWBM: i32 = (PED | WHEEL | BIKE | MOPED) as i32;
const PW: i32 = (PED | WHEEL) as i32;
const BM: i32 = (BIKE | MOPED) as i32;
const MB: i32 = (MOPED | BIKE) as i32;

/// `kCountryAccess`: per-country overrides in [`AccessTypes`] order (trunk, trunk_link, track,
/// footway, pedestrian, bridleway, cycleway, path, motorroad). `-1` means no change from the
/// default access, `0` no access.
pub const K_COUNTRY_ACCESS: &[(&str, [i32; 9])] = &[
    ("Australia", [-1, -1, -1, PWB, -1, -1, -1, -1, -1]),
    ("Austria", [VEHICLES, VEHICLES, -1, -1, -1, -1, -1, PW, -1]),
    ("Belarus", [-1, -1, -1, PWB, PWB, -1, PWB, -1, -1]),
    (
        "Belgium",
        [VEHICLES, VEHICLES, PWBM, -1, PWB, PW, PWBM, PWBM, -1],
    ),
    ("Brazil", [-1, -1, -1, -1, -1, PWB, -1, -1, -1]),
    ("China", [-1, -1, -1, -1, PWB, -1, -1, PWBM, -1]),
    (
        "Denmark",
        [VEHICLES, VEHICLES, PWB, -1, -1, -1, PWB, -1, -1],
    ),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("England", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    (
        "France",
        [VEHICLES, VEHICLES, -1, -1, PWB, -1, -1, PWBM, -1],
    ),
    ("Finland", [-1, -1, -1, -1, PWB, -1, PWB, -1, -1]),
    // Germany - no overrides
    ("Greece", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("Hungary", [VEHICLES, VEHICLES, -1, -1, -1, -1, PWB, -1, -1]),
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
    ("Russia", [-1, -1, -1, -1, -1, -1, MB, -1, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("Alba / Scotland", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("Slovakia", [VEHICLES, VEHICLES, -1, -1, -1, -1, -1, -1, -1]),
    // Spain allows bicycle access on trunk and trunk link without motorroad = yes
    ("Spain", [-1, -1, -1, -1, PWB, -1, -1, PWBM, -1]),
    ("Sweden", [-1, -1, -1, -1, PWB, PW, PWBM, -1, -1]),
    (
        "Switzerland",
        [VEHICLES, VEHICLES, -1, -1, -1, -1, PWBM, -1, -1],
    ),
    ("ประเทศไทย", [-1, -1, -1, -1, PWB, PWB, PWB, PWBM, -1]),
    ("Türkiye", [-1, -1, -1, -1, -1, PW, PWB, -1, -1]),
    // Ukraine - no overrides
    ("United Kingdom", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
    ("United States", [-1, -1, -1, -1, PWB, PWB, PWB, PWBM, -1]),
    // Unused with latest admins, present for backwards compatibility with older admins db
    ("Cymru / Wales", [-1, -1, -1, -1, -1, PWB, PWB, -1, -1]),
];

/// Looks up a country in [`K_COUNTRY_ACCESS`].
pub fn country_access(country: &str) -> Option<&'static [i32; 9]> {
    K_COUNTRY_ACCESS
        .iter()
        .find(|(name, _)| *name == country)
        .map(|(_, access)| access)
}

/// `ProcessAccess`: removes or adds the `access_type` bits.
pub fn process_access(current_access: u32, country_access: u32, access_type: u32) -> u32 {
    let mut new_access = current_access;

    let current = (access_type & current_access) == access_type;
    let country = (access_type & country_access) == access_type;

    if current && !country {
        new_access &= !access_type;
    } else if !current && country {
        new_access |= access_type;
    }

    new_access
}

/// `GetAccess`: the new access for a directed edge. User-entered tags are kept, and a oneway in
/// the opposite direction blocks the matching modes.
pub fn get_access(
    current_access: u32,
    country_access: u32,
    oneway_vehicle: bool,
    oneway_bicycle: bool,
    oneway_pedestrian: bool,
    user_access: &OSMAccess,
) -> u32 {
    let mut new_access = current_access;

    if !oneway_pedestrian && !user_access.foot_tag() {
        new_access = process_access(
            new_access,
            country_access,
            u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS),
        );
    }

    if !oneway_bicycle && !user_access.bike_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_BICYCLE_ACCESS));
    }

    // if the reverse direction is oneway then do not add access for vehicles in the current
    // direction.
    if oneway_vehicle {
        return new_access;
    }

    if !user_access.auto_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_AUTO_ACCESS));
    }
    if !user_access.bus_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_BUS_ACCESS));
    }
    if !user_access.truck_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_TRUCK_ACCESS));
    }
    if !user_access.hov_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_HOV_ACCESS));
    }
    if !user_access.taxi_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_TAXI_ACCESS));
    }
    if !user_access.moped_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_MOPED_ACCESS));
    }
    if !user_access.motorcycle_tag() {
        new_access = process_access(new_access, country_access, u32::from(K_MOTORCYCLE_ACCESS));
    }

    new_access
}

/// `SetCountryAccess`: applies the country overrides to a directed edge's access.
///
/// `country_access` must hold the nine [`AccessTypes`] entries (C++ uses `std::vector::at`).
// branch structure follows countryaccess.cc
#[allow(clippy::if_not_else)]
pub fn set_country_access(
    directededge: &mut DirectedEdge,
    country_access: &[i32],
    user_access: &OSMAccess,
) {
    let mut forward = directededge.forwardaccess();
    let mut reverse = directededge.reverseaccess();

    let has = |mask: u32, bit: u16| mask & u32::from(bit) != 0;
    let vehicle_bits = [
        K_AUTO_ACCESS,
        K_TRUCK_ACCESS,
        K_EMERGENCY_ACCESS,
        K_TAXI_ACCESS,
        K_HOV_ACCESS,
        K_MOPED_ACCESS,
        K_MOTORCYCLE_ACCESS,
        K_BUS_ACCESS,
    ];
    let f_oneway_vehicle = vehicle_bits
        .iter()
        .any(|&b| has(forward, b) && !has(reverse, b));
    let r_oneway_vehicle = vehicle_bits
        .iter()
        .any(|&b| !has(forward, b) && has(reverse, b));

    let f_oneway_bicycle = has(forward, K_BICYCLE_ACCESS) && !has(reverse, K_BICYCLE_ACCESS);
    let r_oneway_bicycle = !has(forward, K_BICYCLE_ACCESS) && has(reverse, K_BICYCLE_ACCESS);

    let f_oneway_pedestrian =
        has(forward, K_PEDESTRIAN_ACCESS) && !has(reverse, K_PEDESTRIAN_ACCESS);
    let r_oneway_pedestrian =
        !has(forward, K_PEDESTRIAN_ACCESS) && has(reverse, K_PEDESTRIAN_ACCESS);

    // country_access[X] = -1 means that no default country overrides are needed.
    // user_access.<type>_tag() == true means that a user set the <type> tag.
    let at = |t: AccessTypes| country_access[t as usize];
    let apply = |forward: &mut u32, reverse: &mut u32, access: u32| {
        *forward = get_access(
            *forward,
            access,
            r_oneway_vehicle,
            r_oneway_bicycle,
            r_oneway_pedestrian,
            user_access,
        );
        *reverse = get_access(
            *reverse,
            access,
            f_oneway_vehicle,
            f_oneway_bicycle,
            f_oneway_pedestrian,
            user_access,
        );
    };

    let classification = directededge.classification();
    // motorroad override.  Only applies to RC <= kPrimary.  If no override is found in the
    // country access, just use the defaults which is no bicycles, mopeds or pedestrians.
    if classification.0 <= RoadClass::Primary.0 && user_access.motorroad_tag() {
        if at(AccessTypes::Motorroad) != -1 {
            apply(
                &mut forward,
                &mut reverse,
                at(AccessTypes::Motorroad) as u32,
            );
        } else {
            // do the trunk and trunk_link logic first
            if classification == RoadClass::Trunk {
                if directededge.link() && at(AccessTypes::TrunkLink) != -1 {
                    apply(
                        &mut forward,
                        &mut reverse,
                        at(AccessTypes::TrunkLink) as u32,
                    );
                } else if at(AccessTypes::Trunk) != -1 {
                    apply(&mut forward, &mut reverse, at(AccessTypes::Trunk) as u32);
                }
            }
            // now remove pedestian, moped and bike access if it is set.  This is the default for
            // motorroad_tag.
            let removed = !u32::from(PED | WHEEL | MOPED | BIKE);
            forward = get_access(
                forward,
                forward & removed,
                r_oneway_vehicle,
                r_oneway_bicycle,
                r_oneway_pedestrian,
                user_access,
            );
            reverse = get_access(
                reverse,
                reverse & removed,
                f_oneway_vehicle,
                f_oneway_bicycle,
                f_oneway_pedestrian,
                user_access,
            );
        }
    } else if classification == RoadClass::Trunk {
        // trunk and trunk_link
        if directededge.link() && at(AccessTypes::TrunkLink) != -1 {
            apply(
                &mut forward,
                &mut reverse,
                at(AccessTypes::TrunkLink) as u32,
            );
        } else if at(AccessTypes::Trunk) != -1 {
            apply(&mut forward, &mut reverse, at(AccessTypes::Trunk) as u32);
        }
    }

    // track, footway, pedestrian, bridleway, cycleway, and path
    let use_type = directededge.use_type();
    if use_type == Use::Track && at(AccessTypes::Track) != -1 {
        apply(&mut forward, &mut reverse, at(AccessTypes::Track) as u32);
    } else if (use_type == Use::Footway
        || use_type == Use::Sidewalk
        || use_type == Use::PedestrianCrossing)
        && at(AccessTypes::Footway) != -1
    {
        apply(&mut forward, &mut reverse, at(AccessTypes::Footway) as u32);
    } else if use_type == Use::Pedestrian && at(AccessTypes::Pedestrian) != -1 {
        apply(
            &mut forward,
            &mut reverse,
            at(AccessTypes::Pedestrian) as u32,
        );
    } else if use_type == Use::Bridleway && at(AccessTypes::Bridleway) != -1 {
        apply(
            &mut forward,
            &mut reverse,
            at(AccessTypes::Bridleway) as u32,
        );
    } else if use_type == Use::Cycleway && at(AccessTypes::Cycleway) != -1 {
        apply(&mut forward, &mut reverse, at(AccessTypes::Cycleway) as u32);
    } else if use_type == Use::Path && at(AccessTypes::Path) != -1 {
        apply(&mut forward, &mut reverse, at(AccessTypes::Path) as u32);
    }

    directededge.set_forwardaccess(forward);
    directededge.set_reverseaccess(reverse);
}
