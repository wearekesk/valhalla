//! Port of `valhalla/skadi/sample.h` and `src/skadi/sample.cc`.

// Numeric casts below reproduce the C++ implicit conversions (double -> size_t / uint16_t,
// int16_t -> double, ...) one for one.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

use bytes::Bytes;

use crate::source::{DirHgtSource, HgtBlob, HgtFormat, HgtSource, tile_corner};

// srtmgl1 holds 1x1 degree tiles but oversamples the edge of the tile by .5 seconds on all
// sides, so the center of pixel 0 is at the tile's lat,lon and there are 3601 pixels per row
// and per column.
/// Pixels per row and per column of a tile.
pub const HGT_DIM: usize = 3601;
/// Pixels per tile.
pub const HGT_PIXELS: usize = HGT_DIM * HGT_DIM;
/// Bytes of an uncompressed tile.
pub const HGT_BYTES: usize = std::mem::size_of::<i16>() * HGT_PIXELS;
/// Sample value marking a void.
pub const NO_DATA_VALUE: i16 = -32768;
const NO_DATA_HIGH: i16 = 16384;
const NO_DATA_LOW: i16 = -16384;
/// Number of 1x1 degree tiles on the globe.
pub const TILE_COUNT: usize = 180 * 360;
/// Size of the pool of unpacked buffers before buffers of unused tiles are recycled.
const UNPACKED_TILES_COUNT: usize = 50;

/// The no data value for this data source.
#[must_use]
pub fn get_no_data_value() -> f64 {
    f64::from(NO_DATA_VALUE)
}

/// The file name of a tile for a given index, e.g. `/N37/N37W122.hgt`.
#[must_use]
pub fn get_hgt_file_name(index: u16) -> String {
    let x = i32::from(index) % 360 - 180;
    let y = i32::from(index) / 360 - 90;
    let dir = format!("{}{:02}", if y < 0 { "/S" } else { "/N" }, y.abs());
    format!(
        "{dir}{dir}{}{:03}.hgt",
        if x < 0 { "W" } else { "E" },
        x.abs()
    )
}

/// Parses the tile index and format from a path, with the semantics of the C++ regex
/// `.*[/\\]([NS])([0-9]{2})([WE])([0-9]{3})\.hgt(\.(gz|lz4))?$`.
#[must_use]
pub fn parse_hgt_name(name: &str) -> Option<(u16, HgtFormat)> {
    let b = name.as_bytes();
    let (stem_end, format) = if b.ends_with(b".hgt") {
        (b.len() - 4, HgtFormat::Raw)
    } else if b.ends_with(b".hgt.gz") {
        (b.len() - 7, HgtFormat::Gzip)
    } else if b.ends_with(b".hgt.lz4") {
        (b.len() - 8, HgtFormat::Lz4)
    } else {
        return None;
    };
    // a separator, then e.g. N37W122
    if stem_end < 8 {
        return None;
    }
    let s = &b[stem_end - 8..stem_end];
    let digits = |r: &[u8]| -> Option<i32> {
        r.iter().try_fold(0i32, |acc, &c| {
            c.is_ascii_digit().then(|| acc * 10 + i32::from(c - b'0'))
        })
    };
    if !matches!(s[0], b'/' | b'\\') || !matches!(s[1], b'N' | b'S') || !matches!(s[4], b'W' | b'E')
    {
        return None;
    }
    let lat_deg = digits(&s[2..4])?;
    let lon_deg = digits(&s[5..8])?;
    let lon = lon_deg * if s[4] == b'E' { 1 } else { -1 } + 180;
    let lat = lat_deg * if s[1] == b'N' { 1 } else { -1 } + 90;
    if (0..360).contains(&lon) && (0..180).contains(&lat) {
        Some(((lat * 360 + lon) as u16, format))
    } else {
        None
    }
}

/// The tile index for a coordinate.
#[must_use]
pub fn get_tile_index<C: Coord>(coord: &C) -> u16 {
    coord.sample_params().0 as u16
}

