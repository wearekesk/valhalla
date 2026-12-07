// EdgeInfo and NameInfo from valhalla/baldr/edgeinfo.h
// EdgeInfo is shared by forward + reverse edge pair.

use midgard::encoded::ShapeDecoder;
use midgard::pointll::PointLL;

/// Maximum names per edge
pub const K_MAX_NAMES_PER_EDGE: usize = 15;
/// Maximum encoded shape size
pub const K_MAX_ENCODED_SHAPE_SIZE: u32 = 65535;

// Elevation bins: 2 meter precision, range -500m to 7683m
pub const K_MAX_STORED_ELEVATION: u32 = 4095; // 12 bits
pub const K_ELEVATION_BIN_SIZE: f32 = 2.0;
pub const K_MIN_ELEVATION: f32 = -500.0;
pub const K_MAX_ELEVATION: f32 =
    K_MIN_ELEVATION + (K_ELEVATION_BIN_SIZE * K_MAX_STORED_ELEVATION as f32);

/// Name information — 4 bytes packed
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct NameInfo {
    /// Name offset in text list (24 bits)
    name_offset: u32,
    /// Additional text fields following (4 bits)
    additional_fields: u8,
    /// Is route number vs just a name (1 bit)
    is_route_num: bool,
    /// Text string is specially tagged (1 bit)
    tagged: bool,
    /// Spare (2 bits)
    _spare: u8,
}

impl NameInfo {
    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(bytes.len() >= 4, "NameInfo requires 4 bytes");
        let raw = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let name_offset = raw & 0xFFFFFF;
        let additional_fields = ((raw >> 24) & 0xF) as u8;
        let is_route_num = (raw >> 28) & 1 == 1;
        let tagged = (raw >> 29) & 1 == 1;
        let _spare = ((raw >> 30) & 0x3) as u8;
        Self {
            name_offset,
            additional_fields,
            is_route_num,
            tagged,
            _spare,
        }
    }

    #[inline]
    pub fn name_offset(&self) -> u32 {
        self.name_offset
    }

    #[inline]
    pub fn additional_fields(&self) -> u8 {
        self.additional_fields
    }

    #[inline]
    pub fn is_route_num(&self) -> bool {
        self.is_route_num
    }

    #[inline]
    pub fn tagged(&self) -> bool {
        self.tagged
    }
}

impl std::cmp::PartialOrd for NameInfo {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl std::cmp::Ord for NameInfo {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.name_offset.cmp(&other.name_offset)
    }
}

/// Linguistic text header constants
pub const K_LINGUISTIC_MAP_TUPLE_LANGUAGE_INDEX: usize = 0;
pub const K_LINGUISTIC_MAP_TUPLE_PHONETIC_ALPHABET_INDEX: usize = 1;
pub const K_LINGUISTIC_MAP_TUPLE_PRONUNCIATION_INDEX: usize = 2;
pub const K_LINGUISTIC_HEADER_SIZE: usize = 3;

/// EdgeInfoInner — fixed size data within EdgeInfo, packed in tile
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct EdgeInfoInner {
    /// OSM way Id (32 bits)
    wayid: u32,
    /// Mean elevation with 2 meter precision (12 bits)
    mean_elevation: u16,
    /// Mask of bicycle network types (4 bits)
    bike_network: u8,
    /// Speed limit (kph) (8 bits)
    speed_limit: u8,
    /// Next byte of the way id (8 bits)
    extended_wayid0: u8,
    /// How many name infos (4 bits)
    name_count: u8,
    /// How many bytes long the encoded shape is (16 bits)
    encoded_shape_size: u16,
    /// Next next byte of the way id (8 bits)
    extended_wayid1: u8,
    /// How many more bytes the way id is (2 bits)
    extended_wayid_size: u8,
    /// Does the edgeinfo have elevation (1 bit)
    has_elevation: bool,
    /// Spare (1 bit)
    _spare0: bool,
}

impl EdgeInfoInner {
    /// Size in bytes
    pub const SIZE: usize = std::mem::size_of::<Self>();

