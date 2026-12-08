//! Port of `test/predictive_traffic.cc` (utrecht fixture with its predicted traffic).

use baldr::{
    GraphId, K_CONSTRAINED_FLOW_MASK, K_CONSTRAINED_FLOW_SECOND_OF_DAY, K_FREE_FLOW_MASK,
    K_INVALID_SECONDS_OF_WEEK, K_NO_FLOW_MASK, K_PREDICTED_FLOW_MASK, TileHierarchy,
};
use graph_reader::GraphReader;
use midgard::constants::{K_SECONDS_PER_DAY, K_SECONDS_PER_WEEK};

fn reader() -> GraphReader {
    let dir = std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data/utrecht_tiles");
    let conf = config::Config::from_value(
        serde_json::json!({ "tile_dir": dir.to_str().unwrap(), "concurrency": 1 }),
    )
    .unwrap();
    GraphReader::new(&conf).unwrap()
}

#[test]
#[ignore = "DISABLED_ upstream: TODO - add this back in when updated data is available"]
fn predictive_traffic_disabled_test_predictive_traffic() {
    let reader = reader();

    let mut count = 0u32;
    for tile_level in TileHierarchy::levels().iter().rev() {
        for tile_id in reader.get_tile_set_level(tile_level.level) {
            let tile = reader.get_graph_tile(tile_id).unwrap();
            let nodecount = tile.header().nodecount();
            let mut node = tile_id;
            for i in 0..nodecount {
                let ni = tile.node(i as usize).unwrap();
                let mut edgeid = GraphId::new(node.tileid(), node.level(), ni.edge_index());
                for idx in ni.edge_index()..ni.edge_index() + ni.edge_count() {
                    let de = tile.directededge(idx as usize).unwrap();
                    if edgeid.value == 67_134_432 {
                        assert_eq!(de.free_flow_speed(), 5, "for edge 67134432");
                        assert_eq!(de.constrained_flow_speed(), 6, "for edge 67134432");
                    } else if edgeid.value == 264_348_364_578 {
                        assert_eq!(de.free_flow_speed(), 13, "for edge 264348364578");
                        assert_eq!(de.constrained_flow_speed(), 9, "for edge 264348364578");
                    }
                    if de.constrained_flow_speed() != 0 || de.free_flow_speed() != 0 {
                        count += 1;
                    }
                    edgeid.increment();
                }
                node.increment();
            }
        }
    }
    assert_eq!(count, 23751, "Incorrect number of edges updated");
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
#[allow(clippy::too_many_lines)]
fn predictive_traffic_test_get_speed() {
    let reader = reader();

    // fixture traffic tile 0/003/196.gph
    let id: GraphId = "0/3196/1155".parse().unwrap();
    let tile = reader.get_graph_tile(id).unwrap();
    let de = tile.directededge(id.id() as usize).unwrap();

    assert!(de.has_predicted_speed(), "No predicted speed on edge {id}");
    assert!(
        de.constrained_flow_speed() != 0,
        "No constrained speed on edge {id}"
    );
    assert!(de.free_flow_speed() != 0, "No freeflow speed on edge {id}");

    let speed = |de: &baldr::DirectedEdge, mask: u8, seconds: u64| {
        tile.get_speed(de, mask, seconds, false, None, 0)
    };

    // Test cases where constrained flow speed is returned
    let expected = 35;
    let actuals = [
        tile.get_speed_default(de),
        speed(de, K_CONSTRAINED_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK),
        speed(de, K_CONSTRAINED_FLOW_MASK, 25201),
    ];
    for actual in actuals {
        assert_eq!(actual, expected, "constrained speeds not equal");
    }

    // Test cases where free flow speed is returned
    let expected = 45;
    let actuals = [
        speed(de, K_FREE_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK),
        speed(de, K_FREE_FLOW_MASK, u64::from(K_SECONDS_PER_DAY)),
        speed(de, K_FREE_FLOW_MASK, 0),
    ];
    for actual in actuals {
        assert_eq!(actual, expected, "freeflow speeds not equal");
    }

    // Test cases where predicted flow speed is returned
    let actual = speed(
        de,
        K_PREDICTED_FLOW_MASK,
        u64::from(K_CONSTRAINED_FLOW_SECOND_OF_DAY),
    );
    assert_eq!(actual, 23, "predicted speed incorrect");

    // Test cases where we has for a time of day that is huge
    let actual = speed(
        de,
        K_PREDICTED_FLOW_MASK,
        u64::from(K_CONSTRAINED_FLOW_SECOND_OF_DAY) + u64::from(K_SECONDS_PER_WEEK),
    );
    assert_eq!(actual, 23, "predicted speed incorrect");

    // Test flow_sources
    let second = u64::from(K_CONSTRAINED_FLOW_SECOND_OF_DAY);
    let mut flow_sources = 0u8;
    let _ = tile.get_speed(
        de,
        K_PREDICTED_FLOW_MASK,
        second,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert!(
        flow_sources & K_PREDICTED_FLOW_MASK != 0,
        "Expected flow_sources to include predicted"
    );

    let _ = tile.get_speed(
        de,
        K_CONSTRAINED_FLOW_MASK,
        second,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert!(
        flow_sources & K_PREDICTED_FLOW_MASK == 0,
        "Expected flow_sources not to include predicted"
    );

    let _ = tile.get_speed(
        de,
        K_NO_FLOW_MASK,
        second,
        false,
        Some(&mut flow_sources),
        0,
    );
    assert!(
        flow_sources & K_PREDICTED_FLOW_MASK == 0,
        "Expected flow_sources not to include predicted"
    );

    // Test case for truck speed
    let mut new_de = *de;
    // Truck speed is not set for the edge initaially. In such case normal speed is used.
    assert_eq!(new_de.truck_speed(), 0);
    assert_eq!(
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            true,
            None,
            0
        ),
        speed(&new_de, K_NO_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK)
    );

    // set truck speed to some value other than normal speed
    let truck_speed = 10;
    assert_ne!(
        speed(&new_de, K_NO_FLOW_MASK, K_INVALID_SECONDS_OF_WEEK),
        truck_speed
    );
    new_de.set_truck_speed(truck_speed);

    // Now GetSpeed should return exactly the truck speed
    assert_eq!(
        tile.get_speed(
            &new_de,
            K_NO_FLOW_MASK,
            K_INVALID_SECONDS_OF_WEEK,
            true,
            None,
            0
        ),
        truck_speed
    );
}
