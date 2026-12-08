//! Port of `test/minbb.cc` (`GraphReader::GetMinimumBoundingBox` on a Rust-built tileset).

use std::path::Path;

use graph_reader::GraphReader;
use midgard::{AABB2, PointLL};

fn reader(tile_dir: &str) -> GraphReader {
    let conf = serde_json::json!({ "tile_dir": tile_dir, "concurrency": 1 });
    GraphReader::from_json(&conf).unwrap()
}

/// The bounding box of the first edge shape of every node of the tileset.
fn data_bb(reader: &GraphReader) -> AABB2<PointLL> {
    let mut bb = AABB2::from_points(&PointLL::default(), &PointLL::default());
    for id in reader.get_tile_set() {
        let t = reader.get_graph_tile(id).unwrap();
        for node in t.nodes() {
            let Ok(edge) = t.directededge(node.edge_index() as usize) else {
                continue;
            };
            for p in t.edgeinfo(edge).unwrap().shape().unwrap() {
                if bb.maxpt().is_valid() {
                    bb.expand_point(&p);
                } else {
                    bb = AABB2::from_points(&p, &p);
                }
            }
        }
    }
    bb
}

fn approx_eq(a: &AABB2<PointLL>, b: &AABB2<PointLL>) -> bool {
    let eq = |x: f64, y: f64| (x - y).abs() <= 0.000_001;
    eq(a.minx(), b.minx())
        && eq(a.miny(), b.miny())
        && eq(a.maxx(), b.maxx())
        && eq(a.maxy(), b.maxy())
}

#[test]
#[ignore = "needs the utrecht_tiles fixture: run `cargo xtask fixtures utrecht_tiles` first"]
fn min_bb_utrecht_bb() {
    let root = std::env::var_os("VALHALLA_FIXTURES_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
        std::path::PathBuf::from,
    );
    let dir = root.join("test/data/utrecht_tiles");
    let r = reader(dir.to_str().unwrap());
    let bb = data_bb(&r);
    assert!(bb.minpt().is_valid());
    assert!(bb.maxpt().is_valid());
    assert!(approx_eq(&r.get_minimum_bounding_box(&bb), &bb));
    let d = 0.0001;
    let sbb = AABB2::new(bb.minx() + d, bb.miny() + d, bb.maxx() - d, bb.maxy() - d);
    assert!(approx_eq(&r.get_minimum_bounding_box(&sbb), &bb));
    let lbb = AABB2::new(bb.minx() - d, bb.miny() - d, bb.maxx() + d, bb.maxy() + d);
    assert!(approx_eq(&r.get_minimum_bounding_box(&lbb), &bb));
}

#[test]
fn min_bb_null_bb() {
    let r = reader("");
    let bb = data_bb(&r);
    assert!(!bb.minpt().is_valid());
    assert!(!bb.maxpt().is_valid());
    assert_eq!(r.get_minimum_bounding_box(&bb), bb);
    let empty = AABB2::from_points(&PointLL::default(), &PointLL::default());
    assert_eq!(r.get_minimum_bounding_box(&empty), bb);
}
