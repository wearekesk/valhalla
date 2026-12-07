//! Port of `test/gurka/test_lit.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Relations, buildtiles, find_edge_by_nodes};

#[test]
fn lit_test_tagged_lit() {
    let layout = map_to_coordinates_default(
        r"
      A---------------------------B
    ",
        10.0,
    );
    let params = [
        ("limited", false),
        ("yes", true),
        ("sunset-sunrise", true),
        ("no", false),
        ("dusk-dawn", true),
        ("automatic", true),
        ("24/7", true),
        ("disused", false),
        // no lit tag
        ("", false),
    ];
    for (lit_value, evaluates_to) in params {
        let mut ways = gurka::ways! { "AB" => {"highway" => "residential"} };
        if !lit_value.is_empty() {
            ways.get_mut("AB")
                .unwrap()
                .insert("lit".into(), lit_value.into());
        }
        let map = buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/tagged_lit",
        );
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &layout, "A", "B");
        assert_eq!(edge.lit(), evaluates_to, "lit={lit_value}");
    }
}
