//! Port of `valhalla/baldr/openlr.h` (`OpenLR` White Paper v1.5 rev 2, binary format version 3).

use midgard::PointLL;

use crate::predicted_speeds::{decode64, encode64};

const GEOM_SCALE: f64 = 100_000.0;

fn sgn_f(v: f64) -> i32 {
    i32::from(0.0 < v) - i32::from(v < 0.0)
}

fn sgn_i(v: i32) -> i32 {
    i32::from(0 < v) - i32::from(v < 0)
}

/// Big endian `B`-byte signed integer (`fixed<int32_t, B>`).
fn fixed(raw: &[u8], index: &mut usize, bytes: u32) -> f64 {
    let mut value: i32 = 0;
    for _ in 0..bytes {
        value = (value << 8) | i32::from(raw[*index]);
        *index += 1;
    }
    let shift = 32 - bytes * 8;
    f64::from((value << shift) >> shift)
}

/// p. 44 Equation 1: decimal coordinates to integer
fn decimal2integer(value: f64) -> i32 {
    (f64::from(sgn_f(value)) * 0.5 + value * f64::from(1i32 << 24) / 360.0) as i32
}

/// p. 45 Equation 2: integer to decimal coordinates
fn integer2decimal(value: i32) -> f64 {
    (f64::from(value) - f64::from(sgn_i(value)) * 0.5) * 360.0 / f64::from(1i32 << 24)
}

/// p. 48 Equation 6: bearing
fn bearing2integer(value: f64) -> i32 {
    (value / 11.25) as i32
}

fn integer2bearing(value: i32) -> f64 {
    f64::from(value) * 11.25 + 11.25 / 2.0
}

/// p. 48 Equation 7: distance to next point
fn distance2integer(value: f64) -> i32 {
    (value / 58.6) as i32
}

fn integer2distance(value: u32) -> f64 {
    f64::from(value) * 58.6
}

/// Form of way (5.2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum FormOfWay {
    #[default]
    Undefined = 0,
    Motorway = 1,
    MultipleCarriageway = 2,
    SingleCarriageway = 3,
    Roundabout = 4,
    TrafficSquare = 5,
    SlipRoad = 6,
    Other = 7,
}

impl FormOfWay {
    #[must_use]
    pub fn from_bits(v: u8) -> Self {
        match v & 0x07 {
            1 => Self::Motorway,
            2 => Self::MultipleCarriageway,
            3 => Self::SingleCarriageway,
            4 => Self::Roundabout,
            5 => Self::TrafficSquare,
            6 => Self::SlipRoad,
            7 => Self::Other,
            _ => Self::Undefined,
        }
    }
}

/// Location reference point (p.35, section 5.4).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LocationReferencePoint {
    pub longitude: f64,
    pub latitude: f64,
    /// 5.2.4 bearing
    pub bearing: f64,
    /// 5.2.5 distance to next LR-point
    pub distance: f64,
    /// 5.2.2 functional road class
    pub frc: u8,
    /// 5.2.6 lowest FRC to next LR-point
    pub lfrcnp: u8,
    /// 5.2.3 form of way
    pub fow: FormOfWay,
}

impl LocationReferencePoint {
    /// First or intermediate point decoded from its attribute bytes.
    #[must_use]
    pub fn from_attributes(
        longitude: f64,
        latitude: f64,
        attribute1: u8,
        attribute2: u8,
        attribute3: u8,
    ) -> Self {
        Self {
            longitude,
            latitude,
            bearing: integer2bearing(i32::from(attribute2 & 0x1f)),
            distance: integer2distance(u32::from(attribute3)),
            frc: (attribute1 >> 3) & 0x07,
            lfrcnp: (attribute2 >> 5) & 0x07,
            fow: FormOfWay::from_bits(attribute1),
        }
    }

    /// Last point decoded from its attribute bytes.
    #[must_use]
    pub fn from_last_attributes(
        longitude: f64,
        latitude: f64,
        attribute1: u8,
        attribute4: u8,
    ) -> Self {
        Self {
            longitude,
            latitude,
            bearing: integer2bearing(i32::from(attribute4 & 0x1f)),
            distance: 0.0,
            frc: (attribute1 >> 3) & 0x07,
            lfrcnp: 0,
            fow: FormOfWay::from_bits(attribute1),
        }
    }

