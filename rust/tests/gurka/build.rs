use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("proto");
    let files = [dir.join("fileformat.proto"), dir.join("osmformat.proto")];
    let fds = protox::compile(&files, [&dir]).expect("failed to parse the OSM PBF .proto files");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("failed to generate Rust from the OSM PBF .proto files");
    println!("cargo:rerun-if-changed={}", dir.display());
}
