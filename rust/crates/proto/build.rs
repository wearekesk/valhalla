use std::env;
use std::path::PathBuf;

fn main() {
    // Compile all Valhalla protobuf definitions from proto/descriptors/.
    // The .proto files use `LITE_RUNTIME` — prost ignores this option,
    // which is fine because Rust prost already generates minimal types.

    let descriptors_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("proto")
        .join("descriptors");

    // Collect all .proto files
    let proto_files = std::fs::read_dir(&descriptors_dir)
        .expect("Failed to read proto/descriptors/")
        .filter_map(|e| {
            let p = e.ok()?.path();
            if p.extension() == Some("proto".as_ref()) {
                Some(p)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    if proto_files.is_empty() {
        eprintln!("warning: no .proto files found in proto/descriptors/");
        return;
    }

    // prost_build configuration
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Generate accessors for all map fields (needed for Options.costings, etc.)
    let mut pb = prost_build::Config::new();
    pb.out_dir(&out_dir)
        .compile_well_known_types()
        .extern_path(".google.protobuf", "::prost::well_known_types")
        .type_attribute(".", "#[derive(serde::Serialize, serde::Deserialize)]")
        .bytes([".valhalla.Location.ll", ".valhalla.LatLng"]);

    pb.compile_protos(
        proto_files
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect::<Vec<_>>()
            .as_slice(),
        &[&descriptors_dir],
    )
    .expect("Failed to compile protobuf definitions");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", descriptors_dir.display());
}
