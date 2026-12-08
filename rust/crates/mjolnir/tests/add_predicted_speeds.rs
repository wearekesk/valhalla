//! `valhalla_add_predicted_traffic` on a small builder tile: CSV parsing (duplicates, bad rows,
//! empty fields), edge speed updates, profile dedup and determinism across thread counts.

use std::path::Path;

use baldr::predicted_speeds::{
    K_BUCKETS_PER_WEEK, PredictedSpeeds, compress_speed_buckets, encode_compressed_speeds,
};
use baldr::{DirectedEdge, GraphId};
use midgard::PointLL;
use mjolnir::add_predicted_speeds::process_traffic_tiles;
use mjolnir::graphtilebuilder::{GraphTileBuilder, read_tile};

fn make_tile(dir: &Path) {
    let mut b = GraphTileBuilder::new(dir, GraphId::new(0, 2, 0), false, true).unwrap();
    for i in 0..4u32 {
        b.directededges().push(DirectedEdge::default());
        let f = f64::from(i);
        b.add_edge_info(
            i,
            GraphId::new(0, 2, i),
            GraphId::new(0, 2, i + 1),
            u64::from(i + 1),
            0.0,
            0,
            50,
            &[
                PointLL::new(f * 0.001, 0.0),
                PointLL::new(f * 0.001 + 0.001, 0.0),
            ],
            &[format!("e{i}").into_bytes()],
            &[],
            &[],
            0,
            false,
        );
    }
    b.store_tile_data().unwrap();
}

fn write_csv(dir: &Path) {
    let speeds = |s: f32| {
        encode_compressed_speeds(&compress_speed_buckets(&vec![
            s;
            K_BUCKETS_PER_WEEK as usize
        ]))
    };
    let traffic = dir.join("2/000/000");
    std::fs::create_dir_all(&traffic).unwrap();
    let rows = [
        format!("2/0/0,40,30,{}", speeds(40.0)),
        // duplicate of edge 0: dropped and counted
        format!("2/0/0,10,10,{}", speeds(10.0)),
        format!("2/0/1,50,20,{}", speeds(40.0)),
        // no profile (empty fields are skipped like boost::char_separator)
        "2/0/2,60,,".to_string(),
        // bad free flow speed: the whole row is dropped
        "2/0/3,x,10".to_string(),
    ];
    std::fs::write(traffic.join("000.csv"), rows.join("\n") + "\n").unwrap();
}

fn run(threads: u32) -> Vec<u8> {
    let tiles = tempfile::tempdir().unwrap();
    let traffic = tempfile::tempdir().unwrap();
    make_tile(tiles.path());
    write_csv(traffic.path());
    let config = config::Config::from_value(serde_json::json!({
        "mjolnir": { "tile_dir": tiles.path().to_str().unwrap() }
    }))
    .unwrap();
    let stats = rayon::ThreadPoolBuilder::new()
        .num_threads(threads as usize)
        .build()
        .unwrap()
        .install(|| process_traffic_tiles(tiles.path(), traffic.path(), false, &config))
        .unwrap();
    assert_eq!(stats.dup_count, 1);
    assert_eq!(stats.updated_count, 3);
    assert_eq!(stats.compressed_count, 2);

    let t = read_tile(tiles.path(), GraphId::new(0, 2, 0))
        .unwrap()
        .unwrap();
    let e = t.directed_edges();
    assert_eq!(
        (e[0].free_flow_speed(), e[0].constrained_flow_speed()),
        (40, 30)
    );
    assert!(e[0].has_predicted_speed() && e[1].has_predicted_speed());
    assert_eq!(e[2].free_flow_speed(), 60);
    assert!(!e[2].has_predicted_speed());
    assert_eq!(e[3].free_flow_speed(), 0);
    assert_eq!(
        t.header().predictedspeeds_count(),
        1,
        "identical profiles are shared"
    );
    let ps = PredictedSpeeds::new(t.predicted_speed_offsets(), t.predicted_speed_profiles());
    assert!((ps.speed(1, 0) - 40.0).abs() < 0.5);
    std::fs::read(tiles.path().join("2/000/000/000.gph")).unwrap()
}

#[test]
fn add_predicted_traffic_is_deterministic() {
    assert_eq!(run(1), run(4));
}
