//! Port of `test/verbal_text_formatter_us_co.cc`.

use baldr::wave1::verbal_text_formatter::{FormatterKind, VerbalTextFormatter};

fn co() -> VerbalTextFormatter {
    VerbalTextFormatter::new(FormatterKind::UsCo, "US", "CO")
}

fn try_process_states_tts(source: &str, expected: &str) {
    assert_eq!(co().process_states_tts(source), expected);
}

fn try_format(source: &str, expected: &str) {
    assert_eq!(co().format(source), expected);
}

#[test]
fn verbal_text_formatter_us_co_test_process_states_tts() {
    try_process_states_tts("AL 261", "Alabama 261");
    try_process_states_tts("AL-261", "Alabama 261");
    try_process_states_tts("Al 261", "Alabama 261");
    try_process_states_tts("AK 1", "Alaska 1");
    try_process_states_tts("AR 107", "Arkansas 107");
    try_process_states_tts("CA 480", "California 480");
    try_process_states_tts("CO 265", "Colorado 265");
    try_process_states_tts("CT 14A", "Connecticut 14A");
    try_process_states_tts("CT 15", "Connecticut 15");
    try_process_states_tts("DE 10", "Delaware 10");
    try_process_states_tts("DC 295", "D C 295");
    try_process_states_tts("FL 535", "Florida 535");
    try_process_states_tts("FL A1A", "Florida A1A");
    try_process_states_tts("GA 400", "Georgia 400");
    try_process_states_tts("HI 92", "Hawaii 92");
    try_process_states_tts("ID 21", "Idaho 21");
    try_process_states_tts("IL 97", "Illinois 97");
    try_process_states_tts("IN 135", "Indiana 135");
    try_process_states_tts("IA 5", "Iowa 5");
    try_process_states_tts("KS 4", "Kansas 4");
    try_process_states_tts("KY 676", "Kentucky 676");
    try_process_states_tts("LA 73", "Louisiana 73");
    try_process_states_tts("ME 27", "Maine 27");
    try_process_states_tts("MD 450", "Maryland 450");
    try_process_states_tts("MA 2", "Massachusetts 2");
    try_process_states_tts("M 43", "Michigan 43");
    try_process_states_tts("MN 55", "Minnesota 55");
    try_process_states_tts("MS 468", "Mississippi 468");
    try_process_states_tts("MO 180", "Missouri 180");
    try_process_states_tts("MO A", "Missouri A");
    try_process_states_tts("Mo JJ", "Missouri JJ");
    try_process_states_tts("MO JJ West", "Missouri JJ West");
    try_process_states_tts("Mo Money Road", "Mo Money Road");
    try_process_states_tts("MT 282", "Montana 282");
    try_process_states_tts("NE 2", "Nebraska 2");
    try_process_states_tts("NE 55W Link", "Nebraska 55W Link");
    try_process_states_tts("NV 592", "Nevada 592");
    try_process_states_tts("NH 13", "New Hampshire 13");
    try_process_states_tts("NJ 33", "New Jersey 33");
    try_process_states_tts("NM 599", "New Mexico 599");
    try_process_states_tts("NY 5", "New York 5");
    try_process_states_tts("NC 50", "North Carolina 50");
    try_process_states_tts("ND 810", "North Dakota 810");
    try_process_states_tts("OH 73", "Ohio 73");
    try_process_states_tts("OK 3", "Oklahoma 3");
    try_process_states_tts("OR 99E Business", "Oregon 99E Business");
    try_process_states_tts("PA 39", "Pennsylvania 39");
    try_process_states_tts("RI 146", "Rhode Island 146");
    try_process_states_tts("SC 12", "South Carolina 12");
    try_process_states_tts("SD 34", "South Dakota 34");
    try_process_states_tts("SD 1806", "South Dakota 1806");
    try_process_states_tts("TN 155", "Tennessee 155");
    try_process_states_tts("TX 165", "Texas 165");
    try_process_states_tts("UT 186", "Utah 186");
    try_process_states_tts("VT 12", "Vermont 12");
    try_process_states_tts("VA 195", "Virginia 195");
    try_process_states_tts("WA 8", "Washington 8");
    try_process_states_tts("WV 7", "West Virginia 7");
    try_process_states_tts("WI 30", "Wisconsin 30");
    try_process_states_tts("WY 212", "Wyoming 212");
}

#[test]
fn verbal_text_formatter_us_co_test_format() {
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
    try_format("SR3032", "State Route 30 32");
    try_format("CT 14A", "Connecticut 14A");
    try_format("Co 7", "Colorado 7");
    try_format("Co 200", "Colorado 2 hundred");
    try_format("CR 539", "County Route 5 39");
    try_format("CR-4003", "County Route 40 o3");
    try_format("T609", "T6 o9");
}

