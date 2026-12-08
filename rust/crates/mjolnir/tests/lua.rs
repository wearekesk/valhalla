//! Port of `test/lua.cc` (graph.lua way transform) plus checks of the node/relation transforms,
//! admin.lua and the config contract.

use mjolnir::tags::{AdminTransform, DefaultTransform, TagTransform, Tags};

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn stof(s: &str) -> f32 {
    s.parse::<f32>().unwrap()
}

#[test]
fn lua_zero_mantissa() {
    let lua = DefaultTransform::new();
    // Check that decimals are properly parsed
    let results = lua.way(&tags(&[("highway", "primary"), ("maxheight", "2.0")]));
    assert_eq!(2.0f32, stof(&results["maxheight"]));
}

fn assert_height_parses(maxheight: &str, expected: f32) {
    let lua = DefaultTransform::new();
    let results = lua.way(&tags(&[("highway", "tertiary"), ("maxheight", maxheight)]));
    assert!(results.contains_key("maxheight"), "{maxheight}");
    let got = stof(&results["maxheight"]);
    assert!(
        (expected - got).abs() <= f32::EPSILON * 4.0 * expected.abs().max(1.0),
        "{maxheight}: {got} != {expected}"
    );
}

#[test]
fn lua_default_meters() {
    // default for a number without units should be meters
    assert_height_parses("1.0", 1.0);
    assert_height_parses("1", 1.0);
    assert_height_parses("1.1", 1.1);
}

#[test]
fn lua_explicit_meters() {
    // check all the common ways of writing meters
    assert_height_parses("1m", 1.0);

    // there could be spaces, or not.
    assert_height_parses("1.1 m", 1.1);
    assert_height_parses("1.1m", 1.1);
    assert_height_parses("1 m", 1.0);

    // but the units can change if they're plural
    assert_height_parses("1 meter", 1.0);
    assert_height_parses("2meters", 2.0);
}

#[test]
fn lua_units_case_insensitive() {
    // case doesn't matter for units
    assert_height_parses("1 METERS", 1.0);
}

#[test]
fn lua_centimeters() {
    // yes, this exists in the data...
    assert_height_parses("100cm", 1.0);
}

#[test]
fn lua_european_decimal() {
    // it's common to see numbers written using the European convention of a
    // comma as the decimal separator.
    assert_height_parses("1,1", 1.1);
}

#[test]
fn lua_feet_and_inches() {
    assert_height_parses("1ft1in", 0.33);
    assert_height_parses("2 feet 1 inch", 0.64);
    assert_height_parses("1 foot 6 inches", 0.46);
    assert_height_parses("1.1 ft", 0.34);
    assert_height_parses("1 ft", 0.3);

    // feet and inches can also be written with single and double quotes (' and ")
    // and even with two single quotes (' and '').
    assert_height_parses("1'", 0.3);
    assert_height_parses("1.1\"", 0.03);
    assert_height_parses("1' 1\"", 0.33);
    assert_height_parses("1'1\"", 0.33);
    assert_height_parses("1'1''", 0.33);
}

#[test]
fn lua_number_double_period() {
    // Way 25494427 version 14 has a "maxheight" tag value of 3..35 with the two
    // dots. This probably shouldn't be parsed?
    let lua = DefaultTransform::new();
    let results = lua.way(&tags(&[("highway", "tertiary"), ("maxheight", "3..35")]));

    // check that the maxheight isn't present...
    assert!(!results.contains_key("maxheight"));

    // ... but that the results aren't completely empty
    assert!(!results.is_empty());
}

#[test]
fn lua_test_forward_backward() {
    let lua = DefaultTransform::new();
    let results = lua.way(&tags(&[
        ("highway", "tertiary"),
        ("maxheight:forward", "1"),
        ("maxheight:backward", "1"),
        ("maxlength:forward", "1"),
        ("maxlength:backward", "1"),
        ("maxwidth:forward", "1"),
        ("maxwidth:backward", "1"),
        ("maxweight:forward", "1"),
        ("maxweight:backward", "1"),
    ]));

    // check that the maxheight is present...
    for k in [
        "maxheight_forward",
        "maxheight_backward",
        "maxlength_forward",
        "maxlength_backward",
        "maxwidth_forward",
        "maxwidth_backward",
        "maxweight_forward",
        "maxweight_backward",
    ] {
        assert!(results.contains_key(k), "{k}");
    }
}

// ---- beyond lua.cc: exact output strings, as C++ sees them through lua_tostring ----

#[test]
fn numbers_are_returned_like_luajit_tostring() {
    let lua = DefaultTransform::new();
    let r = lua.way(&tags(&[
        ("highway", "primary"),
        ("maxspeed", "50 mph"),
        ("maxweight", "3.5 t"),
        ("maxheight", "1ft1in"),
        ("lanes", "2;3"),
    ]));
    assert_eq!(r["road_class"], "2");
    assert_eq!(r["default_speed"], "75");
    assert_eq!(r["use"], "0");
    assert_eq!(r["max_speed"], "80");
    assert_eq!(r["maxweight"], "3.5");
    assert_eq!(r["maxheight"], "0.33");
    assert_eq!(r["lanes"], "2");
    assert_eq!(r["cycle_lane_right"], "0");
    assert_eq!(r["bike_network_mask"], "0");
    // the input tags are part of the output table
    assert_eq!(r["highway"], "primary");
}

