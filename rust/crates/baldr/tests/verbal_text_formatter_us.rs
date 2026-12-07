//! Port of `test/verbal_text_formatter_us.cc`.

use baldr::wave1::verbal_text_formatter::{FormatterKind, VerbalTextFormatter};

fn us(state: &str) -> VerbalTextFormatter {
    VerbalTextFormatter::new(FormatterKind::Us, "US", state)
}

fn try_form_interstate_tts_string(source: &str, expected: &str) {
    assert_eq!(us("PA").form_interstate_tts(source), expected);
}

fn try_form_us_highway_tts_string(source: &str, expected: &str) {
    assert_eq!(us("PA").form_us_highway_tts(source), expected);
}

fn try_process_states_tts(source: &str, expected: &str) {
    assert_eq!(us("").process_states_tts(source), expected);
}

fn try_process_countys_tts(source: &str, expected: &str) {
    assert_eq!(us("").process_countys_tts(source), expected);
}

fn try_form_thousand_tts_string(source: &str, expected: &str) {
    assert_eq!(us("PA").process_thousand_tts(source), expected);
}

fn try_form_hundred_tts_string(source: &str, expected: &str) {
    assert_eq!(us("MD").process_hundred_tts(source), expected);
}

fn try_form_number_split_tts_string(source: &str, expected: &str) {
    assert_eq!(us("PA").form_number_split_tts(source), expected);
}

fn try_form_leading_oh_tts_string(source: &str, expected: &str) {
    assert_eq!(us("PA").form_leading_oh_tts(source), expected);
}

fn try_format(source: &str, expected: &str) {
    assert_eq!(us("PA").format(source), expected);
}

#[test]
fn verbal_text_formatter_test_form_interstate_tts_string() {
    try_form_interstate_tts_string("I H1", "Interstate H1");
    try_form_interstate_tts_string("I 5", "Interstate 5");
    try_form_interstate_tts_string("I 35", "Interstate 35");
    try_form_interstate_tts_string("I 35E", "Interstate 35E");
    try_form_interstate_tts_string("I 35W", "Interstate 35W");
    try_form_interstate_tts_string("I 95 South", "Interstate 95 South");
    try_form_interstate_tts_string("I 270 Spur", "Interstate 270 Spur");
    try_form_interstate_tts_string("I 495 West", "Interstate 495 West");
    try_form_interstate_tts_string("I-695 West", "Interstate 695 West");
    try_form_interstate_tts_string("I-895", "Interstate 895");
    try_form_interstate_tts_string("i-205 East", "Interstate 205 East");
    try_form_interstate_tts_string("WI 129", "WI 129");
}

#[test]
fn verbal_text_formatter_test_form_us_highway_tts_string() {
    try_form_us_highway_tts_string("US 1", "U.S. 1");
    try_form_us_highway_tts_string("US 22", "U.S. 22");
    try_form_us_highway_tts_string("US 220 North", "U.S. 220 North");
    try_form_us_highway_tts_string("US-220 South", "U.S. 220 South");
    try_form_us_highway_tts_string("Us 422 Business Alternate", "U.S. 422 Business Alternate");
    try_form_us_highway_tts_string("Us-522", "U.S. 522");
}

