//! `MessageLite::ParseFromString` as C++ protobuf does it.
//!
//! C++ keeps a field whose wire type disagrees with the schema (e.g. a `LatLng` written as
//! `float` by an older schema) as an unknown field and parses the rest of the message; prost
//! rejects the whole message. [`decode`] drops such fields, at every nesting level, guided by the
//! wire types of `proto/descriptors`, and then decodes with prost. Malformed input still fails.

use prost::{DecodeError, Message, Name};

struct Field {
    number: u32,
    wire_type: u8,
    /// repeated scalars: C++ accepts them packed (wire type 2) as well as unpacked
    packable: bool,
    message: Option<&'static str>,
}

include!(concat!(env!("OUT_DIR"), "/wire_schema.rs"));

fn fields(type_name: &str) -> Option<&'static [Field]> {
    MESSAGES
        .binary_search_by(|(name, _)| (*name).cmp(type_name))
        .ok()
        .map(|i| MESSAGES[i].1)
}

fn read_varint(buf: &[u8], pos: &mut usize) -> Result<u64, DecodeError> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let Some(&byte) = buf.get(*pos) else {
            return Err(DecodeError::new("truncated varint"));
        };
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(DecodeError::new("invalid varint"))
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn advance(buf: &[u8], pos: &mut usize, n: u64) -> Result<(), DecodeError> {
    let end = usize::try_from(n)
        .ok()
        .and_then(|n| pos.checked_add(n))
        .filter(|&end| end <= buf.len())
        .ok_or_else(|| DecodeError::new("buffer underflow"))?;
    *pos = end;
    Ok(())
}

/// Skips the value of a field with `wire_type`; a group up to its end tag.
fn skip(buf: &[u8], pos: &mut usize, number: u64, wire_type: u64) -> Result<(), DecodeError> {
    match wire_type {
        0 => read_varint(buf, pos).map(|_| ()),
        1 => advance(buf, pos, 8),
        2 => {
            let len = read_varint(buf, pos)?;
            advance(buf, pos, len)
        }
        3 => loop {
            let key = read_varint(buf, pos)?;
            let (inner_number, inner_wire) = (key >> 3, key & 7);
            if inner_wire == 4 {
                if inner_number == number {
                    return Ok(());
                }
                return Err(DecodeError::new("unexpected end group tag"));
            }
            skip(buf, pos, inner_number, inner_wire)?;
        },
        5 => advance(buf, pos, 4),
        _ => Err(DecodeError::new("invalid wire type")),
    }
}

fn filter(buf: &[u8], type_name: &str, out: &mut Vec<u8>) -> Result<(), DecodeError> {
    let schema = fields(type_name);
    let mut pos = 0;
    while pos < buf.len() {
        let key = read_varint(buf, &mut pos)?;
        let (number, wire_type) = (key >> 3, key & 7);
        if number == 0 {
            return Err(DecodeError::new("invalid tag value: 0"));
        }
        let start = pos;
        skip(buf, &mut pos, number, wire_type)?;
        let Some(field) = schema.and_then(|s| s.iter().find(|f| u64::from(f.number) == number))
        else {
            continue;
        };
        let expected = u64::from(field.wire_type);
        if wire_type != expected && !(field.packable && wire_type == 2) {
            continue;
        }
        write_varint(out, key);
        match field.message {
            Some(message) if wire_type == 2 => {
                let mut inner = start;
                let len = read_varint(buf, &mut inner)?;
                let mut filtered = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
                filter(&buf[inner..pos], message, &mut filtered)?;
                write_varint(out, filtered.len() as u64);
                out.extend_from_slice(&filtered);
            }
            _ => out.extend_from_slice(&buf[start..pos]),
        }
    }
    Ok(())
}

/// Decodes `buf` as `M` with C++ `ParseFromString` semantics: fields of a wire type the schema
/// does not expect are skipped instead of failing the message.
///
/// # Errors
/// The input is not a well formed protobuf message, or prost rejects the remaining fields.
pub fn decode<M: Message + Name + Default>(buf: &[u8]) -> Result<M, DecodeError> {
    let mut filtered = Vec::with_capacity(buf.len());
    filter(buf, &format!(".{}", M::full_name()), &mut filtered)?;
    M::decode(filtered.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Api, LatLng, Location, Options};

    #[test]
    fn keeps_well_typed_messages() {
        let api = Api {
            options: Some(Options {
                locations: vec![Location {
                    ll: Some(LatLng {
                        has_lat: Some(crate::lat_lng::HasLat::Lat(52.1)),
                        has_lng: Some(crate::lat_lng::HasLng::Lng(5.1)),
                    }),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        let bytes = api.encode_to_vec();
        assert_eq!(decode::<Api>(&bytes).unwrap(), api);
    }

    #[test]
    fn drops_fields_of_a_stale_wire_type() {
        // Location.ll { lat = 1 as float (wire type 5), lng = 2 as double }
        let mut ll = vec![(1 << 3) | 5];
        ll.extend_from_slice(&52.5f32.to_le_bytes());
        ll.push((2 << 3) | 1);
        ll.extend_from_slice(&5.5f64.to_le_bytes());
        let mut location = vec![(1 << 3) | 2, ll.len() as u8];
        location.extend_from_slice(&ll);
        // Options.locations = 14
        let mut options = Vec::new();
        write_varint(&mut options, (14 << 3) | 2);
        write_varint(&mut options, location.len() as u64);
        options.extend_from_slice(&location);
        let mut api = Vec::new();
        write_varint(&mut api, (1 << 3) | 2);
        write_varint(&mut api, options.len() as u64);
        api.extend_from_slice(&options);

        assert!(Api::decode(api.as_slice()).is_err());
        let decoded = decode::<Api>(&api).unwrap();
        let ll = decoded.options.unwrap().locations[0].ll.unwrap();
        assert_eq!(ll.has_lat, None);
        assert_eq!(ll.has_lng, Some(crate::lat_lng::HasLng::Lng(5.5)));
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(decode::<Api>(&[0x0a, 0x05, 0x00]).is_err());
        assert!(decode::<Api>(&[0x00]).is_err());
    }
}
