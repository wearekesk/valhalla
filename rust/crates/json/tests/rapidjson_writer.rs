//! rapidjson's own dtoatest.cpp / writertest.cpp double and writer cases.

use json::{WRITE_NAN_AND_INF_FLAG, Writer, WriterWrapper, dtoa};

fn check(value: f64, expected: &str) {
    assert_eq!(dtoa(value, 324), expected, "dtoa({value:e})");
}

fn check3(value: f64, expected: &str) {
    assert_eq!(dtoa(value, 3), expected, "dtoa({value:e}, 3)");
}

#[test]
fn dtoa_normal() {
    check(0.0, "0.0");
    check(-0.0, "-0.0");
    check(1.0, "1.0");
    check(-1.0, "-1.0");
    check(1.2345, "1.2345");
    check(1.234_567_8, "1.2345678");
    check(0.123_456_789_012, "0.123456789012");
    check(1_234_567.8, "1234567.8");
    check(-79.397_733_558_134_19, "-79.39773355813419");
    check(-36.973_846_435_546_875, "-36.973846435546875");
    check(0.000_001, "0.000001");
    check(0.000_000_1, "1e-7");
    check(1e30, "1e30");
    check(1.234_567_890_123_456e30, "1.234567890123456e30");
    check(5e-324, "5e-324");
    check(2.225_073_858_507_201e-308, "2.225073858507201e-308");
    check(2.225_073_858_507_201_4e-308, "2.2250738585072014e-308");
    check(1.797_693_134_862_315_7e308, "1.7976931348623157e308");
}

#[test]
fn dtoa_prettify_thresholds() {
    check(1e20, "100000000000000000000.0");
    check(1e21, "1e21");
    check(1.5e21, "1.5e21");
    check(123_456_789_012_345_680_000.0, "123456789012345680000.0");
    check(0.1, "0.1");
    check(0.000_012_3, "0.0000123");
    check(1.2e-7, "1.2e-7");
    check(-1.2e-7, "-1.2e-7");
    check(1e-100, "1e-100");
    check(1.5e300, "1.5e300");
    check(100.0, "100.0");
    check(0.3, "0.3");
    check(2.0 / 3.0, "0.6666666666666666");
}

#[test]
fn dtoa_max_decimal_places() {
    check3(0.0, "0.0");
    check3(-0.0, "-0.0");
    check3(1.0, "1.0");
    check3(-1.0, "-1.0");
    check3(1.2345, "1.234");
    check3(1.234_567_8, "1.234");
    check3(0.123_456_789_012, "0.123");
    check3(1_234_567.8, "1234567.8");
    check3(-79.397_733_558_134_19, "-79.397");
    check3(-36.973_846_435_546_875, "-36.973");
    check3(0.000_001, "0.0");
    check3(0.000_000_1, "0.0");
    check3(1e30, "1e30");
    check3(1.234_567_890_123_456e30, "1.234567890123456e30");
    check3(5e-324, "0.0");
    check3(2.225_073_858_507_201e-308, "0.0");
    check3(2.225_073_858_507_201_4e-308, "0.0");
    check3(1.797_693_134_862_315_7e308, "1.7976931348623157e308");
    check3(0.1, "0.1");
    check3(0.12, "0.12");
    check3(0.123, "0.123");
    check3(0.1234, "0.123");
    check3(1.2, "1.2");
    check3(1.23, "1.23");
    check3(1.234, "1.234");
    check3(1.2345, "1.234");
    check3(0.0001, "0.0");
    check3(0.1, "0.1");
    check3(1.1, "1.1");
    check3(0.102, "0.102");
    check3(0.1002, "0.1");
    check3(1.102, "1.102");
    check3(1.1002, "1.1");
    check3(0.01001, "0.01");
    check3(1.01001, "1.01");
    check3(-1e-7, "-0.0");
    assert_eq!(dtoa(0.12345, 1), "0.1");
    assert_eq!(dtoa(0.05, 1), "0.0");
    assert_eq!(dtoa(9.99, 1), "9.9");
}

struct XorShift(u64);
impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn dtoa_round_trips() {
    let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
    for i in 0..200_000 {
        let v = if i % 2 == 0 {
            f64::from_bits(rng.next())
        } else {
            #[allow(clippy::cast_precision_loss)]
            let x = (rng.next() % 2_000_000_000) as f64 / 1e6 - 1000.0;
            x
        };
        if !v.is_finite() {
            continue;
        }
        let ours = dtoa(v, 324);
        assert_eq!(ours.parse::<f64>().unwrap().to_bits(), v.to_bits());
    }
}

