//! CI gates: `no-sys`, `stub-gate` and `ignored-filter`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;

fn cargo(rust: &Path, args: &[&str]) -> Result<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(&cargo)
        .args(args)
        .current_dir(rust)
        .output()
        .map_err(|e| format!("{cargo}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo {} failed: {}\n{}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

/// Package names in a `cargo tree --prefix none --format {p}` listing.
fn tree_names(listing: &str) -> BTreeSet<String> {
    listing
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// The C dependency ring and its `cc` build dependency, allowed only behind the remote features.
const REMOTE_ONLY: [&str; 2] = ["ring", "cc"];
/// Feature names that may activate a dependency through which `ring` is reachable (tile-store's
/// remote backends and the features forwarding to them, and `otel`, which implies `http`).
const REMOTE_FEATURES: [&str; 6] = ["http", "object-store", "s3", "gcs", "azure", "otel"];

/// `-sys` crates allowed on this host: macOS TLS roots for rustls (only reachable on macOS), and
/// `linux-raw-sys`, rustix's pure-Rust syscall layer that links no C.
fn allowed_sys(name: &str) -> bool {
    match name {
        "security-framework-sys" | "core-foundation-sys" => cfg!(target_os = "macos"),
        "linux-raw-sys" => cfg!(target_os = "linux"),
        _ => false,
    }
}

fn check_tree(names: &BTreeSet<String>, all_features: bool, errors: &mut Vec<String>) {
    let label = if all_features {
        "--all-features"
    } else {
        "default features"
    };
    for n in names {
        if n.starts_with("mlua") || n == "lua-src" || n == "luajit-src" {
            errors.push(format!("{label}: {n} (the Lua port replaced mlua)"));
        } else if REMOTE_ONLY.contains(&n.as_str()) {
            if !all_features {
                errors.push(format!(
                    "{label}: {n} outside the tile-store remote features"
                ));
            }
        } else if (n.ends_with("-sys") || n == "cmake" || n == "pkg-config" || n == "bindgen")
            && !allowed_sys(n)
        {
            errors.push(format!("{label}: {n}"));
        }
    }
}

/// Every workspace package's direct dependency through which `ring` is reachable must be optional
/// and switched on only by a remote feature.
fn check_activation(
    rust: &Path,
    ring_paths: &BTreeSet<String>,
    errors: &mut Vec<String>,
) -> Result<()> {
    let meta: serde_json::Value = serde_json::from_str(&cargo(
        rust,
        &["metadata", "--format-version", "1", "--no-deps"],
    )?)
    .map_err(|e| e.to_string())?;
    let packages = meta["packages"]
        .as_array()
        .ok_or("cargo metadata: no packages")?;
    for pkg in packages {
        let pkg_name = pkg["name"].as_str().unwrap_or_default();
        let features = pkg["features"].as_object().cloned().unwrap_or_default();
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let name = dep["name"].as_str().unwrap_or_default();
            if dep["kind"].as_str() == Some("dev")
                || dep.get("path").is_some_and(|p| !p.is_null())
                || !ring_paths.contains(name)
            {
                continue;
            }
            let key = dep["rename"].as_str().unwrap_or(name);
            if dep["optional"].as_bool() != Some(true) {
                errors.push(format!(
                    "{pkg_name}: non-optional dependency {key} pulls in ring"
                ));
                continue;
            }
            let explicit = format!("dep:{key}");
            let mut uses_dep_syntax = false;
            for (feature, values) in &features {
                let enables = values
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .any(|v| {
                        if v == explicit {
                            uses_dep_syntax = true;
                            true
                        } else {
                            v.strip_prefix(key)
                                .is_some_and(|r| r.starts_with('/') || r.starts_with("?/"))
                        }
                    });
                if enables && !REMOTE_FEATURES.contains(&feature.as_str()) {
                    errors.push(format!(
                        "{pkg_name}: feature `{feature}` enables {key}, which pulls in ring"
                    ));
                }
            }
            if !uses_dep_syntax {
                errors.push(format!(
                    "{pkg_name}: optional {key} has an implicit feature; use `dep:{key}`"
                ));
            }
        }
    }
    Ok(())
}

pub fn no_sys(rust: &Path) -> Result<()> {
    let base = [
        "tree",
        "--workspace",
        "-e",
        "normal,build",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ];
    let mut errors = Vec::new();
    for all_features in [false, true] {
        let mut args = base.to_vec();
        if all_features {
            args.push("--all-features");
        }
        let names = tree_names(&cargo(rust, &args)?);
        check_tree(&names, all_features, &mut errors);
        println!(
            "no-sys: {} packages with {}",
            names.len(),
            if all_features {
                "--all-features"
            } else {
                "default features"
            }
        );
    }
    let mut args = base.to_vec();
    args.extend(["--all-features", "-i", "ring"]);
    let ring_paths = tree_names(&cargo(rust, &args)?);
    check_activation(rust, &ring_paths, &mut errors)?;
    if errors.is_empty() {
        println!("no-sys: ok");
        Ok(())
    } else {
        for e in &errors {
            println!("  {e}");
        }
        Err(format!("{} C/sys dependency violations", errors.len()))
    }
}

/// Splits a line into its code (string literal contents blanked) and `//` comment parts. String
/// state does not carry across lines, which is enough for the markers this gate looks for.
fn split_comment(line: &str) -> (String, Option<&str>) {
    let b = line.as_bytes();
    let mut code = Vec::with_capacity(b.len());
    let (mut i, mut in_str) = (0, false);
    while i < b.len() {
        match b[i] {
            b'\\' if in_str => {
                code.extend_from_slice(b"  ");
                i += 2;
                continue;
            }
            b'"' => in_str = !in_str,
            b'\'' if !in_str => {
                // char literals ('"', '\'', '\\'); a lifetime has no closing quote right after
                let skip = if b.get(i + 1) == Some(&b'\\') {
                    line.get(i + 3..).and_then(|r| r.find('\'')).map(|e| e + 3)
                } else {
                    (b.get(i + 2) == Some(&b'\'')).then_some(2)
                };
                if let Some(skip) = skip {
                    code.resize(code.len() + skip + 1, b' ');
                    i += skip + 1;
                    continue;
                }
            }
            b'/' if !in_str && b.get(i + 1) == Some(&b'/') => {
                return (
                    String::from_utf8_lossy(&code).into_owned(),
                    Some(&line[i + 2..]),
                );
            }
            _ => {}
        }
        code.push(if in_str && b[i] != b'"' { b' ' } else { b[i] });
        i += 1;
    }
    (String::from_utf8_lossy(&code).into_owned(), None)
}

fn calls_macro(code: &str, mac: &str) -> bool {
    code.match_indices(mac).any(|(i, _)| {
        let before = code[..i].chars().next_back();
        let after = code[i + mac.len()..].trim_start().chars().next();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
            && matches!(after, Some('(' | '[' | '{'))
    })
}

/// A `// stub` / `/// stub` / `//! stub` marker (any case); copied C++ comments never start so.
fn stub_marker(comment: &str) -> bool {
    let c = comment
        .trim_start_matches(['/', '!'])
        .trim_start()
        .to_ascii_lowercase();
    c.strip_prefix("stub")
        .is_some_and(|r| !r.starts_with(|ch: char| ch.is_alphanumeric()))
}

pub fn stub_hits(source: &str) -> Vec<(usize, &str)> {
    let mut hits = Vec::new();
    for (n, line) in source.lines().enumerate() {
        let (code, comment) = split_comment(line);
        let block_stub = code
            .find("/*")
            .is_some_and(|i| stub_marker(code[i + 2..].trim_start_matches('*')));
        if calls_macro(&code, "todo!")
            || calls_macro(&code, "unimplemented!")
            || comment.is_some_and(stub_marker)
            || block_stub
        {
            hits.push((n + 1, line.trim()));
        }
    }
    hits
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "target") {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

pub fn stub_gate(rust: &Path) -> Result<()> {
    let mut files = Vec::new();
    rust_files(&rust.join("crates"), &mut files);
    rust_files(&rust.join("tests"), &mut files);
    files.sort();
    let mut n = 0;
    for f in &files {
        let source = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        for (line, text) in stub_hits(&source) {
            println!(
                "{}:{line}: {text}",
                f.strip_prefix(rust).unwrap_or(f).display()
            );
            n += 1;
        }
    }
    println!("stub-gate: {} files, {n} hits", files.len());
    if n == 0 {
        Ok(())
    } else {
        Err(format!("{n} todo!/unimplemented!/stub markers"))
    }
}

/// Reads `rust/ci/expected-ignored-failures.txt` (`<nextest binary id> <test name>` per line) and
/// prints the nextest filterset that leaves those tests out of `--run-ignored only`.
pub fn ignored_filter(rust: &Path) -> Result<()> {
    let list = rust.join("ci/expected-ignored-failures.txt");
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let meta: serde_json::Value = serde_json::from_str(&cargo(
        rust,
        &["metadata", "--format-version", "1", "--no-deps"],
    )?)
    .map_err(|e| e.to_string())?;
    let dirs: BTreeMap<String, PathBuf> = meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let manifest = PathBuf::from(p["manifest_path"].as_str()?);
            Some((
                p["name"].as_str()?.to_owned(),
                manifest.parent()?.to_path_buf(),
            ))
        })
        .collect();
    let mut terms = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = || format!("{}:{}", list.display(), n + 1);
        let mut parts = line.split_whitespace();
        let (Some(binary), Some(test_name), None) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("{}: expected `<binary id> <test name>`", at()));
        };
        let (krate, bin) = binary
            .split_once("::")
            .ok_or_else(|| format!("{}: binary id is `crate::test_file`", at()))?;
        let dir = dirs
            .get(krate)
            .ok_or_else(|| format!("{}: unknown crate {krate}", at()))?;
        let file = dir.join("tests").join(format!("{bin}.rs"));
        let source = std::fs::read_to_string(&file)
            .map_err(|e| format!("{}: {}: {e}", at(), file.display()))?;
        let lines: Vec<&str> = source.lines().collect();
        let def = lines
            .iter()
            .position(|l| l.trim_start().starts_with(&format!("fn {test_name}(")))
            .ok_or_else(|| format!("{}: no fn {test_name} in {}", at(), file.display()))?;
        if !lines[def.saturating_sub(4)..def]
            .iter()
            .any(|l| l.trim_start().starts_with("#[ignore"))
        {
            return Err(format!(
                "{}: {test_name} is not #[ignore]d; drop it from the list",
                at()
            ));
        }
        terms.push(format!("(binary_id(={binary}) & test(={test_name}))"));
    }
    if terms.is_empty() {
        println!("all()");
    } else {
        println!("not ({})", terms.join(" | "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_gate_hits() {
        let src = "todo!()\nlet x = unimplemented!(\"y\");\n// stub\n/// Stub: later\n/* stub */\n\
                   let s = \"todo!()\"; // fine\n// C++: the stub network\n// stubborn\nmy_todo!(x)\n\
                   let u = \"http://x\"; todo!()\nlet c = '\"'; // stub\n";
        let lines: Vec<usize> = stub_hits(src).into_iter().map(|(n, _)| n).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 5, 10, 11]);
    }
}
