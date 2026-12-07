//! Port of `test/gurka/test_locate.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::too_many_lines
)]

use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use baldr::GraphId;
use baldr::openlr::OpenLr;
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, NodeLayout, Nodes, Relations, assert, buildtiles, buildtiles_with, do_action_waypoints,
    find_edge_by_nodes,
};
use midgard::pointll::PointLL;
use proto::location::{PreferredSide, SideOfStreet, Type as LocationType};
use proto::options::Action;
use proto::{Api, LatLng, Location, PathEdge};
use serde_json::Value;
use valhalla::worker::pbf::{LatLngExt, LocationExt};

fn lat_lng(ll: &PointLL) -> LatLng {
    let mut l = LatLng::default();
    l.set_lat(ll.lat());
    l.set_lng(ll.lng());
    l
}

fn locate(config: &Config, request: &mut Api) {
    let mut actor = valhalla::Actor::new(config, None).unwrap_or_else(|e| panic!("{e}"));
    actor
        .locate("", None, Some(request))
        .unwrap_or_else(|e| panic!("{e}"));
}

fn locations(api: &Api) -> &[Location] {
    &api.options.as_ref().unwrap().locations
}

fn correlated(api: &Api, filtered: bool) -> &[PathEdge] {
    let correlation = locations(api)[0].correlation.as_ref().unwrap();
    if filtered {
        &correlation.filtered_edges
    } else {
        &correlation.edges
    }
}

mod search {
    use super::*;

    pub fn map() -> &'static Map {
        static MAP: OnceLock<Map> = OnceLock::new();
        MAP.get_or_init(|| {
            // the numbers are not on any edge so they won't affect the graph,
            // they're just reference points for test locations
            let ascii_map = r"
            B
            |\
            | \
           8|  \
            |   \
       9    2 4  7
            A-3--D  1
            |   /
            | 5x6
            | /
            |/
            C




            y
    ";

            let ways = gurka::ways! {
                "AB" => {"highway" => "living_street"}, "AD" => {"highway" => "living_street"},
                "AC" => {"highway" => "living_street"}, "BD" => {"highway" => "living_street"},
                "CD" => {"highway" => "living_street"},
            };

            let layout = map_to_coordinates_default(ascii_map, 100.0);
            // test a high radius
            buildtiles_with(
                &layout,
                &ways,
                &Nodes::new(),
                &Relations::new(),
                "test/data/gurka_search",
                [("service_limits.max_radius", "50000")],
            )
        })
    }

    fn layout() -> &'static NodeLayout {
        &map().nodes
    }

    pub fn do_locate(ll: &PointLL, modifier: impl FnOnce(&mut Location)) -> Api {
        let mut request = Api::default();
        let options = request.options.get_or_insert_with(Default::default);
        options.action = Action::Locate as i32;
        let mut loc = Location {
            ll: Some(lat_lng(ll)),
            ..Location::default()
        };
        modifier(&mut loc);
        options.locations.push(loc);

        locate(&map().config, &mut request);
        request
    }

    pub fn do_locate_plain(ll: &PointLL) -> Api {
        do_locate(ll, |_| {})
    }

    pub fn correlated_edges(api: &Api) -> &[PathEdge] {
        correlated(api, false)
    }

    pub fn edge_count(api: &Api) -> usize {
        correlated_edges(api).len()
    }

    pub fn snapped_to_node(api: &Api) -> bool {
        correlated_edges(api)
            .iter()
            .any(|e| e.begin_node || e.end_node)
    }

    fn edge_id(from: &str, to: &str) -> GraphId {
        let reader = GraphReader::new(&map().config.get_child("mjolnir").unwrap()).unwrap();
        find_edge_by_nodes(&reader, layout(), from, to).0
    }

    pub fn has_edge(api: &Api, from: &str, to: &str) -> bool {
        has_edge_filtered(api, from, to, false)
    }

    pub fn has_edge_filtered(api: &Api, from: &str, to: &str, filtered: bool) -> bool {
        let id = edge_id(from, to);
        correlated(api, filtered)
            .iter()
            .any(|e| GraphId::from_value(e.graph_id) == id)
    }

    pub fn find_path_edge<'a>(
        api: &'a Api,
        from: &str,
        to: &str,
        filtered: bool,
    ) -> Option<&'a PathEdge> {
        let id = edge_id(from, to);
        let found = correlated(api, filtered)
            .iter()
            .find(|e| GraphId::from_value(e.graph_id) == id);
        assert!(found.is_some(), "edge {from}->{to} not in result");
        found
    }

    pub fn sos_for(api: &Api, from: &str, to: &str) -> SideOfStreet {
        let id = edge_id(from, to);
        let e = correlated_edges(api)
            .iter()
            .find(|e| GraphId::from_value(e.graph_id) == id)
            .unwrap_or_else(|| panic!("edge {from}->{to} not in result"));
        e.side_of_street()
    }

    pub fn pt(name: &str) -> PointLL {
        layout()[name]
    }
}