    /// Build a point from non-OpenLR data, quantized the way it will be encoded. `prev` is the
    /// previous point of the reference (coordinates after the first are relative to it).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        longitude: f64,
        latitude: f64,
        bearing: f64,
        frc: u8,
        fow: FormOfWay,
        prev: Option<&LocationReferencePoint>,
        distance: f64,
        lfrcnp: u8,
    ) -> Self {
        let (longitude, latitude) = match prev {
            None => (
                integer2decimal(decimal2integer(longitude)),
                integer2decimal(decimal2integer(latitude)),
            ),
            Some(p) => (
                p.longitude + ((longitude - p.longitude) * GEOM_SCALE).round() / GEOM_SCALE,
                p.latitude + ((latitude - p.latitude) * GEOM_SCALE).round() / GEOM_SCALE,
            ),
        };
        Self {
            longitude,
            latitude,
            bearing: integer2bearing(bearing2integer(bearing)),
            distance: integer2distance(distance2integer(distance) as u32),
            frc,
            lfrcnp,
            fow,
        }
    }
}

/// 5.3.1 side of road
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum SideOfTheRoad {
    #[default]
    DirectlyOnRoadOrNotApplicable = 0,
    RightSideOfRoad = 1,
    LeftSideOfRoad = 2,
    BothSidesOfRoad = 3,
}

impl SideOfTheRoad {
    fn from_bits(v: u8) -> Self {
        match v & 3 {
            1 => Self::RightSideOfRoad,
            2 => Self::LeftSideOfRoad,
            3 => Self::BothSidesOfRoad,
            _ => Self::DirectlyOnRoadOrNotApplicable,
        }
    }
}

/// 5.3.2 orientation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Orientation {
    #[default]
    NoOrientation = 0,
    FirstLrpTowardsSecond = 1,
    SecondLrpTowardsFirst = 2,
    BothDirections = 3,
}

impl Orientation {
    fn from_bits(v: u8) -> Self {
        match v & 3 {
            1 => Self::FirstLrpTowardsSecond,
            2 => Self::SecondLrpTowardsFirst,
            3 => Self::BothDirections,
            _ => Self::NoOrientation,
        }
    }
}

pub const OPENLR_VERSION: u8 = 3;

/// Status byte (p.55), LSB first: `version:3, has_attributes:1, ArF0:1, is_point:1, ArF1:1, rfu:1`.
const STATUS_LINE: u8 = OPENLR_VERSION | (1 << 3);
const STATUS_POINT_ALONG_LINE: u8 = OPENLR_VERSION | (1 << 3) | (1 << 5);

/// Invalid references; messages follow upstream's `std::invalid_argument`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct OpenLrError(pub String);

/// Line or point-along-line location (section 3.1).
#[derive(Debug, Clone)]
pub struct OpenLr {
    pub lrps: Vec<LocationReferencePoint>,
    /// 5.2.9.1 positive offset in 1/256ths of the path length
    pub poff: u8,
    /// 5.2.9.2 negative offset in 1/256ths of the path length
    pub noff: u8,
    pub is_point_along_line: bool,
    pub orientation: Orientation,
    pub side_of_the_road: SideOfTheRoad,
}

impl PartialEq for OpenLr {
    /// Like upstream, `is_point_along_line` is not compared.
    fn eq(&self, o: &Self) -> bool {
        self.lrps.len() == o.lrps.len()
            && self.poff == o.poff
            && self.noff == o.noff
            && self.lrps == o.lrps
            && self.orientation == o.orientation
            && self.side_of_the_road == o.side_of_the_road
    }
}

impl OpenLr {
    /// Decode a binary reference (`base64_encoded` decodes base64 first).
    ///
    /// # Errors
    /// Unsupported version/status, wrong size, or invalid base64.
    pub fn decode(reference: &str, base64_encoded: bool) -> Result<Self, OpenLrError> {
        if base64_encoded {
            let decoded = decode64(reference).map_err(|e| OpenLrError(e.to_string()))?;
            Self::from_binary_with_ref(&decoded, reference)
        } else {
            Self::from_binary_with_ref(reference.as_bytes(), reference)
        }
    }

    /// Decode a binary reference.
    ///
    /// # Errors
    /// Unsupported version/status or wrong size.
    pub fn from_binary(raw: &[u8]) -> Result<Self, OpenLrError> {
        Self::from_binary_with_ref(raw, &String::from_utf8_lossy(raw))
    }