#[test]
fn way_without_tags_or_known_mode_is_filtered() {
    let lua = DefaultTransform::new();
    assert!(lua.way(&Tags::new()).is_empty());
    assert!(lua.way(&tags(&[("building", "yes")])).is_empty());
    assert!(lua.way(&tags(&[("highway", "proposed")])).is_empty());
    assert!(
        lua.way(&tags(&[("highway", "residential"), ("area", "yes")]))
            .is_empty()
    );
    // bridleways with no access are kept for the country access logic
    assert!(!lua.way(&tags(&[("highway", "bridleway")])).is_empty());
}

#[test]
fn lua_runtime_error_filters_the_way() {
    // round(tonumber(".")) raises "attempt to perform arithmetic on a nil value"
    let lua = DefaultTransform::new();
    assert!(
        lua.way(&tags(&[("highway", "primary"), ("maxweight", ".t")]))
            .is_empty()
    );
    assert!(
        !lua.way(&tags(&[("highway", "primary"), ("maxweight", "t")]))
            .is_empty()
    );
}

#[test]
fn oneway_and_reverse() {
    let lua = DefaultTransform::new();
    let r = lua.way(&tags(&[("highway", "residential"), ("oneway", "-1")]));
    assert_eq!(r["oneway"], "true");
    assert_eq!(r["oneway_reverse"], "true");
    assert_eq!(r["auto_forward"], "false");
    assert_eq!(r["auto_backward"], "true");
    assert_eq!(r["pedestrian_forward"], "true");
    assert_eq!(r["pedestrian_backward"], "true");

    let r = lua.way(&tags(&[
        ("highway", "residential"),
        ("oneway", "yes"),
        ("oneway:bicycle", "no"),
    ]));
    assert_eq!(r["auto_backward"], "false");
    assert_eq!(r["bike_backward"], "true");
    assert_eq!(r["bike_forward"], "true");
    assert_eq!(r["cycle_lane_right"], "0");
}

#[test]
fn conditional_destination_suffix() {
    let lua = DefaultTransform::new();
    let r = lua.way(&tags(&[
        ("highway", "residential"),
        ("maxweight", "7.5"),
        ("maxweight:conditional", "none @ destination"),
        ("maxheight:forward:conditional", "none @ destination"),
        ("maxheight:forward", "x"),
    ]));
    assert_eq!(r["maxweight"], "7.5~");
    // tostring(nil) .. "~": the normalized maxheight_forward is nil
    assert_eq!(r["maxheight_forward"], "nil~");
}

#[test]
fn node_transform() {
    let lua = DefaultTransform::new();
    let empty = lua.node(&Tags::new());
    assert_eq!(empty["gate"], "false");
    assert_eq!(empty["access_mask"], "2047");
    assert_eq!(empty["tagged_access"], "0");
    assert_eq!(empty["private"], "false");

    let r = lua.node(&tags(&[("barrier", "bollard")]));
    assert_eq!(r["bollard"], "true");
    // foot + wheelchair + bike
    assert_eq!(r["access_mask"], "262");

    let r = lua.node(&tags(&[
        ("barrier", "toll_booth"),
        ("payment:cash", "yes"),
        ("payment:credit_cards", "no"),
    ]));
    assert_eq!(r["toll_booth"], "true");
    assert_eq!(r["cash_only_toll"], "true");

    let r = lua.node(&tags(&[("highway", "stop"), ("direction", "north")]));
    assert!(!r.contains_key("highway"));
}

#[test]
fn relation_transform() {
    let lua = DefaultTransform::new();
    assert!(lua.relation(&Tags::new()).is_empty());
    let r = lua.relation(&tags(&[
        ("type", "restriction"),
        ("restriction:conditional", "no_left_turn @ (07:00-09:00)"),
    ]));
    assert_eq!(r["restriction"], "0");
    assert_eq!(r["restriction:conditional"], "(07:00-09:00)");

    let r = lua.relation(&tags(&[
        ("type", "restriction"),
        ("restriction", "no_left_turn"),
        ("restriction:hgv", "only_straight_on"),
    ]));
    assert!(!r.contains_key("restriction"));
    assert_eq!(r["restriction:hgv"], "6");

    let r = lua.relation(&tags(&[
        ("type", "route"),
        ("route", "bicycle"),
        ("network", "rcn"),
    ]));
    assert_eq!(r["bike_network_mask"], "2");
    assert!(
        lua.relation(&tags(&[("type", "restriction"), ("restriction", "bogus")]))
            .is_empty()
    );
    assert!(!lua.relation(&tags(&[("type", "connectivity")])).is_empty());
}