#[test]
fn writer_double_round_trips() {
    for (input, values) in [
        (
            "[1.2345,1.2345678,0.123456789012,1234567.8]",
            vec![1.2345, 1.234_567_8, 0.123_456_789_012, 1_234_567.8],
        ),
        ("[-0.0]", vec![-0.0]),
        ("[1e30]", vec![1e30]),
        ("[1.0]", vec![1.0]),
        ("[5e-324]", vec![5e-324]),
        ("[2.225073858507201e-308]", vec![2.225_073_858_507_201e-308]),
        (
            "[2.2250738585072014e-308]",
            vec![2.225_073_858_507_201_4e-308],
        ),
        (
            "[1.7976931348623157e308]",
            vec![1.797_693_134_862_315_7e308],
        ),
    ] {
        let mut w = Writer::new();
        w.start_array();
        for v in values {
            assert!(w.double(v));
        }
        w.end_array();
        assert!(w.is_complete());
        assert_eq!(w.as_str(), input);
    }
}

#[test]
fn writer_string_escaping() {
    let mut w = Writer::new();
    w.start_array();
    w.string("Hello\u{0}World");
    w.string("\"\\/\u{08}\u{0C}\n\r\t");
    w.string("\u{1F}\u{7F}é");
    w.end_array();
    assert_eq!(
        w.as_str(),
        "[\"Hello\\u0000World\",\"\\\"\\\\/\\b\\f\\n\\r\\t\",\"\\u001F\u{7F}é\"]"
    );
}

#[test]
fn writer_nan_inf() {
    let mut w = Writer::new();
    assert!(!w.double(f64::NAN));
    assert!(!w.double(f64::INFINITY));
    let mut w = Writer::with_flags(WRITE_NAN_AND_INF_FLAG);
    assert!(w.double(f64::NAN));
    assert_eq!(w.as_str(), "NaN");
    let mut w = Writer::with_flags(WRITE_NAN_AND_INF_FLAG);
    assert!(w.double(f64::INFINITY));
    assert_eq!(w.as_str(), "Infinity");
    let mut w = Writer::with_flags(WRITE_NAN_AND_INF_FLAG);
    assert!(w.double(f64::NEG_INFINITY));
    assert_eq!(w.as_str(), "-Infinity");
    // The separator is emitted before the failing value, as rapidjson does.
    let mut w = Writer::new();
    w.start_array();
    w.int(1);
    assert!(!w.double(f64::NAN));
    w.end_array();
    assert_eq!(w.as_str(), "[1,]");
}

#[test]
fn writer_raw_value() {
    let mut w = Writer::new();
    w.start_object();
    w.key("a");
    w.int(1);
    w.key("raw");
    w.raw_value("[\"Hello\\nWorld\", 123.456]");
    w.end_object();
    assert_eq!(w.as_str(), "{\"a\":1,\"raw\":[\"Hello\\nWorld\", 123.456]}");
}

#[test]
fn writer_nesting_and_integers() {
    let mut w = Writer::new();
    w.start_object();
    w.key("hello");
    w.string("world");
    w.key("t");
    w.bool(true);
    w.key("f");
    w.bool(false);
    w.key("n");
    w.null();
    w.key("i");
    w.int(123);
    w.key("pi");
    w.double(3.1417);
    w.key("a");
    w.start_array();
    for i in 0..4u32 {
        w.uint(i);
    }
    w.end_array();
    w.key("big");
    w.int64(i64::MIN);
    w.key("ubig");
    w.uint64(u64::MAX);
    w.end_object();
    assert_eq!(
        w.as_str(),
        "{\"hello\":\"world\",\"t\":true,\"f\":false,\"n\":null,\"i\":123,\"pi\":3.1417,\"a\":[0,1,2,3],\
         \"big\":-9223372036854775808,\"ubig\":18446744073709551615}"
    );
}

#[test]
fn writer_wrapper() {
    let mut w = WriterWrapper::new(64);
    w.start_object();
    w.kv("a", &1i32);
    w.kv("b", &2u32);
    w.kv("c", &f64::NAN);
    w.kv("d", "str");
    w.kv("e", &0.1f32);
    w.start_array_named("arr");
    w.value(&1.5f64);
    w.value(&true);
    w.value(&());
    w.end_array();
    w.set_precision(2);
    assert_eq!(w.get_precision(), 2);
    w.kv("p", &1.2345f64);
    w.start_object_named("o");
    w.end_object();
    w.end_object();
    assert_eq!(
        w.get_buffer(),
        "{\"a\":1,\"b\":2,\"c\":null,\"d\":\"str\",\"e\":0.10000000149011612,\"arr\":[1.5,true,null],\
         \"p\":1.23,\"o\":{}}"
    );
}

