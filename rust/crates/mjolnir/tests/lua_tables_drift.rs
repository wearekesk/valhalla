//! Upstream-drift guard: parses the top-level data tables of `lua/graph.lua` and `lua/admin.lua`
//! with a tiny Lua table-literal parser and asserts `data/tags.toml` / `data/admin_tags.toml`
//! hold exactly the same data. Then runs one representative object per table entry through the
//! transforms and checks the output follows the table.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::too_many_lines
)]

use std::collections::BTreeMap;

use mjolnir::tags::lua::number_to_string;
use mjolnir::tags::tables::{EMBEDDED_ADMIN_TABLES, EMBEDDED_GRAPH_TABLES, GraphTables};
use mjolnir::tags::{DefaultTransform, TagTransform, Tags};

#[derive(Debug, Clone, PartialEq)]
enum LuaVal {
    Str(String),
    Num(f64),
    Table(BTreeMap<String, LuaVal>),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Open,
    Close,
    LBracket,
    RBracket,
    Assign,
    Sep,
    Str(String),
    Num(f64),
    Ident(String),
}

fn tokenize(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut toks = Vec::new();
    while i < b.len() {
        let c = b[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                toks.push(Tok::Open);
                i += 1;
            }
            b'}' => {
                toks.push(Tok::Close);
                i += 1;
            }
            b'[' => {
                toks.push(Tok::LBracket);
                i += 1;
            }
            b']' => {
                toks.push(Tok::RBracket);
                i += 1;
            }
            b'=' => {
                toks.push(Tok::Assign);
                i += 1;
            }
            b',' | b';' => {
                toks.push(Tok::Sep);
                i += 1;
            }
            b'"' | b'\'' => {
                let quote = c;
                i += 1;
                let mut s = Vec::new();
                while b[i] != quote {
                    if b[i] == b'\\' {
                        i += 1;
                        s.push(match b[i] {
                            b'n' => b'\n',
                            b't' => b'\t',
                            other => other,
                        });
                    } else {
                        s.push(b[i]);
                    }
                    i += 1;
                }
                i += 1;
                toks.push(Tok::Str(String::from_utf8(s).unwrap()));
            }
            b'0'..=b'9' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                    i += 1;
                }
                toks.push(Tok::Num(src[start..i].parse().unwrap()));
            }
            c if c.is_ascii_alphabetic() || c == b'_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                toks.push(Tok::Ident(src[start..i].to_owned()));
            }
            other => panic!("unexpected byte {:?} in a table literal", other as char),
        }
    }
    toks
}

fn key_string(t: &Tok) -> String {
    match t {
        Tok::Str(s) => s.clone(),
        Tok::Num(n) => number_to_string(*n),
        other => panic!("bad table key {other:?}"),
    }
}

/// Parses `{ [k] = v, ... }` (and positional entries) starting at `toks[*pos] == Open`.
fn parse_table(toks: &[Tok], pos: &mut usize) -> LuaVal {
    assert_eq!(toks[*pos], Tok::Open);
    *pos += 1;
    let mut map = BTreeMap::new();
    let mut next_index = 1;
    loop {
        match &toks[*pos] {
            Tok::Close => {
                *pos += 1;
                return LuaVal::Table(map);
            }
            Tok::Sep => *pos += 1,
            Tok::LBracket => {
                let key = key_string(&toks[*pos + 1]);
                assert_eq!(toks[*pos + 2], Tok::RBracket);
                assert_eq!(toks[*pos + 3], Tok::Assign);
                *pos += 4;
                let v = parse_value(toks, pos);
                map.insert(key, v);
            }
            Tok::Ident(name) if toks[*pos + 1] == Tok::Assign => {
                let key = name.clone();
                *pos += 2;
                let v = parse_value(toks, pos);
                map.insert(key, v);
            }
            _ => {
                let v = parse_value(toks, pos);
                map.insert(next_index.to_string(), v);
                next_index += 1;
            }
        }
    }
}

fn parse_value(toks: &[Tok], pos: &mut usize) -> LuaVal {
    match &toks[*pos] {
        Tok::Open => parse_table(toks, pos),
        Tok::Str(s) => {
            *pos += 1;
            LuaVal::Str(s.clone())
        }
        Tok::Num(n) => {
            *pos += 1;
            LuaVal::Num(*n)
        }
        other => panic!("unsupported value {other:?}"),
    }
}

