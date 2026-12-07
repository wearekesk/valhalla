//! Port of `test/gurka/test_recost.cc`.

#![allow(
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use baldr::{GraphId, K_INVALID_LABEL, RoadClass, TimeInfo};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use proto::options::Action;
use proto::trip_leg::PathCost;
use serde_json::Value;
use sif::costing::CostFactory;
use sif::edge_label::PathEdgeLabel;
use sif::error::Error as SifError;
use sif::recost::recost_forward;
use valhalla::Actor;
use valhalla::worker::Error as WorkerError;

const BUILD_CONFIG: [(&str, &str); 1] = [("mjolnir.shortcuts", "false")];

// several tests rebuild test/data/gurka_recost, which the C++ suite does sequentially
static GURKA_RECOST: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    GURKA_RECOST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(ascii_map: &str, grid: f64, ways: &gurka::Ways, nodes: &Nodes, workdir: &str) -> Map {
    let layout = map_to_coordinates_default(ascii_map, grid);
    buildtiles_with(
        &layout,
        ways,
        nodes,
        &Relations::new(),
        workdir,
        BUILD_CONFIG,
    )
}

fn reader(map: &Map) -> Arc<GraphReader> {
    Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap())
}

fn actor(map: &Map, reader: &Arc<GraphReader>) -> Actor {
    Actor::new(&map.config, Some(Arc::clone(reader))).unwrap()
}

/// The two `{"lon":..,"lat":..}` locations of `from` and `to`, with `std::to_string` precision.
fn locations(map: &Map, from: &str, to: &str) -> String {
    let ll = |n: &str| {
        let p = map.nodes[n];
        format!(r#"{{"lon":{:.6},"lat":{:.6}}}"#, p.lng(), p.lat())
    };
    format!("{},{}", ll(from), ll(to))
}

fn route(actor: &mut Actor, request: &str) -> (proto::Api, String) {
    let mut api = proto::Api::default();
    let json = actor
        .route(request, None, Some(&mut api))
        .unwrap_or_else(|e| panic!("{e}"));
    (api, String::from_utf8(json).unwrap())
}

fn leg(api: &proto::Api) -> &proto::TripLeg {
    &api.trip.as_ref().unwrap().routes[0].legs[0]
}

fn elapsed(c: &PathCost) -> proto::trip_leg::Cost {
    c.elapsed_cost.unwrap_or_default()
}

fn transition(c: &PathCost) -> proto::trip_leg::Cost {
    c.transition_cost.unwrap_or_default()
}

fn node_cost(n: &proto::trip_leg::Node) -> PathCost {
    n.cost.unwrap_or_default()
}

fn expect_near(actual: f64, expected: f64, margin: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= margin,
        "{what}: {actual} is not within {margin} of {expected}"
    );
}

/// `EXPECT_EQ` of two forward/reverse transition costs node by node.
fn expect_same_transitions(forward: &proto::Api, reverse: &proto::Api) {
    let (f, r) = (leg(forward), leg(reverse));
    assert_eq!(f.node.len(), r.node.len());
    for (n, rn) in f.node.iter().zip(&r.node) {
        // if the assert is triggered - probably something is wrong with TransitionCostReverse
        // arguments in the Unidir-A*
        assert_eq!(
            transition(&node_cost(n)).seconds,
            transition(&node_cost(rn)).seconds
        );
        assert_eq!(
            transition(&node_cost(n)).cost,
            transition(&node_cost(rn)).cost
        );
    }
}

#[test]
fn recosting_forward_vs_reverse() {
    let ascii_map = r"
    A---B----C
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "trunk"},
    };
    let map = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/gurka_recost_forward_vs_reverse",
    );

    let reader = reader(&map);
    test_utils::customize_historical_traffic(&map.config, |e| {
        if e.classification() == RoadClass::Residential {
            e.set_constrained_flow_speed(40);
        }
        None
    });

    // run a route and check that the costs are the same for the same options
    let mut actor = actor(&map, &reader);
    let locations = locations(&map, "A", "C");
    let (forward, _) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"date_time":{{"type":1,"value":"2020-08-01T11:12"}}}}"#
        ),
    );
    let (reverse, _) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"date_time":{{"type":2,"value":"2020-08-01T11:12"}}}}"#
        ),
    );
    expect_same_transitions(&forward, &reverse);
}

