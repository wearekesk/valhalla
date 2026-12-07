use std::path::PathBuf;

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
    let fds = protox::compile(&proto_files, [&descriptors_dir]).expect("failed to parse .proto files");

    prost_build::Config::new()
        .type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]")
        .compile_fds(fds)
        .expect("failed to generate Rust from .proto files");

    println!("cargo:rerun-if-changed={}", descriptors_dir.display());
}