/// A coordinate that can be sampled: `(lon, lat)` pairs, in the precision of their type.
///
/// The C++ templates are instantiated for `std::pair<double,double>`, `std::pair<float,float>`,
/// `PointLL` and `Point2`; float pairs keep float arithmetic where C++ does.
pub trait Coord {
    /// Returns the tile index as C++ computes it (an `int`, before narrowing to `uint16_t`)
    /// and the fractional pixel `(u, v)` within that tile.
    fn sample_params(&self) -> (i32, f64, f64);
}

impl Coord for (f64, f64) {
    fn sample_params(&self) -> (i32, f64, f64) {
        let lon = self.0.floor();
        let lat = self.1.floor();
        let index =
            i32::from((lat + 90.0) as i32 as u16) * 360 + i32::from((lon + 180.0) as i32 as u16);
        let u = (self.0 - lon) * (HGT_DIM - 1) as f64;
        let v = (1.0 - (self.1 - lat)) * (HGT_DIM - 1) as f64;
        (index, u, v)
    }
}

impl Coord for (f32, f32) {
    fn sample_params(&self) -> (i32, f64, f64) {
        let lon = self.0.floor();
        let lat = self.1.floor();
        let index =
            i32::from((lat + 90.0) as i32 as u16) * 360 + i32::from((lon + 180.0) as i32 as u16);
        let u = f64::from((self.0 - lon) * (HGT_DIM - 1) as f32);
        let v = (1.0 - f64::from(self.1 - lat)) * (HGT_DIM - 1) as f64;
        (index, u, v)
    }
}

macro_rules! midgard_coord {
    ($($t:ty),*) => {$(
        impl Coord for $t {
            fn sample_params(&self) -> (i32, f64, f64) {
                (self.first, self.second).sample_params()
            }
        }
    )*};
}
midgard_coord!(
    midgard::GeoPoint<f64>,
    midgard::GeoPoint<f32>,
    midgard::PointXY<f64>,
    midgard::PointXY<f32>
);

impl<T: Coord + ?Sized> Coord for &T {
    fn sample_params(&self) -> (i32, f64, f64) {
        (**self).sample_params()
    }
}

#[derive(Clone)]
enum Pixels {
    Raw(Bytes),
    Unpacked(Arc<Vec<u8>>),
}

impl Pixels {
    fn bytes(&self) -> &[u8] {
        match self {
            Pixels::Raw(b) => b,
            Pixels::Unpacked(v) => v,
        }
    }
}

/// Unpacked elevation tile data (C++ `tile_data`). Holding one keeps its buffer from being
/// recycled, like the C++ usage count.
#[derive(Clone)]
struct TileData {
    index: u16,
    data: Option<Pixels>,
}

impl TileData {
    fn empty() -> Self {
        Self {
            index: TILE_COUNT as u16,
            data: None,
        }
    }

    /// Big-endian sample `i`; out of bounds reads count as voids rather than reading past the
    /// buffer as C++ would.
    fn pixel(bytes: &[u8], i: usize) -> i16 {
        match bytes.get(2 * i..2 * i + 2) {
            Some(p) => i16::from_be_bytes([p[0], p[1]]),
            None => NO_DATA_VALUE,
        }
    }