#[test]
fn verbal_text_formatter_test_process_states_tts() {
    try_process_states_tts("AL 261", "Alabama 261");
    try_process_states_tts("AL-261", "Alabama 261");
    try_process_states_tts("Al 261", "Alabama 261");
    try_process_states_tts("AK 1", "Alaska 1");
    try_process_states_tts("AR 107", "Arkansas 107");
    try_process_states_tts("CA 480", "California 480");
    try_process_states_tts("CO 265", "CO 265");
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
fn verbal_text_formatter_test_process_countys_tts() {
    try_process_countys_tts("CR 0", "County Route 0");
    try_process_countys_tts("CR 1.00", "County Route 1.00");
    try_process_countys_tts("CR 100", "County Route 100");
    try_process_countys_tts("CR 100 S", "County Route 100 S");
    try_process_countys_tts("CR 539", "County Route 539");
    try_process_countys_tts("CR-852", "County Route 852");
    try_process_countys_tts("C R A13", "County Route A13");
    try_process_countys_tts("C R 13B", "County Route 13B");
    try_process_countys_tts("C R 404", "County Route 404");
    try_process_countys_tts("CR-4003", "County Route 4003");
    try_process_countys_tts("CR116", "County Route 116");
    try_process_countys_tts("CR A", "County Route A");
    try_process_countys_tts("CR JJ", "County Route JJ");
    try_process_countys_tts("CR J29", "County Route J29");
    try_process_countys_tts("CR 18VV", "County Route 18VV");
    try_process_countys_tts("Cr 8542 Marmot Trail", "County Route 8542 Marmot Trail");
    try_process_countys_tts("ACR 123", "ACR 123");
    try_process_countys_tts("A CR 123", "A County Route 123");
    try_process_countys_tts("CR Ettinger", "CR Ettinger");
    try_process_countys_tts("Crap", "Crap");
    try_process_countys_tts("Co 7", "County Road 7");
    try_process_countys_tts("Co-17", "County Road 17");
    try_process_countys_tts("Co39", "County Road 39");
    try_process_countys_tts("Co 200", "County Road 200");
    try_process_countys_tts("Co 200A", "County Road 200A");
    try_process_countys_tts("Co 200BAD", "Co 200BAD");
}

#[test]
fn verbal_text_formatter_test_form_thousand_tts_string() {
    try_form_thousand_tts_string("1", "1");
    try_form_thousand_tts_string("10", "10");
    try_form_thousand_tts_string("1000", "1 thousand");
    try_form_thousand_tts_string("1000D", "1 thousand D");
    try_form_thousand_tts_string("D1000", "D1 thousand");
    try_form_thousand_tts_string("D1000D", "D1 thousand D");
    try_form_thousand_tts_string("3000-4000", "3 thousand 4 thousand");
    try_form_thousand_tts_string("53000-54000", "53 thousand 54 thousand");
    try_form_thousand_tts_string("Co 2000", "Co 2 thousand");
    try_form_thousand_tts_string("Co 2000A", "Co 2 thousand A");
    try_form_thousand_tts_string("Co A2000", "Co A2 thousand");
    try_form_thousand_tts_string("Co A2000A", "Co A2 thousand A");
    try_form_thousand_tts_string("MD 1000", "MD 1 thousand");
    try_form_thousand_tts_string("MD 1000 West", "MD 1 thousand West");
    try_form_thousand_tts_string("24000", "24 thousand");
    try_form_thousand_tts_string("MD 24000", "MD 24 thousand");
    try_form_thousand_tts_string("MD 24000 West", "MD 24 thousand West");
}

#[test]
fn verbal_text_formatter_test_form_hundred_tts_string() {
    try_form_hundred_tts_string("1", "1");
    try_form_hundred_tts_string("10", "10");
    try_form_hundred_tts_string("100", "1 hundred");
    try_form_hundred_tts_string("100B", "1 hundred B");
    try_form_hundred_tts_string("B100", "B1 hundred");
    try_form_hundred_tts_string("B100B", "B1 hundred B");
    try_form_hundred_tts_string("300-400", "3 hundred 4 hundred");
    try_form_hundred_tts_string("5300-5400", "53 hundred 54 hundred");
    try_form_hundred_tts_string("Co 200", "Co 2 hundred");
    try_form_hundred_tts_string("Co 200A", "Co 2 hundred A");
    try_form_hundred_tts_string("Co A200", "Co A2 hundred");
    try_form_hundred_tts_string("Co A200A", "Co A2 hundred A");
    try_form_hundred_tts_string("MD 100", "MD 1 hundred");
    try_form_hundred_tts_string("MD 100 West", "MD 1 hundred West");
    try_form_hundred_tts_string("2400", "24 hundred");
    try_form_hundred_tts_string("MD 2400", "MD 24 hundred");
    try_form_hundred_tts_string("MD 2400 West", "MD 24 hundred West");
}

#[test]
fn verbal_text_formatter_test_form_number_split_tts_string() {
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
    try_form_number_split_tts_string("101st Street", "101st Street");
    try_form_number_split_tts_string("102nd Street", "102nd Street");
    try_form_number_split_tts_string("103rd Street", "103rd Street");
    try_form_number_split_tts_string("104th Street", "104th Street");
    try_form_number_split_tts_string("101St Street", "101St Street");
    try_form_number_split_tts_string("102ND Street", "102ND Street");
}

#[test]
fn verbal_text_formatter_test_form_leading_oh_tts_string() {
    try_form_leading_oh_tts_string("1", "1");
    try_form_leading_oh_tts_string("1 05", "1 o5");
    try_form_leading_oh_tts_string("West 1 05 1st Avenue", "West 1 o5 1st Avenue");
    try_form_leading_oh_tts_string("10 05 03", "10 o5 o3");
    try_form_leading_oh_tts_string("County Road 00-1 22", "County Road 00-1 22");
    try_form_leading_oh_tts_string("County Road 0-30", "County Road 0-30");
    try_form_leading_oh_tts_string("State Highway 0", "State Highway 0");
}

#[test]
fn verbal_text_formatter_test_format() {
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
    try_format("US Highway 222", "U.S. Highway 2 22");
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
    try_format("SH 1021", "State Highway 10 21");
    try_format("SH-1021", "State Highway 10 21");
    try_format("Sh 1021", "State Highway 10 21");
    try_format("SH3032", "State Highway 30 32");
    try_format("CT 14A", "Connecticut 14A");
    try_format("CR 0", "County Route 0");
    try_format("CR 1.00", "County Route 1.00");
    try_format("CR 100", "County Route 1 hundred");
    try_format("CR 100 S", "County Route 1 hundred S");
    try_format("CR 539", "County Route 5 39");
    try_format("CR-852", "County Route 8 52");
    try_format("C R A13", "County Route A13");
    try_format("C R 13B", "County Route 13B");
    try_format("C R 404", "County Route 4 o4");
    try_format("CR-4003", "County Route 40 o3");
    try_format("CR116", "County Route 1 16");
    try_format("CR A", "County Route A");
    try_format("CR JJ", "County Route JJ");
    try_format("CR J29", "County Route J29");
    try_format("CR 18VV", "County Route 18VV");
    try_format("Cr 8542 Marmot Trail", "County Route 85 42 Marmot Trail");
    try_format("CR Ettinger", "CR Ettinger");
    try_format("Crap", "Crap");
    try_format("Co 7", "County Road 7");
    try_format("Co-17", "County Road 17");
    try_format("Co39", "County Road 39");
    try_format("Co 200", "County Road 2 hundred");
    try_format("Co 200A", "County Road 2 hundred A");
    try_format("Co 200BAD", "Co 2 hundred BAD");
    try_format("Co 2000", "County Road 2 thousand");
    try_format("Co 2000A", "County Road 2 thousand A");
    try_format("Co 2000BAD", "Co 2 thousand BAD");
    try_format("North 2800th", "North 28 hundredth");
    try_format("North 2800th Avenue", "North 28 hundredth Avenue");
    try_format("North 2800Th Avenue", "North 28 hundredth Avenue");
    try_format("North 28000th", "North 28 thousandth");
    try_format("North 28000th Avenue", "North 28 thousandth Avenue");
    try_format("North 28000TH Avenue", "North 28 thousandth Avenue");
    try_format("905 203rd Street", "9 o5 203rd Street");
    try_format("T609", "T6 o9");
}

