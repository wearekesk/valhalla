use std::path::PathBuf;

fn main() {
    // the Mapbox vector tile schema, compiled with the pure-Rust protox
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("proto");
    let file = dir.join("vector_tile.proto");
    let fds = protox::compile([&file], [&dir]).expect("failed to parse vector_tile.proto");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("failed to generate vector_tile.rs");
    println!("cargo:rerun-if-changed={}", file.display());
}
