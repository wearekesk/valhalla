//! Port of `test/gurka/test_search_filter.cc`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use baldr::traffic_tile::{TrafficSpeed, TrafficTileHeader};
use graph_reader::GraphReader;
use gurka::detail::{
    build_valhalla_request, map_to_coordinates, map_to_coordinates_default, to_lls,
};
use gurka::{
    Map, Relation, RelationMember, Relations, buildtiles, find_edge, node_member, way_member,
};
use midgard::pointll::PointLL;
use proto::options::Action;

/// The `valhalla_exception_t` a C++ caller would catch.
#[derive(Debug)]
struct ValhallaError {
    code: u32,
    message: String,
}

/// `gurka::do_action(Options::route, map, request, reader)`, returning the exception instead of
/// throwing it.
fn try_route(
    map: &Map,
    request: &str,
    reader: Option<Arc<GraphReader>>,
) -> Result<proto::Api, ValhallaError> {
    eprintln!("[          ] Valhalla request is: {request}");
    let reader = reader.unwrap_or_else(|| {
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap())
    });
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    match actor.route(request, None, Some(&mut api)) {
        Ok(_) => Ok(api),
        Err(valhalla::worker::Error::Valhalla(e)) => Err(ValhallaError {
            code: e.code,
            message: e.message,
        }),
        Err(valhalla::worker::Error::Std(e)) => panic!("expected a valhalla_exception_t, got {e}"),
    }
}

fn route(map: &Map, request: &str, reader: Option<Arc<GraphReader>>) -> proto::Api {
    gurka::do_action(Action::Route, map, request, reader, None)
}

/// A location object of a request: the node's position and `extra` members.
fn loc(map: &Map, node: &str, extra: &str) -> String {
    let ll = map.nodes[node];
    format!(r#"{{"lat":{:.6},"lon":{:.6}{extra}}}"#, ll.lat(), ll.lng())
}

fn steps(result: &mut proto::Api, expected: &[&str]) {
    gurka::assert::osrm::expect_steps(result, expected, true, "routes");
}

fn path(result: &proto::Api, expected: &[&str]) {
    gurka::assert::raw::expect_path(result, expected, "");
}

/*************************************************************/

fn search_filter_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 100.0;

        // remark: without admin database, left-side driving is the
        // default driving side.
        let ascii_map = r"
    B---------C
    |   2   8 |
    |         ↑
    |1    4  3|
    |7        |
    A---------D
     \        |
      \ 5     |
       \   6  |
        F-----E
        |     |
        |     y
        |     |
        G-x---H
         ";
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"},
            "BC" => {"highway" => "residential", "tunnel" => "yes"},
            "CD" => {"highway" => "primary", "oneway" => "-1"},
            "AD" => {"highway" => "primary"},
            "DE" => {"highway" => "primary"},
            "EF" => {"highway" => "primary", "bridge" => "yes", "toll" => "yes"},
            "AF" => {"highway" => "motorway_link"},
            "FG" => {"highway" => "secondary"},
            "GH" => {"route" => "ferry"},
            "HE" => {"highway" => "secondary"},
        };
        buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/search_filter",
        )
    })
}

fn simple_request(map: &Map, from: &str, from_extra: &str, to: &str, to_extra: &str) -> String {
    format!(
        r#"{{"locations":[{},{}],"costing":"auto"}}"#,
        loc(map, from, from_extra),
        loc(map, to, to_extra)
    )
}

#[test]
fn search_filter_unfiltered() {
    let map = search_filter_map();
    let mut result = route(map, &simple_request(map, "1", "", "2", ""), None);

    // should take the shortest path
    steps(&mut result, &["AB", "BC"]);
    path(&result, &["AB", "BC"]);
}

#[test]
fn search_filter_node_snapped() {
    let map = search_filter_map();
    let request = simple_request(
        map,
        "B",
        r#","search_filter":{"exclude_tunnel":true}"#,
        "C",
        "",
    );
    let mut result = route(map, &request, None);

    // should take the shortest path
    steps(&mut result, &["AB", "AD", "CD"]);
    path(&result, &["AB", "AD", "CD"]);
}

#[test]
fn search_filter_heading() {
    let map = search_filter_map();
    let request = simple_request(
        map,
        "1",
        r#","heading":180,"heading_tolerance":45"#,
        "2",
        "",
    );
    let mut result = route(map, &request, None);

    // should take the long way around starting southbound due to heading at origin
    steps(&mut result, &["AB", "AD", "CD", "BC"]);
    path(&result, &["AB", "AD", "CD", "BC"]);
}