/// Every top-level (column 0) `name = { ... }` / `name = other_name` statement of a Lua file.
fn lua_top_level_tables(src: &str) -> BTreeMap<String, LuaVal> {
    let mut tables = BTreeMap::new();
    let mut offset = 0;
    for line in src.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let Some((name, rest)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim_end();
        let is_ident = !name.is_empty()
            && line.as_bytes()[0].is_ascii_alphabetic()
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
        if !is_ident || name == "function" {
            continue;
        }
        let rest = rest.trim();
        if rest.starts_with('{') {
            let brace = start + line.find('{').unwrap();
            let toks = tokenize(&src[brace..balanced_end(src, brace)]);
            let mut pos = 0;
            tables.insert(name.to_owned(), parse_table(&toks, &mut pos));
        } else if rest.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            // an alias such as `vehicle = motor_vehicle`
            let aliased = tables
                .get(rest)
                .unwrap_or_else(|| panic!("{name} aliases unknown table {rest}"))
                .clone();
            tables.insert(name.to_owned(), aliased);
        } else {
            panic!("unsupported top-level statement: {line}");
        }
    }
    tables
}

/// The byte offset just past the `}` matching the `{` at `open` (ignoring comments and strings).
fn balanced_end(src: &str, open: usize) -> usize {
    let b = src.as_bytes();
    let mut depth = 0;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    panic!("unbalanced table literal");
}

fn toml_to_lua(v: &toml::Value) -> LuaVal {
    match v {
        toml::Value::String(s) => LuaVal::Str(s.clone()),
        toml::Value::Integer(i) => LuaVal::Num(*i as f64),
        toml::Value::Float(f) => LuaVal::Num(*f),
        toml::Value::Table(t) => {
            LuaVal::Table(t.iter().map(|(k, v)| (k.clone(), toml_to_lua(v))).collect())
        }
        other => panic!("unsupported TOML value {other:?}"),
    }
}

