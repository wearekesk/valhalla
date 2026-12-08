//! Embeds every `locales/*.json` (the generated narrative dictionaries; `locales` links to the
//! repository's) as `LOCALES_JSON`, keyed by file stem like C++'s `locales.h`.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("locales")
        .canonicalize()
        .expect("locales/ not found");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("failed to read locales/")
        .filter_map(|e| {
            let p = e.ok()?.path();
            (p.extension() == Some("json".as_ref())).then_some(p)
        })
        .collect();
    files.sort();

    let mut out = String::from("pub(crate) static LOCALES_JSON: &[(&str, &str)] = &[\n");
    for f in &files {
        let stem = f.file_stem().unwrap().to_str().unwrap();
        writeln!(
            out,
            "    ({stem:?}, include_str!({:?})),",
            f.display().to_string()
        )
        .unwrap();
        println!("cargo:rerun-if-changed={}", f.display());
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).unwrap();
    println!("cargo:rerun-if-changed={}", dir.display());
}