#[test]
fn search_filter_preferred_side() {
    let map = search_filter_map();
    let request = simple_request(map, "7", "", "8", r#","preferred_side":"same""#);
    let mut result = route(map, &request, None);

    // should take the long way around starting southbound due to preferred side at destination
    steps(&mut result, &["AB", "AD", "CD", "BC"]);
    path(&result, &["AB", "AD", "CD", "BC"]);
}

#[test]
fn search_filter_street_side_cutoff() {
    let map = search_filter_map();
    let request = simple_request(
        map,
        "7",
        "",
        "8",
        r#","preferred_side":"same","street_side_cutoff":"primary""#,
    );
    let mut result = route(map, &request, None);

    // should take the short way in the north
    steps(&mut result, &["AB", "BC"]);
    path(&result, &["AB", "BC"]);
}

#[test]
fn search_filter_max_road_class() {
    let map = search_filter_map();
    // Should snap origin to CD as the search_filter disallows motorways
    let request = simple_request(
        map,
        "1",
        r#","search_filter":{"max_road_class":"primary"}"#,
        "2",
        "",
    );
    let mut result = route(map, &request, None);
    steps(&mut result, &["AD", "AB", "BC"]);
    path(&result, &["AD", "AB", "BC"]);
}

#[test]
fn search_filter_min_road_class() {
    let map = search_filter_map();
    // Should snap destination to AB as the search_filter disallows primary
    let request = simple_request(
        map,
        "1",
        "",
        "2",
        r#","search_filter":{"min_road_class":"motorway"}"#,
    );
    let mut result = route(map, &request, None);
    steps(&mut result, &["AB"]);
    path(&result, &["AB"]);
}

/// The unfiltered and the filtered route from `from` to `to`.
fn filtered_pair(
    from: &str,
    to: &str,
    filter: &str,
    unfiltered_steps: &[&str],
    unfiltered_path: &[&str],
    filtered_steps: &[&str],
    filtered_path: &[&str],
) {
    let map = search_filter_map();
    let mut result_unfiltered = route(map, &simple_request(map, from, "", to, ""), None);
    steps(&mut result_unfiltered, unfiltered_steps);
    path(&result_unfiltered, unfiltered_path);

    let filter = format!(r#","search_filter":{{"{filter}":true}}"#);
    let mut result_filtered = route(map, &simple_request(map, from, &filter, to, ""), None);
    steps(&mut result_filtered, filtered_steps);
    path(&result_filtered, filtered_path);
}

#[test]
fn search_filter_exclude_tunnel() {
    filtered_pair(
        "2",
        "1",
        "exclude_tunnel",
        &["BC", "AB"],
        &["BC", "AB"],
        &["AB"],
        &["AB"],
    );
}

#[test]
fn search_filter_exclude_bridge() {
    filtered_pair(
        "6",
        "3",
        "exclude_bridge",
        &["EF", "DE"],
        &["EF", "DE", "CD"],
        &["AD", "CD"],
        &["AD", "CD"],
    );
}

#[test]
fn search_filter_exclude_ramp() {
    filtered_pair(
        "5",
        "2",
        "exclude_ramp",
        &["AB", "BC"],
        &["AF", "AB", "BC"],
        &["AD", "AB", "BC"],
        &["AD", "AB", "BC"],
    );
}

#[test]
fn search_filter_exclude_ferry() {
    filtered_pair(
        "x",
        "y",
        "exclude_ferry",
        &["GH", "HE"],
        &["GH", "HE"],
        &["FG", "EF", "HE"],
        &["FG", "EF", "HE"],
    );
}

#[test]
fn search_filter_exclude_toll() {
    filtered_pair(
        "6",
        "3",
        "exclude_toll",
        &["EF", "DE"],
        &["EF", "DE", "CD"],
        &["AD", "CD"],
        &["AD", "CD"],
    );
}

/*************************************************************/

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

/// Closes every listed edge in both directions.
fn close_edges(closure_map: &Map, edges: &[&str]) {
    test_utils::customize_live_traffic_data(
        &closure_map.config,
        |reader, header, index, current| {
            for edge in edges {
                close_bidir_edge(reader, header, index, current, edge, closure_map);
            }
        },
    );
}

const DEFAULT_SPEED: u32 = 36;

fn set_default_speed_on_all_edges(map: &Map) {
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, current| {
        set_live_speed(current, DEFAULT_SPEED);
    });
}

struct ClosureFixture {
    closure_map: Map,
    reader: Arc<GraphReader>,
}

fn build_closure_fixture(
    ascii_map: &str,
    ways: &gurka::Ways,
    relations: &Relations,
    gridsize: f64,
    tile_dir: &str,
) -> ClosureFixture {
    let layout = map_to_coordinates(
        ascii_map,
        gridsize,
        PointLL::new(f64::from(0.05f32), f64::from(0.2f32)),
    );
    let mut closure_map = buildtiles(&layout, ways, &gurka::Nodes::new(), relations, tile_dir);
    let resolved_dir: String = closure_map.config.get("mjolnir.tile_dir").unwrap();
    closure_map
        .config
        .put(
            "mjolnir.traffic_extract",
            &format!("{resolved_dir}/traffic.tar"),
        )
        .unwrap();
    test_utils::build_live_traffic_data_default(&closure_map.config);
    let reader =
        test_utils::make_clean_graphreader(&closure_map.config.get_child("mjolnir").unwrap());
    ClosureFixture {
        closure_map,
        reader,
    }
}

fn primary_ways(names: &[&str]) -> gurka::Ways {
    let speed = DEFAULT_SPEED.to_string();
    let mut ways = gurka::Ways::new();
    for name in names {
        ways.insert(
            (*name).into(),
            gurka::tags! {"highway" => "primary", "maxspeed" => speed},
        );
    }
    ways
}

/// The costings `buildParams` tests closures against.
const COSTINGS: [&str; 6] = [
    "auto",
    "motorcycle",
    "motor_scooter",
    "bus",
    "truck",
    "taxi",
];

/// `SetUpTestSuite` once; the guard serializes the tests sharing the traffic tar, runs `SetUp`
/// now and `TearDown` on drop.
struct WaypointsGuard(MutexGuard<'static, ClosureFixture>);

impl Drop for WaypointsGuard {
    fn drop(&mut self) {
        let map = &mut self.0.closure_map;
        map.config.put("thor.extended_search", &false).unwrap();
        set_default_speed_on_all_edges(map);
    }
}

impl WaypointsGuard {
    fn set_up(&mut self) {
        // Enable extend search, since search in 1 directions exhausts
        // quickly with small gurka map and high cost closed edges
        let map = &mut self.0.closure_map;
        map.config.put("thor.extended_search", &true).unwrap();
        set_default_speed_on_all_edges(map);
    }
}

fn exclude_closures_on_waypoints() -> WaypointsGuard {
    static SUITE: OnceLock<Mutex<ClosureFixture>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let ascii_map = r"
              F----G
              |    |
    A--1--B---C----D--2--E--J--3--K
             /
            I
            |
            H

   L4----5-M-6-N
  ";
        let mut ways = primary_ways(&["AB", "BC", "CD", "DE", "EJ", "JK", "HIC", "LM", "MN"]);
        ways.insert(
            "CFGD".into(),
            gurka::tags! {"highway" => "residential", "maxspeed" => "10"},
        );
        Mutex::new(build_closure_fixture(
            ascii_map,
            &ways,
            &Relations::new(),
            100.0,
            "test/data/traffic_exclude_closures_on_waypoints",
        ))
    });
    WaypointsGuard(suite.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Runs the parameterized test body for every costing, each with its own `SetUp`/`TearDown`.
fn for_each_costing(f: impl Fn(&ClosureFixture, &str)) {
    for costing in COSTINGS {
        eprintln!("[          ] SearchFilter/ExcludeClosuresOnWaypoints/{costing}");
        let mut guard = exclude_closures_on_waypoints();
        guard.set_up();
        f(&guard.0, costing);
    }
}

/// `gurka::do_action(route, closure_map, waypoints, costing, {date_time, current speed}, reader)`
/// as a request string.
fn waypoints_request(map: &Map, waypoints: &[&str], costing: &str, date_type: &str) -> String {
    let costing_speed_type = format!("/costing_options/{costing}/speed_types/0");
    build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        [
            ("/date_time/type", date_type),
            ("/date_time/value", "current"),
            (costing_speed_type.as_str(), "current"),
        ],
        "break",
    )
}

fn route_waypoints(
    f: &ClosureFixture,
    waypoints: &[&str],
    costing: &str,
    date_type: &str,
) -> proto::Api {
    let request = waypoints_request(&f.closure_map, waypoints, costing, date_type);
    route(&f.closure_map, &request, Some(f.reader.clone()))
}

const NO_EXCLUDE: &str = r#","search_filter":{"exclude_closures":false}"#;
const EXCLUDE: &str = r#","search_filter":{"exclude_closures":true}"#;

/// A request over `locations` (node, extra location members) with all speed types and
/// `extra_costing` costing options members.
fn closures_request(
    map: &Map,
    locations: &[(&str, &str)],
    costing: &str,
    date_type: &str,
    extra_costing: &str,
) -> String {
    let locations: Vec<String> = locations
        .iter()
        .map(|(node, extra)| loc(map, node, extra))
        .collect();
    format!(
        r#"{{"locations":[{}],"costing":"{costing}", "costing_options": {{"{costing}": {{"speed_types":["freeflow","constrained","predicted","current"]{extra_costing}}}}}, "date_time":{{"type":"{date_type}", "value": "current"}}}}"#,
        locations.join(",")
    )
}

/*
 *  Tests search_filter.exclude_closures at departure
 */
#[test]
fn exclude_closures_on_waypoints_exclude_closures_at_departure() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // None of the edges are closed
        {
            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE"]);
        }
        {
            close_edges(map, &["AB", "BC"]);

            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            steps(&mut result, &["HIC", "CD"]);
            path(&result, &["HIC", "CD", "DE"]);

            // Specify search filter to disable exclude_closures at departure
            let req_disable_exclude_closures =
                closures_request(map, &[("1", NO_EXCLUDE), ("2", "")], costing, date_type, "");
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE"]);
        }
    });
}

