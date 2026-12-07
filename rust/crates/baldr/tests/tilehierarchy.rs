//! Port of `test/tilehierarchy.cc`.

use baldr::constants::RoadClass;
use baldr::graph_id::{GraphId, K_INVALID_GRAPH_ID};
use baldr::wave1::tilehierarchy::{BBox, TileHierarchy};
use midgard::PointLL;

#[test]
fn tile_hierarchy_parse() {
    let levels = TileHierarchy::levels();
    assert_eq!(levels.len(), 3, "Incorrect number of hierarchy levels");
    assert_eq!(
        levels[1].name, "arterial",
        "Middle hierarchy should be named arterial"
    );
    assert_eq!(levels[0].level, 0, "Top hierarchy should have level 0");
    assert_eq!(
        levels.last().unwrap().tiles.tile_size(),
        0.25f32,
        "Bottom hierarchy should have tile size of .25f"
    );
    assert_eq!(levels[0].level, 0);
    assert_eq!(levels[1].level, 1);
    assert_eq!(levels[2].level, 2);

    let id = TileHierarchy::get_graph_id(&PointLL::new(0.0, 0.0), 34);
    assert!(
        !id.is_valid(),
        "GraphId should be invalid as the level doesn't exist"
    );

    // there are 1440 cols and 720 rows, this spot lands on col 414 and row 522
    let id = TileHierarchy::get_graph_id(&PointLL::new(-76.5, 40.5), 2);
    assert_eq!(id.level(), 2);
    assert_eq!(id.tileid(), (522 * 1440) + 414);
    assert_eq!(id.id(), 0);

    assert_eq!(
        levels[0].importance,
        RoadClass::Primary,
        "Importance should be set to primary"
    );
    assert_eq!(
        levels[1].importance,
        RoadClass::Tertiary,
        "Importance should be set to tertiary"
    );
    assert_eq!(
        levels.last().unwrap().importance,
        RoadClass::ServiceOther,
        "Importance should be set to service/other"
    );
}

#[test]
fn tile_hierarchy_tiles() {
    // there are 1440 cols and 720 rows, this spot lands on col 414 and row 522
    let bbox = BBox::new(-76.49, 40.51, -76.48, 40.52);
    let ids = TileHierarchy::get_graph_ids_at(&bbox, 2);
    assert_eq!(ids.len(), 1, "Should have only found one result.");
    let id = ids[0];
    assert_eq!(id.level(), 2);
    assert_eq!(id.tileid(), (522 * 1440) + 414);
    assert_eq!(id.id(), 0);

    let bbox = BBox::new(-76.51, 40.49, -76.49, 40.51);
    let ids = TileHierarchy::get_graph_ids_at(&bbox, 2);
    assert_eq!(ids.len(), 4, "Should have found 4 results.");
}

#[test]
fn tile_hierarchy_parent() {
    let id = GraphId::from_parts(1440 * 16 + 16, 3, 0);
    let level2 = TileHierarchy::parent(&id).unwrap();
    assert_eq!(level2, GraphId::from_parts(id.tileid(), 2, 0));
    let level1 = TileHierarchy::parent(&level2).unwrap();
    assert_eq!(level1, GraphId::from_parts(360 * 4 + 4, 1, 0));
    let level0 = TileHierarchy::parent(&level1).unwrap();
    assert_eq!(level0, GraphId::from_parts(90 + 1, 0, 0));
    let invalid = TileHierarchy::parent(&level0).unwrap();
    assert_eq!(invalid, GraphId::from_raw(K_INVALID_GRAPH_ID));
}