    fn from_binary_with_ref(raw: &[u8], reference: &str) -> Result<Self, OpenLrError> {
        let size = raw.len();
        let mut index = 0usize;
        let status = *raw.first().ok_or_else(|| {
            OpenLrError("invalid_version 0: Can only parse openlr version 3".into())
        })?;
        index += 1;
        let version = status & 0x07;
        let has_attributes = (status >> 3) & 1;
        let arf0 = (status >> 4) & 1;
        let is_point = (status >> 5) & 1;
        let arf1 = (status >> 6) & 1;
        if version != 3 {
            return Err(OpenLrError(format!(
                "invalid_version {version}: Can only parse openlr version 3"
            )));
        }
        let is_point_along_line = if arf1 == 0 && arf0 == 0 && has_attributes != 0 {
            is_point != 0
        } else {
            return Err(OpenLrError(format!(
                "OpenLR reference invalid status {}",
                String::from_utf8_lossy(raw)
            )));
        };

        if is_point_along_line {
            if size != 17 && size != 16 {
                return Err(OpenLrError(format!(
                    "OpenLR PointAlongLine reference is not the expected 17 bytes: size={size} reference={reference}"
                )));
            }
        } else if size < 16 {
            return Err(OpenLrError(format!(
                "OpenLR Line reference is too small reference={reference}size={size}"
            )));
        }

        let mut lrps = Vec::new();
        let mut longitude = integer2decimal(fixed(raw, &mut index, 3) as i32);
        let mut latitude = integer2decimal(fixed(raw, &mut index, 3) as i32);
        let mut attribute1 = raw[index];
        let mut attribute2 = raw[index + 1];
        let mut attribute3 = raw[index + 2];
        index += 3;
        lrps.push(LocationReferencePoint::from_attributes(
            longitude, latitude, attribute1, attribute2, attribute3,
        ));

        let orientation = if is_point_along_line {
            Orientation::from_bits(attribute1 >> 6)
        } else {
            Orientation::NoOrientation
        };

        // intermediate location reference points
        while index + 7 + 6 <= size {
            longitude += fixed(raw, &mut index, 2) / GEOM_SCALE;
            latitude += fixed(raw, &mut index, 2) / GEOM_SCALE;
            attribute1 = raw[index];
            attribute2 = raw[index + 1];
            attribute3 = raw[index + 2];
            index += 3;
            lrps.push(LocationReferencePoint::from_attributes(
                longitude, latitude, attribute1, attribute2, attribute3,
            ));
        }

        // last location reference point
        longitude += fixed(raw, &mut index, 2) / GEOM_SCALE;
        latitude += fixed(raw, &mut index, 2) / GEOM_SCALE;
        attribute1 = raw[index];
        let attribute4 = raw[index + 1];
        index += 2;

        let side_of_the_road = if is_point_along_line {
            SideOfTheRoad::from_bits(attribute1 >> 6)
        } else {
            SideOfTheRoad::DirectlyOnRoadOrNotApplicable
        };
        lrps.push(LocationReferencePoint::from_last_attributes(
            longitude, latitude, attribute1, attribute4,
        ));

        // offsets
        let mut poff = 0;
        if index < size && (attribute4 >> 6) & 1 != 0 {
            poff = raw[index];
            index += 1;
        }
        let mut noff = 0;
        if index < size && (attribute4 >> 5) & 1 != 0 {
            noff = raw[index];
        }

        Ok(Self {
            lrps,
            poff,
            noff,
            is_point_along_line,
            orientation,
            side_of_the_road,
        })
    }

    /// Build a reference from points.
    ///
    /// # Errors
    /// Fewer than 2 points, or 2 points whose offsets would overlap.
    pub fn new(
        lrps: Vec<LocationReferencePoint>,
        positive_offset_bucket: u8,
        negative_offset_bucket: u8,
        point_along_line: bool,
        orientation: Orientation,
        side_of_the_road: SideOfTheRoad,
    ) -> Result<Self, OpenLrError> {
        if lrps.len() < 2 {
            return Err(OpenLrError(
                "Only descriptors with at least 2 LRPs are supported by this implementation".into(),
            ));
        }
        if lrps.len() == 2
            && 255 - i32::from(positive_offset_bucket) < i32::from(negative_offset_bucket)
        {
            return Err(OpenLrError(
                "Positive offset cannot be greater than the negative offset when there are only two LRPs, as they would overlap".into(),
            ));
        }
        Ok(Self {
            lrps,
            poff: positive_offset_bucket,
            noff: negative_offset_bucket,
            is_point_along_line: point_along_line,
            orientation,
            side_of_the_road,
        })
    }

