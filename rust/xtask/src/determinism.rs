//! `determinism [--threads N]`: builds `utrecht_tiles` with `mjolnir.concurrency` 1 and N
//! (default: the available parallelism) into two roots under `rust/target/determinism` and
//! compares every `.gph` tile byte for byte. The tar extracts are left out: their headers carry
//! the wall-clock mtime.

use std::path::{Path, PathBuf};

use crate::{Result, build_fixtures, build_tools, rust_dir};

fn files_under(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let abs = dir.join(rel);
    let rd = std::fs::read_dir(&abs).map_err(|e| format!("{}: {e}", abs.display()))?;
    for e in rd.flatten() {
        let r = rel.join(e.file_name());
        if e.path().is_dir() {
            files_under(dir, &r, out)?;
        } else if r.extension().is_some_and(|x| x == "gph") {
            out.push(r);
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let threads: u64 = match args.iter().position(|a| a == "--threads") {
        Some(i) => args
            .get(i + 1)
            .and_then(|t| t.parse().ok())
            .ok_or("--threads takes a number")?,
        None => std::thread::available_parallelism().map_or(4, |n| n.get() as u64),
    };
    if threads < 2 {
        return Err("--threads must be at least 2".into());
    }
    let base = rust_dir()?.join("target/determinism");
    let mut dirs = Vec::new();
    for concurrency in [1, threads] {
        let root = base.join(format!("concurrency-{concurrency}"));
        if root.exists() {
            std::fs::remove_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        }
        let c = build_tools(root, concurrency)?;
        eprintln!("mjolnir.concurrency {concurrency}");
        build_fixtures(&c, &["utrecht_tiles"])?;
        dirs.push(c.root.join("test/data/utrecht_tiles"));
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    files_under(&dirs[0], Path::new(""), &mut a)?;
    files_under(&dirs[1], Path::new(""), &mut b)?;
    a.sort();
    b.sort();
    let mut diffs = Vec::new();
    if a != b {
        diffs.push(format!(
            "file lists differ: {} vs {} files",
            a.len(),
            b.len()
        ));
    }
    for rel in a.iter().filter(|r| b.contains(r)) {
        let read = |d: &Path| {
            std::fs::read(d.join(rel)).map_err(|e| format!("{}: {e}", d.join(rel).display()))
        };
        if read(&dirs[0])? != read(&dirs[1])? {
            diffs.push(format!("{} differs", rel.display()));
        }
    }
    println!(
        "determinism: utrecht_tiles, concurrency 1 vs {threads}: {} tiles compared",
        a.len()
    );
    for d in &diffs {
        println!("  {d}");
    }
    if diffs.is_empty() {
        Ok(())
    } else {
        Err(format!("{} differences", diffs.len()))
    }
}