/*
 *  Tests search_filter.exclude_closures at destination
 */
#[test]
fn exclude_closures_on_waypoints_exclude_closures_at_destination() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // None of the edges are closed
        {
            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE"]);
        }
        {
            close_edges(map, &["DE", "CD"]);

            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            // TODO: See https://github.com/valhalla/valhalla/issues/2709 on why its
            // taking CFGD instead of DE
            steps(&mut result, &["AB", "CFGD"]);
            path(&result, &["AB", "BC", "CFGD"]);

            // Specify search filter to disable exclude_closures at destination
            let req_disable_exclude_closures =
                closures_request(map, &[("1", ""), ("2", NO_EXCLUDE)], costing, date_type, "");
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["AB", "CFGD", "DE"]);
            path(&result, &["AB", "BC", "CFGD", "DE"]);
        }
    });
}

/*
 *  Tests search_filter.exclude_closures at midway location
 */
#[test]
fn exclude_closures_on_waypoints_exclude_closures_at_midway() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;
        // None of the edges are closed. Route has multiple waypoints
        {
            let mut result = route_waypoints(f, &["1", "D", "3"], costing, date_type);
            steps(&mut result, &["AB", "DE"]);
            path(&result, &["AB", "BC", "CD", "DE", "EJ", "JK"]);
        }
        {
            close_edges(map, &["CD", "DE"]);

            // The route from 2->3 fails since there's no suitable edge from 2->3
            let request = waypoints_request(map, &["1", "2", "3"], costing, date_type);
            assert!(try_route(map, &request, Some(f.reader.clone())).is_err());
            // Specify search filter to disable exclude_closures at midway waypoint
            let req_disable_exclude_closures = closures_request(
                map,
                &[("1", ""), ("D", NO_EXCLUDE), ("3", "")],
                costing,
                date_type,
                "",
            );
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["AB", "CFGD", "DE"]);
            path(&result, &["AB", "BC", "CFGD", "DE", "EJ", "JK"]);
        }
    });
}

