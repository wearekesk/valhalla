//! Port of `valhalla/baldr/landmark.h`.

/// Obvious landmark types for vehicle routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum LandmarkType {
    Fuel = 1,
    PostOffice = 2,
    Police = 3,
    FireStation = 4,
    CarWash = 5,
    Restaurant = 6,
    FastFood = 7,
    Cafe = 8,
    Bank = 9,
    Pharmacy = 10,
    Kindergarten = 11,
    Bar = 12,
    Hospital = 13,
    Pub = 14,
    Clinic = 15,
    Theatre = 16,
    Cinema = 17,
    Casino = 18,
}

pub const LANDMARK_TYPE_FIRST_VALUE: u8 = LandmarkType::Fuel as u8;
pub const LANDMARK_TYPE_LAST_VALUE: u8 = LandmarkType::Casino as u8;

const ALL: [LandmarkType; 18] = [
    LandmarkType::Fuel,
    LandmarkType::PostOffice,
    LandmarkType::Police,
    LandmarkType::FireStation,
    LandmarkType::CarWash,
    LandmarkType::Restaurant,
    LandmarkType::FastFood,
    LandmarkType::Cafe,
    LandmarkType::Bank,
    LandmarkType::Pharmacy,
    LandmarkType::Kindergarten,
    LandmarkType::Bar,
    LandmarkType::Hospital,
    LandmarkType::Pub,
    LandmarkType::Clinic,
    LandmarkType::Theatre,
    LandmarkType::Cinema,
    LandmarkType::Casino,
];

impl LandmarkType {
    #[must_use]
    pub fn from_u8(v: u8) -> Option<Self> {
        (LANDMARK_TYPE_FIRST_VALUE..=LANDMARK_TYPE_LAST_VALUE)
            .contains(&v)
            .then(|| ALL[usize::from(v - 1)])
    }
}

/// Errors where upstream throws.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LandmarkError {
    #[error("unknown landmark type")]
    UnknownType,
    #[error("Invalid Landmark string: too short")]
    TooShort,
    #[error("Invalid landmark type")]
    InvalidType,
}

/// `string_to_landmark_type`
///
/// # Errors
/// Unknown name.
pub fn string_to_landmark_type(s: &str) -> Result<LandmarkType, LandmarkError> {
    Ok(match s {
        "restaurant" => LandmarkType::Restaurant,
        "fast_food" => LandmarkType::FastFood,
        "cafe" => LandmarkType::Cafe,
        "fuel" => LandmarkType::Fuel,
        "bank" => LandmarkType::Bank,
        "pharmacy" => LandmarkType::Pharmacy,
        "kindergarten" => LandmarkType::Kindergarten,
        "bar" => LandmarkType::Bar,
        "hospital" => LandmarkType::Hospital,
        "post_office" => LandmarkType::PostOffice,
        "pub" => LandmarkType::Pub,
        "clinic" => LandmarkType::Clinic,
        "police" => LandmarkType::Police,
        "fire_station" => LandmarkType::FireStation,
        "car_wash" => LandmarkType::CarWash,
        "theatre" => LandmarkType::Theatre,
        "cinema" => LandmarkType::Cinema,
        "casino" => LandmarkType::Casino,
        _ => return Err(LandmarkError::UnknownType),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Landmark {
    pub id: i64,
    pub name: String,
    pub type_: LandmarkType,
    pub lng: f64,
    pub lat: f64,
}

impl Landmark {
    #[must_use]
    pub fn new(id: i64, name: &str, type_: LandmarkType, lng: f64, lat: f64) -> Self {
        Self {
            id,
            name: name.to_string(),
            type_,
            lng,
            lat,
        }
    }

    /// Decode the tagged-value form: 8 bytes of packed lon/lat, 1 type byte, then the name.
    ///
    /// # Errors
    /// Fewer than 10 bytes or an unknown type byte.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LandmarkError> {
        if bytes.len() < 10 {
            return Err(LandmarkError::TooShort);
        }
        let name = String::from_utf8_lossy(&bytes[9..]).into_owned();
        // `char` is signed upstream, so bytes above 127 are invalid too
        let type_ = LandmarkType::from_u8(bytes[8]).ok_or(LandmarkError::InvalidType)?;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&bytes[..8]);
        let ll = u64::from_le_bytes(raw);
        let lat = ((ll >> 32) & ((1u64 << 31) - 1)) as f64 / 1e7 - 90.0;
        let lng = (ll & ((1u64 << 32) - 1)) as f64 / 1e7 - 180.0;
        Ok(Self {
            id: 0,
            name,
            type_,
            lng,
            lat,
        })
    }

    /// Encode to the tagged-value form (lon/lat packed into 63 bits at 7 digit precision).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let ll = ((self.lng + 180.0) * 1e7 + 0.5) as u64
            | (((self.lat + 90.0) * 1e7 + 0.5) as u64) << 32;
        let mut value = ll.to_le_bytes().to_vec();
        value.push(self.type_ as u8);
        value.extend_from_slice(self.name.as_bytes());
        value
    }
}
