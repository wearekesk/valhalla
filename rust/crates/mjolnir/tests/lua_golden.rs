//! Differential check against outputs recorded from the real Lua scripts.
//!
//! `tests/data/lua_golden.jsonl` holds randomized tag sets with the output tables that
//! `lua/graph.lua` / `lua/admin.lua` produced through the `LuaTagTransform::Transform` contract
//! (filter flag 1 or a Lua error = empty map, values via `tostring`). Set `MJOLNIR_LUA_GOLDEN` to
//! another file in the same format to check a larger recording.

use mjolnir::tags::{AdminTransform, DefaultTransform, TagTransform, Tags};
use serde_json::Value;

fn to_tags(v: &Value) -> Tags {
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn matches_recorded_lua_outputs() {
    let path = std::env::var("MJOLNIR_LUA_GOLDEN")
        .unwrap_or_else(|_| format!("{}/tests/data/lua_golden.jsonl", env!("CARGO_MANIFEST_DIR")));
    let text = std::fs::read_to_string(&path).unwrap();
    let graph = DefaultTransform::new();
    let admin = AdminTransform::new();
    let mut failures = Vec::new();
    let mut count = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let input = to_tags(&case["in"]);
        let expected = to_tags(&case["out"]);
        let got = match case["kind"].as_str().unwrap() {
            "way" => graph.way(&input),
            "node" => graph.node(&input),
            "rel" => graph.relation(&input),
            "admin_rel" => admin.relation(&input),
            "admin_way" => admin.way(&input),
            "admin_node" => admin.node(&input),
            k => panic!("unknown kind {k}"),
        };
        count += 1;
        if got != expected {
            let diff: Vec<String> = expected
                .keys()
                .chain(got.keys())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .filter(|k| expected.get(*k) != got.get(*k))
                .map(|k| format!("{k}: lua={:?} rust={:?}", expected.get(k), got.get(k)))
                .collect();
            failures.push(format!(
                "{}: {:?}\n  {}",
                case["kind"],
                input,
                diff.join("\n  ")
            ));
        }
    }
    assert!(count > 0);
    assert!(
        failures.is_empty(),
        "{} of {count} cases differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