/*
 *  Tests costing_options.ignore_closures:true overrides
 *  search_filter.exclude_closures:true (when exclude_closures:true is not
 *  explicitly set)
 */
#[test]
fn exclude_closures_on_waypoints_ignore_closures_overrides_exclude_closures() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // None of the edges are closed
        {
            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE"]);
        }

        // CD edge is closed in both directions. Route should avoid CD with
        // exclude_closures set to true (default)
        {
            close_edges(map, &["CD", "DE"]);

            let mut result = route_waypoints(f, &["1", "2"], costing, date_type);
            steps(&mut result, &["AB", "CFGD"]);
            path(&result, &["AB", "BC", "CFGD"]);

            // set ignore_closures in costing, while leaving exclude_closures unset
            // (which defaults to true). ignore_closures should override
            // exclude_closures
            let req_disable_exclude_closures = closures_request(
                map,
                &[("1", ""), ("2", "")],
                costing,
                date_type,
                r#", "ignore_closures": true"#,
            );
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE"]);
        }
    });
}

#[test]
fn exclude_closures_on_waypoints_avoid_intermediate_closures() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // None of the edges are closed
        {
            let mut result = route_waypoints(f, &["1", "3"], costing, date_type);
            steps(&mut result, &["AB"]);
            path(&result, &["AB", "BC", "CD", "DE", "EJ", "JK"]);
        }

        // Close edges at departure, intermediate & destination edges
        {
            close_edges(map, &["AB", "CD", "JK"]);

            let mut result = route_waypoints(f, &["1", "3"], costing, date_type);
            steps(&mut result, &["BC", "CFGD", "DE"]);
            path(&result, &["BC", "CFGD", "DE", "EJ"]);

            let req_disable_exclude_closures = closures_request(
                map,
                &[("1", NO_EXCLUDE), ("3", NO_EXCLUDE)],
                costing,
                date_type,
                "",
            );
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["AB", "CFGD", "DE"]);
            path(&result, &["AB", "BC", "CFGD", "DE", "EJ", "JK"]);
        }
    });
}

#[test]
fn exclude_closures_on_waypoints_trivial_route_same_edge() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // Route starts & ends on a single edge
        {
            let mut result = route_waypoints(f, &["4", "5"], costing, date_type);
            steps(&mut result, &["LM"]);
            path(&result, &["LM"]);
        }

        // Close LM edge
        {
            close_edges(map, &["LM"]);

            // No route since the edge is closed
            let request = waypoints_request(map, &["4", "5"], costing, date_type);
            assert!(try_route(map, &request, Some(f.reader.clone())).is_err());

            let req_disable_exclude_closures = closures_request(
                map,
                &[("4", NO_EXCLUDE), ("5", NO_EXCLUDE)],
                costing,
                date_type,
                "",
            );
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["LM"]);
            path(&result, &["LM"]);
        }
    });
}

