//! Port of `test/verbal_text_formatter_us_tx.cc`.

use baldr::wave1::verbal_text_formatter::{FormatterKind, VerbalTextFormatter};

fn tx() -> VerbalTextFormatter {
    VerbalTextFormatter::new(FormatterKind::UsTx, "US", "TX")
}

fn try_form_fm_tts(source: &str, expected: &str) {
    assert_eq!(tx().form_fm_tts(source), expected);
}

fn try_form_rm_tts(source: &str, expected: &str) {
    assert_eq!(tx().form_rm_tts(source), expected);
}

fn try_format(source: &str, expected: &str) {
    assert_eq!(tx().format(source), expected);
}

#[test]
fn verbal_text_formatter_us_tx_test_form_fm_tts() {
    try_form_fm_tts("FM1018", "Farm to Market Road 1018");
    try_form_fm_tts("FM 1018", "Farm to Market Road 1018");
    try_form_fm_tts("FM-1018", "Farm to Market Road 1018");
    try_form_fm_tts("F M 1018", "Farm to Market Road 1018");
    try_form_fm_tts("F-M 1018", "Farm to Market Road 1018");
    try_form_fm_tts("F-M-1018", "Farm to Market Road 1018");
}

#[test]
fn verbal_text_formatter_us_tx_test_form_rm_tts() {
    try_form_rm_tts("RM1018", "Ranch to Market Road 1018");
    try_form_rm_tts("RM 1018", "Ranch to Market Road 1018");
    try_form_rm_tts("RM-1018", "Ranch to Market Road 1018");
    try_form_rm_tts("R M 1018", "Ranch to Market Road 1018");
    try_form_rm_tts("R-M 1018", "Ranch to Market Road 1018");
    try_form_rm_tts("R-M-1018", "Ranch to Market Road 1018");
}

#[test]
fn verbal_text_formatter_us_tx_test_format() {
    try_format("I H1", "Interstate H1");
    try_format("I 5", "Interstate 5");
    try_format("I 35", "Interstate 35");
    try_format("I 35E", "Interstate 35E");
    try_format("I 35W", "Interstate 35W");
    try_format("I 95 South", "Interstate 95 South");
    try_format("I 270 Spur", "Interstate 2 70 Spur");
    try_format("I 495 West", "Interstate 4 95 West");
    try_format("I-695 West", "Interstate 6 95 West");
    try_format("I-895", "Interstate 8 95");
    try_format("i-205 East", "Interstate 2 o5 East");
    try_format("US 1", "U.S. 1");
    try_format("US 22", "U.S. 22");
    try_format("US 220 North", "U.S. 2 20 North");
    try_format("US-220 South", "U.S. 2 20 South");
    try_format("US 202", "U.S. 2 o2");
    try_format("Us 422 Business Alternate", "U.S. 4 22 Business Alternate");
    try_format("Us-522", "U.S. 5 22");
    try_format("AL 233", "Alabama 2 33");
    try_format("AR 107", "Arkansas 1 o7");
    try_format("PA 23", "Pennsylvania 23");
    try_format("PA 283", "Pennsylvania 2 83");
    try_format("PA 100", "Pennsylvania 1 hundred");
    try_format("PA 1080", "Pennsylvania 10 80");
    try_format("PA 4007", "Pennsylvania 40 o7");
    try_format("SR 1021", "State Route 10 21");
    try_format("SR-1021", "State Route 10 21");
    try_format("Sr 1021", "State Route 10 21");
    try_format("CR 539", "County Route 5 39");
    try_format("CR-4003", "County Route 40 o3");
    try_format("FM1018", "Farm to Market Road 10 18");
    try_format("FM 1018", "Farm to Market Road 10 18");
    try_format("FM-1018", "Farm to Market Road 10 18");
    try_format("F M 1018", "Farm to Market Road 10 18");
    try_format("F-M 1018", "Farm to Market Road 10 18");
    try_format("F-M-1018", "Farm to Market Road 10 18");
    try_format("RM1018", "Ranch to Market Road 10 18");
    try_format("RM 1018", "Ranch to Market Road 10 18");
    try_format("RM-1018", "Ranch to Market Road 10 18");
    try_format("R M 1018", "Ranch to Market Road 10 18");
    try_format("R-M 1018", "Ranch to Market Road 10 18");
    try_format("R-M-1018", "Ranch to Market Road 10 18");
    try_format("T609", "T6 o9");
}

