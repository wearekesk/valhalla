//! Port of `valhalla/baldr/compression_utils.h` / `src/baldr/compression_utils.cc` on top of the
//! pure-Rust `miniz_oxide` deflate implementation.
//!
//! The zlib `z_stream` callbacks become closures: the source hands over input chunks, the sink
//! receives output. A callback error aborts the stream and the function returns `false`, like a
//! C++ callback throwing. Inflate accepts gzip and zlib framing (`MAX_WBITS + 32`). Compressed
//! bytes are valid gzip/zlib streams but not byte-identical to zlib's output.

use miniz_oxide::inflate::stream::{InflateState, inflate as mz_inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

/// Error raised by a source/sink callback.
pub type CallbackError = Box<dyn std::error::Error + Send + Sync>;

/// zlib `Z_BEST_COMPRESSION`
pub const Z_BEST_COMPRESSION: i32 = 9;
/// zlib `Z_DEFAULT_COMPRESSION`
pub const Z_DEFAULT_COMPRESSION: i32 = -1;

/// One chunk of deflate input; `finish` is `Z_FINISH` (no more input after this chunk).
#[derive(Debug, Clone, Default)]
pub struct SrcChunk {
    pub data: Vec<u8>,
    pub finish: bool,
}

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *e = c;
        }
        t
    });
    let mut crc = !0u32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Deflate with a gzip (default) or zlib wrapper at a zlib compression level.
pub fn deflate<S, D>(mut src_func: S, mut dst_func: D, level: i32, gzip: bool) -> bool
where
    S: FnMut() -> Result<SrcChunk, CallbackError>,
    D: FnMut(&[u8]) -> Result<(), CallbackError>,
{
    if !(-1..=9).contains(&level) {
        return false;
    }
    let mut input = Vec::new();
    loop {
        match src_func() {
            Ok(chunk) => {
                input.extend_from_slice(&chunk.data);
                if chunk.finish {
                    break;
                }
            }
            Err(_) => return false,
        }
    }
    let lvl = if level < 0 { 6 } else { level as u8 };
    let raw = miniz_oxide::deflate::compress_to_vec(&input, lvl);
    let mut out = Vec::with_capacity(raw.len() + 18);
    if gzip {
        let xfl = match level {
            9 => 2,
            1 => 4,
            _ => 0,
        };
        out.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, xfl, 3]);
        out.extend_from_slice(&raw);
        out.extend_from_slice(&crc32(&input).to_le_bytes());
        out.extend_from_slice(&(input.len() as u32).to_le_bytes());
    } else {
        let flevel: u8 = match lvl {
            0 | 1 => 0,
            2..=5 => 1,
            6 => 2,
            _ => 3,
        };
        let cmf: u8 = 0x78;
        let mut flg: u8 = flevel << 6;
        flg += (31 - ((u16::from(cmf) << 8 | u16::from(flg)) % 31) as u8) % 31;
        out.extend_from_slice(&[cmf, flg]);
        out.extend_from_slice(&raw);
        out.extend_from_slice(&adler32(&input).to_be_bytes());
    }
    dst_func(&out).is_ok()
}

enum Inflated {
    Done(Vec<u8>),
    NeedMore,
    Bad,
}

/// Raw inflate; returns the output and the number of input bytes consumed.
fn inflate_raw(data: &[u8]) -> Result<(Vec<u8>, usize), Inflated> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut out = Vec::new();
    let mut buf = vec![0u8; 1 << 15];
    let mut consumed = 0;
    loop {
        let r = mz_inflate(&mut state, &data[consumed..], &mut buf, MZFlush::None);
        consumed += r.bytes_consumed;
        out.extend_from_slice(&buf[..r.bytes_written]);
        match r.status {
            Ok(MZStatus::StreamEnd) => return Ok((out, consumed)),
            Ok(_) => {
                if r.bytes_consumed == 0 && r.bytes_written == 0 && consumed == data.len() {
                    return Err(Inflated::NeedMore);
                }
            }
            Err(MZError::Buf) => {
                if consumed == data.len() {
                    return Err(Inflated::NeedMore);
                }
            }
            Err(_) => return Err(Inflated::Bad),
        }
    }
}