// node snaps

#[test]
fn search_snap_to_node_a() {
    use search::*;
    let api = do_locate_plain(&pt("A"));
    assert!(snapped_to_node(&api));
    assert_eq!(
        locations(&api)[0].correlation.as_ref().unwrap().edges.len(),
        6
    );
    assert!(has_edge(&api, "A", "B"));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "A", "C"));
}

#[test]
fn search_snap_to_node_d() {
    use search::*;
    let api = do_locate_plain(&pt("D"));
    assert!(snapped_to_node(&api));
    assert!(has_edge(&api, "D", "B"));
    assert!(has_edge(&api, "D", "A"));
    assert!(has_edge(&api, "D", "C"));
}

// point 1 is just past D — should still snap to D and include arriving edges
#[test]
fn search_snap_near_end_of_edge_at_d() {
    use search::*;
    let api = do_locate_plain(&pt("1"));
    assert!(snapped_to_node(&api));
    assert!(has_edge(&api, "D", "B"));
    assert!(has_edge(&api, "D", "A"));
    assert!(has_edge(&api, "D", "C"));
    assert!(has_edge(&api, "B", "D"));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "C", "D"));
}

// regression #2023: point 2 is just above A, beyond search_cutoff but within node_snap_tolerance
#[test]
fn search_node_snap_tolerance_vs_search_cutoff() {
    use search::*;
    let api = do_locate(&pt("2"), |loc| {
        loc.set_search_cutoff(94);
        loc.set_node_snap_tolerance(160);
    });
    assert!(snapped_to_node(&api));
    assert!(has_edge(&api, "A", "B"));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "A", "C"));
    assert!(has_edge(&api, "B", "A"));
    assert!(has_edge(&api, "D", "A"));
    assert!(has_edge(&api, "C", "A"));
    assert_eq!(edge_count(&api), 6);
}

// through location at a node returns all edges
#[test]
fn search_through_location_at_node() {
    use search::*;
    let api = do_locate(&pt("A"), |loc| loc.set_type(LocationType::KThrough));
    assert!(snapped_to_node(&api));
    assert!(has_edge(&api, "A", "B"));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "A", "C"));
    assert!(has_edge(&api, "B", "A"));
    assert!(has_edge(&api, "D", "A"));
    assert!(has_edge(&api, "C", "A"));
    assert_eq!(edge_count(&api), 6);
}

// through + heading south should only match A->C and B->A
#[test]
fn search_through_location_with_heading() {
    use search::*;
    let api = do_locate(&pt("A"), |loc| {
        loc.set_type(LocationType::KThrough);
        loc.set_heading(180);
    });
    assert!(has_edge(&api, "A", "C"));
    assert!(has_edge(&api, "B", "A"));
    assert_eq!(edge_count(&api), 2);
}

// mid-edge snaps — point 3 is ~50% along AD, point 4 is ~40%

#[test]
fn search_mid_point_on_ad() {
    use search::*;
    let api = do_locate_plain(&pt("3"));
    assert!(!snapped_to_node(&api));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "D", "A"));
}

#[test]
fn search_partial_along_ad() {
    use search::*;
    let api = do_locate_plain(&pt("4"));
    assert!(!snapped_to_node(&api));
    assert!(has_edge(&api, "A", "D"));
    assert!(has_edge(&api, "D", "A"));
}

#[test]
fn search_heading_east_selects_forward_edge() {
    use search::*;
    let api = do_locate(&pt("4"), |loc| loc.set_heading(90));
    assert!(has_edge(&api, "A", "D"));
}

#[test]
fn search_heading_west_selects_reverse_edge() {
    use search::*;
    let api = do_locate(&pt("4"), |loc| loc.set_heading(269));
    assert!(has_edge(&api, "D", "A"));
    assert_eq!(edge_count(&api), 1);
}

// heading north is roughly perpendicular to A->D so both edges match
#[test]
fn search_heading_north_yields_filtered_edges() {
    use search::*;
    let api = do_locate(&pt("4"), |loc| loc.set_heading(0));
    assert!(has_edge_filtered(&api, "A", "D", true));
    assert!(has_edge_filtered(&api, "D", "A", true));
}

