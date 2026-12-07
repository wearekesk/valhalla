//! Port of `test/verbal_text_formatter.cc`.

use baldr::wave1::verbal_text_formatter::{FormatterKind, VerbalTextFormatter};

fn try_form_number_split_tts_string(source: &str, expected: &str) {
    let formatter_test = VerbalTextFormatter::new(FormatterKind::Base, "US", "PA");
    assert_eq!(formatter_test.form_number_split_tts(source), expected);
}

fn try_format(source: &str, expected: &str) {
    let formatter_test = VerbalTextFormatter::new(FormatterKind::Base, "FR", "IDF");
    assert_eq!(formatter_test.format(source), expected);
}

#[test]
fn veral_text_formatter_test_form_number_split_tts_string() {
    try_form_number_split_tts_string("1", "1");
    try_form_number_split_tts_string("12", "12");
    try_form_number_split_tts_string("123", "1 23");
    try_form_number_split_tts_string("1234", "12 34");
    try_form_number_split_tts_string("12345", "1 23 45");
    try_form_number_split_tts_string("123456", "12 34 56");
    try_form_number_split_tts_string("1234567", "1 23 45 67");
    try_form_number_split_tts_string("12345678", "12 34 56 78");
    try_form_number_split_tts_string("123456789", "1 23 45 67 89");
    try_form_number_split_tts_string("1234567890", "12 34 56 78 90");
    try_form_number_split_tts_string("105", "1 05");
    try_form_number_split_tts_string("20304", "2 03 04");
    try_form_number_split_tts_string("3010203", "3 01 02 03");
    try_form_number_split_tts_string("PA 220", "PA 2 20");
    try_form_number_split_tts_string("PA 283 West", "PA 2 83 West");
    try_form_number_split_tts_string("CR 1155 North", "CR 11 55 North");
    try_form_number_split_tts_string("146B", "1 46B");
    try_form_number_split_tts_string("1 123456", "1 12 34 56");
    try_form_number_split_tts_string("12 123456", "12 12 34 56");
    try_form_number_split_tts_string("1 123456 1", "1 12 34 56 1");
    try_form_number_split_tts_string("12 123456 1", "12 12 34 56 1");
    try_form_number_split_tts_string("123 123456", "1 23 12 34 56");
    try_form_number_split_tts_string("123456, 123456", "12 34 56, 12 34 56");
    try_form_number_split_tts_string("123456, 123456, 123456", "12 34 56, 12 34 56, 12 34 56");
    try_form_number_split_tts_string("County Road 00-122", "County Road 00-1 22");
    try_form_number_split_tts_string("Road 0110", "Road 01 10");
    try_form_number_split_tts_string("PA 23", "PA 23");
    try_form_number_split_tts_string("PA 283", "PA 2 83");
    try_form_number_split_tts_string("US 202", "US 2 02");
    try_form_number_split_tts_string("PA 1080", "PA 10 80");
    try_form_number_split_tts_string("PA 40001", "PA 4 00 01");
    try_form_number_split_tts_string("PA 4007", "PA 40 07");
    try_form_number_split_tts_string("SR 1021", "SR 10 21");
    try_form_number_split_tts_string("SR-1021", "SR-10 21");
    try_form_number_split_tts_string("Sr 1021", "Sr 10 21");
    try_form_number_split_tts_string("T609", "T6 09");
    try_form_number_split_tts_string("US 422 Business Alternate", "US 4 22 Business Alternate");
}

#[test]
fn veral_text_formatter_test_format() {
    try_format("E411", "E411");
    try_format("A104", "A104");
    try_format("A154", "A154");
    try_format("A320", "A320");
    try_format("A406", "A406");
    try_format("A844", "A844");
}