#[test]
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
fn dtoa_max_decimal_places_rapidjson() {
    assert_eq!(dtoa(0.0, 3), "0.0");
    assert_eq!(dtoa(0.0, 1), "0.0");
    assert_eq!(dtoa(-0.0, 3), "-0.0");
    assert_eq!(dtoa(1.0, 3), "1.0");
    assert_eq!(dtoa(-1.0, 3), "-1.0");
    assert_eq!(dtoa(1.2345, 3), "1.234");
    assert_eq!(dtoa(1.2345, 2), "1.23");
    assert_eq!(dtoa(1.2345, 1), "1.2");
    assert_eq!(dtoa(1.2345678, 3), "1.234");
    assert_eq!(dtoa(1.0001, 3), "1.0");
    assert_eq!(dtoa(1.0001, 2), "1.0");
    assert_eq!(dtoa(1.0001, 1), "1.0");
    assert_eq!(dtoa(0.123456789012, 3), "0.123");
    assert_eq!(dtoa(0.123456789012, 2), "0.12");
    assert_eq!(dtoa(0.123456789012, 1), "0.1");
    assert_eq!(dtoa(0.0001, 4), "0.0001");
    assert_eq!(dtoa(0.0001, 3), "0.0");
    assert_eq!(dtoa(0.0001, 2), "0.0");
    assert_eq!(dtoa(0.0001, 1), "0.0");
    assert_eq!(dtoa(1234567.8, 3), "1234567.8");
    assert_eq!(dtoa(1e30, 3), "1e30");
    assert_eq!(dtoa(5e-324, 3), "0.0");
    assert_eq!(dtoa(2.225073858507201e-308, 3), "0.0");
    assert_eq!(dtoa(2.2250738585072014e-308, 3), "0.0");
    assert_eq!(dtoa(1.7976931348623157e308, 3), "1.7976931348623157e308");
    assert_eq!(dtoa(-0.14000000000000001, 5), "-0.14");
    assert_eq!(dtoa(-0.14000000000000001, 4), "-0.14");
    assert_eq!(dtoa(-0.14000000000000001, 3), "-0.14");
    assert_eq!(dtoa(-0.10000000000000001, 3), "-0.1");
    assert_eq!(dtoa(-0.10000000000000001, 2), "-0.1");
    assert_eq!(dtoa(-0.10000000000000001, 1), "-0.1");
}

#[test]
fn writer_nan_to_null() {
    let mut w = Writer::with_flags(json::writer::WRITE_NAN_AND_INF_NULL_FLAG);
    assert!(w.double(f64::NAN));
    assert_eq!(w.as_str(), "null");
    let mut w = Writer::with_flags(json::writer::WRITE_NAN_AND_INF_NULL_FLAG);
    assert!(w.double(f64::NEG_INFINITY));
    assert_eq!(w.as_str(), "null");
}

#[test]
fn writer_compact_and_integer_round_trips() {
    for (input, ints) in [
        ("[-1]", vec![-1i64]),
        ("[-123]", vec![-123]),
        ("[-2147483648]", vec![-2_147_483_648]),
        ("[0]", vec![0]),
        ("[1]", vec![1]),
        ("[123]", vec![123]),
        ("[2147483647]", vec![2_147_483_647]),
        ("[4294967295]", vec![4_294_967_295]),
        ("[-1234567890123456789]", vec![-1_234_567_890_123_456_789]),
        ("[-9223372036854775808]", vec![i64::MIN]),
        ("[1234567890123456789]", vec![1_234_567_890_123_456_789]),
        ("[9223372036854775807]", vec![i64::MAX]),
    ] {
        let mut w = Writer::new();
        w.start_array();
        for i in ints {
            w.int64(i);
        }
        w.end_array();
        assert_eq!(w.as_str(), input);
    }
    for (input, v) in [("0.0", 0.0), ("-0.0", -0.0), ("1e30", 1e30), ("1.0", 1.0)] {
        let mut w = Writer::new();
        w.double(v);
        assert!(w.is_complete());
        assert_eq!(w.as_str(), input);
    }
}