    // names follow the C++ bilinear filter
    #[allow(clippy::many_single_char_names)]
    fn get(&self, u: f64, v: f64) -> f64 {
        let Some(data) = &self.data else {
            return get_no_data_value();
        };
        let data = data.bytes();
        let out_of_range = |v: i16| !(NO_DATA_LOW..=NO_DATA_HIGH).contains(&v);

        // integer pixel
        let x = u.floor() as usize;
        let y = v.floor() as usize;

        // coefficients
        let u_ratio = u - x as f64;
        let v_ratio = v - y as f64;
        let u_inv = 1.0 - u_ratio;
        let v_inv = 1.0 - v_ratio;
        let mut a_coef = u_inv * v_inv;
        let mut b_coef = u_ratio * v_inv;
        let mut c_coef = u_inv * v_ratio;
        let mut d_coef = u_ratio * v_ratio;

        // values
        let mut adjust = 0.0;
        let a = Self::pixel(data, y * HGT_DIM + x);
        let b = Self::pixel(data, y * HGT_DIM + x + 1);
        if out_of_range(a) {
            a_coef = 0.0;
        }
        if out_of_range(b) {
            b_coef = 0.0;
        }

        // first part of the bilinear interpolation
        let mut value = f64::from(a) * a_coef + f64::from(b) * b_coef;
        adjust += a_coef + b_coef;
        // only need the second part if you aren't right on the row; this also protects from
        // sampling past the end of the image
        if y < HGT_DIM - 1 {
            let c = Self::pixel(data, (y + 1) * HGT_DIM + x);
            let d = Self::pixel(data, (y + 1) * HGT_DIM + x + 1);
            if out_of_range(c) {
                c_coef = 0.0;
            }
            if out_of_range(d) {
                d_coef = 0.0;
            }
            value += f64::from(c) * c_coef + f64::from(d) * d_coef;
            adjust += c_coef + d_coef;
        }
        // if we are missing everything then give up
        if adjust == 0.0 {
            return get_no_data_value();
        }
        // if we were missing some we need to adjust by that
        value / adjust
    }
}

/// State of one tile slot (C++ `cache_item_t` minus the unpacked buffer).
enum Item {
    /// Nothing mapped yet; the source is asked on every access.
    Unloaded,
    /// Loaded but undecodable (C++ `format_t::UNKNOWN` with data).
    Unknown,
    Raw(Bytes),
    Compressed(HgtFormat, Bytes),
}

#[derive(Default)]
struct Pool {
    /// Indexes owning (or about to own) an unpacked buffer.
    reusable: BTreeSet<u16>,
    /// Unpacked buffers; a strong count of 1 means no tile handle uses it.
    unpacked: HashMap<u16, Arc<Vec<u8>>>,
    /// Unpacks in flight. No matter how many requests arrive, one unpack per tile runs.
    pending: HashMap<u16, Arc<OnceLock<TileData>>>,
}

struct Cache<S> {
    source: S,
    items: Box<[RwLock<Item>]>,
    pool: Mutex<Pool>,
    #[cfg(test)]
    unpacks: std::sync::atomic::AtomicUsize,
}