// both directions of a mid-edge snap share one edge, so they must report the same bounding circle
#[test]
fn search_mid_edge_snap_bounding_circle_on_both_directions() {
    use search::*;
    for filtered in [false, true] {
        // heading north is perpendicular to A->D, which moves both directions into filtered_edges
        let api = do_locate(&pt("3"), |loc| {
            if filtered {
                loc.set_heading(0);
            }
        });
        let forward = find_path_edge(&api, "A", "D", filtered).unwrap();
        let reverse = find_path_edge(&api, "D", "A", filtered).unwrap();
        let fc = forward.bounding_circle.unwrap_or_default();
        let rc = reverse.bounding_circle.unwrap_or_default();
        let fll = fc.latlng.unwrap_or_default();
        let rll = rc.latlng.unwrap_or_default();

        assert!(fc.radius > 0, "filtered={filtered}");
        assert_eq!(fc.radius, rc.radius, "filtered={filtered}");
        assert_eq!(fll.lat(), rll.lat(), "filtered={filtered}");
        assert_eq!(fll.lng(), rll.lng(), "filtered={filtered}");
    }
}

// side of street — point 5 is left of CD, point 6 is right of CD
#[test]
fn search_side_of_street_by_perpendicular_offset() {
    use search::*;
    let api = do_locate_plain(&pt("5"));
    assert!(!snapped_to_node(&api));
    let sos_cd = sos_for(&api, "C", "D");
    let sos_dc = sos_for(&api, "D", "C");
    assert_ne!(sos_cd, SideOfStreet::KNone);
    assert_ne!(sos_dc, SideOfStreet::KNone);
    assert_ne!(
        sos_cd, sos_dc,
        "opposite directed edges must have opposite SOS"
    );
}

// snap to the edge at point 4, but derive SOS from display_ll at point 5
#[test]
fn search_side_of_street_via_display_lat_lng() {
    use search::*;
    let display = pt("6");
    let api = do_locate(&pt("5"), |loc| loc.display_ll = Some(lat_lng(&display)));
    let sos_ad = sos_for(&api, "C", "D");
    let sos_da = sos_for(&api, "D", "C");
    assert_ne!(sos_ad, SideOfStreet::KNone);
    assert_ne!(sos_da, SideOfStreet::KNone);
    assert_ne!(sos_ad, sos_da);
}

// display_ll on opposite sides (5 vs 6) should flip SOS
#[test]
fn search_display_lat_lng_flips_side_of_street() {
    use search::*;
    let d5 = pt("5");
    let d6 = pt("6");

    let api_l = do_locate(&pt("x"), |loc| loc.display_ll = Some(lat_lng(&d5)));
    let api_r = do_locate(&pt("x"), |loc| loc.display_ll = Some(lat_lng(&d6)));

    assert_ne!(
        sos_for(&api_l, "C", "D"),
        sos_for(&api_r, "C", "D"),
        "display points on opposite sides should give opposite SOS"
    );
}

// point 9 is far left of AD — beyond street_side_max_distance
#[test]
fn search_display_lat_lng_too_far_gives_none() {
    use search::*;
    let far = pt("9");
    let api = do_locate(&pt("4"), |loc| {
        loc.display_ll = Some(lat_lng(&far));
        loc.set_street_side_max_distance(100);
    });
    assert_eq!(sos_for(&api, "A", "D"), SideOfStreet::KNone);
    assert_eq!(sos_for(&api, "D", "A"), SideOfStreet::KNone);
}

#[test]
fn search_large_street_side_tolerance_suppresses_sos() {
    use search::*;
    let api = do_locate(&pt("5"), |loc| loc.set_street_side_tolerance(2000));
    assert_eq!(sos_for(&api, "C", "D"), SideOfStreet::KNone);
    assert_eq!(sos_for(&api, "D", "C"), SideOfStreet::KNone);
}

// preferred side — point 5 is offset from AD so we get a definite side

#[test]
fn search_preferred_side_opposite() {
    use search::*;
    let api = do_locate(&pt("5"), |loc| {
        loc.set_preferred_side(PreferredSide::Opposite);
    });
    assert_eq!(edge_count(&api), 1);
}

#[test]
fn search_preferred_side_same() {
    use search::*;
    let api = do_locate(&pt("5"), |loc| loc.set_preferred_side(PreferredSide::Same));
    assert_eq!(edge_count(&api), 1);
}

#[test]
fn search_preferred_side_same_vs_opposite_give_different_edges() {
    use search::*;
    let api_s = do_locate(&pt("5"), |loc| loc.set_preferred_side(PreferredSide::Same));
    let api_o = do_locate(&pt("5"), |loc| {
        loc.set_preferred_side(PreferredSide::Opposite);
    });
    assert_eq!(edge_count(&api_s), 1);
    assert_eq!(edge_count(&api_o), 1);
    assert_ne!(
        correlated_edges(&api_s)[0].graph_id,
        correlated_edges(&api_o)[0].graph_id
    );
}