#[test]
#[ignore = "DISABLED upstream"]
fn exclude_closures_on_waypoints_disabled_trivial_route_adjacent_edges() {
    // Test disabled since trivial case use timedep-fwd, which currently
    // does not work with closures at destination
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        // Start and end locations are on adjacent edges. This will use timedep_fwd even with
        // date_type 3
        {
            let mut result = route_waypoints(f, &["4", "6"], costing, date_type);
            steps(&mut result, &["LM"]);
            path(&result, &["LM", "MN"]);
        }

        // Close adjacent edges LM & MN
        {
            close_edges(map, &["LM", "MN"]);

            // Snaps to the nearby edge HIC, since candidate edges are closed
            let mut res = route_waypoints(f, &["4", "6"], costing, date_type);
            steps(&mut res, &["HIC"]);
            path(&res, &["HIC", "HIC"]);

            let req_disable_exclude_closures = closures_request(
                map,
                &[("4", NO_EXCLUDE), ("6", NO_EXCLUDE)],
                costing,
                date_type,
                "",
            );
            // TODO: Enable once timedep-fwd handles clsures at destination edges
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["LM"]);
            path(&result, &["LM", "MN"]);
        }
    });
}

/*
 *  Tests costing_options.ignore_closures and search_filter.exclude_closures
 *  cannot both be specified
 */
#[test]
fn exclude_closures_on_waypoints_conflicting_options() {
    for_each_costing(|f, costing| {
        let date_type = "3"; // invariant time
        let map = &f.closure_map;

        let expect_143 = |bad_request: &str| {
            let e = try_route(map, bad_request, Some(f.reader.clone()))
                .expect_err("expected a valhalla_exception_t");
            assert_eq!(e.code, 143);
            assert_eq!(
                "ignore_closures in costing and exclude_closures in search_filter cannot both be specified",
                e.message
            );
        };

        // ignore_closures:true & exclude_closures:true on all locations
        expect_143(&closures_request(
            map,
            &[("A", EXCLUDE), ("E", EXCLUDE)],
            costing,
            date_type,
            r#", "ignore_closures": true"#,
        ));
        // ignore_closures:true & exclude_closures:false on all locations
        expect_143(&closures_request(
            map,
            &[("A", NO_EXCLUDE), ("E", NO_EXCLUDE)],
            costing,
            date_type,
            r#", "ignore_closures": true"#,
        ));
        // ignore_closures:false & exclude_closures:true on all locations
        expect_143(&closures_request(
            map,
            &[("A", EXCLUDE), ("E", EXCLUDE)],
            costing,
            date_type,
            r#", "ignore_closures":false"#,
        ));
        // ignore_closures:false & exclude_closures:false on all locations
        expect_143(&closures_request(
            map,
            &[("A", NO_EXCLUDE), ("E", NO_EXCLUDE)],
            costing,
            date_type,
            r#", "ignore_closures":false"#,
        ));
        // ignore_closures:true & exclude_closures:false on one location
        expect_143(&closures_request(
            map,
            &[("A", ""), ("C", NO_EXCLUDE), ("E", "")],
            costing,
            date_type,
            r#", "ignore_closures":false"#,
        ));
    });
}

/// `ClosuresWithRestrictions` and `ClosuresWithTimedepRoutes` share
/// `test/data/traffic_exclude_closures`, so the suite whose tiles are there is rebuilt when the
/// other one needs the directory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SharedSuite {
    Restrictions,
    TimedepRoutes,
}

const SHARED_TILE_DIR: &str = "test/data/traffic_exclude_closures";