fn gzip_header_len(d: &[u8]) -> Result<usize, Inflated> {
    if d.len() < 10 {
        return Err(Inflated::NeedMore);
    }
    if d[2] != 8 {
        return Err(Inflated::Bad);
    }
    let flags = d[3];
    let mut pos = 10;
    if flags & 0x04 != 0 {
        if d.len() < pos + 2 {
            return Err(Inflated::NeedMore);
        }
        pos += 2 + usize::from(u16::from_le_bytes([d[pos], d[pos + 1]]));
    }
    for bit in [0x08u8, 0x10] {
        if flags & bit != 0 {
            match d.get(pos..).and_then(|s| s.iter().position(|&c| c == 0)) {
                Some(z) => pos += z + 1,
                None => return Err(Inflated::NeedMore),
            }
        }
    }
    if flags & 0x02 != 0 {
        pos += 2;
    }
    if d.len() < pos {
        return Err(Inflated::NeedMore);
    }
    Ok(pos)
}

fn try_inflate(d: &[u8]) -> Inflated {
    if d.len() < 2 {
        return Inflated::NeedMore;
    }
    if d[0] == 0x1f && d[1] == 0x8b {
        let start = match gzip_header_len(d) {
            Ok(s) => s,
            Err(e) => return e,
        };
        let (out, used) = match inflate_raw(&d[start..]) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let t = start + used;
        if d.len() < t + 8 {
            return Inflated::NeedMore;
        }
        let crc = u32::from_le_bytes([d[t], d[t + 1], d[t + 2], d[t + 3]]);
        let isize = u32::from_le_bytes([d[t + 4], d[t + 5], d[t + 6], d[t + 7]]);
        if crc != crc32(&out) || isize != out.len() as u32 {
            return Inflated::Bad;
        }
        Inflated::Done(out)
    } else {
        let (cmf, flg) = (d[0], d[1]);
        if cmf & 0x0f != 8 || (cmf >> 4) > 7 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
            return Inflated::Bad;
        }
        // a preset dictionary is Z_NEED_DICT
        if flg & 0x20 != 0 {
            return Inflated::Bad;
        }
        let (out, used) = match inflate_raw(&d[2..]) {
            Ok(r) => r,
            Err(e) => return e,
        };
        let t = 2 + used;
        if d.len() < t + 4 {
            return Inflated::NeedMore;
        }
        if u32::from_be_bytes([d[t], d[t + 1], d[t + 2], d[t + 3]]) != adler32(&out) {
            return Inflated::Bad;
        }
        Inflated::Done(out)
    }
}

/// Inflate gzip or zlib wrapped data. The source is asked for more input until the stream ends;
/// an empty chunk before the end fails.
pub fn inflate<S, D>(mut src_func: S, mut dst_func: D) -> bool
where
    S: FnMut() -> Result<Vec<u8>, CallbackError>,
    D: FnMut(&[u8]) -> Result<(), CallbackError>,
{
    let mut input = Vec::new();
    loop {
        match src_func() {
            Ok(chunk) if !chunk.is_empty() => input.extend_from_slice(&chunk),
            _ => return false,
        }
        match try_inflate(&input) {
            Inflated::Done(out) => return dst_func(&out).is_ok(),
            Inflated::NeedMore => {}
            Inflated::Bad => return false,
        }
    }
}

/// Convenience: deflate a whole buffer.
#[must_use]
pub fn deflate_bytes(data: &[u8], level: i32, gzip: bool) -> Option<Vec<u8>> {
    let mut once = Some(data.to_vec());
    let mut out = Vec::new();
    let ok = deflate(
        || {
            Ok(SrcChunk {
                data: once.take().unwrap_or_default(),
                finish: true,
            })
        },
        |b| {
            out.extend_from_slice(b);
            Ok(())
        },
        level,
        gzip,
    );
    ok.then_some(out)
}

/// Convenience: inflate a whole gzip or zlib buffer.
#[must_use]
pub fn inflate_bytes(data: &[u8]) -> Option<Vec<u8>> {
    let mut once = Some(data.to_vec());
    let mut out = Vec::new();
    let ok = inflate(
        || Ok(once.take().unwrap_or_default()),
        |b| {
            out.extend_from_slice(b);
            Ok(())
        },
    );
    ok.then_some(out)
}