// B->D edge — point 7 is ~40% along BD, point 8 is offset from BD

#[test]
fn search_partial_along_bd() {
    use search::*;
    let api = do_locate_plain(&pt("7"));
    assert!(!snapped_to_node(&api));
    assert!(has_edge(&api, "B", "D"));
    assert!(has_edge(&api, "D", "B"));
}

#[test]
fn search_side_of_street_on_ab() {
    use search::*;
    let api = do_locate_plain(&pt("8"));
    let sos_bd = sos_for(&api, "B", "A");
    let sos_db = sos_for(&api, "A", "B");
    assert_ne!(sos_bd, SideOfStreet::KNone);
    assert_ne!(sos_db, SideOfStreet::KNone);
    assert_ne!(sos_bd, sos_db);
}

// reachability — use computed points since these are off-graph locations

#[test]
fn search_reachability_zero_everything() {
    use search::*;
    let near_b = PointLL::new(
        pt("B").lng() - f64::from(0.001f32),
        pt("B").lat() - f64::from(0.01f32),
    );
    let api = do_locate(&near_b, |loc| {
        loc.set_minimum_reachability(0);
        loc.set_radius(0);
    });
    assert!(edge_count(&api) >= 1);
}

#[test]
fn search_reachability_high_radius() {
    use search::*;
    let api = do_locate(&pt("8"), |loc| {
        loc.set_minimum_reachability(0);
        loc.set_radius(20000);
    });
    assert_eq!(edge_count(&api), 10);
}

#[test]
fn search_reachability_mid_radius() {
    use search::*;
    let shortest = pt("B").distance(&pt("A")) as u32;
    let api = do_locate(&pt("B"), |loc| {
        loc.set_minimum_reachability(0);
        loc.set_radius(shortest.saturating_sub(100));
    });
    assert!(edge_count(&api) > 0);
    assert!(edge_count(&api) < 10);
}

#[test]
fn search_reachability_high_requirement() {
    use search::*;
    let near_b = PointLL::new(
        pt("B").lng() - f64::from(0.001f32),
        pt("B").lat() - f64::from(0.001f32),
    );
    let api = do_locate(&near_b, |loc| {
        loc.set_minimum_reachability(10);
        loc.set_radius(0);
    });
    for e in correlated_edges(&api) {
        assert!(e.outbound_reach >= 4);
        assert!(e.inbound_reach >= 4);
    }
}

#[test]
fn search_reachability_exact_threshold() {
    use search::*;
    let near_b = PointLL::new(
        pt("B").lng() - f64::from(0.001f32),
        pt("B").lat() - f64::from(0.01f32),
    );
    let api = do_locate(&near_b, |loc| {
        loc.set_minimum_reachability(4);
        loc.set_radius(0);
    });
    for e in correlated_edges(&api) {
        assert!(e.outbound_reach >= 4);
        assert!(e.inbound_reach >= 4);
    }
}

#[test]
fn search_reachability_lower_threshold() {
    use search::*;
    let near_b = PointLL::new(
        pt("B").lng() - f64::from(0.001f32),
        pt("B").lat() - f64::from(0.01f32),
    );
    let api = do_locate(&near_b, |loc| {
        loc.set_minimum_reachability(3);
        loc.set_radius(0);
    });
    for e in correlated_edges(&api) {
        assert!(e.outbound_reach >= 3);
        assert!(e.inbound_reach >= 3);
    }
}

// search cutoff

#[test]
fn search_cutoff_far_away_finds_nothing() {
    use search::*;
    let api = do_locate_plain(&PointLL::new(-77.0, -77.0));
    assert_eq!(edge_count(&api), 0);
}

#[test]
fn search_cutoff_too_small_finds_nothing() {
    use search::*;
    let far = PointLL::new(pt("C").lng() - 1.0, pt("C").lat() - 1.0);
    let dist = far.distance(&pt("C"));
    let api = do_locate(&far, |loc| loc.set_search_cutoff((dist - 1.0) as u32));
    assert_eq!(edge_count(&api), 0);
}

#[test]
fn search_cutoff_just_big_enough_finds_something() {
    use search::*;
    // next node should be just 500 meters away
    let api = do_locate(&pt("y"), |loc| loc.set_search_cutoff(501));
    assert!(edge_count(&api) > 0);
}

fn near_c_and_edge_pt() -> (PointLL, PointLL) {
    use search::pt;
    let near_c = PointLL::new(
        pt("C").lng() - f64::from(0.00005f32),
        pt("C").lat() + f64::from(0.00005f32),
    );
    let edge_pt = PointLL::new(pt("C").lng(), pt("C").lat() + f64::from(0.00005f32));
    (near_c, edge_pt)
}