struct SharedGuard(MutexGuard<'static, Option<(SharedSuite, ClosureFixture)>>);

impl SharedGuard {
    fn fixture(&self) -> &ClosureFixture {
        &self.0.as_ref().expect("built").1
    }
}

impl Drop for SharedGuard {
    fn drop(&mut self) {
        if let Some((_, f)) = self.0.as_ref() {
            set_default_speed_on_all_edges(&f.closure_map);
        }
    }
}

fn shared_suite(suite: SharedSuite) -> SharedGuard {
    static SHARED: Mutex<Option<(SharedSuite, ClosureFixture)>> = Mutex::new(None);
    let mut guard = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.as_ref().is_none_or(|(s, _)| *s != suite) {
        *guard = None;
        let fixture = match suite {
            SharedSuite::Restrictions => {
                let ascii_map = r"
    A---------B
    |         |
    C         D
    |         |
    E----F----G
         |
         H
  ";
                let ways = primary_ways(&["AB", "AC", "CE", "BD", "DG", "EF", "FG", "FH"]);
                let relations = vec![Relation {
                    members: vec![
                        RelationMember::new(way_member, "FH", "from"),
                        RelationMember::new(way_member, "EF", "to"),
                        RelationMember::new(node_member, "F", "via"),
                    ],
                    tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
                }];
                let mut f =
                    build_closure_fixture(ascii_map, &ways, &relations, 20.0, SHARED_TILE_DIR);
                f.closure_map
                    .config
                    .put("thor.extended_search", &true)
                    .unwrap();
                f
            }
            SharedSuite::TimedepRoutes => {
                let ascii_map = r"

             I--J
             |  |
    A--B--C--D--E--F--G--H

    ";
                let ways = primary_ways(&["AB", "BC", "CD", "DE", "EF", "FG", "GH", "DIJE"]);
                build_closure_fixture(ascii_map, &ways, &Relations::new(), 20.0, SHARED_TILE_DIR)
            }
        };
        *guard = Some((suite, fixture));
    }
    let guard = SharedGuard(guard);
    set_default_speed_on_all_edges(&guard.fixture().closure_map);
    guard
}

#[test]
fn closures_with_restrictions_avoid_closure_with_restriction() {
    for costing in COSTINGS {
        eprintln!("[          ] SearchFilter/ClosuresWithRestrictions/{costing}");
        let guard = shared_suite(SharedSuite::Restrictions);
        let f = guard.fixture();
        let map = &f.closure_map;
        let date_type = "3";
        {
            close_edges(map, &["EF", "FG", "FH"]);

            let req =
                closures_request(map, &[("H", NO_EXCLUDE), ("C", "")], costing, date_type, "");
            let mut result = route(map, &req, Some(f.reader.clone()));
            steps(&mut result, &["FH", "FG", "DG", "AB", "AC"]);
            path(&result, &["FH", "FG", "DG", "BD", "AB", "AC"]);

            // For G->C since closed edges have high cost, the route will take the longer loop
            // (GDBAC). To prevent that and force it to take closed edges (since we want to test
            // the left-turn restriction created above does not take effect for going straight),
            // we close AB
            close_edges(map, &["AB"]);

            let req_disable_exclude_closures =
                closures_request(map, &[("G", NO_EXCLUDE), ("C", "")], costing, date_type, "");
            let mut result = route(map, &req_disable_exclude_closures, Some(f.reader.clone()));
            steps(&mut result, &["FG", "CE"]);
            path(&result, &["FG", "EF", "CE"]);
        }
    }
}

#[test]
fn closures_with_timedep_routes_ignore_closure_with_timedep_forward() {
    for costing in COSTINGS {
        eprintln!("[          ] SearchFilter/ClosuresWithTimedepRoutes/{costing}");
        let guard = shared_suite(SharedSuite::TimedepRoutes);
        let f = guard.fixture();
        let map = &f.closure_map;
        // use current departure time which makes use of timedep fwd A*
        let date_type = "0";

        {
            let result = route_waypoints(f, &["A", "G"], costing, date_type);
            path(&result, &["AB", "BC", "CD", "DE", "EF", "FG"]);
        }
        {
            close_edges(map, &["AB", "BC"]);

            let req =
                closures_request(map, &[("A", NO_EXCLUDE), ("G", "")], costing, date_type, "");
            let result = route(map, &req, Some(f.reader.clone()));
            path(&result, &["AB", "BC", "CD", "DE", "EF", "FG"]);
        }

        // Close an interdmediate edge. Route should avoid it while not ignoring the
        // consecutive closures at origin
        {
            close_edges(map, &["DE"]);

            let req =
                closures_request(map, &[("A", NO_EXCLUDE), ("G", "")], costing, date_type, "");
            let result = route(map, &req, Some(f.reader.clone()));
            path(&result, &["AB", "BC", "CD", "DIJE", "EF", "FG"]);
        }
        // TODO: Ensure this test work with timedep reverse (date_type = "2")
        // Refer https://github.com/valhalla/valhalla/issues/2733
    }
}

#[test]
fn closures_with_timedep_routes_ignore_closure_with_timedep_reverse() {
    for costing in COSTINGS {
        eprintln!("[          ] SearchFilter/ClosuresWithTimedepRoutes/{costing}");
        let guard = shared_suite(SharedSuite::TimedepRoutes);
        let f = guard.fixture();
        let map = &f.closure_map;
        // use arrive by time which makes use of timedep reverse A*
        let date_type = "2";

        {
            let result = route_waypoints(f, &["B", "H"], costing, date_type);
            path(&result, &["BC", "CD", "DE", "EF", "FG", "GH"]);
        }
        {
            close_edges(map, &["FG", "GH"]);

            let req =
                closures_request(map, &[("B", ""), ("H", NO_EXCLUDE)], costing, date_type, "");
            let result = route(map, &req, Some(f.reader.clone()));
            path(&result, &["BC", "CD", "DE", "EF", "FG", "GH"]);
        }
        // Close an interdmediate edge. Route should avoid it while not ignoring the
        // consecutive closures at destination
        {
            close_edges(map, &["DE"]);

            let req =
                closures_request(map, &[("B", ""), ("H", NO_EXCLUDE)], costing, date_type, "");
            let result = route(map, &req, Some(f.reader.clone()));
            path(&result, &["BC", "CD", "DIJE", "EF", "FG", "GH"]);
        }

        // TODO: Ensure this test work with timedep fwd (date_type = "0")
        // Refer https://github.com/valhalla/valhalla/issues/2733
    }
}

/*********************************************************************/

struct Waypoint {
    node: &'static str,
    preferred_level: i16,
}

const fn wp(node: &'static str, preferred_level: i16) -> Waypoint {
    Waypoint {
        node,
        preferred_level,
    }
}

fn level_search_filter_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 50.0;

        // Difficult to represent visually, so here is a stacked view:
        //
        // ground level:
        //  C-----------------D
        //  |                 |
        //  |                 |
        //  |                 |
        // (A)---------------(B)
        //
        // first floor:
        //   G---------------H
        //   |               |
        //   |               |
        //   |               |
        //  (E)-------------(F)
        //
        // () = connected via stairs
        let ascii_map = r"
      C-G-----------H-D
      | |  x    y   | |
      | |           | |
      | |           | |                z
      | |           | |                       w
      | |           | |
      A~E-----------F~B
    ";

        let ways = gurka::ways! {
            // ground floor
            "AB" => {"highway" => "corridor", "level" => "0"},
            "AC" => {"highway" => "corridor", "level" => "0"},
            "CD" => {"highway" => "corridor", "level" => "0"},
            "DB" => {"highway" => "corridor", "level" => "0"},
            // level 1
            "EG" => {"highway" => "corridor", "level" => "1"},
            "EF" => {"highway" => "corridor", "level" => "1"},
            "GH" => {"highway" => "corridor", "level" => "1"},
            "HF" => {"highway" => "corridor", "level" => "1"},
            // stairs
            "AE" => {"highway" => "steps", "level" => "0;1"},
            "FB" => {"highway" => "steps", "level" => "0;1"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        gurka::buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_multi_level_loki",
            Vec::<(&str, &str)>::new(),
        )
    })
}

