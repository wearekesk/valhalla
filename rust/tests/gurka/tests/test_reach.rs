//! Port of `test/gurka/test_reach.cc`.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use baldr::K_DEFAULT_FLOW_MASK;
use baldr::traffic_tile::{TrafficSpeed, TrafficTileHeader};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles, find_edge, find_edge_by_nodes};
use loki::reach::Reach;
use midgard::pointll::PointLL;
use proto::costing::options::HasFlowMask;
use proto::costing::{
    HasFilterClosures, HasOptions, Options as CostingOptions, Type as CostingType,
};
use sif::costing::CostFactory;
use thor::dijkstras::DijkstrasReach;

const DEFAULT_SPEED: u32 = 36;
const TILE_DIR: &str = "test/data/reach_with_closures";

struct TestReach {
    closure_map: Map,
    reader: Arc<GraphReader>,
}

fn set_live_speed(live_speed: &mut TrafficSpeed, speed: u32) {
    live_speed.set_breakpoint1(255);
    live_speed.set_overall_encoded_speed(speed >> 1);
    live_speed.set_encoded_speed1(speed >> 1);
}

fn close_dir_edge(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    end_node: &str,
    closure_map: &Map,
) {
    let tile_id = baldr::GraphId::from_value(header.tile_id);
    let edge = find_edge(reader, &closure_map.nodes, edge_name, end_node).0;
    if edge.tile_base() == tile_id && edge.id() == index {
        set_live_speed(current, 0);
    }
}

fn close_bidir_edge(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    closure_map: &Map,
) {
    let start_node = &edge_name[..1];
    let end_node = &edge_name[edge_name.len() - 1..];
    close_dir_edge(
        reader,
        header,
        index,
        current,
        edge_name,
        start_node,
        closure_map,
    );
    close_dir_edge(
        reader,
        header,
        index,
        current,
        edge_name,
        end_node,
        closure_map,
    );
}

/// `SetUpTestSuite` once; the returned guard serializes the tests sharing the traffic tar and
/// runs `SetUp` now and `TearDown` on drop.
fn fixture() -> FixtureGuard {
    static SUITE: OnceLock<Mutex<TestReach>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let ascii_map = r"

      A---B---C
      |   |   |
      D---E---F
      |   |   |
      G---H---I


      K--L--M--N--O
     ";
        let speed = DEFAULT_SPEED.to_string();
        let mut ways = gurka::Ways::new();
        for name in [
            "AB", "BC", "AD", "BE", "CF", "DE", "EF", "DG", "EH", "FI", "GH", "HI", "KL", "LM",
            "MN", "NO",
        ] {
            ways.insert(
                name.into(),
                gurka::tags! {"highway" => "primary", "maxspeed" => speed},
            );
        }
        let layout = map_to_coordinates(
            ascii_map,
            10.0,
            PointLL::new(f64::from(0.05f32), f64::from(0.2f32)),
        );
        let mut closure_map = buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            TILE_DIR,
        );
        let tile_dir: String = closure_map.config.get("mjolnir.tile_dir").unwrap();
        closure_map
            .config
            .put(
                "mjolnir.traffic_extract",
                &format!("{tile_dir}/traffic.tar"),
            )
            .unwrap();
        test_utils::build_live_traffic_data_default(&closure_map.config);
        let reader =
            test_utils::make_clean_graphreader(&closure_map.config.get_child("mjolnir").unwrap());
        Mutex::new(TestReach {
            closure_map,
            reader,
        })
    });
    let guard = suite
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    set_default_speed_on_all_edges(&guard.closure_map);
    FixtureGuard(guard)
}

struct FixtureGuard(MutexGuard<'static, TestReach>);

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        set_default_speed_on_all_edges(&self.0.closure_map);
    }
}

fn set_default_speed_on_all_edges(map: &Map) {
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, current| {
        set_live_speed(current, DEFAULT_SPEED);
    });
}

fn costing(filter_closures: bool) -> sif::dynamic_cost::CostPtr {
    let c = proto::Costing {
        r#type: CostingType::Auto as i32,
        has_options: Some(HasOptions::Options(CostingOptions {
            has_flow_mask: Some(HasFlowMask::FlowMask(u32::from(K_DEFAULT_FLOW_MASK))),
            ..CostingOptions::default()
        })),
        has_filter_closures: Some(HasFilterClosures::FilterClosures(filter_closures)),
        ..proto::Costing::default()
    };
    CostFactory::default().create(&c).unwrap()
}

fn reach_of(t: &TestReach, from: &str, to: &str, filter_closures: bool) -> (u16, u16) {
    let costing = costing(filter_closures);
    let (id, edge) = find_edge_by_nodes(&t.reader, &t.closure_map.nodes, from, to);
    // C++ `Reach` is a `thor::Dijkstras`, so its exact retry expansion is always available
    let reach = Reach::new()
        .with_exact_expansion(Box::new(DijkstrasReach::default()))
        .reach(
            &edge,
            id,
            50,
            &t.reader,
            &costing,
            loki::reach::K_INBOUND | loki::reach::K_OUTBOUND,
        );
    (reach.inbound, reach.outbound)
}

#[test]
fn test_reach_reach_with_no_closures() {
    let f = fixture();
    // auto costing with the default flow mask (includes current) to consider live speeds and
    // without filtering closed edges
    let (inbound, outbound) = reach_of(&f.0, "A", "B", false);

    // all edges should have the same in/outbound reach
    assert_eq!(inbound, outbound);
    assert_eq!(inbound, 9);
    assert_eq!(outbound, 9);
}

#[test]
fn test_reach_reach_with_closures() {
    let f = fixture();
    let map = &f.0.closure_map;
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        for name in ["AB", "BC", "AD", "BE"] {
            close_bidir_edge(reader, header, index, current, name, map);
        }
    });

    // Check reach for AB - enclosed by closures, so reach should be 0
    let (inbound, outbound) = reach_of(&f.0, "A", "B", true);
    assert_eq!(inbound, outbound);
    assert_eq!(inbound, 0);
    assert_eq!(outbound, 0);

    // Check reach for HI - open, but reduced reach without ignoring closures
    assert_eq!(reach_of(&f.0, "H", "I", true), (7, 7));

    // Check reach for AB ignoring closures
    assert_eq!(reach_of(&f.0, "A", "B", false), (8, 8));

    // Check reach for HI ignoring closures
    assert_eq!(reach_of(&f.0, "H", "I", false), (7, 7));
}

#[test]
#[ignore = "DISABLED_ upstream"]
fn test_reach_disabled_reach_with_closures2() {
    let f = fixture();
    let map = &f.0.closure_map;
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        for name in ["LM", "MN"] {
            close_bidir_edge(reader, header, index, current, name, map);
        }
    });

    let (inbound, outbound) = reach_of(&f.0, "K", "L", false);
    assert_eq!(inbound, outbound);
    assert_eq!(inbound, 3);
    assert_eq!(outbound, 3);
}