#[test]
fn search_edge_snap_cutoff_just_out_of_reach() {
    use search::*;
    let (near_c, edge_pt) = near_c_and_edge_pt();
    let dist = near_c.distance(&edge_pt);
    let api = do_locate(&near_c, |loc| loc.set_search_cutoff((dist - 1.0) as u32));
    assert_eq!(edge_count(&api), 0);
}

#[test]
fn search_edge_snap_cutoff_just_within_reach() {
    use search::*;
    let (near_c, edge_pt) = near_c_and_edge_pt();
    let dist = near_c.distance(&edge_pt);
    let api = do_locate(&near_c, |loc| loc.set_search_cutoff((dist + 10.0) as u32));
    assert!(edge_count(&api) > 0);
}

mod street_hint {
    use super::*;

    pub fn map() -> &'static Map {
        static MAP: OnceLock<Map> = OnceLock::new();
        MAP.get_or_init(|| {
            // 1 is 10 m from CD, 20 m from the island GH, 30 m from EF and 40 m from AB
            let ascii_map = r"
        A-----------B
        |           |
        |  G-----H  |
        |           |
        |     1     |
        C-----------D
        |           |
        E-----------F
    ";

            let ways = gurka::ways! {
                "AB" => {"highway" => "residential", "name" => "Bergstraße"},
                "GH" => {"highway" => "residential", "name" => "Bergstraße"},
                "CD" => {"highway" => "residential", "name" => "Burgstraße"},
                "EF" => {"highway" => "residential", "name" => "Bahnhofstraße"},
                "ACE" => {"highway" => "residential", "name" => "Schulweg"},
                "BDF" => {"highway" => "residential", "name" => "Kirchweg"},
            };

            let layout = map_to_coordinates_default(ascii_map, 10.0);
            buildtiles(
                &layout,
                &ways,
                &Nodes::new(),
                &Relations::new(),
                "test/data/gurka_street_hint",
            )
        })
    }

    pub fn do_locate_with(
        hint: &str,
        modifier: impl FnOnce(&mut Location),
        config: Option<&Config>,
    ) -> Api {
        let mut request = Api::default();
        let options = request.options.get_or_insert_with(Default::default);
        options.action = Action::Locate as i32;
        let mut loc = Location {
            ll: Some(lat_lng(&map().nodes["1"])),
            street: hint.to_owned(),
            ..Location::default()
        };
        // the whole map is below the default reachability
        loc.set_minimum_reachability(0);
        modifier(&mut loc);
        options.locations.push(loc);

        locate(config.unwrap_or(&map().config), &mut request);
        request
    }

    pub fn do_locate(hint: &str) -> Api {
        do_locate_with(hint, |_| {}, None)
    }

    pub fn get_locate_edge_ids(api: &Api, filtered: bool) -> BTreeSet<u64> {
        correlated(api, filtered)
            .iter()
            .map(|e| e.graph_id)
            .collect()
    }

    pub fn get_way_edge_ids(from: &str, to: &str) -> BTreeSet<u64> {
        let reader = GraphReader::new(&map().config.get_child("mjolnir").unwrap()).unwrap();
        let layout = &map().nodes;
        BTreeSet::from([
            find_edge_by_nodes(&reader, layout, from, to).0.value,
            find_edge_by_nodes(&reader, layout, to, from).0.value,
        ])
    }
}

#[test]
fn street_hint_no_hint_snaps_to_closest() {
    use street_hint::*;
    assert_eq!(
        get_locate_edge_ids(&do_locate(""), false),
        get_way_edge_ids("C", "D")
    );
}

#[test]
fn street_hint_hint_beats_distance() {
    use street_hint::*;
    let api = do_locate("Bahnhofstr");
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("E", "F"));
    // what's in filtered edges is equal to no-hint unfiltered edges
    assert_eq!(
        get_locate_edge_ids(&api, true),
        get_locate_edge_ids(&do_locate(""), false)
    );
}

#[test]
fn street_hint_hint_without_match_keeps_baseline() {
    use street_hint::*;
    let api = do_locate("Hauptstr");
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("C", "D"));
    assert!(get_locate_edge_ids(&api, true).is_empty());
}

#[test]
fn street_hint_hint_outside_radius_keeps_baseline() {
    use street_hint::*;
    let api = do_locate_with("Bahnhofstr", |loc| loc.street_radius = 5, None);
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("C", "D"));
}

#[test]
fn street_hint_radius_clamped_to_max_street_radius() {
    use street_hint::*;
    // EF is 30 m away, the limit keeps it out of reach despite the large requested radius
    let mut config = map().config.clone();
    config.put("service_limits.max_street_radius", &25).unwrap();
    let api = do_locate_with("Bahnhofstr", |loc| loc.street_radius = 1000, Some(&config));
    assert_eq!(locations(&api)[0].street_radius, 25);
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("C", "D"));
}

