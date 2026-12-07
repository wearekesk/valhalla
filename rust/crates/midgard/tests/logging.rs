//! Port of test/logging.cc
//!
//! The C++ test binary is built with every log level enabled; `set_level(All)` stands in.
#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::needless_raw_string_hashes,
    clippy::manual_assert,
    clippy::manual_midpoint,
    clippy::doc_markdown,
    clippy::items_after_statements,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::explicit_counter_loop,
    clippy::uninlined_format_args,
    clippy::const_is_empty,
    clippy::bool_assert_comparison,
    clippy::assert_is_empty
)]
mod common;

use std::collections::HashMap;
use std::time::Duration;

use midgard::logging::{self, LoggingLevel};
use midgard::{log_debug, log_error, log_info, log_trace, log_warn};

fn work() -> usize {
    let s = format!("hi my name is: {:?}", std::thread::current().id());
    for _ in 0..2 {
        log_error!(s);
        std::thread::sleep(Duration::from_millis(10));
        log_warn!(s);
        std::thread::sleep(Duration::from_millis(10));
        log_info!(s);
        std::thread::sleep(Duration::from_millis(10));
        log_debug!(s);
        std::thread::sleep(Duration::from_millis(10));
        log_trace!(s);
        std::thread::sleep(Duration::from_millis(10));
        logging::log_custom(&s, " [CUSTOM] ");
    }
    10
}

fn config(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn logging_file_logger_test() {
    logging::set_level(LoggingLevel::All);
    let dir = common::test_dir("logging");
    let base_path = dir
        .join("test")
        .join("file_log_test.log")
        .to_string_lossy()
        .to_string();

    let _ = std::fs::remove_file(&base_path);
    for i in 1..=4 {
        let _ = std::fs::remove_file(format!("{base_path}.{i}"));
    }

    // configure bogusly
    let thread_log = dir
        .join("test")
        .join("thread_file_log_test.log")
        .to_string_lossy()
        .to_string();
    assert!(
        logging::configure(&config(&[
            ("type", "file"),
            ("file_name", &thread_log),
            ("reopen_interval", "opi-903"),
        ]))
        .is_err()
    );

    // configure properly
    logging::configure(&config(&[
        ("type", "file"),
        ("file_name", &base_path),
        ("reopen_interval", "1"),
        ("max_file_size", "4000"), // small size to trigger rolling
        ("max_archived_files", "3"),
    ]))
    .expect("configure");

    let results: Vec<_> = (0..4).map(|_| std::thread::spawn(work)).collect();
    for result in results {
        assert!(result.join().is_ok());
    }

    // wait for logger to close and reopen the file
    log_trace!("force log close/reopen");
    std::thread::sleep(Duration::from_millis(1010));

    let (mut error, mut warn, mut info, mut debug, mut trace, mut custom) = (0, 0, 0, 0, 0, 0);
    {
        let content = std::fs::read_to_string(&base_path).expect("log file");
        for line in content.lines() {
            error += usize::from(line.contains(" [ERROR] "));
            warn += usize::from(line.contains(" [WARN] "));
            info += usize::from(line.contains(" [INFO] "));
            debug += usize::from(line.contains(" [DEBUG] "));
            trace += usize::from(line.contains(" [TRACE] "));
            custom += usize::from(line.contains(" [CUSTOM] "));
        }
    }
    let line_count = error + warn + info + debug + trace;
    assert_eq!(line_count, 41);

    assert_eq!(error, 8);
    assert_eq!(warn, 8);
    assert_eq!(info, 8);
    assert_eq!(debug, 8);
    assert_eq!(trace, 9);
    assert_eq!(custom, 8);

    // log rolling
    let message =
        "This message should be long enough to trigger log rolling when multiple are written.";
    for i in 0..200 {
        log_info!(format!("Test message {i}: {message}"));
    }

    std::thread::sleep(Duration::from_millis(100));

    assert!(
        std::path::Path::new(&base_path).exists(),
        "Current log file should exist"
    );

    let archived_count = (1..=5)
        .filter(|i| std::path::Path::new(&format!("{base_path}.{i}")).exists())
        .count();
    assert!(archived_count > 0, "Should have at least one archived file");

    let _ = std::fs::remove_dir_all(dir);
}