#[test]
fn recosting_forward_vs_reverse_internal_turn() {
    let ascii_map = r"
           1
           |
    A------B-----C
           |
    2------E----F
  ";
    let ways = gurka::ways! {
        "ABC" => {"highway" => "tertiary", "oneway" => "yes"},
        "1B" => {"highway" => "tertiary", "oneway" => "yes"},
        // BE is supposed to be an internal edge
        "BE" => {"highway" => "tertiary"},
        "FE2" => {"highway" => "tertiary", "oneway" => "yes"},
    };
    let nodes = gurka::nodes! {
        "B" => {"highway" => "traffic_signals"},
        "E" => {"highway" => "traffic_signals"},
    };
    let map = build(
        ascii_map,
        4.0,
        &ways,
        &nodes,
        "test/data/gurka_recost_forward_vs_reverse_internal_turn",
    );

    let reader = reader(&map);
    // run a route and check that the costs are the same for the same options
    let mut actor = actor(&map, &reader);
    let locations = locations(&map, "1", "2");
    let (forward, _) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"date_time":{{"type":1,"value":"2020-08-01T11:12"}}}}"#
        ),
    );
    let (reverse, _) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"date_time":{{"type":2,"value":"2020-08-01T11:12"}}}}"#
        ),
    );
    assert_eq!(leg(&forward).node.len(), leg(&reverse).node.len());
    let node_count = leg(&forward).node.len();
    let forward_cost = elapsed(&node_cost(&leg(&forward).node[node_count - 1]));
    let reverse_cost = elapsed(&node_cost(&leg(&reverse).node[node_count - 1]));
    // if assert is triggered - check if uturn on internal edges is detected correctly
    expect_near(forward_cost.cost, reverse_cost.cost, 0.1, "elapsed cost");
}

/// The per node checks of a single `"same"` recosting.
fn expect_same_recost(
    api: &proto::Api,
    exact: bool,
    cost_margin: f64,
    seconds_margin: f64,
    speed: f32,
) {
    for n in &leg(api).node {
        assert_eq!(n.recosts.len(), 1);
        let (c, r) = (node_cost(n), n.recosts[0]);
        if exact {
            assert_eq!(elapsed(&c).seconds, elapsed(&r).seconds);
            assert_eq!(elapsed(&c).cost, elapsed(&r).cost);
        } else {
            expect_near(
                elapsed(&c).seconds,
                elapsed(&r).seconds,
                seconds_margin,
                "seconds",
            );
            if cost_margin == 0.0 {
                assert_eq!(elapsed(&c).cost, elapsed(&r).cost);
            } else {
                expect_near(elapsed(&c).cost, elapsed(&r).cost, cost_margin, "cost");
            }
        }
        assert_eq!(transition(&c).seconds, transition(&r).seconds);
        assert_eq!(transition(&c).cost, transition(&r).cost);
        if let Some(edge) = &n.edge {
            expect_near(
                f64::from(edge.speed),
                f64::from(speed),
                f64::from(0.1f32),
                "speed",
            );
        }
    }
}

const RECOST_MAP: &str = r"A--1--B-2-3-C
                                         |     |
                                         |     |
                                         4     5
                                         |     |
                                         |     |
                                         D--6--E--7--F";