#[test]
fn street_hint_hint_below_threshold_keeps_baseline() {
    use street_hint::*;
    // shares only `bahnhof` with Bahnhofstraße, which is half its weight
    assert_eq!(
        get_locate_edge_ids(&do_locate("Bahnhofplatz"), false),
        get_way_edge_ids("C", "D")
    );
    let api = do_locate_with("Bahnhofplatz", |loc| loc.street_threshold = 0.4, None);
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("E", "F"));
}

#[test]
fn street_hint_hint_takes_closest_best_match() {
    use street_hint::*;
    assert_eq!(
        get_locate_edge_ids(&do_locate("Bergstr"), false),
        get_way_edge_ids("G", "H")
    );
}

#[test]
fn street_hint_hint_radius_takes_all_best_matches_within() {
    use street_hint::*;
    // GH is 20 m and AB 40 m away, both are Bergstraße
    let mut ids = get_way_edge_ids("G", "H");
    ids.extend(get_way_edge_ids("A", "B"));
    let api = do_locate_with("Bergstr", |loc| loc.set_radius(50), None);
    assert_eq!(get_locate_edge_ids(&api, false), ids);
    assert!(
        locations(&api)[0]
            .correlation
            .as_ref()
            .unwrap()
            .street_matched
    );

    let api_small = do_locate_with("Bergstr", |loc| loc.set_radius(30), None);
    assert_eq!(
        get_locate_edge_ids(&api_small, false),
        get_way_edge_ids("G", "H")
    );
}

#[test]
fn street_hint_hint_unreachable_takes_next_best_match() {
    use street_hint::*;
    // the island GH is the closest best match but can't reach 3 nodes, AB is the same street
    let api = do_locate_with("Bergstr", |loc| loc.set_minimum_reachability(3), None);
    assert_eq!(get_locate_edge_ids(&api, false), get_way_edge_ids("A", "B"));
    assert!(
        locations(&api)[0]
            .correlation
            .as_ref()
            .unwrap()
            .street_matched
    );
}

#[test]
fn street_hint_hint_all_unreachable_keeps_baseline() {
    use street_hint::*;
    // no best match can reach more nodes than the map has, the baseline stays
    let reach = |loc: &mut Location| loc.set_minimum_reachability(20);
    let api = do_locate_with("Bergstr", reach, None);
    assert_eq!(
        get_locate_edge_ids(&api, false),
        get_locate_edge_ids(&do_locate_with("", reach, None), false)
    );
    assert!(
        !locations(&api)[0]
            .correlation
            .as_ref()
            .unwrap()
            .street_matched
    );
}