impl<S: HgtSource> Cache<S> {
    fn new(source: S) -> Self {
        Self {
            source,
            items: (0..TILE_COUNT)
                .map(|_| RwLock::new(Item::Unloaded))
                .collect(),
            pool: Mutex::new(Pool::default()),
            #[cfg(test)]
            unpacks: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn pool(&self) -> MutexGuard<'_, Pool> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets tile `index` so the next access asks the source again.
    fn reset(&self, index: u16) {
        let Some(item) = self.items.get(usize::from(index)) else {
            return;
        };
        *item.write().unwrap_or_else(PoisonError::into_inner) = Item::Unloaded;
        let mut pool = self.pool();
        pool.reusable.remove(&index);
        pool.unpacked.remove(&index);
    }

    fn load(&self, index: u16, item: &RwLock<Item>) {
        let mut slot = item.write().unwrap_or_else(PoisonError::into_inner);
        if !matches!(*slot, Item::Unloaded) {
            return;
        }
        let (lat, lon) = tile_corner(index);
        match self.source.get(lat, lon) {
            Ok(Some(HgtBlob {
                format: HgtFormat::Raw,
                bytes,
            })) => {
                if bytes.len() == HGT_BYTES {
                    *slot = Item::Raw(bytes);
                }
            }
            Ok(Some(HgtBlob { format, bytes })) => *slot = Item::Compressed(format, bytes),
            Ok(None) => {}
            Err(e) => tracing::warn!(
                "Failed to load elevation tile {}: {e}",
                get_hgt_file_name(index)
            ),
        }
    }

    /// Mirrors `cache_t::source`.
    fn source(&self, index: u16) -> TileData {
        // bail if it's out of bounds
        let Some(item) = self.items.get(usize::from(index)) else {
            return TileData::empty();
        };

        // if we don't have anything maybe it's lazy loaded
        if matches!(
            *item.read().unwrap_or_else(PoisonError::into_inner),
            Item::Unloaded
        ) {
            self.load(index, item);
        }

        let (format, packed) = match &*item.read().unwrap_or_else(PoisonError::into_inner) {
            Item::Unloaded | Item::Unknown => return TileData::empty(),
            Item::Raw(bytes) => {
                return TileData {
                    index,
                    data: Some(Pixels::Raw(bytes.clone())),
                };
            }
            Item::Compressed(format, bytes) => (*format, bytes.clone()),
        };

        // compressed: wait for an unpack in flight, reuse an unpacked buffer or unpack it
        let mut pool = self.pool();
        if let Some(pending) = pool.pending.get(&index) {
            let pending = Arc::clone(pending);
            drop(pool);
            return pending.wait().clone();
        }
        if let Some(unpacked) = pool.unpacked.get(&index) {
            return TileData {
                index,
                data: Some(Pixels::Unpacked(Arc::clone(unpacked))),
            };
        }

        let pending = Arc::new(OnceLock::new());
        pool.pending.insert(index, Arc::clone(&pending));

        let mut buffer = None;
        if pool.reusable.len() >= UNPACKED_TILES_COUNT {
            let free = pool.reusable.iter().copied().find(|i| {
                pool.unpacked
                    .get(i)
                    .is_some_and(|b| Arc::strong_count(b) == 1)
            });
            if let Some(i) = free {
                pool.reusable.remove(&i);
                buffer = pool
                    .unpacked
                    .remove(&i)
                    .and_then(|b| Arc::try_unwrap(b).ok());
            }
        }
        pool.reusable.insert(index);
        drop(pool);

        let mut buffer = buffer.unwrap_or_else(|| vec![0u8; HGT_BYTES]);
        #[cfg(test)]
        self.unpacks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let ok = unpack(format, &packed, &mut buffer);
        if !ok {
            *item.write().unwrap_or_else(PoisonError::into_inner) = Item::Unknown;
        }

        let mut pool = self.pool();
        let rv = if ok {
            let buffer = Arc::new(buffer);
            pool.unpacked.insert(index, Arc::clone(&buffer));
            TileData {
                index,
                data: Some(Pixels::Unpacked(buffer)),
            }
        } else {
            // C++ leaves the garbage buffer attached, where a thread that saw the compressed
            // format before the failure could still pick it up
            pool.reusable.remove(&index);
            TileData::empty()
        };
        pool.pending.remove(&index);
        // a second set cannot happen: only this thread created this pending entry
        let _ = pending.set(rv.clone());
        drop(pool);
        rv
    }
}

/// Decompresses `src` into `dst`, which holds exactly one raw tile.
///
/// A stream shorter than a tile leaves the remainder zeroed; bytes beyond a tile are consumed
/// (so the stream trailer is still verified) but dropped.
fn unpack(format: HgtFormat, src: &[u8], dst: &mut [u8]) -> bool {
    fn fill(mut reader: impl Read, dst: &mut [u8]) -> std::io::Result<()> {
        let mut filled = 0;
        while filled < dst.len() {
            match reader.read(&mut dst[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        dst[filled..].fill(0);
        std::io::copy(&mut reader, &mut std::io::sink())?;
        Ok(())
    }

    match format {
        HgtFormat::Gzip => {
            // zlib's inflateInit2(MAX_WBITS + 32) auto-detects gzip or zlib headers
            let result = if src.is_empty() {
                Err(std::io::ErrorKind::UnexpectedEof.into())
            } else if src.starts_with(&[0x1f, 0x8b]) {
                fill(flate2::read::GzDecoder::new(src), dst)
            } else {
                fill(flate2::read::ZlibDecoder::new(src), dst)
            };
            if result.is_err() {
                tracing::warn!("Corrupt gzip elevation data");
                return false;
            }
        }
        HgtFormat::Lz4 => {
            if fill(lz4_flex::frame::FrameDecoder::new(src), dst).is_err() {
                tracing::warn!("Corrupt lz4 elevation data");
                return false;
            }
        }
        HgtFormat::Raw => {
            tracing::warn!("Corrupt elevation data of unknown type");
            return false;
        }
    }
    true
}

/// Samples elevation tiles (C++ `skadi::sample`). Thread safe; share it behind an `Arc`.
pub struct Sample<S: HgtSource = DirHgtSource> {
    cache: Cache<S>,
}

impl Sample<DirHgtSource> {
    /// The tile index for a coordinate; see [`get_tile_index`].
    #[must_use]
    pub fn get_tile_index<C: Coord>(coord: &C) -> u16 {
        get_tile_index(coord)
    }

    /// Samples tiles found in the directory `data_source` (C++ `sample(const std::string&)`).
    #[must_use]
    pub fn new(data_source: &str) -> Self {
        Self::with_source(DirHgtSource::new(data_source))
    }

    /// C++ `sample(const ptree&)`: reads `additional_data.elevation`.
    ///
    /// `additional_data.elevation_url` (remote download of missing tiles) is not supported.
    #[must_use]
    pub fn from_config(config: &serde_json::Value) -> Self {
        let get = |pointer: &str| {
            config
                .pointer(pointer)
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
        };
        if !get("/additional_data/elevation_url").is_empty() {
            tracing::warn!("additional_data.elevation_url is not supported, ignoring it");
        }
        Self::new(get("/additional_data/elevation"))
    }

    /// Registers a raw tile at `path` as tile index 0. Used only in tests.
    #[doc(hidden)]
    pub fn add_single_tile(&self, path: &str) {
        self.cache.source.insert(0, path, HgtFormat::Raw);
        self.cache.reset(0);
    }

    /// Saves a tile named like `/N00/N00E005.hgt.gz` into the data source and makes it
    /// available (C++ `sample::store`). Returns true if it already existed.
    pub fn store(&self, path: &str, raw_data: &[u8]) -> bool {
        let (stored, index) = self.cache.source.store_tile(path, raw_data);
        if let Some(index) = index {
            self.cache.reset(index);
        }
        stored
    }
}

impl<S: HgtSource> Sample<S> {
    /// Samples tiles from an arbitrary source.
    pub fn with_source(source: S) -> Self {
        Self {
            cache: Cache::new(source),
        }
    }

    /// The tile source.
    pub fn source(&self) -> &S {
        &self.cache.source
    }

    /// A single sample; [`get_no_data_value`] where there is no data.
    pub fn get<C: Coord>(&self, coord: &C) -> f64 {
        let mut tile = TileData::empty();
        self.get_with(coord, &mut tile)
    }

    /// One sample per coordinate, reusing the current tile while consecutive coordinates fall
    /// in it.
    pub fn get_all<I>(&self, coords: I) -> Vec<f64>
    where
        I: IntoIterator,
        I::Item: Coord,
    {
        let coords = coords.into_iter();
        let mut values = Vec::with_capacity(coords.size_hint().0);
        let mut tile = TileData::empty();
        for coord in coords {
            values.push(self.get_with(&coord, &mut tile));
        }
        values
    }

    fn get_with<C: Coord>(&self, coord: &C, tile: &mut TileData) -> f64 {
        let (index, u, v) = coord.sample_params();
        // the caller can pass a cached tile, so only fetch one if it's not the one they have
        if index != i32::from(tile.index) {
            *tile = self.cache.source(index as u16);
            if tile.data.is_none() {
                return get_no_data_value();
            }
        }
        tile.get(u, v)
    }

    #[cfg(test)]
    fn unpack_count(&self) -> usize {
        self.cache.unpacks.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[cfg(test)]
    fn unpacked_buffers(&self) -> usize {
        self.cache.pool().unpacked.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use std::io::Write;

    /// Serves the same compressed tile everywhere.
    struct Everywhere(HgtBlob);

    impl HgtSource for Everywhere {
        fn get(&self, _lat: i16, _lon: i16) -> io::Result<Option<HgtBlob>> {
            Ok(Some(self.0.clone()))
        }
    }

    /// Only the first two rows are encoded; a short stream leaves the rest of the tile zeroed,
    /// which keeps these debug-build tests fast.
    fn gz_tile(value: i16) -> Bytes {
        let raw: Vec<u8> = std::iter::repeat_n(value.to_be_bytes(), 2 * HGT_DIM)
            .flatten()
            .collect();
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(&raw).unwrap();
        Bytes::from(enc.finish().unwrap())
    }

    #[test]
    fn concurrent_unpacks_are_deduplicated() {
        let s = Sample::with_source(Everywhere(HgtBlob {
            format: HgtFormat::Gzip,
            bytes: gz_tile(7),
        }));
        std::thread::scope(|scope| {
            for _ in 0..16 {
                scope.spawn(|| assert_eq!(s.get(&(5.0001, 5.9999)), 7.0));
            }
        });
        assert_eq!(s.unpack_count(), 1);
        assert_eq!(s.get(&(5.0002, 5.9998)), 7.0);
        assert_eq!(s.unpack_count(), 1);
    }

    #[test]
    fn unpacked_buffers_are_bounded() {
        let s = Sample::with_source(Everywhere(HgtBlob {
            format: HgtFormat::Gzip,
            bytes: gz_tile(3),
        }));
        for lon in 0..(UNPACKED_TILES_COUNT as i32 + 20) {
            assert_eq!(s.get(&(f64::from(lon) + 0.0001, 0.9999)), 3.0);
        }
        assert_eq!(s.unpacked_buffers(), UNPACKED_TILES_COUNT);
        // buffers in use are not recycled, so the pool grows past the bound
        let s = Sample::with_source(Everywhere(HgtBlob {
            format: HgtFormat::Gzip,
            bytes: gz_tile(3),
        }));
        let held: Vec<_> = (0..(UNPACKED_TILES_COUNT as u16 + 5))
            .map(|i| s.cache.source(i))
            .collect();
        assert!(held.iter().all(|t| t.data.is_some()));
        assert_eq!(s.unpacked_buffers(), UNPACKED_TILES_COUNT + 5);
    }

    #[test]
    fn corrupt_tiles_have_no_data() {
        for format in [HgtFormat::Gzip, HgtFormat::Lz4] {
            let s = Sample::with_source(Everywhere(HgtBlob {
                format,
                bytes: Bytes::from_static(b"definitely not compressed"),
            }));
            assert_eq!(s.get(&(1.5, 1.5)), get_no_data_value());
            assert_eq!(s.get(&(1.5, 1.5)), get_no_data_value());
            assert_eq!(s.unpack_count(), 1);
        }
    }

    #[test]
    fn short_raw_tiles_are_rejected() {
        let s = Sample::with_source(Everywhere(HgtBlob {
            format: HgtFormat::Raw,
            bytes: Bytes::from(vec![0u8; HGT_BYTES - 2]),
        }));
        assert_eq!(s.get(&(1.5, 1.5)), get_no_data_value());
    }

    #[test]
    fn parse_names() {
        assert_eq!(
            parse_hgt_name("/a/N37W122.hgt"),
            Some((127 * 360 + 58, HgtFormat::Raw))
        );
        assert_eq!(
            parse_hgt_name("x\\S90W180.hgt.gz"),
            Some((0, HgtFormat::Gzip))
        );
        assert_eq!(
            parse_hgt_name("/N00E000.hgt.lz4"),
            Some((90 * 360 + 180, HgtFormat::Lz4))
        );
        assert_eq!(parse_hgt_name("N37W122.hgt"), None);
        assert_eq!(parse_hgt_name("/N90E000.hgt"), None);
        assert_eq!(parse_hgt_name("/N00E180.hgt"), None);
        assert_eq!(parse_hgt_name("/N00E000.hgt.tar"), None);
        assert_eq!(parse_hgt_name("/n00E000.hgt"), None);
        assert_eq!(parse_hgt_name("/N0aE000.hgt"), None);
    }

    #[test]
    fn file_names_round_trip() {
        for index in [0u16, 1, 359, 360, 32767, 32768, 64799] {
            assert_eq!(
                parse_hgt_name(&get_hgt_file_name(index)),
                Some((index, HgtFormat::Raw))
            );
        }
    }
}
