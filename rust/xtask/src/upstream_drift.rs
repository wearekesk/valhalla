//! `upstream-drift [--against <ref>] [--base <rev>]`: the upstream files that changed between
//! `rust/UPSTREAM_SHA` (or `--base`) and `--against` (default `origin/master`) and that have a Rust
//! counterpart, either through a row of `rust/docs/PARITY.md` or through the directory mappings
//! below. Fails when there are any.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use crate::Result;

/// Upstream inputs the Rust build reads directly or mirrors file by file, outside PARITY.md.
const DIR_MAPPINGS: [(&str, &str); 3] = [
    ("proto/", "crates/proto (built from proto/descriptors)"),
    ("locales/", "crates/odin (build.rs embeds locales/*.json)"),
    (
        "test/gurka/test_",
        "tests/gurka/tests/<same stem>.rs (cargo xtask gurka-inventory)",
    ),
];

/// C++ path -> Rust counterpart, from every PARITY.md table row that names a Rust file.
pub fn parity_map(parity: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in parity.lines() {
        let cells: Vec<&str> = line.split('|').map(str::trim).collect();
        if cells.len() < 5 {
            continue;
        }
        let (Some(cpp), rust) = (
            cells[1].strip_prefix('`').and_then(|c| c.strip_suffix('`')),
            cells[3].trim_matches('`'),
        ) else {
            continue;
        };
        let upstream_dir = [
            "src/",
            "valhalla/",
            "lua/",
            "proto/",
            "locales/",
            "test/",
            "scripts/",
        ]
        .iter()
        .any(|d| cpp.starts_with(d));
        if upstream_dir && cpp.contains('.') && !rust.is_empty() {
            map.insert(cpp.to_owned(), rust.replace('`', ""));
        }
    }
    map
}

fn counterpart(file: &str, parity: &BTreeMap<String, String>) -> Option<String> {
    if let Some(r) = parity.get(file) {
        return Some(r.clone());
    }
    DIR_MAPPINGS
        .iter()
        .find(|(prefix, _)| file.starts_with(prefix))
        .map(|(_, r)| (*r).to_owned())
}

fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

pub fn run(source: &Path, args: &[String]) -> Result<()> {
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let against = flag("--against").unwrap_or_else(|| "origin/master".into());
    let base = match flag("--base") {
        Some(b) => b,
        None => std::fs::read_to_string(source.join("rust/UPSTREAM_SHA"))
            .map_err(|e| format!("rust/UPSTREAM_SHA: {e}"))?
            .trim()
            .to_owned(),
    };
    let parity_path = source.join("rust/docs/PARITY.md");
    let parity = parity_map(
        &std::fs::read_to_string(&parity_path)
            .map_err(|e| format!("{}: {e}", parity_path.display()))?,
    );
    let range = format!("{base}..{against}");
    let changed = git(source, &["diff", "--name-only", &range])?;
    let drift: Vec<(&str, String)> = changed
        .lines()
        .filter_map(|f| counterpart(f, &parity).map(|r| (f, r)))
        .collect();
    println!(
        "upstream-drift: {range}: {} changed files, {} with a Rust counterpart ({} PARITY.md rows)",
        changed.lines().count(),
        drift.len(),
        parity.len()
    );
    if drift.is_empty() {
        return Ok(());
    }
    for (cpp, rust) in &drift {
        println!("  {cpp} -> {rust}");
    }
    let files: Vec<&str> = drift.iter().map(|(f, _)| *f).collect();
    let mut log_args = vec!["log", "--oneline", &range, "--"];
    log_args.extend(&files);
    println!("commits:\n{}", git(source, &log_args)?.trim_end());
    Err(format!(
        "{} upstream files changed since {base}; port them and bump rust/UPSTREAM_SHA",
        drift.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parity_rows() {
        let md = "| C++ file | Lines | Rust file | Status |\n|---|---|---|---|\n\
                  | `src/a.cc` | 1 | `crates/a/src/a.rs` | ported |\n\
                  | `src/b.cc` | 1 | | missing |\n\
                  | `tile-store` | purpose | ported | tests |\n";
        let m = parity_map(md);
        assert_eq!(m.len(), 1);
        assert_eq!(m["src/a.cc"], "crates/a/src/a.rs");
        assert_eq!(
            counterpart("locales/de-DE.json", &m).as_deref(),
            Some(DIR_MAPPINGS[1].1)
        );
        assert_eq!(counterpart("src/b.cc", &m), None);
    }
}
