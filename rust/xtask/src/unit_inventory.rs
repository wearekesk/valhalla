//! `unit-inventory`: every `TEST`, `TEST_F` and `TEST_P` in the C++ unit tests (`test/*.cc`, plus
//! the `INLINE_TEST` blocks of `src/sif/*cost.cc` and `src/tyr/route_serializer_osrm.cc`) must
//! have a Rust `#[test] fn <suite>_<name>` (both in snake case) somewhere in the workspace. The
//! C++ file to Rust crate mapping is not 1:1, so every Rust source under `rust/` is searched.
//! `test/gurka` is covered by `gurka-inventory`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::gurka_inventory::{cpp_tests, snake};

/// Names of the functions carrying a `#[test]` (or `#[tokio::test]`) attribute.
pub fn rust_test_fns(source: &str) -> BTreeSet<String> {
    let mut fns = BTreeSet::new();
    let mut is_test = false;
    for line in source.lines() {
        let t = line.trim_start();
        if t.starts_with("#[") {
            if t.starts_with("#[test]") || t.starts_with("#[tokio::test") {
                is_test = true;
            }
            continue;
        }
        if t.starts_with("//") || t.is_empty() {
            continue;
        }
        if is_test {
            let decl = t.trim_start_matches("pub ").trim_start_matches("async ");
            if let Some(rest) = decl.strip_prefix("fn ") {
                let ident: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !ident.is_empty() {
                    fns.insert(ident);
                }
            }
        }
        is_test = false;
    }
    fns
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if p.is_dir() {
            if name != "target" && !name.starts_with('.') {
                rust_sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The C++ sources holding unit tests, relative to the source dir.
fn cpp_sources(source_dir: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let test_dir = source_dir.join("test");
    for e in std::fs::read_dir(&test_dir).map_err(|e| format!("{}: {e}", test_dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.extension().is_some_and(|x| x == "cc")
            && let Some(n) = p.file_name().and_then(|n| n.to_str())
        {
            files.push(format!("test/{n}"));
        }
    }
    let sif = source_dir.join("src/sif");
    for e in std::fs::read_dir(&sif).map_err(|e| format!("{}: {e}", sif.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if let Some(n) = p.file_name().and_then(|n| n.to_str())
            && n.ends_with("cost.cc")
        {
            files.push(format!("src/sif/{n}"));
        }
    }
    files.push("src/tyr/route_serializer_osrm.cc".into());
    files.sort();
    Ok(files)
}

pub fn run(source_dir: &Path, args: &[String]) -> Result<(), String> {
    let mut rs = Vec::new();
    rust_sources(&source_dir.join("rust"), &mut rs);
    let mut fns = BTreeSet::new();
    for p in &rs {
        let s = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        fns.extend(rust_test_fns(&s));
    }

    let quiet = args.iter().any(|a| a == "--summary");
    let (mut total, mut found) = (0usize, 0usize);
    let mut rows = Vec::new();
    for rel in cpp_sources(source_dir)? {
        let path = source_dir.join(&rel);
        let source =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let tests = cpp_tests(&source);
        if tests.is_empty() {
            continue;
        }
        let missing: Vec<String> = tests
            .iter()
            .map(|(suite, name)| format!("{}_{}", snake(suite), snake(name)))
            .filter(|f| !fns.contains(f))
            .collect();
        total += tests.len();
        found += tests.len() - missing.len();
        if !quiet {
            for m in &missing {
                println!("missing {rel}: {m}");
            }
        }
        rows.push((rel, tests.len(), missing.len()));
    }
    println!(
        "{:<44} {:>5} {:>5} {:>7}",
        "C++ file", "total", "found", "missing"
    );
    for (rel, n, miss) in &rows {
        if !quiet || *miss > 0 {
            println!("{rel:<44} {n:>5} {:>5} {miss:>7}", n - miss);
        }
    }
    let complete = rows.iter().filter(|r| r.2 == 0).count();
    println!(
        "unit inventory: {found}/{total} C++ tests have a Rust test, {complete}/{} files complete, {} missing",
        rows.len(),
        total - found
    );
    if args.iter().any(|a| a == "--check") && found != total {
        return Err(format!("{} unit tests are not ported", total - found));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_attributed_test_fns() {
        let src = "#[test]\nfn a_b() {}\nfn helper() {}\n#[test]\n#[ignore = \"x\"]\n// c\nfn c_d() {}\n#[tokio::test]\nasync fn e_f() {}\n";
        let fns = rust_test_fns(src);
        assert_eq!(
            fns.into_iter().collect::<Vec<_>>(),
            vec!["a_b", "c_d", "e_f"]
        );
    }
}
