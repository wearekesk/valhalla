//! `gurka-inventory`: every `TEST`, `TEST_F` and `TEST_P` in `test/gurka/test_*.cc` must have a
//! Rust test `fn <suite>_<name>` (both in snake case) in `rust/tests/gurka/tests/test_*.rs` of the
//! same file name.

use std::collections::BTreeSet;
use std::path::Path;

/// Camel case or mixed identifiers to snake case: `OSMWayMarshalling` -> `osm_way_marshalling`,
/// `way_ids1` stays, `Test2Way` -> `test2_way`.
pub fn snake(ident: &str) -> String {
    let chars: Vec<char> = ident.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !out.ends_with('_') && !out.is_empty() {
                out.push('_');
            }
            continue;
        }
        if c.is_ascii_uppercase() && i > 0 {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
            if (prev.is_ascii_lowercase()
                || prev.is_ascii_digit()
                || (prev.is_ascii_uppercase() && next_lower))
                && !out.ends_with('_')
            {
                out.push('_');
            }
        }
        out.push(c.to_ascii_lowercase());
    }
    out.trim_end_matches('_').to_owned()
}

/// `(suite, name)` of every gtest test macro in a C++ source.
pub fn cpp_tests(source: &str) -> Vec<(String, String)> {
    let mut tests = Vec::new();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset + (line.len() - line.trim_start_matches([' ', '\t']).len());
        offset += line.len();
        let line = &source[start..];
        let rest = ["TEST(", "TEST_F(", "TEST_P("]
            .iter()
            .find_map(|m| line.strip_prefix(m));
        let Some(rest) = rest else { continue };
        // the arguments may wrap onto the next lines
        let args = rest.split(')').next().unwrap_or("");
        let mut parts = args.splitn(2, ',');
        let suite = parts.next().unwrap_or("").trim();
        let name = parts.next().unwrap_or("").trim();
        if !suite.is_empty() && !name.is_empty() {
            tests.push((suite.to_owned(), name.to_owned()));
        }
    }
    tests
}

/// Every `fn <ident>` in a Rust source.
pub fn rust_fns(source: &str) -> BTreeSet<String> {
    let mut fns = BTreeSet::new();
    for (i, _) in source.match_indices("fn ") {
        if i > 0 && source.as_bytes()[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let ident: String = source[i + 3..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !ident.is_empty() {
            fns.insert(ident);
        }
    }
    fns
}

pub fn run(source_dir: &Path, args: &[String]) -> Result<(), String> {
    let cpp_dir = source_dir.join("test/gurka");
    let rust_dir = source_dir.join("rust/tests/gurka/tests");
    let mut files: Vec<_> = std::fs::read_dir(&cpp_dir)
        .map_err(|e| format!("{}: {e}", cpp_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "cc")
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("test_"))
        })
        .collect();
    files.sort();

    let quiet = args.iter().any(|a| a == "--summary");
    let (mut total, mut ported, mut files_done) = (0usize, 0usize, 0usize);
    for cpp in &files {
        let stem = cpp.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let source = std::fs::read_to_string(cpp).map_err(|e| format!("{}: {e}", cpp.display()))?;
        let tests = cpp_tests(&source);
        let rust_file = rust_dir.join(format!("{stem}.rs"));
        let fns = std::fs::read_to_string(&rust_file)
            .map_or_else(|_| BTreeSet::new(), |s| rust_fns(&s));
        let missing: Vec<String> = tests
            .iter()
            .map(|(suite, name)| format!("{}_{}", snake(suite), snake(name)))
            .filter(|f| !fns.contains(f))
            .collect();
        total += tests.len();
        ported += tests.len() - missing.len();
        if missing.is_empty() && !tests.is_empty() {
            files_done += 1;
        }
        if !quiet {
            for m in &missing {
                println!("missing {stem}.rs: {m}");
            }
        }
    }
    println!(
        "gurka inventory: {ported}/{total} C++ tests have a Rust test, {files_done}/{} files complete, {} missing",
        files.len(),
        total - ported
    );
    if args.iter().any(|a| a == "--check") && ported != total {
        return Err(format!("{} gurka tests are not ported", total - ported));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snake_case_rules() {
        assert_eq!(snake("ParseWays"), "parse_ways");
        assert_eq!(snake("OsmWayMarshalling"), "osm_way_marshalling");
        assert_eq!(snake("OSMWayMarshalling"), "osm_way_marshalling");
        assert_eq!(snake("way_ids1"), "way_ids1");
        assert_eq!(snake("WayIds"), "way_ids");
        assert_eq!(snake("tagged_lit"), "tagged_lit");
        assert_eq!(snake("Test2Way"), "test2_way");
        assert_eq!(snake("_Leading__Double_"), "leading_double");
    }

    #[test]
    fn finds_cpp_tests_and_rust_fns() {
        let cpp = "TEST(A, B) {\n  TEST_F(Fix,\n         CaseOne) {\nTEST_P(LitTest, tagged_lit) {\n// TEST(no\n";
        assert_eq!(
            cpp_tests(cpp),
            vec![
                ("A".into(), "B".into()),
                ("Fix".into(), "CaseOne".into()),
                ("LitTest".into(), "tagged_lit".into())
            ]
        );
        let fns = rust_fns("#[test]\nfn a_b() {}\npub fn fix_case_one(){}\nfn_x");
        assert!(fns.contains("a_b") && fns.contains("fix_case_one") && !fns.contains("x"));
    }
}
