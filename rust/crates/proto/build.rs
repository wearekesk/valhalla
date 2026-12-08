use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use prost_types::field_descriptor_proto::{Label, Type};
use prost_types::{DescriptorProto, FileDescriptorSet};

fn main() {
    // rust/crates/proto -> repo root -> proto/descriptors (single source of truth, shared with C++)
    let descriptors_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../proto/descriptors")
        .canonicalize()
        .expect("proto/descriptors not found");

    let mut proto_files: Vec<PathBuf> = std::fs::read_dir(&descriptors_dir)
        .expect("failed to read proto/descriptors")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension() == Some("proto".as_ref())).then_some(p)
        })
        .collect();
    proto_files.sort();

    // protox is a pure-Rust protobuf compiler: no protoc binary needed.
    let fds =
        protox::compile(&proto_files, [&descriptors_dir]).expect("failed to parse .proto files");

    write_wire_schema(
        &fds,
        &PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("wire_schema.rs"),
    );

    prost_build::Config::new()
        .enable_type_names()
        .type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]")
        .compile_fds(fds)
        .expect("failed to generate Rust from .proto files");

    println!("cargo:rerun-if-changed={}", descriptors_dir.display());
}

fn wire_type(t: Type) -> u8 {
    match t {
        Type::Double | Type::Fixed64 | Type::Sfixed64 => 1,
        Type::Float | Type::Fixed32 | Type::Sfixed32 => 5,
        Type::String | Type::Bytes | Type::Message => 2,
        Type::Group => 3,
        _ => 0,
    }
}

fn collect(prefix: &str, msg: &DescriptorProto, out: &mut Vec<(String, String)>) {
    let name = format!("{prefix}.{}", msg.name());
    for nested in &msg.nested_type {
        collect(&name, nested, out);
    }
    let mut fields = String::new();
    for f in &msg.field {
        let wire = wire_type(f.r#type());
        let packable = f.label() == Label::Repeated && wire != 2 && wire != 3;
        let message = if f.r#type() == Type::Message {
            format!("Some({:?})", f.type_name())
        } else {
            "None".to_string()
        };
        write!(
            fields,
            "Field {{ number: {}, wire_type: {wire}, packable: {packable}, message: {message} }}, ",
            f.number()
        )
        .unwrap();
    }
    out.push((name, fields));
}

/// For every message: the wire type each field number expects, the table `lenient` decodes with.
fn write_wire_schema(fds: &FileDescriptorSet, dest: &Path) {
    let mut messages = Vec::new();
    for file in &fds.file {
        let prefix = if file.package().is_empty() {
            String::new()
        } else {
            format!(".{}", file.package())
        };
        for msg in &file.message_type {
            collect(&prefix, msg, &mut messages);
        }
    }
    messages.sort();
    let mut out = String::from("static MESSAGES: &[(&str, &[Field])] = &[\n");
    for (name, fields) in &messages {
        writeln!(out, "    ({name:?}, &[{fields}]),").unwrap();
    }
    out.push_str("];\n");
    std::fs::write(dest, out).unwrap();
}
