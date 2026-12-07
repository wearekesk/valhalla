//! Collects the narrative locale names and their aliases from `../locales/*.json`, the keys
//! `odin::get_locales()` is made of, so request parsing can validate `language` without odin.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../locales")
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

    let mut names = Vec::new();
    for file in &files {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(file).expect("unreadable locale");
        let json: serde_json::Value = serde_json::from_str(&text).expect("invalid locale json");
        names.push(name);
        if let Some(aliases) = json.get("aliases").and_then(serde_json::Value::as_array) {
            for alias in aliases.iter().filter_map(serde_json::Value::as_str) {
                assert!(
                    !names.iter().any(|n| n == alias),
                    "duplicate locale alias {alias}"
                );
                names.push(alias.to_string());
            }
        }
        println!("cargo:rerun-if-changed={}", file.display());
    }
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut out = String::from("pub(crate) static LOCALE_NAMES: &[&str] = &[\n");
    for n in &names {
        writeln!(out, "    {n:?},").unwrap();
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).unwrap();
}