    /// Line location with default orientation/side.
    ///
    /// # Errors
    /// See [`OpenLr::new`].
    pub fn line(
        lrps: Vec<LocationReferencePoint>,
        poff: u8,
        noff: u8,
    ) -> Result<Self, OpenLrError> {
        Self::new(
            lrps,
            poff,
            noff,
            false,
            Orientation::NoOrientation,
            SideOfTheRoad::DirectlyOnRoadOrNotApplicable,
        )
    }

    #[must_use]
    pub fn get_first_coordinate(&self) -> PointLL {
        PointLL::new(self.lrps[0].longitude, self.lrps[0].latitude)
    }

    #[must_use]
    pub fn get_last_coordinate(&self) -> PointLL {
        let l = &self.lrps[self.lrps.len() - 1];
        PointLL::new(l.longitude, l.latitude)
    }

    /// Sum of the distances of all points but the last.
    #[must_use]
    pub fn get_length(&self) -> f64 {
        self.lrps[1..self.lrps.len() - 1]
            .iter()
            .fold(self.lrps[0].distance, |d, lrp| d + lrp.distance)
    }

    #[must_use]
    pub fn to_binary(&self) -> Vec<u8> {
        let mut result = Vec::new();
        let append2 = |r: &mut Vec<u8>, v: i32| {
            r.push((v >> 8) as u8);
            r.push(v as u8);
        };
        let append3 = |r: &mut Vec<u8>, v: i32| {
            r.push((v >> 16) as u8);
            r.push((v >> 8) as u8);
            r.push(v as u8);
        };

        result.push(if self.is_point_along_line {
            STATUS_POINT_ALONG_LINE
        } else {
            STATUS_LINE
        });

        let first = &self.lrps[0];
        let mut longitude = first.longitude;
        let mut latitude = first.latitude;
        append3(&mut result, decimal2integer(longitude));
        append3(&mut result, decimal2integer(latitude));
        let mut attr1 = ((first.frc & 0x7) << 3) | (first.fow as u8 & 0x7);
        if self.is_point_along_line {
            attr1 |= (self.orientation as u8) << 6;
        }
        result.push(attr1);
        result.push(((first.lfrcnp & 0x7) << 5) | (bearing2integer(first.bearing) & 0x1f) as u8);
        result.push(distance2integer(first.distance) as u8);

        for lrp in &self.lrps[1..self.lrps.len() - 1] {
            append2(
                &mut result,
                (GEOM_SCALE * (lrp.longitude - longitude)).round() as i32,
            );
            append2(
                &mut result,
                (GEOM_SCALE * (lrp.latitude - latitude)).round() as i32,
            );
            result.push(((lrp.frc & 0x7) << 3) | (lrp.fow as u8 & 0x7));
            result.push(((lrp.lfrcnp & 0x7) << 5) | (bearing2integer(lrp.bearing) & 0x1f) as u8);
            result.push(distance2integer(lrp.distance) as u8);
            longitude = lrp.longitude;
            latitude = lrp.latitude;
        }

        let pofff = self.poff != 0;
        let nofff = self.noff != 0;
        let last = &self.lrps[self.lrps.len() - 1];
        append2(
            &mut result,
            (GEOM_SCALE * (last.longitude - longitude)).round() as i32,
        );
        append2(
            &mut result,
            (GEOM_SCALE * (last.latitude - latitude)).round() as i32,
        );
        result.push(
            ((self.side_of_the_road as u8) << 6) | ((last.frc & 0x7) << 3) | (last.fow as u8 & 0x7),
        );
        result.push(
            (u8::from(pofff) << 6)
                | (u8::from(nofff) << 5)
                | (bearing2integer(last.bearing) & 0x1f) as u8,
        );

        if pofff {
            result.push(self.poff);
        }
        if nofff {
            result.push(self.noff);
        }
        result
    }

    #[must_use]
    pub fn to_base64(&self) -> String {
        encode64(&self.to_binary())
    }
}
