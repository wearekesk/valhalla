//! Decoding of the committed `test/pinpoints/*.pbf` requests.
//!
//! Some pinpoints were written with an older schema (e.g. `LatLng` as `float`). C++
//! `ParseFromString` keeps a field whose wire type disagrees with the schema as an unknown field
//! and carries on; prost rejects the message. [`decode_api`] drops such fields before decoding,
//! guided by the descriptors compiled from `../proto`, which gives the C++ view of the message.

#![allow(clippy::cast_possible_truncation)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use prost::Message;
use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{DescriptorProto, FieldDescriptorProto};

fn descriptors() -> &'static HashMap<String, DescriptorProto> {
    static DESCRIPTORS: OnceLock<HashMap<String, DescriptorProto>> = OnceLock::new();
    DESCRIPTORS.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../proto/descriptors");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| {
                let p = e.unwrap().path();
                (p.extension() == Some("proto".as_ref())).then_some(p)
            })
            .collect();
        files.sort();
        let fds = protox::compile(&files, [&dir]).unwrap();
        let mut map = HashMap::new();
        for file in fds.file {
            let prefix = format!(".{}", file.package());
            for msg in file.message_type {
                insert(&mut map, &prefix, msg);
            }
        }
        map
    })
}

fn insert(map: &mut HashMap<String, DescriptorProto>, prefix: &str, msg: DescriptorProto) {
    let name = format!("{prefix}.{}", msg.name());
    for nested in &msg.nested_type {
        insert(map, &name, nested.clone());
    }
    map.insert(name, msg);
}

fn read_varint(buf: &[u8], pos: &mut usize) -> u64 {
    let mut value = 0u64;
    let mut shift = 0;
    loop {
        let byte = buf[*pos];
        *pos += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return value;
        }
        shift += 7;
    }
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn expected_wire_type(field: &FieldDescriptorProto) -> u64 {
    match field.r#type() {
        Type::Double | Type::Fixed64 | Type::Sfixed64 => 1,
        Type::Float | Type::Fixed32 | Type::Sfixed32 => 5,
        Type::String | Type::Bytes | Type::Message | Type::Group => 2,
        _ => 0,
    }
}

fn filter(buf: &[u8], type_name: &str) -> Vec<u8> {
    let msg = &descriptors()[type_name];
    let mut out = Vec::with_capacity(buf.len());
    let mut pos = 0;
    while pos < buf.len() {
        let key = read_varint(buf, &mut pos);
        let (number, wire_type) = (key >> 3, key & 7);
        let start = pos;
        match wire_type {
            0 => {
                read_varint(buf, &mut pos);
            }
            1 => pos += 8,
            2 => {
                let len = read_varint(buf, &mut pos) as usize;
                pos += len;
            }
            5 => pos += 4,
            _ => panic!("unsupported wire type {wire_type}"),
        }
        let Some(field) = msg
            .field
            .iter()
            .find(|f| u64::from(f.number().unsigned_abs()) == number)
        else {
            continue;
        };
        let expected = expected_wire_type(field);
        let packed = wire_type == 2 && expected != 2 && field.label() == Label::Repeated;
        if wire_type != expected && !packed {
            continue;
        }
        write_varint(&mut out, key);
        if field.r#type() == Type::Message {
            let mut inner = start;
            let len = read_varint(buf, &mut inner) as usize;
            let filtered = filter(&buf[inner..inner + len], field.type_name());
            write_varint(&mut out, filtered.len() as u64);
            out.extend_from_slice(&filtered);
        } else {
            out.extend_from_slice(&buf[start..pos]);
        }
    }
    out
}

/// `Api::ParseFromString` with C++'s tolerance for fields of a stale wire type.
pub fn decode_api(bytes: &[u8]) -> proto::Api {
    proto::Api::decode(filter(bytes, ".valhalla.Api").as_slice()).unwrap()
}

pub fn load_pinpoint(rel: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .join(rel),
    )
    .unwrap()
}