#[test]
fn recosting_same_historical() {
    let _guard = lock();
    let ascii_map = r"A--1--B-2-3-C-----G
                                         |     |     |
                                         |     |     8
                                         4     5     H
                                         |     |
                                         |     |
                                         D--6--E--7--F";
    let ways = gurka::ways! {
        "A1B23CG8H" => {"highway" => "residential"},
        "D6E7F" => {"highway" => "residential"},
        "B4D" => {"highway" => "trunk"},
        "C5E" => {"highway" => "trunk"},
    };
    let map = build(
        ascii_map,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/gurka_recost",
    );
    let reader = reader(&map);

    // add historical traffic so that we can get different costs at different times
    test_utils::customize_historical_traffic(&map.config, |e| {
        e.set_free_flow_speed(80);
        e.set_speed(55);
        e.set_constrained_flow_speed(10);
        // TODO: add historical 5 minutely buckets
        None
    });

    // run a route and check that the costs are the same for the same options
    let mut actor = actor(&map, &reader);
    let locations = locations(&map, "F", "A");

    // check the recostings all match using bidirectional a* with no time, should default to
    // constrained
    {
        let (api, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{locations}],"recostings":[{{"costing":"auto","name":"same"}}]}}"#
            ),
        );
        expect_same_recost(&api, false, 0.0, 0.0001, 10.0);
    }

    // disable constrained flow to make sure we get back the default speed
    {
        let (api, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{locations}],"recostings":[{{"costing":"auto","name":"same","speed_types":[]}}],"costing_options":{{"auto":{{"speed_types":[]}}}}}}"#
            ),
        );
        expect_same_recost(&api, true, 0.0, 0.0, 55.0);
    }

    // set the time should use time dep forward and freeflow at 1am
    {
        let (api, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{locations}],"recostings":[{{"costing":"auto","name":"same"}}],"date_time":{{"type":1,"value":"2020-08-01T01:23"}}}}"#
            ),
        );
        expect_same_recost(&api, false, 0.0001, 0.0001, 80.0);
    }

    // trivial route should use astar and constrained
    {
        let trivial = self::locations(&map, "D", "B");
        let (api, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{trivial}],"recostings":[{{"costing":"auto","name":"same"}}]}}"#
            ),
        );
        expect_same_recost(&api, true, 0.0, 0.0, 10.0);
    }

    // TODO: There's a difference in the way a route is costed in reverse vs forward this could be
    // a result of FormPath in timedep_reverse or it could be a result of the difference between
    // upd: the costs are pretty close but still different. Probably the order of float operations
    // can cause this diff
    let cost_threshold = f64::from(0.0001f32);
    // set times but different types and make sure the costings are the same
    {
        let unambiguous = self::locations(&map, "8", "A");
        let (forward, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{unambiguous}],"date_time":{{"type":1,"value":"2020-08-01T11:12"}}}}"#
            ),
        );
        println!("{}", leg(&forward).shape);
        let (reverse, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{unambiguous}],"date_time":{{"type":2,"value":"2020-08-01T11:12"}}}}"#
            ),
        );
        assert_eq!(leg(&forward).node.len(), leg(&reverse).node.len());
        for (n, rn) in leg(&forward).node.iter().zip(&leg(&reverse).node) {
            let (c, rc) = (node_cost(n), node_cost(rn));
            expect_near(
                elapsed(&c).seconds,
                elapsed(&rc).seconds,
                cost_threshold,
                "seconds",
            );
            expect_near(elapsed(&c).cost, elapsed(&rc).cost, cost_threshold, "cost");
            assert_eq!(transition(&c).seconds, transition(&rc).seconds);
            assert_eq!(transition(&c).cost, transition(&rc).cost);
            if let Some(edge) = &n.edge {
                assert_eq!(edge.id, rn.edge.as_ref().map_or(0, |e| e.id));
            }
        }
    }

    // set the time should use time dep reverse and constrained
    {
        let (api, _) = route(
            &mut actor,
            &format!(
                r#"{{"costing":"auto","locations":[{locations}],"recostings":[{{"costing":"auto","name":"same"}}],"date_time":{{"type":2,"value":"2020-08-01T11:12"}}}}"#
            ),
        );
        for n in &leg(&api).node {
            assert_eq!(n.recosts.len(), 1);
            let (c, r) = (node_cost(n), n.recosts[0]);
            expect_near(
                elapsed(&c).seconds,
                elapsed(&r).seconds,
                cost_threshold,
                "seconds",
            );
            expect_near(elapsed(&c).cost, elapsed(&r).cost, 0.0001, "cost");
            assert_eq!(transition(&c).seconds, transition(&r).seconds);
            assert_eq!(transition(&c).cost, transition(&r).cost);
            if let Some(edge) = &n.edge {
                expect_near(f64::from(edge.speed), 10.0, f64::from(0.1f32), "speed");
            }
        }
    }
}

fn edge_id(n: &proto::trip_leg::Node) -> GraphId {
    n.edge
        .as_ref()
        .map_or(GraphId::INVALID, |e| GraphId::from_value(e.id))
}