fn assert_same_tables(lua_file: &str, toml_text: &str) {
    let path = format!("{}/../../../lua/{lua_file}", env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(&path).unwrap();
    let lua = lua_top_level_tables(&src);
    let toml: toml::Table = toml::from_str(toml_text).unwrap();
    let toml: BTreeMap<String, LuaVal> = toml
        .iter()
        .map(|(k, v)| (k.clone(), toml_to_lua(v)))
        .collect();
    assert!(!lua.is_empty());

    let lua_names: Vec<&String> = lua.keys().collect();
    let toml_names: Vec<&String> = toml.keys().collect();
    assert_eq!(
        lua_names, toml_names,
        "{lua_file}: the set of data tables differs"
    );
    for (name, value) in &lua {
        assert_eq!(
            Some(value),
            toml.get(name),
            "{lua_file}: table `{name}` differs"
        );
    }
}

#[test]
fn graph_lua_tables_match_tags_toml() {
    assert_same_tables("graph.lua", EMBEDDED_GRAPH_TABLES);
}

#[test]
fn admin_lua_tables_match_admin_tags_toml() {
    assert_same_tables("admin.lua", EMBEDDED_ADMIN_TABLES);
}

#[test]
fn literal_parser_handles_lua_syntax() {
    let lua = lua_top_level_tables(
        "a = {\n[\"x\"] = \"1\", -- c\n[2] = 3,\n['q'] = {[\"k\"] = 'v'}\n}\nb = a\nfunction f()\n  c = {1}\nend\n",
    );
    let mut inner = BTreeMap::new();
    inner.insert("k".to_owned(), LuaVal::Str("v".into()));
    let mut a = BTreeMap::new();
    a.insert("x".to_owned(), LuaVal::Str("1".into()));
    a.insert("2".to_owned(), LuaVal::Num(3.0));
    a.insert("q".to_owned(), LuaVal::Table(inner));
    assert_eq!(lua["a"], LuaVal::Table(a.clone()));
    assert_eq!(lua["b"], LuaVal::Table(a));
    assert_eq!(lua.len(), 2);
}

// ---- exhaustive per-entry checks against the tables ----

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn tables() -> GraphTables {
    GraphTables::from_toml_str(EMBEDDED_GRAPH_TABLES).unwrap()
}

fn num(v: f64) -> String {
    number_to_string(v)
}

#[test]
fn every_highway_entry() {
    let t = tables();
    let lua = DefaultTransform::new();
    for (highway, modes) in &t.highway {
        let r = lua.way(&tags(&[("highway", highway)]));
        if modes.values().all(|v| v == "false") && highway != "bridleway" {
            assert!(r.is_empty(), "highway={highway} should be filtered");
            continue;
        }
        for (mode, value) in modes {
            assert_eq!(r.get(mode), Some(value), "highway={highway} {mode}");
        }
        let rc = t.road_class.get(highway).copied().unwrap_or(7.0);
        assert_eq!(r["road_class"], num(rc), "highway={highway}");
        let speed = if highway == "track" {
            5.0
        } else {
            t.default_speed[&num(rc)]
        };
        assert_eq!(r["default_speed"], num(speed), "highway={highway}");
        assert_eq!(
            r.contains_key("link"),
            highway.contains("_link"),
            "highway={highway}"
        );
    }
}

#[test]
fn every_way_access_entry() {
    let t = tables();
    let lua = DefaultTransform::new();
    for (v, allowed) in &t.access {
        let r = lua.way(&tags(&[("highway", "residential"), ("access", v)]));
        if allowed == "false" && v != "emergency" && v != "psv" {
            assert!(r.is_empty(), "access={v}");
            continue;
        }
        if allowed == "true" {
            assert_eq!(r["auto_forward"], "true", "access={v}");
            assert_eq!(r["pedestrian_forward"], "true", "access={v}");
        }
        let private = t.private.get(v).map_or("false", String::as_str);
        assert_eq!(r["private"], private, "access={v}");
        let no_thru = t.no_thru_traffic.get(v).map_or("false", String::as_str);
        assert_eq!(r["no_thru_traffic"], no_thru, "access={v}");
    }

    let per_mode: [(&str, &BTreeMap<String, String>, &[&str]); 9] = [
        (
            "motor_vehicle",
            &t.motor_vehicle,
            &[
                "auto_forward",
                "truck_forward",
                "motorcycle_forward",
                "moped_forward",
            ],
        ),
        ("vehicle", &t.vehicle, &["auto_forward", "bike_forward"]),
        (
            "motorcar",
            &t.motor_vehicle,
            &["auto_forward", "auto_backward"],
        ),
        ("hgv", &t.truck, &["truck_forward"]),
        ("bus", &t.bus, &["bus_forward"]),
        ("taxi", &t.taxi, &["taxi_forward"]),
        (
            "foot",
            &t.foot,
            &["pedestrian_forward", "pedestrian_backward"],
        ),
        ("bicycle", &t.bicycle, &["bike_forward"]),
        ("moped", &t.moped, &["moped_forward"]),
    ];
    for (key, table, outputs) in per_mode {
        for (v, expected) in table {
            let r = lua.way(&tags(&[("highway", "residential"), (key, v)]));
            for out in outputs {
                assert_eq!(r.get(*out), Some(expected), "{key}={v} {out}");
            }
        }
    }
    for (v, expected) in &t.psv {
        let r = lua.way(&tags(&[("highway", "residential"), ("psv", v)]));
        assert_eq!(&r["bus_forward"], expected, "psv={v}");
        assert_eq!(&r["taxi_forward"], expected, "psv={v}");
    }
    for (v, expected) in &t.cycleway {
        let r = lua.way(&tags(&[("highway", "residential"), ("cycleway", v)]));
        assert_eq!(&r["bike_forward"], expected, "cycleway={v}");
    }
    for (v, expected) in &t.wheelchair {
        let r = lua.way(&tags(&[("highway", "residential"), ("wheelchair", v)]));
        assert_eq!(&r["wheelchair"], expected, "wheelchair={v}");
    }
}

#[test]
fn every_way_attribute_entry() {
    let t = tables();
    let lua = DefaultTransform::new();
    let way = |k: &str, v: &str| lua.way(&tags(&[("highway", "residential"), (k, v)]));
    for (v, expected) in &t.oneway {
        assert_eq!(way("oneway", v).get("oneway"), Some(expected), "oneway={v}");
    }
    for (key, table) in [
        ("bridge", &t.bridge),
        ("tunnel", &t.tunnel),
        ("toll", &t.toll),
    ] {
        for (v, expected) in table {
            assert_eq!(&way(key, v)[key], expected, "{key}={v}");
        }
        assert_eq!(way(key, "unlisted-value")[key], "false");
    }
    for (v, expected) in &t.lit {
        assert_eq!(&way("lit", v)["lit"], expected, "lit={v}");
    }
    for (v, expected) in &t.use_ {
        assert_eq!(way("service", v)["use"], num(*expected), "service={v}");
    }
    for (v, expected) in &t.hazmat {
        assert_eq!(&way("hazmat", v)["hazmat"], expected, "hazmat={v}");
    }
    for v in t.truck.keys() {
        assert_eq!(
            way("hgv", v).contains_key("truck_route"),
            t.truck_hgv.contains_key(v),
            "hgv={v}"
        );
    }
    for v in t
        .shoulder
        .keys()
        .chain(t.shoulder_right.keys())
        .chain(t.shoulder_left.keys())
    {
        let r = way("shoulder", v);
        let (right, left) = match t.shoulder.get(v) {
            Some(both) => (both.clone(), both.clone()),
            None => (
                t.shoulder_right
                    .get(v)
                    .cloned()
                    .unwrap_or_else(|| "false".into()),
                t.shoulder_left
                    .get(v)
                    .cloned()
                    .unwrap_or_else(|| "false".into()),
            ),
        };
        assert_eq!(r["shoulder_right"], right, "shoulder={v}");
        assert_eq!(r["shoulder_left"], left, "shoulder={v}");
    }
    let lanes: Vec<&String> = t
        .shared
        .keys()
        .chain(t.separated.keys())
        .chain(t.dedicated.keys())
        .collect();
    for v in lanes {
        let expected = t
            .shared
            .get(v)
            .or_else(|| t.separated.get(v))
            .or_else(|| t.dedicated.get(v))
            .copied()
            .unwrap();
        let r = way("cycleway", v);
        assert_eq!(r["cycle_lane_right"], num(expected), "cycleway={v}");
        assert_eq!(r["cycle_lane_left"], num(expected), "cycleway={v}");
    }
    for (v, expected) in &t.buffer {
        let r = way("cycleway:both:buffer", v);
        assert_eq!(
            r["cycle_lane_right"],
            num(*expected),
            "cycleway:both:buffer={v}"
        );
    }
    for (v, expected) in &t.bike_reverse {
        assert_eq!(
            &way("cycleway", v)["cycle_lane_right_opposite"],
            expected,
            "cycleway={v}"
        );
    }
    for (v, expected) in &t.bus_reverse {
        let r = lua.way(&tags(&[
            ("highway", "residential"),
            ("oneway", "yes"),
            ("busway:left", v),
        ]));
        assert_eq!(&r["bus_backward"], expected, "busway:left={v}");
    }
    for (v, flag) in &t.conditional_access_restriction {
        let r = lua.way(&tags(&[
            ("highway", "residential"),
            ("maxweight", "5"),
            ("maxweight:conditional", v),
        ]));
        let expected = if *flag == 1.0 { "5~" } else { "5" };
        assert_eq!(r["maxweight"], expected, "maxweight:conditional={v}");
    }
}

#[test]
fn every_node_access_entry() {
    let t = tables();
    let lua = DefaultTransform::new();
    let checks: [(&str, &BTreeMap<String, f64>, i64); 9] = [
        ("motorcar", &t.motor_vehicle_node, 1),
        ("foot", &t.foot_node, 2),
        ("bicycle", &t.bicycle_node, 4),
        ("hgv", &t.truck_node, 8),
        ("taxi", &t.taxi_node, 32),
        ("bus", &t.bus_node, 64),
        ("wheelchair", &t.wheelchair_node, 256),
        ("moped", &t.moped_node, 512),
        ("motorcycle", &t.motor_cycle_node, 1024),
    ];
    for (key, table, bit) in checks {
        for (v, value) in table {
            let r = lua.node(&tags(&[(key, v)]));
            let mask: i64 = r["access_mask"].parse().unwrap();
            assert_eq!(mask & bit, *value as i64, "{key}={v}");
            assert_eq!(r["tagged_access"], "1", "{key}={v}");
        }
    }
    // an unset psv tag falls back to the mode's default bit
    for v in t.psv_bus_node.keys().chain(t.psv_taxi_node.keys()) {
        let mask: i64 = lua.node(&tags(&[("psv", v)]))["access_mask"]
            .parse()
            .unwrap();
        assert_eq!(
            mask & 64,
            t.psv_bus_node.get(v).map_or(64, |b| *b as i64),
            "psv={v}"
        );
        assert_eq!(
            mask & 32,
            t.psv_taxi_node.get(v).map_or(32, |b| *b as i64),
            "psv={v}"
        );
    }
}

#[test]
fn every_restriction_entry() {
    let t = tables();
    let lua = DefaultTransform::new();
    for (v, value) in &t.restriction {
        let r = lua.relation(&tags(&[("type", "restriction"), ("restriction", v)]));
        assert_eq!(r["restriction"], num(*value), "restriction={v}");
        let r = lua.relation(&tags(&[("type", "restriction"), ("restriction:bus", v)]));
        assert_eq!(r["restriction:bus"], num(*value), "restriction:bus={v}");
        assert!(!r.contains_key("restriction"));
    }
}

#[test]
fn every_admin_entry() {
    let admin = mjolnir::tags::AdminTransform::new();
    for (name, value) in &admin.tables().drive_on_right {
        let r = admin.relation(&tags(&[
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", "4"),
            ("name", name),
        ]));
        assert_eq!(&r["drive_on_right"], value, "{name}");
    }
    for (name, value) in &admin.tables().allow_intersection_names {
        let r = admin.relation(&tags(&[
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", "4"),
            ("name:en", name),
        ]));
        assert_eq!(&r["allow_intersection_names"], value, "{name}");
    }
}