fn level_route(waypoints: &[Waypoint], cutoff: u32) -> Result<proto::Api, ValhallaError> {
    let map = level_search_filter_map();
    let mut nodes = Vec::new();
    let mut options: HashMap<String, String> = HashMap::new();
    for (index, wp) in waypoints.iter().enumerate() {
        nodes.push(wp.node);
        options.insert(
            format!("/locations/{index}/search_filter/level"),
            wp.preferred_level.to_string(),
        );
        if cutoff > 0 {
            options.insert(
                format!("/locations/{index}/search_cutoff"),
                cutoff.to_string(),
            );
        }
    }
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, &nodes)],
        "pedestrian",
        &options,
        "break",
    );
    try_route(map, &request, None)
}

#[test]
fn level_search_filter_traverse_levels() {
    let result = level_route(&[wp("x", 0), wp("y", 1)], 0).unwrap_or_else(|e| panic!("{e:?}"));
    let warnings = &result.info.as_ref().expect("info").warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, 302);
    path(&result, &["CD", "AC", "AE", "EG", "GH"]);
}

#[test]
fn level_search_filter_non_existent_level() {
    let e = level_route(&[wp("x", 0), wp("y", 6)], 0).expect_err("We should not get to here");
    assert_eq!(e.code, 171);
    assert_eq!(e.message, "No suitable edges near location");
}

#[test]
fn level_search_filter_cutoff() {
    let e = level_route(&[wp("x", 0), wp("z", 1)], 0).expect_err("We should not get to here");
    assert_eq!(e.code, 171);
    assert_eq!(e.message, "No suitable edges near location");
}

#[test]
fn level_search_filter_cutoff_override() {
    let result = level_route(&[wp("x", 0), wp("z", 1)], 9000).expect("Shoud succeed");
    assert_eq!(result.info.as_ref().expect("info").warnings.len(), 1);
}

#[test]
fn level_search_filter_cutoff_clamped() {
    // w is about 1300m away, so the search_cutoff being clamped to 1000 should result
    // in an exception
    let e = level_route(&[wp("x", 0), wp("w", 1)], 2000).expect_err("Should fail");
    assert_eq!(e.code, 171);
}

/*************************************************************/

struct RestrictionCase {
    tag: &'static str,
    value: &'static str,
}

/// The `SearchFilter/ExcludeRestricted` instantiation.
const RESTRICTION_CASES: [RestrictionCase; 5] = [
    RestrictionCase {
        tag: "maxweight",
        value: "7.5",
    },
    RestrictionCase {
        tag: "maxheight",
        value: "3.5",
    },
    RestrictionCase {
        tag: "maxwidth",
        value: "2.2",
    },
    RestrictionCase {
        tag: "maxlength",
        value: "10",
    },
    RestrictionCase {
        tag: "maxaxleload",
        value: "8",
    },
];

// 40 t truck, over every limit below
const K_TRUCK: &str =
    r#""height":4.0,"width":2.55,"length":16.5,"weight":40.0,"axle_load":11.5,"axle_count":5"#;

/// Runs the parameterized test body for every restriction case; the tests share the per-tag
/// tile directories.
fn for_each_restriction(f: impl Fn(&RestrictionCase)) {
    static WORKDIRS: Mutex<()> = Mutex::new(());
    let _lock = WORKDIRS.lock().unwrap_or_else(PoisonError::into_inner);
    for param in &RESTRICTION_CASES {
        eprintln!("[          ] SearchFilter/ExcludeRestricted/{}", param.tag);
        f(param);
    }
}