#[test]
fn recosting_all_algorithms() {
    let _guard = lock();
    let ways = gurka::ways! {
        "A1B23C" => {"highway" => "residential"},
        "D6E7F" => {"highway" => "residential"},
        "B4D" => {"highway" => "trunk"},
        "C5E" => {"highway" => "trunk"},
    };
    let map = build(
        RECOST_MAP,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/gurka_recost",
    );
    let reader = reader(&map);

    // run all the permutations
    let named_locations = "1A2B3C4D5E6F7";
    let options: [&[(&str, &str)]; 3] = [
        &[],
        &[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-06-09T14:12"),
        ],
        &[
            ("/date_time/type", "2"),
            ("/date_time/value", "2020-06-22T14:12"),
        ],
    ];
    for option in options {
        let option: HashMap<&str, &str> = option.iter().copied().collect();
        for i in 0..named_locations.len() {
            for j in (i + 2..named_locations.len()).step_by(2) {
                // get the api response out using the normal means
                let start = &named_locations[i..=i];
                let end = &named_locations[j..=j];
                let api = gurka::do_action_waypoints(
                    Action::Route,
                    &map,
                    &[start, end],
                    "auto",
                    &option,
                    Some(Arc::clone(&reader)),
                    None,
                    "break",
                    None,
                );
                let leg = leg(&api);

                // setup a callback for the recosting to get each edge
                let mut edge_itr = leg.node.iter();
                let mut edge_cb = || edge_itr.next().map_or(GraphId::INVALID, edge_id);

                // TODO: remove this when costing works the same in the reverse direction (see
                // comment above)
                let reverse = option.get("/date_time/type") == Some(&"2");

                // setup a callback for the recosting to tell us about the new label each made
                let mut elapsed_idx = 0usize;
                let mut length = 0.0f64;
                let mut pred = K_INVALID_LABEL;
                let mut label_cb = |label: &PathEdgeLabel| {
                    let n = &leg.node[elapsed_idx];
                    let edge = n.edge.as_ref().unwrap();
                    length += f64::from(edge.length_km) * 1000.0;
                    assert_eq!(GraphId::from_value(edge.id), label.edgeid());
                    assert_eq!(pred, label.predecessor());
                    pred = pred.wrapping_add(1);
                    assert_eq!(edge.travel_mode as u8, label.mode().0);
                    expect_near(length, f64::from(label.path_distance()), 2.0, "distance");
                    expect_near(
                        transition(&node_cost(n)).seconds,
                        f64::from(label.transition_cost().secs),
                        0.1,
                        "transition secs",
                    );
                    if !reverse {
                        expect_near(
                            transition(&node_cost(n)).cost,
                            f64::from(label.transition_cost().cost),
                            0.1,
                            "transition cost",
                        );
                    }
                    // TODO: test restrictions
                    // we need to move to the next node which has the elapsed time at the end of
                    // the edge
                    elapsed_idx += 1;
                    let n = &leg.node[elapsed_idx];
                    expect_near(
                        elapsed(&node_cost(n)).seconds,
                        f64::from(label.cost().secs),
                        0.1,
                        "elapsed secs",
                    );
                    if !reverse {
                        expect_near(
                            elapsed(&node_cost(n)).cost,
                            f64::from(label.cost().cost),
                            0.1,
                            "elapsed cost",
                        );
                    }
                };

                let options = api.options.as_ref().unwrap();
                // find the percentage of the edges used
                let mut src_pct = 0.0f32;
                for edge in &options.locations[0].correlation.as_ref().unwrap().edges {
                    if edge_id(&leg.node[0]).value == edge.graph_id {
                        src_pct = edge.percent_along as f32;
                        break;
                    }
                }
                let mut tgt_pct = 1.0f32;
                for edge in &options.locations[1].correlation.as_ref().unwrap().edges {
                    if edge_id(&leg.node[leg.node.len() - 2]).value == edge.graph_id {
                        tgt_pct = edge.percent_along as f32;
                        break;
                    }
                }

                // is there time dependence and in what direction
                let mut date_time = option
                    .get("/date_time/value")
                    .map_or_else(String::new, |s| (*s).to_owned());
                // build up the costing object
                let costing = CostFactory::default().create_from_options(options).unwrap();

                let start_edge_id = edge_id(&leg.node[0]);
                let node = reader
                    .nodeinfo(reader.edge_endnode(start_edge_id, &mut None), &mut None)
                    .unwrap();
                let time_info = TimeInfo::make(&mut date_time, node.timezone() as i32, None);

                // recost the path
                recost_forward(
                    &*reader,
                    &*costing,
                    &mut edge_cb,
                    &mut label_cb,
                    src_pct,
                    tgt_pct,
                    &time_info,
                    false,
                    false,
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn recosting_throwing() {
    let _guard = lock();
    let ways = gurka::ways! {
        "A1B23C" => {"highway" => "residential"},
        "D6E7F" => {"highway" => "residential"},
        "B4D" => {"highway" => "pedestrian"},
        "C5E" => {"highway" => "pedestrian"},
    };
    let nodes = gurka::nodes! {
        "E" => {"barrier" => "gate"},
    };
    let map = build(RECOST_MAP, 10.0, &ways, &nodes, "test/data/gurka_recost");
    let reader = reader(&map);
    let do_route = |from: &str, to: &str| {
        gurka::do_action_waypoints(
            Action::Route,
            &map,
            &[from, to],
            "pedestrian",
            HashMap::<String, String>::new(),
            Some(Arc::clone(&reader)),
            None,
            "break",
            None,
        )
    };
    let invalid = TimeInfo::invalid();
    let recost = |edge_cb: &mut dyn FnMut() -> GraphId,
                  label_cb: &mut dyn FnMut(&PathEdgeLabel),
                  costing: &dyn sif::dynamic_cost::DynamicCost,
                  source_pct: f32,
                  target_pct: f32| {
        recost_forward(
            &*reader, costing, edge_cb, label_cb, source_pct, target_pct, &invalid, false, false,
        )
    };

    // cross the graph as a pedestrian
    let api = do_route("A", "F");

    // build up the costing object
    let costing = CostFactory::default()
        .create_type(proto::costing::Type::Auto)
        .unwrap();

    // setup a callback for the recosting to tell us about the new label each made
    let mut called = false;

    {
        // setup a callback for the recosting to get each edge
        let mut edge_itr = leg(&api).node.iter();
        let mut edge_cb = || edge_itr.next().map_or(GraphId::INVALID, edge_id);
        let mut label_cb = |_: &PathEdgeLabel| called = true;

        // those percentages are bonkers
        assert!(matches!(
            recost(&mut edge_cb, &mut label_cb, &*costing, -90.0, 476.0),
            Err(SifError::Logic(_))
        ));

        // this edge id is valid but doesnt exist
        assert!(matches!(
            recost(
                &mut || GraphId::from_value(123_456_789),
                &mut label_cb,
                &*costing,
                0.0,
                1.0
            ),
            Err(SifError::Runtime(_))
        ));

        // this edge id is not valid
        recost(&mut || GraphId::INVALID, &mut label_cb, &*costing, 0.0, 1.0).unwrap();
    }
    assert!(!called);

    // this path isnt possible with a car because the second edge doesnt have auto access
    called = false;
    {
        let mut edge_itr = leg(&api).node.iter();
        let mut edge_cb = || edge_itr.next().map_or(GraphId::INVALID, edge_id);
        let mut label_cb = |_: &PathEdgeLabel| called = true;
        assert!(matches!(
            recost(&mut edge_cb, &mut label_cb, &*costing, 0.0, 1.0),
            Err(SifError::Runtime(_))
        ));
    }
    assert!(called);

    // go in the reverse direction
    let api = do_route("F", "A");

    // this path isnt possible with a car because the first node is a gate
    called = false;
    {
        let mut edge_itr = leg(&api).node.iter();
        let mut edge_cb = || edge_itr.next().map_or(GraphId::INVALID, edge_id);
        let mut label_cb = |_: &PathEdgeLabel| called = true;
        assert!(matches!(
            recost(&mut edge_cb, &mut label_cb, &*costing, 0.0, 1.0),
            Err(SifError::Runtime(_))
        ));
    }
    assert!(called);

    // travel only on pedestrian edges
    let api = do_route("B", "D");

    // it wont be able to evaluate any edges because they are all pedestrian only
    called = false;
    {
        let mut edge_itr = leg(&api).node.iter();
        let mut edge_cb = || edge_itr.next().map_or(GraphId::INVALID, edge_id);
        let mut label_cb = |_: &PathEdgeLabel| called = true;
        assert!(matches!(
            recost(&mut edge_cb, &mut label_cb, &*costing, 0.0, 1.0),
            Err(SifError::Runtime(_))
        ));
    }
    assert!(!called);
}

#[test]
fn recosting_error_request() {
    let config = test_utils::make_config(
        "foo_bar",
        HashMap::<String, String>::new(),
        &std::collections::HashSet::default(),
    );
    let reader = Arc::new(GraphReader::new(&config.get_child("mjolnir").unwrap()).unwrap());
    let mut actor = Actor::new(&config, Some(reader)).unwrap();

    let code = |actor: &mut Actor, request: &str| match actor.route(request, None, None) {
        Err(WorkerError::Valhalla(e)) => e.code,
        Err(e) => panic!("Expected valhalla_exception_t, got {e}"),
        Ok(_) => panic!("Request should have thrown: {request}"),
    };

    // No costing should have thrown
    assert_eq!(
        code(
            &mut actor,
            r#"{"costing":"auto","locations":[],"recostings":[{"frosting":"chocolate"}]}"#
        ),
        127
    );
    // Wrong costing should have thrown
    assert_eq!(
        code(
            &mut actor,
            r#"{"costing":"auto","locations":[],"recostings":[{"costing":"foo"}]}"#
        ),
        125
    );
    // No costing should have thrown
    assert_eq!(
        code(
            &mut actor,
            r#"{"costing":"auto","locations":[],"recostings":[{"name":"foo"}]}"#
        ),
        127
    );
    // Duplicate names should have thrown
    assert_eq!(
        code(
            &mut actor,
            r#"{"costing":"auto","locations":[],"recostings":[{"costing":"auto"},{"costing":"auto"}]}"#
        ),
        128
    );
    // Duplicate names should have thrown
    assert_eq!(
        code(
            &mut actor,
            r#"{"costing":"auto","locations":[],"recostings":[{"costing":"auto","name": "same"},{"costing":"auto","name": "same"}]}"#
        ),
        128
    );
}

/// `d[key]` of a json object: rapidjson asserts the member exists.
fn member<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key)
        .unwrap_or_else(|| panic!("missing member {key} in {v}"))
}

fn expect_numbers(v: &Value, keys: &[&str]) {
    for key in keys {
        assert!(member(v, key).is_number(), "{key} is not a number in {v}");
    }
}

fn expect_nulls(v: &Value, keys: &[&str]) {
    for key in keys {
        assert!(member(v, key).is_null(), "{key} is not null in {v}");
    }
}

fn array<'a>(v: &'a Value, key: &str) -> &'a Vec<Value> {
    member(v, key).as_array().unwrap()
}

fn greater_equal(lesser: &PathCost, greater: &PathCost, cost: bool, transition_too: bool) {
    if cost {
        assert!(elapsed(greater).cost >= elapsed(lesser).cost);
    }
    let is_greater = elapsed(greater).seconds > elapsed(lesser).seconds;
    let is_equal = (elapsed(greater).seconds - elapsed(lesser).seconds).abs() < 0.0001;
    assert!(is_greater || is_equal);
    if transition_too {
        if cost {
            assert!(transition(greater).cost >= transition(lesser).cost);
        }
        assert!(transition(greater).seconds >= transition(lesser).seconds);
    }
}

#[test]
fn recosting_api() {
    let _guard = lock();
    let ways = gurka::ways! {
        "A1B23C" => {"highway" => "trunk", "hgv" => "no"},
        "D6E7F" => {"highway" => "trunk", "hgv" => "no"},
        "B4D" => {"highway" => "residential", "hgv" => "no"},
        "C5E" => {"highway" => "trunk", "hgv" => "no"},
    };
    let map = build(
        RECOST_MAP,
        10.0,
        &ways,
        &Nodes::new(),
        "test/data/gurka_recost",
    );
    let reader = reader(&map);
    let mut actor = actor(&map, &reader);
    let locations = locations(&map, "1", "7");

    // lets also do a bunch of costings, note that one recosting omits the optional "name"
    // parameter in which case it'll take the costing name as "name" field
    let (api, json) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"recostings":[
      {{"costing":"auto"}},
      {{"costing":"auto","name":"avoid_highways","use_highways":0.1}},
      {{"costing":"bicycle","name":"slower"}},
      {{"costing":"pedestrian","name":"slower_still"}},
      {{"costing":"pedestrian","name":"slowest","walking_speed":2}}]}}"#
        ),
    );

    // check we have the right amount of costing information at all places
    for n in &leg(&api).node {
        assert_eq!(n.recosts.len(), 5);
        greater_equal(&node_cost(n), &n.recosts[0], true, true);
        greater_equal(&n.recosts[0], &n.recosts[1], true, true);
        // this should be strickly bigger because of avoid highways
        if elapsed(&node_cost(n)).seconds > 0.0 {
            assert!(elapsed(&n.recosts[1]).cost > elapsed(&n.recosts[0]).cost);
        }
        greater_equal(&n.recosts[1], &n.recosts[2], true, false);
        // bike cost uses different costing units so we only do the seconds
        greater_equal(&n.recosts[2], &n.recosts[3], false, false);
        greater_equal(&n.recosts[3], &n.recosts[4], true, true);
    }

    let all_times = [
        "time",
        "time_auto",
        "time_avoid_highways",
        "time_slower",
        "time_slower_still",
        "time_slowest",
    ];
    // verify json has the right info
    {
        let d: Value = serde_json::from_str(&json).expect("parse error");
        let trip = member(&d, "trip");
        expect_numbers(member(trip, "summary"), &all_times);
        for leg in array(trip, "legs") {
            expect_numbers(member(leg, "summary"), &all_times);
            for man in array(leg, "maneuvers") {
                expect_numbers(man, &all_times);
            }
        }
    }

    // do it again for osrm format
    let (_, json) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","format":"osrm", "locations":[{locations}],"recostings":[
      {{"costing":"auto","name":"same"}},
      {{"costing":"auto","name":"avoid_highways","use_highways":0.1}},
      {{"costing":"bicycle","name":"slower"}},
      {{"costing":"pedestrian","name":"slower_still"}},
      {{"costing":"pedestrian","name":"slowest","walking_speed":2}}]}}"#
        ),
    );

    let osrm_all = [
        "duration",
        "duration_same",
        "duration_avoid_highways",
        "duration_slower",
        "duration_slower_still",
        "duration_slowest",
        "weight",
        "weight_same",
        "weight_avoid_highways",
        "weight_slower",
        "weight_slower_still",
        "weight_slowest",
    ];
    // verify json has the right info
    {
        let d: Value = serde_json::from_str(&json).expect("parse error");
        for route in array(&d, "routes") {
            expect_numbers(route, &osrm_all);
            for leg in array(route, "legs") {
                expect_numbers(leg, &osrm_all);
                for step in array(leg, "steps") {
                    expect_numbers(step, &osrm_all);
                }
            }
        }
    }

    // do it again and verify that truck doesnt work
    let (api, json) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","locations":[{locations}],"recostings":[
      {{"costing":"truck","name":"nope"}},
      {{"costing":"auto","name":"same"}}]}}"#
        ),
    );

    // the first recosting should always be blank
    for n in &leg(&api).node {
        assert_eq!(n.recosts.len(), 2);
        assert!(n.recosts[0].elapsed_cost.is_none());
        assert!(n.recosts[0].transition_cost.is_none());
        assert!(n.recosts[1].elapsed_cost.is_some());
        assert!(n.recosts[1].transition_cost.is_some());
    }

    // verify json has the right info
    {
        let d: Value = serde_json::from_str(&json).expect("parse error");
        let trip = member(&d, "trip");
        let check = |v: &Value| {
            expect_numbers(v, &["time", "time_same"]);
            expect_nulls(v, &["time_nope"]);
        };
        check(member(trip, "summary"));
        for leg in array(trip, "legs") {
            check(member(leg, "summary"));
            for man in array(leg, "maneuvers") {
                check(man);
            }
        }
    }

    // do it again for osrm format
    let (_, json) = route(
        &mut actor,
        &format!(
            r#"{{"costing":"auto","format":"osrm","locations":[{locations}],"recostings":[
      {{"costing":"truck","name":"nope"}},
      {{"costing":"auto","name":"same"}}]}}"#
        ),
    );

    // verify json has the right info
    {
        let d: Value = serde_json::from_str(&json).expect("parse error");
        let check = |v: &Value| {
            expect_numbers(v, &["duration", "duration_same", "weight", "weight_same"]);
            expect_nulls(v, &["duration_nope", "weight_nope"]);
        };
        for route in array(&d, "routes") {
            check(route);
            for leg in array(route, "legs") {
                check(leg);
                for step in array(leg, "steps") {
                    check(step);
                }
            }
        }
    }
}