#[test]
fn admin_transform() {
    let lua = AdminTransform::new();
    let r = lua.relation(&tags(&[
        ("type", "boundary"),
        ("boundary", "administrative"),
        ("admin_level", "2"),
        ("name", "United Kingdom"),
        ("ISO3166-1:alpha2", "GB"),
        ("note", "x"),
    ]));
    assert_eq!(r["iso_code"], "GB");
    assert_eq!(r["drive_on_right"], "false");
    assert_eq!(r["allow_intersection_names"], "false");
    assert!(!r.contains_key("note"));

    let r = lua.relation(&tags(&[
        ("type", "boundary"),
        ("boundary", "administrative"),
        ("admin_level", "4"),
        ("name", "Bayern"),
        ("ISO3166-2", "DE-BY"),
    ]));
    assert_eq!(r["iso_code"], "BY");
    assert_eq!(r["drive_on_right"], "true");

    // tonumber(admin_level) is nil: the comparison raises, the relation is dropped
    assert!(
        lua.relation(&tags(&[
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", "x"),
            ("default_language", "de"),
        ]))
        .is_empty()
    );
    assert!(lua.way(&Tags::new()).is_empty());
    assert_eq!(lua.node(&Tags::new()), Tags::new());
}

#[test]
fn config_rejects_lua_scripts() {
    let cfg: config::Config = r#"{"mjolnir":{"graph_lua_name":"graph.lua"}}"#.parse().unwrap();
    let err = DefaultTransform::from_config(&cfg).unwrap_err().to_string();
    assert!(err.contains("mjolnir.graph_lua_name"), "{err}");
    assert!(err.contains("no Lua runtime"), "{err}");

    let cfg: config::Config = r#"{"mjolnir":{"admin_lua_name":"admin.lua"}}"#.parse().unwrap();
    assert!(AdminTransform::from_config(&cfg).is_err());

    let cfg: config::Config = r#"{"mjolnir":{}}"#.parse().unwrap();
    assert!(DefaultTransform::from_config(&cfg).is_ok());
    assert!(AdminTransform::from_config(&cfg).is_ok());
}

#[test]
fn config_table_override() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tags.toml");
    let text = mjolnir::tags::tables::EMBEDDED_GRAPH_TABLES.replace(
        "[default_speed]\n\"0\" = 105",
        "[default_speed]\n\"0\" = 111",
    );
    std::fs::write(&path, text).unwrap();
    let cfg: config::Config = format!(
        r#"{{"mjolnir":{{"tag_transform_tables":{}}}}}"#,
        serde_json::to_string(path.to_str().unwrap()).unwrap()
    )
    .parse()
    .unwrap();
    let lua = DefaultTransform::from_config(&cfg).unwrap();
    let r = lua.way(&tags(&[("highway", "motorway")]));
    assert_eq!(r["default_speed"], "111");
}

fn position(r: &Tags, key: &str) -> usize {
    r.get_index_of(key)
        .unwrap_or_else(|| panic!("{key} missing"))
}

#[test]
fn transform_keeps_input_tag_order() {
    let lua = DefaultTransform::new();
    let r = lua.way(&tags(&[
        ("name:fr", "Rue"),
        ("highway", "residential"),
        ("name:de", "Strasse"),
        ("name", "Street"),
    ]));
    let keys: Vec<&str> = r.keys().map(String::as_str).take(4).collect();
    assert_eq!(keys, ["name:fr", "highway", "name:de", "name"]);
}

#[test]
fn transform_appends_derived_keys_in_assignment_order() {
    let lua = DefaultTransform::new();
    let r = lua.way(&tags(&[("highway", "platform")]));
    // the parser's use=platform handler overrides road_class, so it must come after it
    assert!(position(&r, "road_class") < position(&r, "default_speed"));
    assert!(position(&r, "default_speed") < position(&r, "use"));
    assert_eq!(r["use"], "35");

    // a user tag is overwritten in place: road_class stays where the input had it
    let r = lua.way(&tags(&[("road_class", "0"), ("highway", "platform")]));
    assert_eq!(position(&r, "road_class"), 0);
    assert_eq!(r["road_class"], "7");
    assert!(position(&r, "road_class") < position(&r, "use"));

    // junction=intersection appends tagged_internal_intersection after the user's tag
    let r = lua.way(&tags(&[
        ("highway", "primary"),
        ("internal_intersection", "false"),
        ("junction", "intersection"),
    ]));
    assert!(position(&r, "internal_intersection") < position(&r, "tagged_internal_intersection"));
}

#[test]
fn transform_oneway_reverse_swaps_values_in_place() {
    let lua = DefaultTransform::new();
    let fwd = lua.way(&tags(&[("highway", "primary"), ("oneway", "yes")]));
    let rev = lua.way(&tags(&[("highway", "primary"), ("oneway", "-1")]));
    assert_eq!(rev["auto_forward"], fwd["auto_backward"]);
    assert_eq!(rev["auto_backward"], fwd["auto_forward"]);
    let fwd_keys: Vec<&String> = fwd.keys().collect();
    let rev_keys: Vec<&String> = rev.keys().collect();
    assert_eq!(fwd_keys, rev_keys);
}