fn route(map: &Map, waypoints: &[&str], options: &HashMap<String, String>) -> Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        options.clone(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn street_hint_route_starts_on_hinted_street() {
    let map = street_hint::map();
    let reach: HashMap<String, String> = [
        ("/locations/0/minimum_reachability", "0"),
        ("/locations/1/minimum_reachability", "0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let result = route(map, &["1", "B"], &reach);
    assert::raw::expect_path(&result, &["Burgstraße", "Kirchweg"], "");

    let mut hinted = reach.clone();
    hinted.insert("/locations/0/street".into(), "Bahnhofstr".into());
    let result = route(map, &["1", "B"], &hinted);
    assert::raw::expect_path(&result, &["Bahnhofstraße", "Kirchweg", "Kirchweg"], "");
}

#[test]
fn street_hint_responses_report_hint() {
    let map = street_hint::map();
    // 1 matches, A has no hint and B's hint matches nothing
    let waypoints = ["1", "A", "B"];
    let mut options: HashMap<String, String> = [
        ("/locations/0/minimum_reachability", "0"),
        ("/locations/1/minimum_reachability", "0"),
        ("/locations/2/minimum_reachability", "0"),
        ("/locations/0/street", "Bahnhofstr"),
        ("/locations/2/street", "Hauptstr"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();

    let check = |matched: &Value, unhinted: &Value, unmatched: &Value| {
        assert_eq!(matched["street"].as_str(), Some("Bahnhofstr"));
        let score = matched["street_score"].as_f64().unwrap();
        assert!((score - 1.0).abs() <= 0.001, "{score}");
        assert_eq!(matched["street_matched"].as_bool(), Some(true));

        assert!(unhinted.get("street").is_none());
        assert!(unhinted.get("street_score").is_none());
        assert!(unhinted.get("street_matched").is_none());

        assert_eq!(unmatched["street"].as_str(), Some("Hauptstr"));
        assert!(unmatched["street_score"].as_f64().unwrap() < 0.6);
        assert_eq!(unmatched["street_matched"].as_bool(), Some(false));
    };

    let run = |action: Action, options: &HashMap<String, String>| -> Value {
        let mut json = String::new();
        do_action_waypoints(
            action,
            map,
            &waypoints,
            "auto",
            options.clone(),
            None,
            Some(&mut json),
            "break",
            None,
        );
        serde_json::from_str(&json).unwrap()
    };

    // normal valhalla request
    let response = run(Action::Route, &options);
    let locations = &response["trip"]["locations"];
    check(&locations[0], &locations[1], &locations[2]);

    // osrm request
    options.insert("/format".into(), "osrm".into());
    let response = run(Action::Route, &options);
    let osrm_waypoints = &response["waypoints"];
    check(&osrm_waypoints[0], &osrm_waypoints[1], &osrm_waypoints[2]);

    // locate
    options.remove("/format");
    let response = run(Action::Locate, &options);
    check(&response[0], &response[1], &response[2]);
}

#[test]
fn locate_basic_properties() {
    let ascii_map = r"
    A-1--B--2-C
    |    |    |
    3    4    5
    |    |    |
    D-6--E--7-F
    |    |    |
    8    9    0
    |    |    |
    G-a--H--b-I";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxweight" => "3.5"},
        "BC" => {"highway" => "primary", "maxheight" => "4.8"},
        "AD" => {"highway" => "residential", "maxaxles" => "3"},
        "BE" => {"highway" => "motorway_link", "hgv:conditional" => "no @ 23:00-05:00"},
        "CF" => {"highway" => "pedestrian"},
        "DE" => {"highway" => "trunk"},
        "EF" => {"highway" => "secondary"},
        "DG" => {"highway" => "trunk_link"},
        "EH" => {"highway" => "cycleway"},
        "FI" => {"highway" => "service"},
        "GH" => {"highway" => "tertiary"},
        "HI" => {"highway" => "unclassified"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let traffic_extract = test_utils::resolve("test/data/gurka_locate_basic/traffic.tar");
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_locate_basic",
        [
            ("mjolnir.concurrency", "1"),
            ("mjolnir.reclassify_links", "0"),
            ("mjolnir.traffic_extract", traffic_extract.as_str()),
        ],
    );
    test_utils::build_live_traffic_data_default(&map.config);

    // turn on some traffic for fun
    test_utils::customize_live_traffic_data(&map.config, |_reader, _tile, _index, current| {
        current.set_overall_encoded_speed(124 >> 1);
        current.set_encoded_speed1(126 >> 1);
        current.set_congestion1(0); // unknown
        current.set_breakpoint1(85);
        current.set_encoded_speed2(124 >> 1);
        current.set_congestion2(32); // middle
        current.set_breakpoint2(170);
        current.set_encoded_speed3(122 >> 1);
        current.set_congestion3(63); // high
    });

    // call locate to see some info about each edge
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut json = String::new();
    do_action_waypoints(
        Action::Locate,
        &map,
        &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "a", "b"],
        "none",
        Vec::<(String, String)>::new(),
        Some(reader.clone()),
        Some(&mut json),
        "break",
        None,
    );
    let response: Value = serde_json::from_str(&json).expect("bad json response");

    // assert the information we know is correct
    assert_eq!(response.as_array().unwrap().len(), 12);
    let way_names = [
        "AB", "BC", "AD", "BE", "CF", "DE", "EF", "DG", "EH", "FI", "GH", "HI",
    ];
    let allowed_headings = [0, 90, 180, 270, 360];
    // check each locations resulting info
    for (i, way_name) in way_names.iter().enumerate() {
        // get some info
        let mut classification = ways[*way_name]["highway"].clone();
        let link = classification.contains("_link");
        // this is stripped off into a bit on the edge
        if link {
            classification.truncate(classification.len() - 5);
        }
        // the lowest FRCs are all just service_other
        if classification == "service"
            || classification == "pedestrian"
            || classification == "cycleway"
        {
            classification = "service_other".to_owned();
        }

        // check both directions of the edge
        let edges = response
            .pointer(&format!("/{i}/edges"))
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(edges.len(), 2);

        // check if headings make sense
        let h1 = response
            .pointer(&format!("/{i}/edges/0/heading"))
            .unwrap()
            .as_f64()
            .unwrap() as i32;
        let h2 = response
            .pointer(&format!("/{i}/edges/1/heading"))
            .unwrap()
            .as_f64()
            .unwrap() as i32;
        assert_eq!(h2, (h1 + 180) % 360);

        for edge in edges {
            let p = |ptr: &str| edge.pointer(ptr).unwrap_or_else(|| panic!("{ptr} missing"));
            assert_eq!(p("/edge_info/names/0").as_str().unwrap(), *way_name);
            assert_eq!(
                p("/edge/classification/classification").as_str().unwrap(),
                classification
            );
            assert_eq!(p("/edge/classification/link").as_bool().unwrap(), link);

            // parse openlr
            OpenLr::decode(p("/linear_reference").as_str().unwrap(), true).unwrap();

            // check out some traffic
            assert_eq!(p("/live_speed/speed_0").as_i64().unwrap(), 126);
            assert!(p("/live_speed/congestion_0").is_null());
            assert_eq!(p("/live_speed/breakpoint_0").as_f64().unwrap(), 0.33);
            assert_eq!(p("/live_speed/speed_1").as_i64().unwrap(), 124);
            assert_eq!(p("/live_speed/congestion_1").as_f64().unwrap(), 0.5);
            assert_eq!(p("/live_speed/breakpoint_1").as_f64().unwrap(), 0.66);
            assert_eq!(p("/live_speed/speed_2").as_i64().unwrap(), 122);
            assert_eq!(p("/live_speed/congestion_2").as_f64().unwrap(), 1.0);

            // make sure the heading was determined correctly
            let heading = p("/heading").as_f64().unwrap() as i32;
            assert!(allowed_headings.contains(&heading));

            // are there access restrictions
            if ways[*way_name].len() == 2 {
                assert_eq!(p("/access_restrictions").as_array().unwrap().len(), 1);
            }
        }
    }

    // if we  search with a cutoff and a certain heading and tolerance we should end up with no results
    let cutoff_options = [
        ("/locations/0/heading", "45"),
        ("/locations/0/heading_tolerance", "20"),
        ("/locations/0/search_cutoff", "1"),
    ];
    let result = do_action_waypoints(
        Action::Locate,
        &map,
        &["1", "2"],
        "none",
        cutoff_options,
        Some(reader.clone()),
        Some(&mut json),
        "break",
        None,
    );
    let loc = &locations(&result)[0];
    assert_eq!(loc.heading_tolerance(), 20);
    assert_eq!(loc.heading(), 45);
    assert_eq!(loc.search_cutoff(), 1);
    assert!(loc.correlation.as_ref().unwrap().edges.is_empty());
    assert!(!loc.correlation.as_ref().unwrap().filtered_edges.is_empty());

    let result = do_action_waypoints(
        Action::Route,
        &map,
        &["1", "2"],
        "auto",
        cutoff_options,
        Some(reader),
        Some(&mut json),
        "break",
        None,
    );
    let loc = &locations(&result)[0];
    assert_eq!(loc.heading_tolerance(), 20);
    assert_eq!(loc.heading(), 45);
    assert_eq!(loc.search_cutoff(), 1);

    // filtered edges should have been moved to edges
    assert!(!loc.correlation.as_ref().unwrap().edges.is_empty());
    assert!(loc.correlation.as_ref().unwrap().filtered_edges.is_empty());
    let info = result.info.as_ref().unwrap();
    assert_eq!(info.warnings.len(), 1);
    assert_eq!(info.warnings[0].code, 215);
}

#[test]
fn locate_locate_shoulder() {
    let ascii_map = r"
    A---B---C
    |   |   |
    D---E---F
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "shoulder" => "yes"},
        "BC" => {"highway" => "motorway", "shoulder" => "false"}, // Tagged as false
        "AD" => {"highway" => "residential"},                     // No shoulder tag
        "BE" => {"highway" => "residential", "shoulder" => "yes"},
        "CF" => {"highway" => "residential"},
        "DE" => {"highway" => "tertiary"},
        "EF" => {"highway" => "tertiary", "shoulder" => "yes"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_locate_shoulder_moderate",
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut json = String::new();
    do_action_waypoints(
        Action::Locate,
        &map,
        &["B", "C", "E", "F"],
        "none",
        Vec::<(String, String)>::new(),
        Some(reader),
        Some(&mut json),
        "break",
        None,
    );

    let response: Value = serde_json::from_str(&json).unwrap();

    let expected_shoulders: HashMap<&str, bool> = HashMap::from([
        ("AB", true),
        ("BC", false),
        ("AD", false),
        ("BE", true),
        ("CF", false),
        ("DE", false),
        ("EF", true),
    ]);

    for location in response.as_array().unwrap() {
        for edge in location["edges"].as_array().unwrap() {
            let way_name = edge["edge_info"]["names"][0].as_str().unwrap();

            assert!(edge.get("shoulder").is_some());

            let shoulder_value = edge["shoulder"].as_bool().unwrap();
            assert_eq!(
                shoulder_value,
                expected_shoulders.get(way_name).copied().unwrap_or(false),
                "Way {way_name} has incorrect shoulder value."
            );
        }
    }
}