// BC is restricted, BD-DE-EC goes around it. Requests with a date_time use time-dependent
// forward A*, the others bidirectional A*
fn build_restricted(param: &RestrictionCase, extra_bc_tags: &[(String, String)]) -> Map {
    let ascii_map = r"
    X---A---B---C---F---Y
            |   |
            D---E
    ";
    let mut ways = gurka::ways! {
        "XA" => {"highway" => "residential"},
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", param.tag => param.value},
        "CF" => {"highway" => "residential"},
        "FY" => {"highway" => "residential"},
        "BD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
        "EC" => {"highway" => "residential"},
    };
    for (k, v) in extra_bc_tags {
        ways.get_mut("BC").unwrap().insert(k.clone(), v.clone());
    }
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        &format!(
            "test/data/search_filter_exclude_restricted_{}{}",
            param.tag,
            if extra_bc_tags.is_empty() {
                ""
            } else {
                "_exempt"
            }
        ),
    )
}

fn restricted_location(map: &Map, node: &str, exclude_restricted: bool) -> String {
    let filter = if exclude_restricted {
        r#","search_filter":{"exclude_restricted":true}"#
    } else {
        ""
    };
    loc(map, node, filter)
}

fn restricted_route(
    map: &Map,
    from: &str,
    to: &str,
    costing_options: &str,
    exclude_restricted: bool,
    depart_at: bool,
) -> proto::Api {
    let date_time = if depart_at {
        r#","date_time":{"type":1,"value":"2026-11-05T10:00"}"#
    } else {
        ""
    };
    let request = format!(
        r#"{{"locations":[{},{}],"costing":"truck","costing_options":{{"truck":{{{costing_options}}}}}{date_time}}}"#,
        restricted_location(map, from, exclude_restricted),
        restricted_location(map, to, exclude_restricted)
    );
    route(map, &request, None)
}

fn restricted_matrix(map: &Map, from: &str, to: &str, exclude_restricted: bool) -> proto::Api {
    let request = format!(
        r#"{{"sources":[{}],"targets":[{}],"costing":"truck","costing_options":{{"truck":{{{K_TRUCK}}}}}}}"#,
        restricted_location(map, from, exclude_restricted),
        restricted_location(map, to, exclude_restricted)
    );
    gurka::do_action(Action::SourcesToTargets, map, &request, None, None)
}

#[test]
fn exclude_restricted_unfiltered_origin_edge_is_not_checked() {
    // without the filter, the restriction on the origin edge is ignored
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        for depart_at in [false, true] {
            path(
                &restricted_route(&map, "B", "Y", K_TRUCK, false, depart_at),
                &["BC", "CF", "FY"],
            );
        }
    });
}

#[test]
fn exclude_restricted_unfiltered_destination_edge_is_not_checked_by_bidirectional_a_star() {
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        path(
            &restricted_route(&map, "X", "C", K_TRUCK, false, false),
            &["XA", "AB", "BC"],
        );
    });
}

#[test]
fn exclude_restricted_filtered_origin_edge_is_avoided() {
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        for depart_at in [false, true] {
            path(
                &restricted_route(&map, "B", "Y", K_TRUCK, true, depart_at),
                &["BD", "DE", "EC", "CF", "FY"],
            );
        }
    });
}

#[test]
fn exclude_restricted_filtered_destination_edge_is_avoided() {
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        for depart_at in [false, true] {
            path(
                &restricted_route(&map, "X", "C", K_TRUCK, true, depart_at),
                &["XA", "AB", "BD", "DE", "EC"],
            );
        }
    });
}

#[test]
fn exclude_restricted_restriction_inside_route_is_always_checked() {
    // BC is mid-route here, so thor checks it anyway
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        for filtered in [false, true] {
            path(
                &restricted_route(&map, "X", "Y", K_TRUCK, filtered, false),
                &["XA", "AB", "BD", "DE", "EC", "CF", "FY"],
            );
        }
    });
}

#[test]
fn exclude_restricted_vehicle_within_limits_keeps_the_edge() {
    // a small truck is within every limit
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        let small_truck =
            r#""height":2.5,"width":1.9,"length":5.0,"weight":3.0,"axle_load":1.5,"axle_count":2"#;
        path(
            &restricted_route(&map, "B", "Y", small_truck, true, false),
            &["BC", "CF", "FY"],
        );
    });
}

#[test]
fn exclude_restricted_except_destination_is_not_filtered() {
    // restrictions that exempt destinations are kept
    for_each_restriction(|param| {
        let map = build_restricted(
            param,
            &[(
                format!("{}:conditional", param.tag),
                "none @ destination".to_owned(),
            )],
        );
        path(
            &restricted_route(&map, "B", "Y", K_TRUCK, true, false),
            &["BC", "CF", "FY"],
        );
    });
}

#[test]
fn exclude_restricted_matrix_avoids_filtered_origin_edge() {
    for_each_restriction(|param| {
        let map = build_restricted(param, &[]);
        let distance = |exclude: bool| {
            f64::from(
                restricted_matrix(&map, "B", "Y", exclude)
                    .matrix
                    .expect("matrix")
                    .distances[0],
            )
        };
        let unfiltered = distance(false);
        assert!(
            (unfiltered - 1200.0).abs() <= 10.0,
            "{unfiltered} is not within 10 of 1200"
        );
        let filtered = distance(true);
        assert!(
            (filtered - 1600.0).abs() <= 10.0,
            "{filtered} is not within 10 of 1600"
        );
    });
}
