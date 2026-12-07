//! Port of test/json.cc.

use json::{Fixed, Value, array, map};

fn s(v: &str) -> Value {
    Value::from(v)
}
fn u(v: u64) -> Value {
    Value::from(v)
}
fn fx(value: f64, precision: usize) -> Value {
    Value::from(Fixed { value, precision })
}

#[test]
#[allow(clippy::too_many_lines)]
fn json_serialize() {
    let result = map([
        (
            "hint_data",
            map([
                (
                    "locations",
                    array([
                        s("_____38_SADaFQQAKwEAABEAAAAAAAAAdgAAAFfLwga4tW0C4P6W-wAARAA"),
                        s("fzhIAP____8wFAQA1AAAAC8BAAAAAAAAAAAAAP____9Uu20CGAiX-wAAAAA"),
                    ])
                    .into(),
                ),
                ("checksum", u(2_875_622_111)),
            ])
            .into(),
        ),
        (
            "route_name",
            array([s("West 26th Street"), s("Madison Avenue")]).into(),
        ),
        ("via_indices", array([u(0), u(9)]).into()),
        ("found_alternative", Value::from(false)),
        (
            "route_summary",
            map([
                ("end_point", s("West 29th Street")),
                ("start_point", s("West 26th Street")),
                ("total_time", u(145)),
                ("total_distance", u(878)),
            ])
            .into(),
        ),
        (
            "via_points",
            array([
                array([fx(40.744_377, 3), fx(-73.990_433, 3)]).into(),
                array([fx(40.745_811, 3), fx(-73.988_075, 3)]).into(),
            ])
            .into(),
        ),
        (
            "route_instructions",
            array([
                array([
                    s("10"),
                    s("West 26th Street"),
                    u(216),
                    u(0),
                    u(52),
                    s("215m"),
                    s("SE"),
                    u(118),
                ])
                .into(),
                array([
                    s("1"),
                    s("East 26th Street"),
                    u(153),
                    u(2),
                    u(29),
                    s("153m"),
                    s("SE"),
                    u(120),
                ])
                .into(),
                array([
                    s("7"),
                    s("Madison Avenue"),
                    u(237),
                    u(3),
                    u(25),
                    s("236m"),
                    s("NE"),
                    u(29),
                ])
                .into(),
                array([
                    s("7"),
                    s("East 29th Street"),
                    u(155),
                    u(6),
                    u(29),
                    s("154m"),
                    s("NW"),
                    u(299),
                ])
                .into(),
                array([
                    s("1"),
                    s("West 29th Street"),
                    u(118),
                    u(7),
                    u(21),
                    s("117m"),
                    s("NW"),
                    u(299),
                ])
                .into(),
                array([s("15"), s(""), u(0), u(8), u(0), s("0m"), s("N"), u(0)]).into(),
            ])
            .into(),
        ),
        (
            "route_geometry",
            s("ozyulA~p_clCfc@ywApTar@li@ybBqe@c[ue@e[ue@i[ci@dcB}^rkA"),
        ),
        ("status_message", s("Found route between points")),
        ("status", u(0)),
        ("escaped_string", s("\"\t\r\n\\\u{07}")),
    ]);

    let answer = "{\"escaped_string\":\"\\\"\\t\\r\\n\\\\\\u0007\",\"hint_data\":{\"checksum\":\
        2875622111,\"locations\":[\"_____38_SADaFQQAKwEAABEAAAAAAAAAdgAAAFfLwga4tW0C4P6W-\
        wAARAA\",\"fzhIAP____8wFAQA1AAAAC8BAAAAAAAAAAAAAP____9Uu20CGAiX-wAAAAA\"]},\"route_\
        name\":[\"West 26th Street\",\"Madison \
        Avenue\"],\"found_alternative\":false,\"route_summary\":{\"total_distance\":878,\
        \"total_time\":145,\"start_point\":\"West 26th Street\",\"end_point\":\"West 29th \
        Street\"},\"via_points\":[[40.744,-73.990],[40.746,-73.988]],\"route_instructions\":[[\
        \"10\",\"West 26th Street\",216,0,52,\"215m\",\"SE\",118],[\"1\",\"East 26th \
        Street\",153,2,29,\"153m\",\"SE\",120],[\"7\",\"Madison \
        Avenue\",237,3,25,\"236m\",\"NE\",29],[\"7\",\"East 29th \
        Street\",155,6,29,\"154m\",\"NW\",299],[\"1\",\"West 29th \
        Street\",118,7,21,\"117m\",\"NW\",299],[\"15\",\"\",0,8,0,\"0m\",\"N\",0]],\"route_\
        geometry\":\"ozyulA~p_clCfc@ywApTar@li@ybBqe@c[ue@e[ue@i[ci@dcB}^rkA\",\"status_\
        message\":\"Found route between points\",\"via_indices\":[0,9],\"status\":0}";

    let text = result.to_string();
    let res: serde_json::Value = serde_json::from_str(&text).expect("result parses");
    let ans: serde_json::Value = serde_json::from_str(answer).expect("answer parses");
    assert_eq!(res, ans, "Wrong json");
    assert!(text.contains("\"via_points\":[[40.744,-73.990],[40.746,-73.988]]"));
}

#[test]
fn ostream_escaping_and_primitives() {
    assert_eq!(
        s("a/b\u{1b}\u{7f}é").to_string(),
        "\"a\\/b\\u001B\\u007Fé\""
    );
    assert_eq!(Value::from(-5i64).to_string(), "-5");
    assert_eq!(Value::Null.to_string(), "null");
    assert_eq!(Value::from(None::<u64>).to_string(), "null");
    assert_eq!(fx(f64::INFINITY, 2).to_string(), "\"inf\"");
    assert_eq!(fx(1.0, 0).to_string(), "1");
    assert_eq!(
        Value::from(json::Float { value: 1_234_567.0 }).to_string(),
        "1.23457e+06"
    );
    assert_eq!(Value::from(json::Float { value: 0.5 }).to_string(), "0.5");
    assert_eq!(
        Value::from(json::Float { value: f64::NAN }).to_string(),
        "\"nan\""
    );
    assert_eq!(
        Value::from(json::RawJson {
            data: "{\"a\":1}".into()
        })
        .to_string(),
        "{\"a\":1}"
    );
    let mut m = json::Map::new();
    assert!(m.emplace("k", 1u64));
    assert!(!m.emplace("k", 2u64));
    m.insert("k", 3u64);
    m.insert("j", true);
    assert_eq!(Value::from(m).to_string(), "{\"k\":3,\"j\":true}");
    assert_eq!(Value::from(json::Array::new()).to_string(), "[]");
}