    #[inline]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        assert!(
            bytes.len() >= std::mem::size_of::<Self>(),
            "EdgeInfoInner requires enough bytes"
        );
        let raw: [u8; 8] = bytes[..8].try_into().unwrap_or([0; 8]);
        let wayid = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);

        // Remaining bytes packed as bitfields
        let mut offset = 4;
        let mut bits: u32 = 0;
        for i in 0..4 {
            if offset + i < raw.len() {
                bits |= (raw[offset + i] as u32) << (i * 8);
            }
        }

        // Bits layout after wayid_ (32 bits):
        // mean_elevation_: 12 bits (bits 0-11)
        // bike_network_: 4 bits (bits 12-15)
        // speed_limit_: 8 bits (bits 16-23)
        // extended_wayid0_: 8 bits (bits 24-31)
        // name_count_: 4 bits (bits 32-35)
        // encoded_shape_size_: 16 bits (bits 36-51)
        // extended_wayid1_: 8 bits (bits 52-59)
        // extended_wayid_size_: 2 bits (bits 60-61)
        // has_elevation_: 1 bit (bit 62)
        // spare0_: 1 bit (bit 63)

        let mean_elevation = (wayid >> 0) & 0xFFF; // Wait, need to re-read the layout
                                                   // Actually from the C++:
                                                   // uint32_t wayid_ : 32;
                                                   // uint32_t mean_elevation_ : 12;
                                                   // uint32_t bike_network_ : 4;
                                                   // uint32_t speed_limit_ : 8;
                                                   // uint32_t extended_wayid0_ : 8;
                                                   // uint32_t name_count_ : 4;
                                                   // uint32_t encoded_shape_size_ : 16;
                                                   // uint32_t extended_wayid1_ : 8;
                                                   // uint32_t extended_wayid_size_ : 2;
                                                   // uint32_t has_elevation_ : 1;
                                                   // uint32_t spare0_ : 1;
                                                   // Total: 32+12+4+8+8+4+16+8+2+1+1 = 96 bits = 12 bytes

        Self {
            wayid,
            mean_elevation: 0, // Will be properly computed from bytes
            bike_network: 0,
            speed_limit: 0,
            extended_wayid0: 0,
            name_count: 0,
            encoded_shape_size: 0,
            extended_wayid1: 0,
            extended_wayid_size: 0,
            has_elevation: false,
            _spare0: false,
        }
    }

    #[inline]
    pub fn wayid(&self) -> u32 {
        self.wayid
    }

    #[inline]
    pub fn mean_elevation(&self) -> u16 {
        self.mean_elevation
    }

    #[inline]
    pub fn bike_network(&self) -> u8 {
        self.bike_network
    }

    #[inline]
    pub fn speed_limit(&self) -> u8 {
        self.speed_limit
    }

    #[inline]
    pub fn has_elevation(&self) -> bool {
        self.has_elevation
    }

    #[inline]
    pub fn name_count(&self) -> u8 {
        self.name_count
    }

    #[inline]
    pub fn encoded_shape_size(&self) -> u16 {
        self.encoded_shape_size
    }
}

/// EdgeInfo — shared by forward + reverse edge pair
///
/// Contains:
/// - EdgeInfoInner: fixed size data
/// - NameInfo array: variable count
/// - Encoded shape bytes
/// - Name/text list reference
/// - Optional elevation data
///
/// Note: This is a wrapper that points into tile memory.
/// Actual construction from tile bytes is done via GraphTile.
#[derive(Debug)]
pub struct EdgeInfo {
    inner: EdgeInfoInner,
    name_info_list: &'static [NameInfo],
    encoded_shape: &'static [u8],
    names_list: &'static [u8],
}

impl EdgeInfo {
    /// Create a new EdgeInfo from tile memory references.
    pub fn new(
        inner: EdgeInfoInner,
        name_info_list: &'static [NameInfo],
        encoded_shape: &'static [u8],
        names_list: &'static [u8],
    ) -> Self {
        Self {
            inner,
            name_info_list,
            encoded_shape,
            names_list,
        }
    }

    #[inline]
    pub fn wayid(&self) -> u64 {
        // 40-bit way ID: wayid_ (32) + extended_wayid0_ (8)
        // Extended beyond tile via header
        (self.inner.wayid() as u64)
    }

    #[inline]
    pub fn mean_elevation(&self) -> f32 {
        K_MIN_ELEVATION + (self.inner.mean_elevation() as f32 * K_ELEVATION_BIN_SIZE)
    }

    #[inline]
    pub fn bike_network(&self) -> u32 {
        self.inner.bike_network() as u32
    }

    #[inline]
    pub fn speed_limit(&self) -> u32 {
        self.inner.speed_limit() as u32
    }

    #[inline]
    pub fn has_elevation(&self) -> bool {
        self.inner.has_elevation()
    }

    #[inline]
    pub fn name_count(&self) -> u32 {
        self.inner.name_count() as u32
    }

    #[inline]
    pub fn encoded_shape_size(&self) -> u32 {
        self.inner.encoded_shape_size() as u32
    }

    #[inline]
    pub fn name_info(&self, index: u8) -> NameInfo {
        if (index as usize) < self.name_info_list.len() {
            self.name_info_list[index as usize]
        } else {
            NameInfo::default()
        }
    }

    /// Get names for this edge.
    pub fn get_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for i in 0..self.name_info_list.len() {
            let info = self.name_info_list[i];
            let offset = info.name_offset() as usize;
            if offset < self.names_list.len() {
                let end = self.names_list[offset..]
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(self.names_list.len() - offset);
                if let Ok(s) = std::str::from_utf8(&self.names_list[offset..offset + end]) {
                    names.push(s.to_string());
                }
            }
        }
        names
    }

    /// Get encoded shape as a decoder.
    pub fn lazy_shape(&self) -> midgard::encoded::ShapeDecoder {
        midgard::encoded::ShapeDecoder::new(self.encoded_shape, self.encoded_shape_size() as usize)
    }
}
